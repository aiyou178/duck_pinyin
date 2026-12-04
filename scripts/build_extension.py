"""Build a native Rust C API extension and append DuckDB extension metadata.

Footer layout follows duckdb/extension-ci-tools/scripts/append_extension_metadata.py.
Use the legacy stable V1 C API entrypoint supported by DuckDB 2.0.
"""

import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tomllib

from community_build import C_API_VERSION, DUCKDB_VERSION

ROOT = Path(__file__).resolve().parents[1]

PLATFORM_TARGETS = {
    "linux_amd64": "x86_64-unknown-linux-gnu",
    "linux_amd64_gcc4": "x86_64-unknown-linux-gnu",
    "linux_arm64": "aarch64-unknown-linux-gnu",
    "osx_amd64": "x86_64-apple-darwin",
    "osx_arm64": "aarch64-apple-darwin",
    "windows_amd64": "x86_64-pc-windows-msvc",
    "windows_arm64": "aarch64-pc-windows-msvc",
}


def cargo_target(duckdb_platform):
    """Select native/cross Cargo output without silently relabelling a build."""
    if duckdb_platform not in PLATFORM_TARGETS:
        raise ValueError(f"Unsupported native DuckDB platform: {duckdb_platform}")
    expected = PLATFORM_TARGETS[duckdb_platform]
    requested = os.environ.get("CARGO_BUILD_TARGET")
    if requested and requested != expected:
        raise ValueError(
            f"CARGO_BUILD_TARGET={requested} does not match "
            f"DUCKDB_PLATFORM={duckdb_platform} ({expected})"
        )
    host = subprocess.check_output(
        ["rustc", "-vV"], text=True, cwd=ROOT
    ).split("host: ", 1)[1].splitlines()[0].strip()
    return requested or (expected if expected != host else None)


def library_filename(extension, target):
    if target and "windows" in target:
        return f"{extension}.dll"
    if target and "apple" in target:
        return f"lib{extension}.dylib"
    if target and "linux" in target:
        return f"lib{extension}.so"
    return {
        "Darwin": f"lib{extension}.dylib",
        "Linux": f"lib{extension}.so",
        "Windows": f"{extension}.dll",
    }[platform.system()]


def field(value):
    raw = value.encode("ascii")
    if len(raw) > 32:
        raise ValueError("extension metadata fields must fit in 32 bytes")
    return raw.ljust(32, b"\0")


def write_binary(source, dest, abi, version, api_version, duckdb_platform, engine, *, rust_target=None):
    # Valid Wasm custom-section prefix; native loaders locate the final 512 bytes.
    signature = b"\x00\x93\x04\x10duckdb_signature\x80\x04"
    metadata = ["", "", "", abi, version, api_version, duckdb_platform, "4"]
    temporary = dest.with_suffix(".tmp")
    temporary.write_bytes(source.read_bytes() + signature + b"".join(map(field, metadata)) + b"\0" * 256)
    temporary.replace(dest)
    package = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]
    info = {"extension": package["name"], "extension_version": version,
            "duckdb_version": engine, "platform": duckdb_platform, "abi": abi,
            "cargo_version": package["version"], "cargo_target": rust_target or PLATFORM_TARGETS[duckdb_platform],
            "pg_pinyin_commit": json.loads((ROOT / "data/import.json").read_bytes())["revision"]}
    if abi == "C_STRUCT":
        info["c_api_version"] = api_version
    dest.with_suffix(".json").write_text(json.dumps(info, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=("release", "debug"), default="release")
    args = parser.parse_args()
    import duckdb

    if duckdb.__version__ != DUCKDB_VERSION:
        sys.exit(f"Need duckdb=={DUCKDB_VERSION}, found {duckdb.__version__}; run make configure")
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text())
    extension = manifest["package"]["name"]
    version_file = ROOT / "VERSION"
    version = (version_file.read_text().strip() if version_file.is_file()
               else manifest["package"]["version"])
    duckdb_platform = os.environ.get("DUCKDB_PLATFORM") or duckdb.sql("PRAGMA platform").fetchall()[0][0]
    build_target = cargo_target(duckdb_platform)
    command = ["cargo", "build", "--locked"]
    if build_target:
        command.extend(["--target", build_target])
    if args.profile == "release":
        command.append("--release")
    env = dict(os.environ, DUCKDB_EXTENSION_NAME=extension,
               DUCKDB_EXTENSION_MIN_DUCKDB_VERSION=C_API_VERSION)
    subprocess.run(command, cwd=ROOT, env=env, check=True)
    filename = library_filename(extension, build_target)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not target.is_absolute():
        target = ROOT / target
    if build_target:
        target /= build_target
    source = target / args.profile / filename
    dest = ROOT / "build" / args.profile / f"{extension}.duckdb_extension"
    dest.parent.mkdir(parents=True, exist_ok=True)
    write_binary(source, dest, "C_STRUCT", version, C_API_VERSION, duckdb_platform, DUCKDB_VERSION)
    distribution = dest.parent / "extension" / extension
    distribution.mkdir(parents=True, exist_ok=True)
    shutil.copy2(dest, distribution / dest.name)
    shutil.copy2(dest.with_suffix(".json"), distribution / dest.with_suffix(".json").name)
    print(dest)


if __name__ == "__main__":
    main()
