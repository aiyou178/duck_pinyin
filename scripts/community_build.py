"""Adapt the native Rust build to DuckDB's community CI make targets.

This bootstrap remains compatible with older system Python installations so
manylinux builds can select their preinstalled CPython 3.12 before importing
the Python 3.11+ build helper or DuckDB wheel. Host and Docker environments use
separate task-local virtual environments; neither is copied into a release.
"""

import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
DUCKDB_VERSION = (os.environ.get("DUCKDB_VERSION") or "2.0.1").lstrip("v")
C_API_VERSION = "v1.5.6"
EXTENSION_NAME = "duck_pinyin"


def run(command, env=None):
    print("+ " + " ".join(str(part) for part in command), flush=True)
    subprocess.run([str(part) for part in command], cwd=str(ROOT), env=env, check=True)


def python_version(executable):
    try:
        result = subprocess.check_output(
            [executable, "-c", "import sys; print('%s.%s' % sys.version_info[:2])"],
            universal_newlines=True,
            stderr=subprocess.DEVNULL,
        ).strip()
        return tuple(int(part) for part in result.split("."))
    except (OSError, ValueError, subprocess.CalledProcessError):
        return (0, 0)


def select_python(requested):
    # The explicit make override wins when it supports the wheel. Generic
    # system names may resolve to Python 3.6 in the manylinux build image.
    candidates = [requested]
    candidates.extend(
        str(path)
        for path in sorted(Path("/opt/python").glob("cp312-*/bin/python3.12"))
    )
    candidates.extend(["python3.12", "python3.13", "python3.14", "python3.11", sys.executable])
    for candidate in candidates:
        executable = shutil.which(candidate)
        if executable and python_version(executable) >= (3, 11):
            return executable
    raise RuntimeError(
        "DuckDB 2.0 needs Python 3.11 or later. Install Python 3.12 and set "
        "PYTHON_BIN=/path/to/python3.12 when invoking make."
    )


def runtime_context():
    return "container" if os.environ.get("LINUX_CI_IN_DOCKER") == "1" else "host"


def runtime_record():
    return ROOT / "build" / "configure" / ("runtime-" + runtime_context() + ".json")


def community_mode():
    if os.environ.get("CI_EXTENSION_NAME") or os.environ.get("LINUX_CI_IN_DOCKER") == "1":
        return True
    record = runtime_record()
    return record.is_file() and json.loads(record.read_text()).get("mode") == "community"


def environment_python(community):
    # Linux CI configures on the runner, builds inside Docker, then may run
    # tests on the runner again. A mounted host venv cannot be reused in Docker.
    venv = ROOT / "build" / "configure" / runtime_context() / "venv" if community else ROOT / ".venv"
    return venv / ("Scripts/python.exe" if os.name == "nt" else "bin/python")


def configure(requested, community):
    interpreter = select_python(requested)
    executable = environment_python(community)
    venv = executable.parent.parent
    venv.parent.mkdir(parents=True, exist_ok=True)
    if not executable.is_file() or python_version(str(executable)) < (3, 11):
        run([interpreter, "-m", "venv", "--clear", venv])
    requirements = ["-r", ROOT / "requirements-dev.txt"]
    if DUCKDB_VERSION != "2.0.1":
        requirements = ["duckdb==" + DUCKDB_VERSION]
    run([executable, "-m", "pip", "install", *requirements])
    record = runtime_record()
    record.parent.mkdir(parents=True, exist_ok=True)
    record.write_text(json.dumps({
        "mode": "community" if community else "local",
        "python": str(executable),
    }) + "\n")
    print("Configured Python: " + str(executable), flush=True)
    return executable


def configured_python(requested):
    community = community_mode()
    executable = environment_python(community)
    if not executable.is_file():
        return configure(requested, community)
    return executable


def extension_path(profile):
    requested = os.environ.get("DUCK_PINYIN_EXTENSION")
    if requested:
        candidates = [Path(requested)]
    else:
        base = ROOT / "build" / profile
        candidates = [
            base / "repository" / (EXTENSION_NAME + ".duckdb_extension"),
            base / "extension" / EXTENSION_NAME / (EXTENSION_NAME + ".duckdb_extension"),
            base / (EXTENSION_NAME + ".duckdb_extension"),
        ]
    for candidate in candidates:
        if candidate.is_file():
            return candidate.resolve()
    raise FileNotFoundError("No built extension found: " + ", ".join(map(str, candidates)))


