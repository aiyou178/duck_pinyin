"""Build a DuckDB-Wasm side module from the native SQL catalog and the Rust kernels."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from build_catalog import ROOT, SDK, unpack_headers
from build_extension import write_binary
from community_build import DUCKDB_VERSION

PLATFORMS = ("wasm_eh", "wasm_threads")
TARGET = "wasm32-unknown-emscripten"
# Build libstd with the same PIC, exception and shared-memory model as each
# side module. Rustup's precompiled Emscripten sysroot uses a single ABI.
TOOLCHAIN = "nightly-2026-06-01"


def configure():
    subprocess.run(["rustup", "toolchain", "install", TOOLCHAIN, "--profile", "minimal",
                    "--component", "rust-src", "--no-self-update"], check=True)


def build(platform, engine):
    if not shutil.which("em++"):
        raise SystemExit("Activate Emscripten 6.0.9 before building DuckDB-Wasm.")
    headers = unpack_headers(ROOT / "build/catalog-sdk" / engine, engine)
    destination = ROOT / "build/wasm" / engine / platform
    destination.mkdir(parents=True, exist_ok=True)
    target_dir = ROOT / "build" / platform / "cargo"
    rust_flags = ["-Crelocation-model=pic"]
    cpp_flags = ["-fwasm-exceptions", "-DWEBDB_FAST_EXCEPTIONS=1"]
    if platform == "wasm_threads":
        rust_flags.append("-Ctarget-feature=+atomics,+bulk-memory,+mutable-globals")
        cpp_flags.extend(["-pthread", "-sSHARED_MEMORY=1"])
    else:
        cpp_flags.append("-DDUCKDB_NO_THREADS=1")
    # libduckdb-sys uses pre-generated C bindings here. At the final link
    # those symbols resolve to the Wasm host, which owns the vectors.
    env = dict(os.environ, CARGO_TARGET_DIR=str(target_dir), DUCKDB_DOWNLOAD_LIB="0", DUCKDB_STATIC="0",
               DUCKDB_INCLUDE_DIR=str(headers), DUCKDB_LIB_DIR=str(headers),
               CARGO_ENCODED_RUSTFLAGS="\x1f".join(rust_flags))
    subprocess.run(["cargo", "+" + TOOLCHAIN, "rustc", "-Zbuild-std=std,panic_unwind",
                    "--locked", "--lib", "--release", "--target", TARGET, "--crate-type", "staticlib",
                    "--no-default-features", "--features", "catalog"], cwd=ROOT, env=env, check=True)
    kernels = target_dir / TARGET / "release/libduck_pinyin.a"
    version = (ROOT / "VERSION").read_text().strip()
    with tempfile.TemporaryDirectory(dir=destination) as tmp:
        module = Path(tmp) / "pinyin.wasm"
        subprocess.run(["em++", "-O3", "-DNDEBUG", "-std=c++17", "-fPIC", "-DDUCKDB_BUILD_LOADABLE_EXTENSION",
                        *cpp_flags, "-I", headers, ROOT / "native/catalog.cpp", kernels,
                        "-sSIDE_MODULE=2", "-sEXPORTED_FUNCTIONS=_duck_pinyin_duckdb_cpp_init",
                        "-o", module], check=True)
        binary = destination / "duck_pinyin.duckdb_extension.wasm"
        packaged = Path(tmp) / binary.name
        write_binary(module, packaged, "CPP", version, "v" + engine, platform, engine, rust_target=TARGET)
        published = ROOT / "build" / platform / "extension/duck_pinyin"
        published.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=published) as staging:
            for path in (packaged.with_suffix(".json"), packaged):
                pending = Path(staging) / path.name
                shutil.copyfile(path, pending)
                pending.replace(published / path.name)
                path.replace(destination / path.name)
    print(binary, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("configure", *PLATFORMS))
    parser.add_argument("--engine", choices=SDK, default=DUCKDB_VERSION)
    args = parser.parse_args()
    if args.action == "configure":
        configure()
    else:
        build(args.action, args.engine)
