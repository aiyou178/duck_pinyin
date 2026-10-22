//! The only DuckDB-specific layer. Core modules remain usable without DuckDB.

use std::{
    collections::HashMap,
    error::Error,
    panic::{AssertUnwindSafe, catch_unwind},
};

use duckdb::{
    Connection,
    core::{DataChunkHandle, Inserter, LogicalTypeHandle, LogicalTypeId},
    ffi::{
        duckdb_data_chunk_get_vector, duckdb_list_entry, duckdb_list_vector_get_child,
        duckdb_list_vector_get_size, duckdb_string_t, duckdb_struct_vector_get_child,
        duckdb_validity_row_is_valid, duckdb_vector, duckdb_vector_get_data,
        duckdb_vector_get_validity,
    },
    types::DuckString,
    vscalar::{ScalarFunctionSignature, VScalar},
    vtab::arrow::WritableVector,
};

use crate::{romanize, search};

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

struct PinyinScalar<const OP: u8>;

pub(crate) fn register(con: &Connection) -> Result<(), Box<dyn Error>> {
    con.register_scalar_function::<PinyinScalar<CHAR>>("pinyin_char_romanize")?;
    con.register_scalar_function::<PinyinScalar<WORD>>("pinyin_word_romanize")?;
    con.register_scalar_function::<PinyinScalar<TOKENS>>("pinyin_word_romanize_tokens")?;
    con.register_scalar_function::<PinyinScalar<BATCH>>("pinyin_word_romanize_batch")?;
    con.register_scalar_function::<PinyinScalar<PATTERNS>>("pinyin_regex_phrase_patterns")?;
    con.register_scalar_function::<PinyinScalar<PATTERNS_MODE>>(
        "pinyin_regex_phrase_patterns_mode",
    )?;
    con.register_scalar_function::<PinyinScalar<REGEX>>("pinyin_regex_phrase")?;
    con.register_scalar_function::<PinyinScalar<REGEX_MODE>>("pinyin_regex_phrase_mode")?;
    con.register_scalar_function::<PinyinScalar<PHRASE>>("pinyin_phrase")?;
    con.register_scalar_function::<PinyinScalar<MATCHES>>("pinyin_matches")?;
    Ok(())
}

impl<const OP: u8> VScalar for PinyinScalar<OP> {
    type State = ();

    fn invoke(
        _: &Self::State,
        input: &mut DataChunkHandle,
        output: &mut dyn WritableVector,
    ) -> Result<(), Box<dyn Error>> {
        // Catch the complete callback, including vector handling, so errors
        // have a stable SQL-facing message in addition to duckdb-rs's guard.
        match catch_unwind(AssertUnwindSafe(|| invoke::<OP>(input, output))) {
            Ok(Ok(())) => Ok(()),
            // duckdb-rs uses CString when reporting errors: sanitize embedded
            // NULs from user-controlled error messages before returning them.
            Ok(Err(error)) => Err(error.replace('\0', "\\0").into()),
            Err(_) => Err("duck_pinyin panicked while evaluating a function".into()),
        }
    }

