//! Vector callback for the engine-matched C++ catalog build.
use super::*;
use std::ffi::{CString, c_char};

/// The C++ scalar callback supplies flattened, borrowed DuckDB vectors. Rust
/// owns an error string until the caller releases it with duck_pinyin_free_error.
#[unsafe(no_mangle)]
unsafe extern "C" fn duck_pinyin_evaluate(
    operation: u8,
    chunk: duckdb_data_chunk,
    mut output: duckdb_vector,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let input = Inputs::from_chunk(chunk);
        match operation {
            CHAR => invoke::<CHAR>(&input, &mut output),
            WORD => invoke::<WORD>(&input, &mut output),
            TOKENS => invoke::<TOKENS>(&input, &mut output),
            BATCH => invoke::<BATCH>(&input, &mut output),
            PATTERNS => invoke::<PATTERNS>(&input, &mut output),
            PATTERNS_MODE => invoke::<PATTERNS_MODE>(&input, &mut output),
            REGEX => invoke::<REGEX>(&input, &mut output),
            REGEX_MODE => invoke::<REGEX_MODE>(&input, &mut output),
            PHRASE => invoke::<PHRASE>(&input, &mut output),
            MATCHES => invoke::<MATCHES>(&input, &mut output),
            ENGLISH_STEM => invoke::<ENGLISH_STEM>(&input, &mut output),
            ENGLISH_NORMALIZE => invoke::<ENGLISH_NORMALIZE>(&input, &mut output),
            WORD_ENGLISH => invoke::<WORD_ENGLISH>(&input, &mut output),
            WORD_ENGLISH_BATCH => invoke::<WORD_ENGLISH_BATCH>(&input, &mut output),
            INITIALS => invoke::<INITIALS>(&input, &mut output),
            INITIALS_BATCH => invoke::<INITIALS_BATCH>(&input, &mut output),
            INITIALS_QUERY_TOKENS => invoke::<INITIALS_QUERY_TOKENS>(&input, &mut output),
            INITIALS_PHRASE => invoke::<INITIALS_PHRASE>(&input, &mut output),
            WORD_FILTERED => invoke::<WORD_FILTERED>(&input, &mut output),
            WORD_FILTERED_BATCH => invoke::<WORD_FILTERED_BATCH>(&input, &mut output),
            _ => Err("Unknown duck_pinyin scalar operation".to_owned()),
        }
    }));
    let message = match result {
        Ok(Ok(())) => return std::ptr::null_mut(),
        Ok(Err(message)) => message,
        Err(_) => "duck_pinyin panicked while evaluating a function".to_owned(),
    };
    CString::new(message.replace('\0', "\\0"))
        .unwrap()
        .into_raw()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn duck_pinyin_free_error(error: *mut c_char) {
    // SAFETY: the caller returns a non-null pointer allocated by into_raw above once.
    unsafe { drop(CString::from_raw(error)) }
}
