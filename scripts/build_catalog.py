"""Build the documented scalar catalog for an exact DuckDB engine and platform."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
from urllib.request import urlopen

from build_extension import PLATFORM_TARGETS, cargo_target, write_binary

ROOT = Path(__file__).resolve().parents[1]
SDK = json.loads((ROOT / "native/sdk-lock.json").read_text())


def fetch(directory, url, digest):
    archive = directory / url.rsplit("/", 1)[1]
    if not archive.exists():
        directory.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(dir=directory, delete=False) as temp:
            pending = Path(temp.name)
        try:
            with urlopen(url, timeout=120) as response, pending.open("wb") as out:
                shutil.copyfileobj(response, out)
            if checksum(pending) != digest:
                raise ValueError("Invalid download checksum for " + archive.name)
            pending.replace(archive)
        finally:
            pending.unlink(missing_ok=True)
    elif checksum(archive) != digest:
        raise ValueError("Invalid cached SDK archive: " + str(archive))
    return archive


def checksum(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def publish_sdk_dir(source, destination):
    # A second target may finish extracting the same pinned SDK concurrently.
    try:
        source.rename(destination)
    except OSError:
        if not destination.is_dir():
            raise


def unpack_headers(sdk_dir, version):
    lock = SDK[version]
    crate = lock["headers_crate"]
    crate_name = f"libduckdb-sys-{crate}"
    archive = fetch(sdk_dir, f"https://static.crates.io/crates/libduckdb-sys/{crate_name}.crate",
                    lock["headers_sha256"])
    headers = sdk_dir / "headers"
    if not headers.is_dir():
        with tempfile.TemporaryDirectory(dir=sdk_dir) as tmp, tarfile.open(archive) as outer:
            with outer.extractfile(f"{crate_name}/duckdb.tar.gz") as inner, tarfile.open(fileobj=inner, mode="r|gz") as src:
                for member in src:
                    if member.isfile() and member.name.startswith("duckdb/src/include/"):
                        src.extract(member, tmp, filter="data")
            publish_sdk_dir(Path(tmp, "duckdb/src/include"), headers)
    return headers


def unpack(sdk_dir, version, platform):
    headers = unpack_headers(sdk_dir, version)
    lock = SDK[version]
    triplet = platform.replace("_", "-")
    name = f"duckdb-static-libs-{triplet}.tar.gz"
    archive = fetch(sdk_dir, f"https://github.com/duckdb/duckdb/releases/download/v{version}/{name}",
                    lock["static_libraries"][triplet])
    libraries = sdk_dir / triplet
    if not libraries.is_dir():
        with tempfile.TemporaryDirectory(dir=sdk_dir) as tmp, tarfile.open(archive) as source:
            for member in source:
                if member.isfile() and Path(member.name).suffix in (".a", ".lib"):
                    source.extract(member, tmp, filter="data")
            publish_sdk_dir(Path(tmp), libraries)
    return headers, libraries


def build(engine, platform, profile, destination):
    if engine not in SDK or platform.replace("_", "-") not in SDK[engine]["static_libraries"]:
        raise ValueError(f"Unsupported catalog build for DuckDB {engine} on {platform}")
    headers, libraries = unpack(ROOT / "build/catalog-sdk" / engine, engine, platform)
    target = cargo_target(platform)
    if os.name == "nt" and not target:
        # Apply the SDK's static CRT only to target code, not host proc macros.
        target = PLATFORM_TARGETS[platform]
    rust_args = ["cargo", "rustc", "--locked", "--lib", "--no-default-features",
                 "--features", "catalog", "--crate-type", "staticlib"]
    if target:
        rust_args.extend(["--target", target])
    if profile == "release":
        rust_args.append("--release")
    env = dict(os.environ, DUCKDB_DOWNLOAD_LIB="0", DUCKDB_STATIC="0", DUCKDB_LIB_DIR=str(libraries),
               DUCKDB_INCLUDE_DIR=str(headers))
    if os.name == "nt":
        # The official MSVC static SDK uses /MT for its release objects.
        flag_key = "CARGO_TARGET_" + target.upper().replace("-", "_") + "_RUSTFLAGS"
        env[flag_key] = (env.get(flag_key, "") + " -C target-feature=+crt-static").strip()
    subprocess.run(rust_args, cwd=ROOT, env=env, check=True)
    rust_dir = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
    if target:
        rust_dir /= target
    kernels = rust_dir / profile / ("duck_pinyin.lib" if os.name == "nt" else "libduck_pinyin.a")
    output = ROOT / "build/catalog" / engine / platform / profile
    config = "Release" if profile == "release" else "RelWithDebInfo"
    configure = ["cmake", "-S", str(ROOT / "native"), "-B", str(output), f"-DCMAKE_BUILD_TYPE={config}",
                 f"-DPINYIN_KERNELS={kernels}", f"-DDUCKDB_HEADERS={headers}", f"-DDUCKDB_LIBRARIES={libraries}"]
    if platform.startswith("osx_"):
        configure.append("-DCMAKE_OSX_ARCHITECTURES=" + ("x86_64" if platform == "osx_amd64" else "arm64"))
    if os.name == "nt" and not os.environ.get("CMAKE_GENERATOR", "").startswith("Ninja"):
        configure.extend(["-A", "ARM64" if platform == "windows_arm64" else "x64"])
    subprocess.run(configure, cwd=ROOT, check=True)
    subprocess.run(["cmake", "--build", str(output), "--config", config], cwd=ROOT, check=True)
    library = output / "duck_pinyin_catalog.native"
    if not library.exists():
        library = output / config / library.name
    version = (ROOT / "VERSION").read_text().strip()
    dest = output / "duck_pinyin.duckdb_extension"
    write_binary(library, dest, "CPP", version, "v" + engine, platform, engine)
    if destination is not None:
        destination.mkdir(parents=True, exist_ok=True)
        shutil.copy2(dest, destination / dest.name)
        shutil.copy2(dest.with_suffix(".json"), destination)
    print(dest, flush=True)
    return dest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", choices=SDK, required=True)
    parser.add_argument("--platform")
    parser.add_argument("--profile", choices=("debug", "release"), default="release")
    parser.add_argument("--destination", type=Path)
    parser.add_argument("--test", action="store_true", help="install by name, exercise catalog examples and run SQL/FTS tests")
    args = parser.parse_args()
    if not args.platform:
        import duckdb
        args.platform = os.environ.get("DUCKDB_PLATFORM") or duckdb.sql("PRAGMA platform").fetchall()[0][0]
    if args.test:
        import duckdb
        if duckdb.__version__ != args.engine:
            parser.error("run --test with the matching DuckDB Python package")
    artifact = build(args.engine, args.platform, args.profile, args.destination)
    if args.test:
        env = dict(os.environ, DUCK_PINYIN_EXTENSION=str(artifact), DUCK_PINYIN_TEST_FTS="1")
        subprocess.run([sys.executable, "tests/catalog_metadata.py", "-v"], cwd=ROOT, env=env, check=True)
        subprocess.run([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-v"], cwd=ROOT, env=env, check=True)