    fn signatures() -> Vec<ScalarFunctionSignature> {
        match OP {
            CHAR => vec![
                signature(vec![varchar()], varchar()),
                signature(vec![varchar(), dictionary()], varchar()),
            ],
            WORD => vec![
                signature(vec![varchar()], varchar()),
                signature(vec![varchar(), dictionary(), dictionary()], varchar()),
            ],
            TOKENS => vec![signature(vec![strings()], varchar())],
            BATCH => vec![signature(vec![strings()], strings())],
            PATTERNS => vec![
                signature(vec![varchar()], strings()),
                signature(vec![varchar(), boolean()], strings()),
            ],
            PATTERNS_MODE => vec![
                signature(vec![varchar(), varchar()], strings()),
                signature(vec![varchar(), varchar(), boolean()], strings()),
            ],
            REGEX => vec![
                signature(vec![varchar()], varchar()),
                signature(vec![varchar(), integer()], varchar()),
                signature(vec![varchar(), integer(), boolean()], varchar()),
            ],
            REGEX_MODE => vec![
                signature(vec![varchar(), varchar()], varchar()),
                signature(vec![varchar(), varchar(), integer()], varchar()),
                signature(vec![varchar(), varchar(), integer(), boolean()], varchar()),
            ],
            PHRASE => vec![
                signature(vec![varchar()], varchar()),
                signature(vec![varchar(), integer()], varchar()),
            ],
            MATCHES => vec![
                signature(vec![varchar(), varchar()], boolean()),
                signature(vec![varchar(), varchar(), varchar()], boolean()),
                signature(vec![varchar(), varchar(), varchar(), integer()], boolean()),
                signature(
                    vec![varchar(), varchar(), varchar(), integer(), boolean()],
                    boolean(),
                ),
            ],
            _ => unreachable!("invalid scalar operation"),
        }
    }
}

fn varchar() -> LogicalTypeHandle {
    LogicalTypeId::Varchar.into()
}

fn boolean() -> LogicalTypeHandle {
    LogicalTypeId::Boolean.into()
}

fn integer() -> LogicalTypeHandle {
    LogicalTypeId::Integer.into()
}

fn strings() -> LogicalTypeHandle {
    LogicalTypeHandle::list(&varchar())
}

fn dictionary() -> LogicalTypeHandle {
    LogicalTypeHandle::map(&varchar(), &varchar())
}

fn signature(
    parameters: Vec<LogicalTypeHandle>,
    result: LogicalTypeHandle,
) -> ScalarFunctionSignature {
    ScalarFunctionSignature::exact(parameters, result)
}

/// Read-only view of the input. Raw C API access avoids `ListVector::child`,
/// which reserves capacity even for input vectors and assumes a chosen size.
/// DuckDB flattens scalar callback input, including nested child vectors.
struct Inputs<'a> {
    chunk: &'a DataChunkHandle,
}

impl Inputs<'_> {
    fn vector(&self, column: usize) -> duckdb_vector {
        // SAFETY: columns come from a registered exact signature and the chunk
        // stays live for the complete callback.
        unsafe { duckdb_data_chunk_get_vector(self.chunk.get_ptr(), column as u64) }
    }

    fn row_is_null(&self, row: usize) -> bool {
        (0..self.chunk.num_columns()).any(|column| is_null(self.vector(column), row))
    }

    fn string(&self, column: usize, row: usize) -> String {
        // SAFETY: registered VARCHAR column, live chunk, valid row. Callers
        // skip rows with any NULL argument before requesting a value.
        unsafe { read_string(self.vector(column), row) }
    }

    fn boolean(&self, column: usize, row: usize) -> bool {
        // SAFETY: registered BOOLEAN column and a non-NULL in-bounds row.
        unsafe {
            *duckdb_vector_get_data(self.vector(column))
                .cast::<bool>()
                .add(row)
        }
    }

    fn integer(&self, column: usize, row: usize) -> i32 {
        // SAFETY: registered INTEGER column and a non-NULL in-bounds row.
        unsafe {
            *duckdb_vector_get_data(self.vector(column))
                .cast::<i32>()
                .add(row)
        }
    }

    fn list(&self, column: usize, row: usize) -> Result<Vec<Option<String>>, String> {
        let vector = self.vector(column);
        let (offset, end) = list_bounds(vector, row)?;
        // SAFETY: registered VARCHAR[] column. The child belongs to the live
        // input vector, and list_bounds checked every child index.
        let child = unsafe { duckdb_list_vector_get_child(vector) };
        Ok((offset..end)
            .map(|index| {
                if is_null(child, index) {
                    None
                } else {
                    Some(unsafe { read_string(child, index) })
                }
            })
            .collect())
    }

    fn dictionary(
        &self,
        column: usize,
        row: usize,
        characters: bool,
    ) -> Result<HashMap<String, String>, String> {
        let vector = self.vector(column);
        let (offset, end) = list_bounds(vector, row)?;
        // A DuckDB MAP is a LIST of STRUCT(key, value). These borrowed child
        // pointers remain valid until this callback returns.
        let entries = unsafe { duckdb_list_vector_get_child(vector) };
        let keys = unsafe { duckdb_struct_vector_get_child(entries, 0) };
        let values = unsafe { duckdb_struct_vector_get_child(entries, 1) };
        let mut dictionary = HashMap::with_capacity(end - offset);
        for index in offset..end {
            if is_null(entries, index) || is_null(keys, index) || is_null(values, index) {
                return Err("pinyin override MAP keys and values must not be NULL".into());
            }
            // SAFETY: both children are VARCHAR, non-NULL and bounds checked.
            let key = unsafe { read_string(keys, index) };
            let value = unsafe { read_string(values, index) };
            if key.is_empty() || (characters && key.chars().count() != 1) {
                return Err(if characters {
                    "character override MAP keys must contain exactly one character".into()
                } else {
                    "word override MAP keys must not be empty".into()
                });
            }
            dictionary.insert(key, value);
        }
        Ok(dictionary)
    }
}

