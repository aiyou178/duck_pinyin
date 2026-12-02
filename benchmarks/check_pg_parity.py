"""Compare DuckDB with pg_pinyin's pinned Rust romanizer and hand-labeled SQL cases."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

import duckdb

ROOT = Path(__file__).resolve().parents[1]


def unicode_literal(match):
    """Translate the PostgreSQL U& literals used in the upstream SQL fixtures."""
    decoded = re.sub(r"\\([0-9a-fA-F]{4})", lambda char: chr(int(char[1], 16)), match[1])
    return f"'{decoded}'"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pg_repository", type=Path, help="local clone of aiyou178/pg_pinyin")
    parser.add_argument("--extension", type=Path, default=ROOT / "build/release/duck_pinyin.duckdb_extension")
    args = parser.parse_args()
    revision = json.loads((ROOT / "data/import.json").read_bytes())["revision"]

    def upstream(path):
        return subprocess.check_output(["git", "-C", args.pg_repository, "show", f"{revision}:{path}"])

    with tempfile.TemporaryDirectory() as directory, duckdb.connect(config={"allow_unsigned_extensions": True}) as con:
        tmp = Path(directory)
        for name in ("src/romanization.rs", "sql/data/pinyin_mapping.csv", "sql/data/pinyin_words.csv"):
            target = tmp / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(upstream(name))
        oracle = tmp / ("reference.exe" if os.name == "nt" else "reference")
        subprocess.run(
            ["rustc", "--edition=2024", "-O", ROOT / "benchmarks/pg_reference.rs", "-o", oracle],
            check=True,
            env=dict(os.environ, PG_PINYIN_ROOT=str(tmp)),
        )
        reference = tmp / "reference.tsv"
        with reference.open("wb") as out:
            subprocess.run([oracle], stdout=out, check=True)

        con.execute("LOAD '" + str(args.extension.resolve()).replace("'", "''") + "'")
        rows, char_errors, word_errors = con.execute("""
            SELECT count(*), countif(pinyin_char_romanize(k) IS DISTINCT FROM ref_char),
                   countif(pinyin_word_romanize(k) IS DISTINCT FROM ref_word)
            FROM read_csv(?, delim='\t', header=false, quote='', nullstr='[NULL]',
                          columns={'k':'VARCHAR', 'ref_char':'VARCHAR', 'ref_word':'VARCHAR'})
        """, [str(reference)]).fetchone()
        report = {
            "pg_revision": revision,
            "duckdb": duckdb.__version__,
            "dictionary_rows": rows,
            "char_mismatches": char_errors,
            "word_mismatches": word_errors,
            "query_fixtures": {},
        }

        for table, filename, mode, columns in [
            ("mode_pattern_gold", "06_pinyin_query_modes.sql", "mode", "label,value,mode,generated,expected"),
            ("auto_pattern_gold", "09_pinyin_auto.sql", "'auto'", "label,value,generated,expected"),
        ]:
            sql = upstream("test/pgtap/" + filename).decode()
            values = sql.split("INSERT INTO " + table + " VALUES", 1)[1].split(";", 1)[0]
            values = re.sub(r"U&'([^']*)'", unicode_literal, values)
            count, errors = con.execute(f"""
                SELECT count(*), countif(pinyin_regex_phrase_patterns_mode(value, {mode}, generated)
                                         IS DISTINCT FROM expected)
                FROM (VALUES {values}) AS gold({columns})
            """).fetchone()
            report["query_fixtures"][table] = {"cases": count, "mismatches": errors}
        print(json.dumps(report, indent=2))
        return bool(char_errors or word_errors or any(case["mismatches"] for case in report["query_fixtures"].values()))


if __name__ == "__main__":
    raise SystemExit(main())
