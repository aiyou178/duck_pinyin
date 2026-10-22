"""Verify byte-exact pinned dictionaries, notices, and adapted source receipts."""

import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def verify():
    imports = json.loads((ROOT / "data/import.json").read_text(encoding="utf-8"))
    for name, receipt in imports["files"].items():
        content = (ROOT / name).read_bytes()
        if len(content) != receipt["bytes"] or hashlib.sha256(content).hexdigest() != receipt["sha256"]:
            raise SystemExit(f"Pinned import does not match its receipt: {name}")
    print(f"Verified {len(imports['files'])} pinned import receipts")


if __name__ == "__main__":
    verify()
