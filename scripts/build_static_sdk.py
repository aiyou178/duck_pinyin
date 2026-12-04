"""Build a single-architecture macOS duck_pinyin SDK for each requested architecture."""

import argparse
import gzip
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile

from build_catalog import ROOT, SDK, checksum, fetch, publish_sdk_dir
from build_extension import PLATFORM_TARGETS

ENGINE = "2.0.1"
LOCK = SDK[ENGINE]
VERSION = (ROOT / "VERSION").read_text().strip()
ARCHES = {"arm64": "osx_arm64", "x86_64": "osx_amd64"}
MIN_MACOS = "11.0"
ARCHIVE = "libduck_pinyin_extension.a"
INPUTS = ROOT / "build/static-inputs"
BUILD = ROOT / "build/static-sdk"
DIST = ROOT / "dist/macos-static"


def unpack(archive, destination, prefix=""):
    if destination.is_dir():
        return destination
    with tempfile.TemporaryDirectory(dir=destination.parent) as temp, tarfile.open(archive) as source:
        for member in source:
            if member.isfile() and member.name.startswith(prefix):
                source.extract(member, temp, filter="data")
        publish_sdk_dir(Path(temp) / prefix, destination)
    return destination


def engine_inputs(platform_name):
    source = fetch(INPUTS, LOCK["source_url"], LOCK["source_sha256"])
    source_dir = unpack(source, INPUTS / f"src-{ENGINE}", f"duckdb-{ENGINE}/external/duckdb/")
    triplet = platform_name.replace("_", "-")
    name = f"duckdb-static-libs-{triplet}.tar.gz"
    url = f"https://github.com/duckdb/duckdb/releases/download/v{ENGINE}/{name}"
    archive = fetch(INPUTS, url, LOCK["static_libraries"][triplet])
    return source_dir, unpack(archive, INPUTS / f"{ENGINE}-{triplet}")


def cmake(source, build, arch, engine_libs, *options):
    subprocess.run([
        "cmake", "-G", "Ninja", "-S", source, "-B", build, "-DCMAKE_BUILD_TYPE=Release",
        f"-DCMAKE_OSX_ARCHITECTURES={arch}", f"-DCMAKE_OSX_DEPLOYMENT_TARGET={MIN_MACOS}",
        f"-DDUCKDB_EXPLICIT_VERSION=v{ENGINE}", f"-DGIT_COMMIT_HASH={LOCK['source_commit'][:10]}",
        f"-DPREBUILT_BINARY={engine_libs / 'libduckdb_static.a'}",
        "-DPREBUILT_EXTENSIONS=core_functions;parquet;json;icu", "-DBUILD_SHELL=OFF",
        "-DBUILD_UNITTESTS=OFF", *options,
    ], check=True)


def rust_kernels(platform_name, headers, libraries):
    target = PLATFORM_TARGETS[platform_name]
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
    cargo_target = Path(os.environ.get("CARGO_TARGET_DIR", BUILD / "cargo")).resolve()
    flags = [f"--remap-path-prefix={path}={alias}" for path, alias in
             ((cargo_home, "/cargo"), (ROOT, "/duck_pinyin"), (cargo_target, "/target"))]
    env = dict(os.environ, CARGO_TARGET_DIR=str(cargo_target), CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags),
               DUCKDB_DOWNLOAD_LIB="0", DUCKDB_STATIC="0", DUCKDB_LIB_DIR=str(libraries),
               DUCKDB_INCLUDE_DIR=str(headers), MACOSX_DEPLOYMENT_TARGET=MIN_MACOS)
    subprocess.run(["cargo", "rustc", "--locked", "--release", "--lib", "--no-default-features",
                    "--features", "catalog", "--crate-type", "staticlib", "--target", target],
                   cwd=ROOT, env=env, check=True)
    return cargo_target / target / "release/libduck_pinyin.a"


def package(sdk, archive):
    # Normalize all tar headers, ordering and gzip time, including license files.
    with tempfile.NamedTemporaryFile(dir=archive.parent, delete=False) as tmp:
        pending = Path(tmp.name)
    try:
        with pending.open("wb") as out, gzip.GzipFile(filename="", mode="wb", fileobj=out, mtime=0) as gz:
            with tarfile.open(fileobj=gz, mode="w|", format=tarfile.USTAR_FORMAT) as tar:
                for path in sorted(sdk.rglob("*")):
                    if path.is_file():
                        info = tarfile.TarInfo(path.relative_to(sdk).as_posix())
                        info.size = path.stat().st_size
                        with path.open("rb") as data:
                            tar.addfile(info, data)
        pending.chmod(0o644)
        pending.replace(archive)
    finally:
        pending.unlink(missing_ok=True)
    digest = checksum(archive)
    archive.with_suffix(".gz.sha256").write_text(f"{digest}  {archive.name}\n")
    print(f"{digest}  {archive}", flush=True)


def build(arch):
    platform_name = ARCHES[arch]
    source, libraries = engine_inputs(platform_name)
    kernels = rust_kernels(platform_name, source / "src/include", libraries)
    native = BUILD / arch / "extension"
    cmake(source, native, arch, libraries, f"-DDUCKDB_EXTENSION_CONFIGS={ROOT / 'native/static/extension_config.cmake'}",
          f"-DPINYIN_KERNELS={kernels}")
    subprocess.run(["cmake", "--build", native, "--target", "duck_pinyin_extension"], check=True)

    DIST.mkdir(parents=True, exist_ok=True)
    archive = DIST / f"duck_pinyin-{VERSION}-duckdb-{ENGINE}-macos-{arch}.tar.gz"
    with tempfile.TemporaryDirectory(dir=native) as tmp:
        sdk = Path(tmp)
        # build_static_extension supplies catalog + descriptor. Flatten just these
        # and the Rust kernels, leaving all engine symbols to the consumer.
        subprocess.run(["xcrun", "libtool", "-static", "-D", "-no_warning_for_no_symbols",
                        "-o", sdk / ARCHIVE, native / "extension/duck_pinyin" / ARCHIVE, kernels], check=True)
        shutil.copyfile(ROOT / "native/static/DuckPinyinStatic.cmake", sdk / "DuckPinyinStatic.cmake")
        for name in ["LICENSE", "NOTICE.md", "data/NOTICE.md", "data/MIT-sources.txt", "data/CC-BY-SA-3.0.txt",
                     "data/CC-BY-SA-4.0.txt", "data/import.json", "data/manifest.json", "data/sources.lock.json"]:
            (sdk / name).parent.mkdir(exist_ok=True)
            shutil.copyfile(ROOT / name, sdk / name)
        manifest = {"name": "duck_pinyin", "extension_version": VERSION, "duckdb_version": ENGINE,
                    "duckdb_commit": LOCK["source_commit"], "architecture": arch, "macos_minimum": MIN_MACOS,
                    "archive": ARCHIVE, "archive_sha256": checksum(sdk / ARCHIVE)}
        (sdk / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        package(sdk, archive)
    return archive, source, libraries


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arch", choices=ARCHES, action="append", help="repeatable; default: both")
    parser.add_argument("--verify", action="store_true", help="link and run each packaged SDK and the matching catalog build")
    args = parser.parse_args()
    if platform.system() != "Darwin":
        parser.error("the macOS SDK build requires Xcode Command Line Tools on macOS")
    for arch in dict.fromkeys(args.arch or ARCHES):
        archive, source, libraries = build(arch)
        if args.verify:
            subprocess.run([sys.executable, ROOT / "tests/static_sdk/verify.py", archive,
                            "--arch", arch, "--source", source, "--libraries", libraries], check=True)


if __name__ == "__main__":
    main()
