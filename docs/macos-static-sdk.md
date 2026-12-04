# macOS static SDK for DuckDB 2.0.1

Each SDK contains one architecture of `duck_pinyin` 0.1.1 targeting macOS 11.0. The producer compiles the Community catalog and its Rust kernels from baseline `1c30ee8bcbbbdf4d5e2b8d7332c9146807061075`. DuckDB's `build_static_extension` generates the C++ extension descriptor. The application links that descriptor and both sets of object files with its own DuckDB engine.

## Consume a built SDK

Choose `arm64` for Apple Silicon or `x86_64` for Intel. Verify the SHA-256 supplied with the delivery and extract the corresponding archive into a separate directory per architecture.

The SDK delivery has its own tag and per-architecture checksum files. [Download the macOS SDK r1](https://github.com/aiyou178/duck_pinyin/releases/tag/sdk-macos-0.1.1-duckdb-2.0.1-r1)

| Architecture | r1 compressed archive SHA-256 |
| --- | --- |
| `arm64` | `29c026e9cca82974bf0185afc66b706f138446c8eda055bd18a90d967faf6bc9` |
| `x86_64` | `3847cae82d50fa6f4cd6b3b5b218e56f4b7e00380840f53fe70da1f23697dc0e` |

```text
dist/macos-static/duck_pinyin-0.1.1-duckdb-2.0.1-macos-<arch>.tar.gz
  DuckPinyinStatic.cmake
  libduck_pinyin_extension.a
  manifest.json
  LICENSE
  NOTICE.md
  data/...
```

The paths inside the archive start at its root. `manifest.json` records the library digest, architecture, minimum macOS, extension version and DuckDB source commit. Ship the included license and dictionary notices with the application.

Set `DUCK_PINYIN_SDK` to the extracted directory. After adding DuckDB 2.0.1 to the build, include the CMake file and add `duck_pinyin` to the engine target's existing `duckdb_link_extensions` call. DuckDB generates one loader for the entire list and registers it when the library opens.

```cmake
include("${DUCK_PINYIN_SDK}/DuckPinyinStatic.cmake")
duckdb_link_extensions(miaoness_engine PRIVATE core_functions parquet json icu fts loadable_extensions duck_pinyin)
```

For a non-CMake linker, include `duck_pinyin` in DuckDB's generated static extension loader, link `libduck_pinyin_extension.a` before `libduckdb_static.a`, and run `duckdb_register_static_extensions()` before opening the first database. The application owns final linking, Apple signing and notarization.

```sql
SELECT installed, loaded, install_mode, extension_version
FROM duckdb_extensions() WHERE extension_name = 'duck_pinyin';
-- true, true, STATICALLY_LINKED, 0.1.1
```

## Rebuild and verify

Use macOS, Xcode Command Line Tools, CMake, Ninja, Python 3.12+ and the Rust toolchain in `rust-toolchain.toml`. Install both Rust targets on an Apple Silicon host. Running the Intel verification there requires Rosetta. Each CI job runs the matching architecture on its own runner.

```sh
rustup target add --toolchain 1.96.0 aarch64-apple-darwin x86_64-apple-darwin
python3.12 scripts/build_static_sdk.py --verify
```

To build just one archive, pass `--arch arm64` or `--arch x86_64`. Omit `--verify` for packaging alone. The command accepts a plain source checkout or extracted source tarball and writes each archive and its `.sha256` file to `dist/macos-static/`.

`native/sdk-lock.json` pins DuckDB's official source distribution and static libraries to SHA-256 for DuckDB commit `8d78114e90a53823803660bf821f6073ac87da8c`. Cargo uses the checked-in lockfile. For byte-level comparisons, use the same Apple compiler and SDK, Rust toolchain, and Python compression implementation. Archive timestamps, owners and member order are normalized.

The r1 artifacts were built with Xcode 27.2 (27B52), macOS SDK 27.2, Rust 1.96.0, CMake 4.4.5, Ninja 1.13.2 and Python 3.14.10 with zlib 1.2.12.

`--verify` extracts the finished package into a fresh directory, builds a shared library with DuckDB's loader, checks Mach-O deployment targets and queries a new in-memory database with external access disabled. A separate engine loads the SHA-256-pinned Community and GitHub portable v0.1.1 releases. The verifier compares the Community catalog metadata and executes every overload example and the same polyphonic, full-pinyin and initials queries against all three builds. The portable control runs in its own process with unsigned extensions enabled.
