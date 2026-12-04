"""Link the delivered archive into a real DuckDB and compare the two published dynamic formats."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "scripts"))
from build_static_sdk import ARCHES, ARCHIVE, BUILD, ENGINE, INPUTS, MIN_MACOS, VERSION, checksum, cmake, fetch
from build_catalog import publish_sdk_dir

RELEASE = "0.1.1"
DYNAMIC = json.loads((HERE / "dynamic-lock.json").read_text())
CATALOG = """
    SELECT json_array(function_name, parameters, parameter_types, return_type, description, comment, examples)
    FROM duckdb_functions() WHERE function_type = 'scalar' AND starts_with(function_name, 'pinyin_')
    ORDER BY function_name, len(parameters)
"""
SEARCH = """
    SELECT json_array(pinyin_char_romanize('重庆银行'), reading, pinyin_word_romanize('音乐'),
        pinyin_matches(reading, 'chongqingyinhang', 'full'), pinyin_matches(reading, 'cqyh', 'initials'),
        pinyin_matches(reading, 'zhongqingyinxing', 'full'), pinyin_matches(reading, 'cqyx', 'initials'),
        pinyin_word_romanize_batch(['重庆', NULL, '银行']), pinyin_matches(NULL, 'cq'))
    FROM (SELECT pinyin_word_romanize('重庆银行') AS reading)