fn is_null(vector: duckdb_vector, row: usize) -> bool {
    // SAFETY: callers supply an in-bounds row of a live vector. A NULL validity
    // pointer means every row is valid according to DuckDB's C API.
    unsafe {
        let validity = duckdb_vector_get_validity(vector);
        !validity.is_null() && !duckdb_validity_row_is_valid(validity, row as u64)
    }
}

unsafe fn read_string(vector: duckdb_vector, row: usize) -> String {
    // Copy duckdb_string_t rather than lending a mutable reference into input.
    // The pointed-to string storage is read only and owned by the input chunk.
    let mut value = unsafe {
        *duckdb_vector_get_data(vector)
            .cast::<duckdb_string_t>()
            .add(row)
    };
    DuckString::new(&mut value).as_str().into_owned()
}

fn list_bounds(vector: duckdb_vector, row: usize) -> Result<(usize, usize), String> {
    // SAFETY: the parent is a live LIST/MAP and row is non-NULL and in bounds.
    let entry = unsafe {
        *duckdb_vector_get_data(vector)
            .cast::<duckdb_list_entry>()
            .add(row)
    };
    let offset = usize::try_from(entry.offset).map_err(|_| "list offset exceeds address space")?;
    let length = usize::try_from(entry.length).map_err(|_| "list length exceeds address space")?;
    let end = offset.checked_add(length).ok_or("list bounds overflow")?;
    let size = unsafe { duckdb_list_vector_get_size(vector) };
    if end as u64 > size {
        return Err("invalid DuckDB list bounds".into());
    }
    Ok((offset, end))
}

