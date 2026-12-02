//! Registration for the portable V1 release archives.
use super::*;
use duckdb::{
    Connection,
    core::{DataChunkHandle, LogicalTypeHandle, LogicalTypeId},
    vscalar::{ScalarFunctionSignature, VScalar},
};
use std::error::Error;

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
        match catch_unwind(AssertUnwindSafe(|| {
            invoke::<OP>(&Inputs::from_chunk(input.get_ptr()), output)
        })) {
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
