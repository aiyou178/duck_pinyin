//! Shared vector handling for the native catalog and stable V1 entrypoints.

use std::{
    borrow::Cow,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
};

use duckdb::{
    core::Inserter,
    ffi::{
        duckdb_data_chunk, duckdb_data_chunk_get_column_count, duckdb_data_chunk_get_size,
        duckdb_data_chunk_get_vector, duckdb_list_entry, duckdb_list_vector_get_child,
        duckdb_list_vector_get_size, duckdb_string_t, duckdb_struct_vector_get_child,
        duckdb_vector, duckdb_vector_get_data, duckdb_vector_get_validity,
    },
    vtab::arrow::WritableVector,
};

use crate::{
    romanization::{CharDictionary, CharDictionaryBuilder, WordTrie, WordTrieBuilder},
    romanize, search,
};

const CHAR: u8 = 0;
const WORD: u8 = 1;
const TOKENS: u8 = 2;
const BATCH: u8 = 3;
const PATTERNS: u8 = 4;
const PATTERNS_MODE: u8 = 5;
const REGEX: u8 = 6;
const REGEX_MODE: u8 = 7;
const PHRASE: u8 = 8;
const MATCHES: u8 = 9;
const ENGLISH_STEM: u8 = 10;
const ENGLISH_NORMALIZE: u8 = 11;
const WORD_ENGLISH: u8 = 12;
const WORD_ENGLISH_BATCH: u8 = 13;
const INITIALS: u8 = 14;
const INITIALS_BATCH: u8 = 15;
const INITIALS_QUERY_TOKENS: u8 = 16;
const INITIALS_PHRASE: u8 = 17;
const WORD_FILTERED: u8 = 18;
const WORD_FILTERED_BATCH: u8 = 19;

const MAX_COLUMNS: usize = 5;
const NULL_LIST_LEN: u32 = u32::MAX;

#[cfg(feature = "extension")]
mod v1;
#[cfg(feature = "extension")]
pub(crate) use v1::register;

#[cfg(feature = "catalog")]
mod catalog;

/// Read-only view of the input. Raw C API access avoids `ListVector::child`,
/// which reserves capacity even for input vectors and assumes a chosen size.
/// DuckDB flattens scalar callback input, including nested child vectors.
/// Hoisting per-column vector, data, and validity pointers removes per-row
/// C API calls from the inner evaluation loops.
struct Inputs {
    vectors: [duckdb_vector; MAX_COLUMNS],
    data: [*const c_void; MAX_COLUMNS],
    validity: [*const u64; MAX_COLUMNS],
    columns: usize,
    rows: usize,
    has_nulls: bool,
}

impl Inputs {
    // Both entrypoints borrow a live, flattened DuckDB chunk for this callback.
    fn from_chunk(chunk: duckdb_data_chunk) -> Self {
        unsafe {
            let columns = duckdb_data_chunk_get_column_count(chunk) as usize;
            assert!(
                columns <= MAX_COLUMNS,
                "duck_pinyin scalar column count exceeded limit"
            );
            let rows = duckdb_data_chunk_get_size(chunk) as usize;
            let mut vectors = [std::ptr::null_mut(); MAX_COLUMNS];
            let mut data = [std::ptr::null(); MAX_COLUMNS];
            let mut validity = [std::ptr::null(); MAX_COLUMNS];
            let mut has_nulls = false;
            for col in 0..columns {
                let vector = duckdb_data_chunk_get_vector(chunk, col as u64);
                vectors[col] = vector;
                data[col] = duckdb_vector_get_data(vector);
                let mask = duckdb_vector_get_validity(vector);
                validity[col] = mask;
                if !mask.is_null() {
                    has_nulls = true;
                }
            }
            Self {
                vectors,
                data,
                validity,
                columns,
                rows,
                has_nulls,
            }
        }
    }

    #[inline(always)]
    fn row_is_null(&self, row: usize) -> bool {
        if !self.has_nulls {
            return false;
        }
        for col in 0..self.columns {
            let mask = self.validity[col];
            if !mask.is_null() && !unsafe { validity_is_valid(mask, row) } {
                return true;
            }
        }
        false
    }

    #[inline(always)]
    fn bytes(&self, column: usize, row: usize) -> &[u8] {
        // SAFETY: registered VARCHAR column, live chunk, valid row. Callers
        // skip rows with any NULL argument before requesting a value.
        unsafe { read_bytes(self.data[column].cast::<duckdb_string_t>(), row) }
    }

