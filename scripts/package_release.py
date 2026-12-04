"""Package a native or browser extension with its data licenses and sources."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import zipfile

from community_build import DUCKDB_VERSION
from verify_imports import verify

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runner", required=True)
    parser.add_argument("--wasm", choices=("wasm_eh", "wasm_threads"))
    args = parser.parse_args()
    verify()
    version = (ROOT / "VERSION").read_text().strip()
    ref = os.environ.get("GITHUB_REF", "")
    if ref.startswith("refs/tags/") and ref != f"refs/tags/v{version}":
        raise SystemExit(f"Release tag must be v{version}")
    if args.wasm:
        binary = ROOT / "build/wasm" / DUCKDB_VERSION / args.wasm / "duck_pinyin.duckdb_extension.wasm"
    else:
        binary = ROOT / "build/release/duck_pinyin.duckdb_extension"
    info = json.loads(binary.with_suffix(".json").read_text())
    if info["extension_version"] != version:
        raise SystemExit("Rebuild the extension after changing VERSION")
    target_platform = info["platform"]
    if args.wasm:
        if (info["abi"], info["duckdb_version"], target_platform) != ("CPP", DUCKDB_VERSION, args.wasm):
            raise SystemExit("Build the Wasm module for the requested engine and platform")
        name = f"duck_pinyin-{version}-duckdb-{DUCKDB_VERSION}-{target_platform}"
        root = ""
        binary_path = f"repository/v{DUCKDB_VERSION}/{target_platform}/{binary.name}"
    elif info["abi"] == "C_STRUCT":
        suffix = f"-{args.runner}" if target_platform.startswith("linux_") else ""
        name = f"duck_pinyin-{version}-{target_platform}{suffix}"
        root = f"{name}/"
        binary_path = binary.name
    else:
        raise SystemExit("Run make portable before packaging a cross-patch release archive")
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    binary_bytes = binary.read_bytes()
    info.update(source_commit=commit, runner=args.runner,
                binary_sha256=hashlib.sha256(binary_bytes).hexdigest())
    destination = ROOT / "dist"
    destination.mkdir(exist_ok=True)
    archive = destination / f"{name}.zip"
    paths = [ROOT / name for name in ("LICENSE", "NOTICE.md", "README.md", "README.zh-CN.md", "VERSION")]
    paths += sorted((ROOT / "data").glob("*"))
    paths += sorted((ROOT / "sql").glob("*.sql"))
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as package:
        for path in paths:
            if path.is_file():
                package.writestr(root + path.relative_to(ROOT).as_posix(), path.read_bytes())
        package.writestr(root + binary_path, binary_bytes)
        package.writestr(root + "BUILD_INFO.json", json.dumps(info, indent=2) + "\n")
    with archive.open("rb") as stream:
        checksum = hashlib.file_digest(stream, "sha256").hexdigest()
    archive.with_suffix(".zip.sha256").write_text(f"{checksum}  {archive.name}\n")
    print(archive)


if __name__ == "__main__":
    main()
