"""Check that all archives and their SHA-256 files are present before publishing."""

import argparse
import hashlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NATIVE = ("linux_amd64-ubuntu-24.04", "linux_arm64-ubuntu-24.04-arm",
          "osx_amd64", "osx_arm64", "windows_amd64", "windows_arm64")


def verify(directory, version):
    prefix = f"duck_pinyin-{version}"
    archives = {f"{prefix}-{platform}.zip" for platform in NATIVE}
    archives.update(f"{prefix}-duckdb-{engine}-{platform}.zip"
                    for engine in ("2.0.0", "2.0.1") for platform in ("wasm_eh", "wasm_threads"))
    archives.update(f"{prefix}-duckdb-2.0.1-macos-{arch}.tar.gz" for arch in ("arm64", "x86_64"))
    expected = archives | {f"{name}.sha256" for name in archives}
    actual = {path.name for path in directory.iterdir() if path.is_file()}
    if actual != expected:
        raise SystemExit(f"Missing release assets: {sorted(expected - actual)}; "
                         f"unexpected release assets: {sorted(actual - expected)}")
    for name in sorted(archives):
        with (directory / name).open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        if (directory / f"{name}.sha256").read_text() != f"{digest}  {name}\n":
            raise SystemExit(f"Invalid SHA-256 receipt for {name}")
    print(f"Verified {len(archives)} release archives and their SHA-256 receipts")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    verify(args.directory, (ROOT / "VERSION").read_text().strip())