    #[inline(always)]
    fn str(&self, column: usize, row: usize) -> Cow<'_, str> {
        // SAFETY: registered VARCHAR column, live chunk, valid row. Callers
        // skip rows with any NULL argument before requesting a value.
        unsafe { read_str(self.data[column].cast::<duckdb_string_t>(), row) }
    }

    #[inline(always)]
    fn boolean(&self, column: usize, row: usize) -> bool {
        // SAFETY: registered BOOLEAN column and a non-NULL in-bounds row.
        unsafe { *self.data[column].cast::<bool>().add(row) }
    }

    #[inline(always)]
    fn integer(&self, column: usize, row: usize) -> i32 {
        // SAFETY: registered INTEGER column and a non-NULL in-bounds row.
        unsafe { *self.data[column].cast::<i32>().add(row) }
    }

    fn map_entries_children(
        &self,
        column: usize,
    ) -> (
        *const u64,
        *const duckdb_string_t,
        *const u64,
        *const duckdb_string_t,
        *const u64,
    ) {
        // A DuckDB MAP is a LIST of STRUCT(key, value). These borrowed child
        // pointers remain valid until this callback returns.
        unsafe {
            let entries = duckdb_list_vector_get_child(self.vectors[column]);
            let keys = duckdb_struct_vector_get_child(entries, 0);
            let values = duckdb_struct_vector_get_child(entries, 1);
            (
                duckdb_vector_get_validity(entries),
                duckdb_vector_get_data(keys).cast::<duckdb_string_t>(),
                duckdb_vector_get_validity(keys),
                duckdb_vector_get_data(values).cast::<duckdb_string_t>(),
                duckdb_vector_get_validity(values),
            )
        }
    }

    fn build_char_dictionary(
        &self,
        column: usize,
        (offset, end): (usize, usize),
    ) -> Result<CharDictionary, String> {
        let (entries_val, keys_data, keys_val, values_data, values_val) =
            self.map_entries_children(column);
        let mut builder = CharDictionaryBuilder::with_capacity(end - offset);
        for index in offset..end {
            if is_null_mask(entries_val, index)
                || is_null_mask(keys_val, index)
                || is_null_mask(values_val, index)
            {
                return Err("pinyin override MAP keys and values must not be NULL".into());
            }
            // SAFETY: both children are VARCHAR, non-NULL and bounds checked.
            let key = unsafe { read_str(keys_data, index) };
            let value = unsafe { read_str(values_data, index) };
            if key.is_empty() || key.chars().count() != 1 {
                return Err(
                    "character override MAP keys must contain exactly one character".into(),
                );
            }
            builder.insert(&key, &value);
        }
        Ok(builder.build())
    }

    fn build_word_trie(
        &self,
        column: usize,
        (offset, end): (usize, usize),
    ) -> Result<WordTrie, String> {
        let (entries_val, keys_data, keys_val, values_data, values_val) =
            self.map_entries_children(column);
        let mut builder = WordTrieBuilder::with_capacity(end - offset);
        for index in offset..end {
            if is_null_mask(entries_val, index)
                || is_null_mask(keys_val, index)
                || is_null_mask(values_val, index)
            {
                return Err("pinyin override MAP keys and values must not be NULL".into());
            }
            // SAFETY: both children are VARCHAR, non-NULL and bounds checked.
            let key = unsafe { read_str(keys_data, index) };
            let value = unsafe { read_str(values_data, index) };
            if key.is_empty() {
                return Err("word override MAP keys must not be empty".into());
            }
            builder.insert(&key, &value);
        }
        Ok(builder.build())
    }
}

#[derive(Default)]
struct CharMapCache {
    child_size: Option<u64>,
    bounds: Option<(usize, usize)>,
    dict: Option<CharDictionary>,
}

impl CharMapCache {
    fn get<'a>(
        &'a mut self,
        input: &Inputs,
        column: usize,
        row: usize,
    ) -> Result<Option<&'a CharDictionary>, String> {
        let child_size = *self
            .child_size
            .get_or_insert_with(|| unsafe { duckdb_list_vector_get_size(input.vectors[column]) });
        let bounds = list_bounds_raw(
            input.data[column].cast::<duckdb_list_entry>(),
            child_size,
            row,
        )?;
        if bounds.0 == bounds.1 {
            return Ok(None);
        }
        if self.bounds != Some(bounds) {
            let dict = input.build_char_dictionary(column, bounds)?;
            self.dict = Some(dict);
            self.bounds = Some(bounds);
        }
        Ok(self.dict.as_ref())
    }
}