fn invoke<const OP: u8>(
    chunk: &DataChunkHandle,
    output: &mut dyn WritableVector,
) -> Result<(), String> {
    let input = Inputs { chunk };
    if OP == BATCH || OP == PATTERNS || OP == PATTERNS_MODE {
        let mut rows = Vec::with_capacity(chunk.len());
        for row in 0..chunk.len() {
            if input.row_is_null(row) {
                rows.push(None);
            } else if OP == BATCH {
                rows.push(Some(
                    input
                        .list(0, row)?
                        .into_iter()
                        .map(|value| value.map(|value| romanize::word_romanize(&value)))
                        .collect(),
                ));
            } else {
                let value = input.string(0, row);
                let mode = if OP == PATTERNS_MODE {
                    input.string(1, row)
                } else {
                    "compat".into()
                };
                let generated_column = if OP == PATTERNS_MODE { 2 } else { 1 };
                let generated =
                    chunk.num_columns() > generated_column && input.boolean(generated_column, row);
                rows.push(Some(
                    search::patterns(&value, &mode, generated)?
                        .into_iter()
                        .map(Some)
                        .collect(),
                ));
            }
        }
        return write_lists(output, rows);
    }

    let mut vector = output.flat_vector();
    for row in 0..chunk.len() {
        if input.row_is_null(row) {
            vector.set_null(row);
            continue;
        }
        if OP == MATCHES {
            let value = input.string(0, row);
            let query = input.string(1, row);
            let mode = if chunk.num_columns() > 2 {
                input.string(2, row)
            } else {
                "compat".into()
            };
            let slope = if chunk.num_columns() > 3 {
                input.integer(3, row)
            } else {
                0
            };
            let generated = chunk.num_columns() > 4 && input.boolean(4, row);
            let matched = search::matches(&value, &query, &mode, generated, slope)?;
            // SAFETY: registered BOOLEAN output, row < input.len(), no other
            // mutable wrapper/reference to this output vector is held.
            unsafe { *vector.as_mut_ptr::<bool>().add(row) = matched };
            continue;
        }

        let result = match OP {
            CHAR => {
                let value = input.string(0, row);
                if chunk.num_columns() == 1 {
                    romanize::char_romanize(&value)
                } else {
                    romanize::char_romanize_with_overrides(&value, &input.dictionary(1, row, true)?)
                }
            }
            WORD => {
                let value = input.string(0, row);
                if chunk.num_columns() == 1 {
                    romanize::word_romanize(&value)
                } else {
                    romanize::word_romanize_with_overrides(
                        &value,
                        &input.dictionary(1, row, true)?,
                        &input.dictionary(2, row, false)?,
                    )
                }
            }
            TOKENS => {
                let values: Vec<String> = input
                    .list(0, row)?
                    .into_iter()
                    .collect::<Option<Vec<_>>>()
                    .ok_or("pinyin_word_romanize_tokens does not accept NULL list elements")?;
                romanize::word_tokens(&values)
            }
            REGEX | REGEX_MODE | PHRASE => {
                let value = input.string(0, row);
                let mode = match OP {
                    REGEX_MODE => input.string(1, row),
                    PHRASE => "full".into(),
                    _ => "compat".into(),
                };
                let slope_column = if OP == REGEX_MODE { 2 } else { 1 };
                let slope = if chunk.num_columns() > slope_column {
                    input.integer(slope_column, row)
                } else {
                    0
                };
                let generated = OP != PHRASE
                    && chunk.num_columns() > slope_column + 1
                    && input.boolean(slope_column + 1, row);
                search::phrase_regex(&value, &mode, generated, slope)?
            }
            _ => return Err("invalid pinyin scalar operation".into()),
        };
        vector.insert(row, result.as_str());
    }
    Ok(())
}

fn write_lists(
    output: &mut dyn WritableVector,
    rows: Vec<Option<Vec<Option<String>>>>,
) -> Result<(), String> {
    let total = rows
        .iter()
        .try_fold(0usize, |total, row| {
            total.checked_add(row.as_ref().map_or(0, Vec::len))
        })
        .ok_or("pinyin output list size overflow")?;
    let mut vector = output.list_vector();
    let mut offset = 0;
    // Reserve once before taking a child wrapper: later reallocations would
    // invalidate a child pointer. Its capacity is total, not STANDARD_VECTOR_SIZE.
    let mut child = vector.child(total);
    for (row, values) in rows.into_iter().enumerate() {
        match values {
            None => {
                vector.set_entry(row, offset, 0);
                vector.set_null(row);
            }
            Some(values) => {
                vector.set_entry(row, offset, values.len());
                for value in values {
                    match value {
                        Some(value) => child.insert(offset, value.as_str()),
                        None => child.set_null(offset),
                    }
                    offset += 1;
                }
            }
        }
    }
    vector.set_len(total);
    Ok(())
}