def read_footer(extension):
    with extension.open("rb") as file:
        file.seek(-512, os.SEEK_END)
        return [file.read(32).rstrip(b"\0").decode("ascii") for _ in range(8)]


def test_environment(executable, extension, fields, fts):
    cpp = fields[3] == "CPP" and fields[5] == "v" + DUCKDB_VERSION
    portable = fields[3] == "C_STRUCT" and fields[5] == C_API_VERSION
    if fields[7] != "4" or not (cpp or portable):
        raise ValueError("Unexpected DuckDB ABI metadata in " + str(extension))
    engine = json.loads(subprocess.check_output(
        [str(executable), "-c", "import duckdb,json; "
         "print(json.dumps({'version': duckdb.__version__, "
         "'platform': duckdb.sql('PRAGMA platform').fetchall()[0][0]}))"],
        universal_newlines=True,
    ))
    if engine["version"] != DUCKDB_VERSION:
        raise RuntimeError("Expected DuckDB " + DUCKDB_VERSION + ", found " + engine["version"])
    env = dict(os.environ, DUCK_PINYIN_EXTENSION=str(extension))
    env.pop("DUCK_PINYIN_ALLOW_PLATFORM_MISMATCH", None)
    if fields[6] != engine["platform"]:
        same_linux_amd64 = (
            platform.system() == "Linux"
            and platform.machine().lower() in ("x86_64", "amd64")
            and fields[6] == "linux_amd64"
            and engine["platform"] == "linux_amd64_gcc4"
        )
        if not (portable and same_linux_amd64):
            raise RuntimeError("Cannot test " + fields[6] + " extension with " + engine["platform"])
        env["DUCK_PINYIN_ALLOW_PLATFORM_MISMATCH"] = "1"
        print(
            "Community Linux test: loading the unchanged linux_amd64 binary "
            "with a same-architecture " + engine["platform"] + " wheel; "
            "the test connection explicitly overrides the compiler-label metadata check.",
            flush=True,
        )
    if fts:
        env["DUCK_PINYIN_TEST_FTS"] = "1"
    print("Testing distribution artifact bytes: " + str(extension), flush=True)
    return env


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("configure", "build", "test", "benchmark", "engine-info", "distribution-matrix"))
    parser.add_argument("--python", default="python3")
    parser.add_argument("--profile", choices=("release", "debug"), default="release")
    parser.add_argument("--fts", action="store_true")
    parser.add_argument("--community", action="store_true")
    parser.add_argument("--portable", action="store_true", help="build the stable V1 release archive")
    args = parser.parse_args()
    if args.action == "engine-info":
        print("C API " + C_API_VERSION + "; qualified engine DuckDB " + DUCKDB_VERSION
              + "; upstream requested " + os.environ.get("DUCKDB_TAG", os.environ.get("DUCKDB_VERSION", "unspecified")))
        return
    if args.action == "distribution-matrix":
        matrix = ROOT / "extension-ci-tools" / "config" / "distribution_matrix.json"
        if not matrix.is_file():
            raise FileNotFoundError("The official workflow supplies " + str(matrix))
        print(matrix.read_text())
        return
    if args.action == "configure":
        configure(args.python, args.community)
        return
    executable = configured_python(args.python)
    if args.action == "build":
        if args.portable:
            run([executable, ROOT / "scripts/build_extension.py", "--profile", args.profile])
        else:
            base = ROOT / "build" / args.profile
            run([executable, ROOT / "scripts/build_catalog.py", "--engine", DUCKDB_VERSION, "--profile", args.profile,
                 "--destination", base])
            distribution = base / "extension" / EXTENSION_NAME
            distribution.mkdir(parents=True, exist_ok=True)
            shutil.copy2(base / (EXTENSION_NAME + ".duckdb_extension"), distribution)
            shutil.copy2(base / (EXTENSION_NAME + ".json"), distribution)
    elif args.action == "benchmark":
        run([executable, ROOT / "benchmarks" / "benchmark.py"])
    else:
        extension = extension_path(args.profile)
        fields = read_footer(extension)
        env = test_environment(executable, extension, fields, args.fts)
        if fields[3] == "CPP":
            run([executable, ROOT / "tests/catalog_metadata.py", "-v"], env=env)
        run([executable, "-m", "unittest", "discover", "-s", "tests", "-v"], env=env)


if __name__ == "__main__":
    main()