"""


def literal(path):
    return "'" + str(path).replace("'", "''") + "'"


def dynamic_controls(platform_name, dest, dynamic):
    inputs = INPUTS / platform_name
    inputs.mkdir(exist_ok=True)
    digests = DYNAMIC[platform_name]
    name = "duck_pinyin.duckdb_extension"
    expected = digests["community_binary"]
    repository = inputs / f"community-{expected}"
    installed = Path(f"v{ENGINE}") / platform_name / name
    # Preserve DuckDB's real install receipt so the verifier uses the
    # Community signing keys on every LOAD, including offline cache hits.
    if not repository.is_dir():
        with tempfile.TemporaryDirectory(dir=inputs) as tmp:
            staged = Path(tmp) / "repository"
            subprocess.run([dynamic, f"SET extension_directories=[{literal(staged)}]",
                            "INSTALL duck_pinyin FROM community"], check=True)
            if checksum(staged / installed) != expected:
                raise ValueError("Community returned a different duck_pinyin binary for " + platform_name)
            publish_sdk_dir(staged, repository)
    if checksum(repository / installed) != expected:
        raise ValueError("Invalid cached Community extension: " + str(repository / installed))
    release = f"duck_pinyin-{RELEASE}-{platform_name}"
    url = f"https://github.com/aiyou178/duck_pinyin/releases/download/v{RELEASE}/{release}.zip"
    portable = fetch(inputs, url, digests["portable"])
    (dest / "portable").mkdir()
    with zipfile.ZipFile(portable) as zip_file, zip_file.open(f"{release}/{name}") as src:
        with (dest / "portable" / name).open("wb") as out:
            shutil.copyfileobj(src, out)
    return repository, dest / "portable" / name


def check_macho(path, arch):
    assert subprocess.check_output(["lipo", "-archs", path], text=True).strip() == arch, path
    versions = set()
    with subprocess.Popen(["otool", "-l", path], stdout=subprocess.PIPE, text=True) as proc:
        legacy = False
        for line in proc.stdout:
            fields = line.strip().split()
            if fields[:1] == ["cmd"]:
                legacy = fields[1] == "LC_VERSION_MIN_MACOSX"
            if fields[:1] == ["minos"] or (legacy and fields[:1] == ["version"]):
                versions.add(tuple(int(part) for part in fields[1].split(".")))
        if proc.wait():
            raise RuntimeError(f"otool failed on {path}")
    assert versions and all(v[:2] <= (11, 0) for v in versions), (path, versions)
    print(f"{path.name}: {arch}, maximum object deployment target {'.'.join(map(str, max(versions)))}")


def check_sql(builtin, dynamic, community, portable):
    def query(command, sql):
        output = subprocess.check_output([*command, sql], text=True)
        return [json.loads(line) for line in output.splitlines()]

    empty = builtin.parent / "empty"
    empty.mkdir()
    isolate = f"SET extension_directories=[{literal(empty)}]"
    static = [builtin, isolate]
    signed = [dynamic, f"SET extension_directories=[{literal(community)}]", "LOAD duck_pinyin FROM community"]
    v1 = [dynamic, "--unsigned", isolate, "LOAD " + literal(portable)]
    status = """SELECT json_array(version(), extension_version, install_mode, installed, loaded,
                    current_setting('allow_unsigned_extensions'))
                FROM duckdb_extensions() WHERE extension_name = 'duck_pinyin'"""
    actual = query(static, status)
    assert actual == [["v" + ENGINE, VERSION, "STATICALLY_LINKED", True, True, False]], actual
    assert query([*static, "LOAD duck_pinyin"], status) == actual
    assert query([dynamic, isolate], status) == []
    signed_status, = query(signed, status)
    assert signed_status == ["v" + ENGINE, RELEASE, "REPOSITORY", True, True, False], signed_status
    print(f"DuckDB {actual[0][0]} / duck_pinyin {actual[0][1]} / {actual[0][2]}", flush=True)

    # duckdb_extensions() enumerates installation directories. Disable all
    # external access for the subsequent catalog and scalar queries.
    static.append("SET enable_external_access=false")
    catalog = query(static, CATALOG)
    assert len(catalog) == 22 and len({row[0] for row in catalog}) == 10
    assert all(all(row) for row in catalog)
    assert catalog == query(signed, CATALOG), "Community catalog differs"
    # Run every documented example through all three adapters, including MAPs,
    # nested lists, regex generation, and positive skip budgets.
    examples = [example for row in catalog for example in row[-1]]
    examples_sql = " UNION ALL ".join(f"SELECT to_json(({example})) AS value, {i} AS n"
                                      for i, example in enumerate(examples)) + " ORDER BY n"
    reference = query(static, examples_sql)
    assert len(reference) == len(examples) and all(value is not None for value in reference)
    expected_search = [["zhong qing yin xing", "chong qing yin hang", "yin yue", True, True, False, False,
                        ["chong qing", None, "yin hang"], None]]
    for command in (static, signed, v1):
        assert query(command, SEARCH) == expected_search, command[0]
        assert query(command, examples_sql) == reference, command[0]
    print(f"Community catalog matches; {len(examples)} overload examples and polyphonic/full/initials fixtures "
          "agree with Community and portable v0.1.1.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--arch", choices=ARCHES, required=True)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--libraries", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="packaged sdk ", dir=BUILD / args.arch) as tmp:
        sdk = Path(tmp)
        with tarfile.open(args.archive) as package:
            package.extractall(sdk, filter="data")
        manifest = json.loads((sdk / "manifest.json").read_text())
        assert manifest["archive_sha256"] == checksum(sdk / ARCHIVE)
        assert (manifest["architecture"], manifest["macos_minimum"]) == (args.arch, MIN_MACOS)
        check_macho(sdk / ARCHIVE, args.arch)
        build = sdk / "consumer"
        cmake(HERE, build, args.arch, args.libraries, f"-DDUCKDB_MODULE_BASE_DIR={args.source}",
              f"-DDUCK_PINYIN_SDK={sdk}")
        subprocess.run(["cmake", "--build", build, "--target", "builtin_query", "dynamic_query"], check=True)
        check_macho(build / "libbuiltin_engine.dylib", args.arch)
        community, portable = dynamic_controls(ARCHES[args.arch], sdk, build / "dynamic_query")
        check_sql(build / "builtin_query", build / "dynamic_query", community, portable)


if __name__ == "__main__":
    main()