#[derive(Default)]
struct WordMapCache {
    child_size: Option<u64>,
    bounds: Option<(usize, usize)>,
    trie: Option<WordTrie>,
}

impl WordMapCache {
    fn get<'a>(
        &'a mut self,
        input: &Inputs,
        column: usize,
        row: usize,
    ) -> Result<Option<&'a WordTrie>, String> {
        let child_size = *self
            .child_size
            .get_or_insert_with(|| unsafe { duckdb_list_vector_get_size(input.vectors[column]) });
        let bounds = list_bounds_raw(
            input.data[column].cast::<duckdb_list_entry>(),
            child_size,
            row,
        )?;
        if bounds.0 == bounds.1 {
            return Ok(None);
        }
        if self.bounds != Some(bounds) {
            let trie = input.build_word_trie(column, bounds)?;
            self.trie = Some(trie);
            self.bounds = Some(bounds);
        }
        Ok(self.trie.as_ref())
    }
}

#[derive(Default)]
struct MatchCache {
    query: Vec<u8>,
    mode: Vec<u8>,
    slope: i32,
    generated: bool,
    compiled: Option<search::CompiledQuery>,
}

#[inline(always)]
unsafe fn validity_is_valid(validity: *const u64, row: usize) -> bool {
    (unsafe { *validity.add(row >> 6) } & (1u64 << (row & 63))) != 0
}

#[inline(always)]
fn is_null_mask(validity: *const u64, row: usize) -> bool {
    !validity.is_null() && !unsafe { validity_is_valid(validity, row) }
}

/// Borrow raw bytes from a non-NULL VARCHAR in a flattened DuckDB vector
/// without calling into the C API or validating UTF-8.
///
/// # Safety
/// `data` must point to the `duckdb_string_t` buffer of a live VARCHAR vector
/// and `row` must be an in-bounds non-NULL index.
#[inline(always)]
unsafe fn read_bytes<'a>(data: *const duckdb_string_t, row: usize) -> &'a [u8] {
    let string = unsafe { &*data.add(row) };
    let len = unsafe { string.value.inlined.length as usize };
    if len <= 12 {
        unsafe {
            std::slice::from_raw_parts(string.value.inlined.inlined.as_ptr().cast::<u8>(), len)
        }
    } else {
        unsafe { std::slice::from_raw_parts(string.value.pointer.ptr.cast::<u8>(), len) }
    }
}

/// Borrow a non-NULL VARCHAR from a flattened DuckDB vector without calling
/// into the C API or allocating a heap `String` for valid UTF-8.
#[inline(always)]
unsafe fn read_str<'a>(data: *const duckdb_string_t, row: usize) -> Cow<'a, str> {
    String::from_utf8_lossy(unsafe { read_bytes(data, row) })
}

#[inline]
fn list_bounds_raw(
    entries: *const duckdb_list_entry,
    child_size: u64,
    row: usize,
) -> Result<(usize, usize), String> {
    // SAFETY: the parent is a live LIST/MAP and row is non-NULL and in bounds.
    let entry = unsafe { *entries.add(row) };
    let offset = usize::try_from(entry.offset).map_err(|_| "list offset exceeds address space")?;
    let length = usize::try_from(entry.length).map_err(|_| "list length exceeds address space")?;
    let end = offset.checked_add(length).ok_or("list bounds overflow")?;
    if end as u64 > child_size {
        return Err("invalid DuckDB list bounds".into());
    }
    Ok((offset, end))
}

