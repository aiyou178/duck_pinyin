"""Link the delivered archive into DuckDB and compare with the current loadable catalog."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "scripts"))
from build_catalog import build as build_catalog, checksum
from build_static_sdk import ARCHES, ARCHIVE, BUILD, ENGINE, MIN_MACOS, VERSION, cmake

CATALOG = """
    SELECT json_array(function_name, parameters, parameter_types, return_type, description, comment, examples)
    FROM duckdb_functions() WHERE function_type = 'scalar' AND starts_with(function_name, 'pinyin_')
    ORDER BY function_name, len(parameters)
"""
SEARCH = """
    SELECT json_array(pinyin_char_romanize('重庆银行'), reading, pinyin_word_romanize('音乐'),
        pinyin_matches(reading, 'chongqingyinhang', 'full'), pinyin_matches(reading, 'cqyh', 'initials'),
        pinyin_matches(reading, 'zhongqingyinxing', 'full'), pinyin_matches(reading, 'cqyx', 'initials'),
        pinyin_word_romanize_batch(['重庆', NULL, '银行']), pinyin_matches(NULL, 'cq'),
        pinyin_regex_phrase_patterns_mode('tuikuanguize', 'full'),
        pinyin_matches(pinyin_word_romanize('退款规则'), 'tuikuanguize', 'full'),
        pinyin_word_romanize('广东省东莞市莞城街道'),
        pinyin_word_romanize_english('上海 Café 的 running databases 指南'),
        pinyin_initials('中国银行北京分行'),
        regexp_matches(pinyin_initials('中国银行北京分行'), pinyin_initials_phrase('zgyh')),
        pinyin_word_romanize_filtered('中国银行的信用卡业务'))
    FROM (SELECT pinyin_word_romanize('重庆银行') AS reading)
"""


def literal(path):
    return "'" + str(path).replace("'", "''") + "'"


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


def check_sql(builtin, dynamic, extension):
    def query(command, sql):
        output = subprocess.check_output([*command, sql], text=True)
        return [json.loads(line) for line in output.splitlines()]

    empty = builtin.parent / "empty"
    empty.mkdir()
    isolate = f"SET extension_directories=[{literal(empty)}]"
    static = [builtin, isolate]
    loadable = [dynamic, "--unsigned", isolate, "LOAD " + literal(extension)]
    status = """SELECT json_array(version(), extension_version, install_mode, installed, loaded,
                    current_setting('allow_unsigned_extensions'))
                FROM duckdb_extensions() WHERE extension_name = 'duck_pinyin'"""
    actual = query(static, status)
    assert actual == [["v" + ENGINE, VERSION, "STATICALLY_LINKED", True, True, False]], actual
    assert query([*static, "LOAD duck_pinyin"], status) == actual
    assert query([dynamic, isolate], status) == []
    loadable_status, = query(loadable, status)
    assert loadable_status[:2] == ["v" + ENGINE, VERSION] and loadable_status[4], loadable_status
    print(f"DuckDB {actual[0][0]} / duck_pinyin {actual[0][1]} / {actual[0][2]}", flush=True)

    # duckdb_extensions() enumerates installation directories. Disable all
    # external access for the subsequent catalog and scalar queries.
    static.append("SET enable_external_access=false")
    catalog = query(static, CATALOG)
    assert len(catalog) == 39 and len({row[0] for row in catalog}) == 20
    assert all(all(row) for row in catalog)
    assert catalog == query(loadable, CATALOG), "Loadable catalog differs"
    # Run every documented example through both adapters, including MAPs,
    # nested lists, regex generation, and positive skip budgets.
    examples = [example for row in catalog for example in row[-1]]
    examples_sql = " UNION ALL ".join(f"SELECT to_json(({example})) AS value, {i} AS n"
                                      for i, example in enumerate(examples)) + " ORDER BY n"
    reference = query(static, examples_sql)
    assert len(reference) == len(examples) and all(value is not None for value in reference)
    expected_search = [["zhong qing yin xing", "chong qing yin hang", "yin yue", True, True, False, False,
                        ["chong qing", None, "yin hang"], None, ["tui", "kuan", "gui", "ze"], True,
                        "guang dong sheng dong guan shi guan cheng jie dao",
                        "shang hai cafe de run databas zhi nan",
                        "z g y h b j f h", True,
                        "zhong guo yin hang xin yong ka ye wu"]]
    for command in (static, loadable):
        assert query(command, SEARCH) == expected_search, command[0]
        assert query(command, examples_sql) == reference, command[0]
    print(f"Static and loadable catalogs, {len(examples)} overload examples and query fixtures agree.")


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
        assert (manifest["extension_version"], manifest["duckdb_version"]) == (VERSION, ENGINE)
        check_macho(sdk / ARCHIVE, args.arch)
        build = sdk / "consumer"
        cmake(HERE, build, args.arch, args.libraries, f"-DDUCKDB_MODULE_BASE_DIR={args.source}",
              f"-DDUCK_PINYIN_SDK={sdk}")
        subprocess.run(["cmake", "--build", build, "--target", "builtin_query", "dynamic_query"], check=True)
        check_macho(build / "libbuiltin_engine.dylib", args.arch)
        extension = build_catalog(ENGINE, ARCHES[args.arch], "release", None)
        check_sql(build / "builtin_query", build / "dynamic_query", extension)


if __name__ == "__main__":
    main()
