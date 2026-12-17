//! Chinese romanization and phrase matching for DuckDB.

pub mod english;
mod frozen_dict;
pub mod query_modes;
pub mod regex_phrase;
mod romanization;
pub mod romanize;
pub mod search;

#[cfg(any(feature = "extension", feature = "catalog"))]
mod adapter;

#[cfg(feature = "extension")]
use duckdb::{Connection, duckdb_entrypoint_c_api};

/// Register the extension through DuckDB's version-pinned C extension API.
///
/// # Safety
/// DuckDB must initialize the C API function table before invoking this entrypoint.
#[cfg(feature = "extension")]
#[duckdb_entrypoint_c_api(ext_name = "duck_pinyin", min_duckdb_version = "v1.5.6")]
pub unsafe fn extension_entrypoint(con: Connection) -> Result<(), Box<dyn std::error::Error>> {
    // The generated C entrypoint calls this Rust function. No panic from
    // registration may unwind across that boundary either.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| adapter::register(&con))) {
        Ok(result) => result,
        Err(_) => Err("duck_pinyin panicked while registering functions".into()),
    }
}