fn invoke_batch<const OP: u8>(
    input: &Inputs,
    output: &mut dyn WritableVector,
) -> Result<(), String> {
    let in_list = input.vectors[0];
    let entries = input.data[0].cast::<duckdb_list_entry>();
    let child_size = unsafe { duckdb_list_vector_get_size(in_list) };

    let mut total = 0usize;
    for row in 0..input.rows {
        if input.row_is_null(row) {
            continue;
        }
        let (offset, end) = list_bounds_raw(entries, child_size, row)?;
        total = total
            .checked_add(end - offset)
            .ok_or("pinyin output list size overflow")?;
    }

    let mut out_list = output.list_vector();
    out_list.try_reserve(total).map_err(|err| err.to_string())?;
    // Reserve once before taking a child wrapper: later reallocations would
    // invalidate a child pointer. Its capacity is total, not STANDARD_VECTOR_SIZE.
    let mut out_child = out_list.child(total);

    let in_child = unsafe { duckdb_list_vector_get_child(in_list) };
    let in_child_data = unsafe { duckdb_vector_get_data(in_child).cast::<duckdb_string_t>() };
    let in_child_validity = unsafe { duckdb_vector_get_validity(in_child) };
    let in_child_has_nulls = !in_child_validity.is_null();

    let mut scratch = romanize::Scratch::default();
    let mut out_buf = String::new();
    let mut out_offset = 0usize;

    for row in 0..input.rows {
        if input.row_is_null(row) {
            out_list.set_entry(row, out_offset, 0);
            out_list.set_null(row);
            continue;
        }
        let entry = unsafe { *entries.add(row) };
        let offset = entry.offset as usize;
        let len = entry.length as usize;
        let end = offset + len;
        out_list.set_entry(row, out_offset, len);
        let stem = OP == WORD_ENGLISH_BATCH && (input.columns <= 1 || input.boolean(1, row));

        for idx in offset..end {
            if in_child_has_nulls && !unsafe { validity_is_valid(in_child_validity, idx) } {
                out_child.set_null(out_offset);
            } else {
                let text = unsafe { read_str(in_child_data, idx) };
                match OP {
                    BATCH => {
                        romanize::word_romanize_into(&text, None, None, &mut scratch, &mut out_buf)
                    }
                    WORD_ENGLISH_BATCH => romanize::word_romanize_english_into(
                        &text,
                        stem,
                        None,
                        None,
                        &mut scratch,
                        &mut out_buf,
                    ),
                    INITIALS_BATCH => {
                        romanize::initials_into(&text, None, None, &mut scratch, &mut out_buf)
                    }
                    WORD_FILTERED_BATCH => romanize::word_romanize_filtered_into(
                        &text,
                        None,
                        None,
                        &mut scratch,
                        &mut out_buf,
                    ),
                    _ => unreachable!("invalid batch scalar operation"),
                }
                out_child.insert(out_offset, out_buf.as_str());
            }
            out_offset += 1;
        }
    }
    out_list.try_set_len(total).map_err(|err| err.to_string())?;
    Ok(())
}

fn invoke<const OP: u8>(input: &Inputs, output: &mut dyn WritableVector) -> Result<(), String> {
    if matches!(
        OP,
        BATCH | WORD_ENGLISH_BATCH | INITIALS_BATCH | WORD_FILTERED_BATCH
    ) {
        return invoke_batch::<OP>(input, output);
    }

    if matches!(OP, PATTERNS | PATTERNS_MODE | INITIALS_QUERY_TOKENS) {
        let mut lengths: Vec<u32> = Vec::with_capacity(input.rows);
        let mut values: Vec<String> = Vec::with_capacity(input.rows.saturating_mul(3));
        let mut scratch = romanize::Scratch::default();
        for row in 0..input.rows {
            if input.row_is_null(row) {
                lengths.push(NULL_LIST_LEN);
            } else if OP == INITIALS_QUERY_TOKENS {
                let start = values.len();
                let value = input.str(0, row);
                romanize::initials_query_tokens_append(&value, &mut scratch, &mut values);
                let len = u32::try_from(values.len() - start)
                    .ok()
                    .filter(|&len| len != NULL_LIST_LEN)
                    .ok_or("pinyin output list length overflow")?;
                lengths.push(len);
            } else {
                let value = input.str(0, row);
                let mode = if OP == PATTERNS_MODE {
                    input.str(1, row)
                } else {
                    Cow::Borrowed("compat")
                };
                let generated_column = if OP == PATTERNS_MODE { 2 } else { 1 };
                let generated =
                    input.columns > generated_column && input.boolean(generated_column, row);
                let patterns = search::patterns(&value, &mode, generated)?;
                let len = u32::try_from(patterns.len())
                    .ok()
                    .filter(|&len| len != NULL_LIST_LEN)
                    .ok_or("pinyin output list length overflow")?;
                values.extend(patterns);
                lengths.push(len);
            }
        }
        return write_flat_lists(output, &lengths, &values);
    }

    let mut vector = output.flat_vector();
    if OP == MATCHES {
        let mut cache = MatchCache::default();
        // SAFETY: registered BOOLEAN output vector; data buffer stays valid across set_null calls.
        let out_ptr = unsafe { vector.as_mut_ptr::<bool>() };
        for row in 0..input.rows {
            if input.row_is_null(row) {
                vector.set_null(row);
                continue;
            }
            let query_bytes = input.bytes(1, row);
            let mode_bytes = if input.columns > 2 {
                input.bytes(2, row)
            } else {
                b"compat"
            };
            let slope = if input.columns > 3 {
                input.integer(3, row)
            } else {
                0
            };
            let generated = input.columns > 4 && input.boolean(4, row);
            let hit = cache.compiled.is_some()
                && cache.slope == slope
                && cache.generated == generated
                && cache.query.as_slice() == query_bytes
                && cache.mode.as_slice() == mode_bytes;
            if !hit {
                let query = String::from_utf8_lossy(query_bytes);
                let mode = String::from_utf8_lossy(mode_bytes);
                let compiled = search::CompiledQuery::compile(&query, &mode, generated, slope)?;
                cache.query.clear();
                cache.query.extend_from_slice(query_bytes);
                cache.mode.clear();
                cache.mode.extend_from_slice(mode_bytes);
                cache.slope = slope;
                cache.generated = generated;
                cache.compiled = Some(compiled);
            }
            let compiled = cache.compiled.as_ref().unwrap();
            let matched = if compiled.is_empty() {
                false
            } else {
                let value = input.str(0, row);
                compiled.matches(&value)
            };
            // SAFETY: registered BOOLEAN output, row < input.len(), no other
            // mutable wrapper/reference to this output vector is held.
            unsafe { *out_ptr.add(row) = matched };
        }
        return Ok(());
    }

    let mut scratch = romanize::Scratch::default();
    let mut out_buf = String::new();
    let mut token_buf: Vec<String> = Vec::new();
    let mut seg_buf: Vec<Cow<'_, str>> = Vec::new();
    let mut char_map_cache = CharMapCache::default();
    let mut word_map_cache = WordMapCache::default();
    let (tokens_entries, tokens_child_size, tokens_child_data, tokens_child_validity) =
        if OP == TOKENS {
            let list = input.vectors[0];
            let child = unsafe { duckdb_list_vector_get_child(list) };
            (
                input.data[0].cast::<duckdb_list_entry>(),
                unsafe { duckdb_list_vector_get_size(list) },
                unsafe {
                    duckdb_vector_get_data(child)
                        .cast_const()
                        .cast::<duckdb_string_t>()
                },
                unsafe { duckdb_vector_get_validity(child).cast_const() },
            )
        } else {
            (std::ptr::null(), 0, std::ptr::null(), std::ptr::null())
        };

    for row in 0..input.rows {
        if input.row_is_null(row) {
            vector.set_null(row);
            continue;
        }

        match OP {
            CHAR => {
                let value = input.str(0, row);
                if input.columns == 1 {
                    romanize::char_romanize_into(&value, None, &mut out_buf);
                } else {
                    let chars = char_map_cache.get(input, 1, row)?;
                    romanize::char_romanize_into(&value, chars, &mut out_buf);
                }
            }
            WORD => {
                let value = input.str(0, row);
                if input.columns == 1 {
                    romanize::word_romanize_into(&value, None, None, &mut scratch, &mut out_buf);
                } else {
                    let chars = char_map_cache.get(input, 1, row)?;
                    let words = word_map_cache.get(input, 2, row)?;
                    romanize::word_romanize_into(&value, chars, words, &mut scratch, &mut out_buf);
                }
            }
            TOKENS => {
                let (offset, end) = list_bounds_raw(tokens_entries, tokens_child_size, row)?;
                seg_buf.clear();
                seg_buf.reserve(end - offset);
                let child_has_nulls = !tokens_child_validity.is_null();
                for idx in offset..end {
                    if child_has_nulls && !unsafe { validity_is_valid(tokens_child_validity, idx) }
                    {
                        return Err(
                            "pinyin_word_romanize_tokens does not accept NULL list elements".into(),
                        );
                    }
                    seg_buf.push(unsafe { read_str(tokens_child_data, idx) });
                }
                romanize::word_tokens_into(&seg_buf, &mut out_buf);
            }
            ENGLISH_STEM => {
                let value = input.str(0, row);
                romanize::english_stem_into(&value, &mut scratch.english, &mut out_buf);
            }
            ENGLISH_NORMALIZE => {
                let value = input.str(0, row);
                let stem = input.columns <= 1 || input.boolean(1, row);
                romanize::english_normalize_into(&value, stem, &mut scratch.english, &mut out_buf);
            }
            WORD_ENGLISH => {
                let value = input.str(0, row);
                let stem = input.columns <= 1 || input.boolean(1, row);
                if input.columns <= 2 {
                    romanize::word_romanize_english_into(
                        &value,
                        stem,
                        None,
                        None,
                        &mut scratch,
                        &mut out_buf,
                    );
                } else {
                    let chars = char_map_cache.get(input, 2, row)?;
                    let words = word_map_cache.get(input, 3, row)?;
                    romanize::word_romanize_english_into(
                        &value,
                        stem,
                        chars,
                        words,
                        &mut scratch,
                        &mut out_buf,
                    );
                }
            }
            INITIALS => {
                let value = input.str(0, row);
                if input.columns == 1 {
                    romanize::initials_into(&value, None, None, &mut scratch, &mut out_buf);
                } else {
                    let chars = char_map_cache.get(input, 1, row)?;
                    let words = word_map_cache.get(input, 2, row)?;
                    romanize::initials_into(&value, chars, words, &mut scratch, &mut out_buf);
                }
            }
            INITIALS_PHRASE => {
                let query = input.str(0, row);
                let slope = if input.columns > 1 {
                    input.integer(1, row)
                } else {
                    0
                };
                search::initials_phrase_regex_into(
                    &query,
                    slope,
                    &mut scratch,
                    &mut token_buf,
                    &mut out_buf,
                )?;
            }
            WORD_FILTERED => {
                let value = input.str(0, row);
                if input.columns == 1 {
                    romanize::word_romanize_filtered_into(
                        &value,
                        None,
                        None,
                        &mut scratch,
                        &mut out_buf,
                    );
                } else {
                    let chars = char_map_cache.get(input, 1, row)?;
                    let words = word_map_cache.get(input, 2, row)?;
                    romanize::word_romanize_filtered_into(
                        &value,
                        chars,
                        words,
                        &mut scratch,
                        &mut out_buf,
                    );
                }
            }
            REGEX | REGEX_MODE | PHRASE => {
                let value = input.str(0, row);
                let mode = match OP {
                    REGEX_MODE => input.str(1, row),
                    PHRASE => Cow::Borrowed("full"),
                    _ => Cow::Borrowed("compat"),
                };
                let slope_column = if OP == REGEX_MODE { 2 } else { 1 };
                let slope = if input.columns > slope_column {
                    input.integer(slope_column, row)
                } else {
                    0
                };
                let generated = OP != PHRASE
                    && input.columns > slope_column + 1
                    && input.boolean(slope_column + 1, row);
                search::phrase_regex_into(&value, &mode, generated, slope, &mut out_buf)?;
            }
            _ => return Err("invalid pinyin scalar operation".into()),
        }
        vector.insert(row, out_buf.as_str());
    }
    Ok(())
}

fn write_flat_lists(
    output: &mut dyn WritableVector,
    lengths: &[u32],
    values: &[String],
) -> Result<(), String> {
    let total = values.len();
    let mut vector = output.list_vector();
    vector.try_reserve(total).map_err(|err| err.to_string())?;
    let mut offset = 0;
    // Reserve once before taking a child wrapper: later reallocations would
    // invalidate a child pointer. Its capacity is total, not STANDARD_VECTOR_SIZE.
    let child = vector.child(total);
    for (row, &len) in lengths.iter().enumerate() {
        if len == NULL_LIST_LEN {
            vector.set_entry(row, offset, 0);
            vector.set_null(row);
        } else {
            let count = len as usize;
            vector.set_entry(row, offset, count);
            for value in &values[offset..offset + count] {
                child.insert(offset, value.as_str());
                offset += 1;
            }
        }
    }
    vector.try_set_len(total).map_err(|err| err.to_string())?;
    Ok(())
}
