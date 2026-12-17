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

EXTRA_SENTENCES = [
    "Running",
    "Databases",
    "User's",
    "PostgreSQL's Café naïve résumé ＡＢＣ123 running!",
    "PostgreSQL’s Café naïve résumé ＡＢＣ123 running!",
    "Cafe\u0301's re\u0301sume\u0301s İstanbul ıstanbul",
    "上海 Café 的 running databases 指南",
    "上海 Cafe\u0301's re\u0301sume\u0301s",
    "中国银行北京分行",
    "重庆解放碑 PostgreSQL",
    "ZGYH",
    "二〇〇八",
    "中国银行的信用卡业务",
    "好的",
    "目的明确且不了解细节的方案",
    "real-time full_text UTF-8 Straße",
]


def unicode_literal(match):
    """Translate the PostgreSQL U& literals used in the upstream SQL fixtures."""
    decoded = re.sub(r"\\([0-9a-fA-F]{4})", lambda char: chr(int(char[1], 16)), match[1])
    return f"'{decoded}'"


def find_unicode_normalization_rlib():
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not target_dir.is_absolute():
        target_dir = ROOT / target_dir
    # Release deps are compiled with fat LTO bitcode only, which breaks direct
    # rustc linking against the rlib on toolchains whose system linker lags rustc's LLVM.
    deps = target_dir / "debug" / "deps"
    candidates = list(deps.glob("libunicode_normalization-*.rlib")) if deps.is_dir() else []
    if not candidates:
        subprocess.run(
            ["cargo", "build", "--locked", "--lib", "--no-default-features"],
            cwd=ROOT,
            check=True,
        )
        candidates = list(deps.glob("libunicode_normalization-*.rlib")) if deps.is_dir() else []
    if not candidates:
        raise RuntimeError("Could not locate libunicode_normalization-*.rlib in target/debug/deps")
    rlib = max(candidates, key=lambda path: path.stat().st_mtime)
    return rlib, rlib.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pg_repository", type=Path, help="local clone of aiyou178/pg_pinyin")
    parser.add_argument("--extension", type=Path, default=ROOT / "build/release/duck_pinyin.duckdb_extension")
    args = parser.parse_args()
    revision = json.loads((ROOT / "data/import.json").read_bytes())["revision"]

    def upstream(path):
        return subprocess.check_output(["git", "-C", args.pg_repository, "show", f"{revision}:{path}"])

    rlib, deps_dir = find_unicode_normalization_rlib()

    with tempfile.TemporaryDirectory() as directory, duckdb.connect(config={"allow_unsigned_extensions": True}) as con:
        tmp = Path(directory)
        for name in (
            "src/english.rs",
            "src/frozen_dict.rs",
            "src/romanization.rs",
            "sql/data/pinyin_mapping.csv",
            "sql/data/pinyin_words.csv",
        ):
            target = tmp / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(upstream(name))
        oracle = tmp / ("reference.exe" if os.name == "nt" else "reference")
        subprocess.run(
            [
                "rustc",
                "--edition=2024",
                "-O",
                "--extern",
                f"unicode_normalization={rlib}",
                "-L",
                f"dependency={deps_dir}",
                ROOT / "benchmarks/pg_reference.rs",
                "-o",
                oracle,
            ],
            check=True,
            env=dict(os.environ, PG_PINYIN_ROOT=str(tmp)),
        )
        reference = tmp / "reference.tsv"
        with reference.open("wb") as out:
            subprocess.run([oracle], stdout=out, check=True)

        con.execute("LOAD '" + str(args.extension.resolve()).replace("'", "''") + "'")
        (
            rows,
            char_errors,
            word_errors,
            eng_stem_errors,
            eng_nostem_errors,
            initials_errors,
            filtered_errors,
        ) = con.execute("""
            SELECT count(*), countif(pinyin_char_romanize(k) IS DISTINCT FROM ref_char),
                   countif(pinyin_word_romanize(k) IS DISTINCT FROM ref_word),
                   countif(pinyin_word_romanize_english(k, true) IS DISTINCT FROM ref_eng_stem),
                   countif(pinyin_word_romanize_english(k, false) IS DISTINCT FROM ref_eng_nostem),
                   countif(pinyin_initials(k) IS DISTINCT FROM ref_initials),
                   countif(pinyin_word_romanize_filtered(k) IS DISTINCT FROM ref_filtered)
            FROM read_csv(?, delim='\t', header=false, quote='', nullstr='[NULL]',
                          columns={'k':'VARCHAR', 'ref_char':'VARCHAR', 'ref_word':'VARCHAR',
                                   'ref_eng_stem':'VARCHAR', 'ref_eng_nostem':'VARCHAR',
                                   'ref_initials':'VARCHAR', 'ref_filtered':'VARCHAR'})
        """, [str(reference)]).fetchone()

        domain_eval = json.loads(upstream("test/fixtures/pinyin_polyphone_domain_eval.json"))
        sentences = [item["text"] for item in domain_eval] + EXTRA_SENTENCES
        sentence_input = tmp / "sentences.txt"
        sentence_input.write_text("\n".join(sentences) + "\n", encoding="utf-8")
        sentence_ref = tmp / "sentences.tsv"
        with sentence_ref.open("wb") as out:
            subprocess.run([oracle, "--sentences", sentence_input], stdout=out, check=True)

        (
            sentence_rows,
            s_word_err,
            s_eng_stem_err,
            s_eng_nostem_err,
            s_init_err,
            s_init_tok_err,
            s_filt_err,
            s_stem_err,
            s_norm_stem_err,
            s_norm_nostem_err,
        ) = con.execute("""
            SELECT count(*),
                   countif(pinyin_word_romanize(s) IS DISTINCT FROM ref_word),
                   countif(pinyin_word_romanize_english(s, true) IS DISTINCT FROM ref_eng_stem),
                   countif(pinyin_word_romanize_english(s, false) IS DISTINCT FROM ref_eng_nostem),
                   countif(pinyin_initials(s) IS DISTINCT FROM ref_init),
                   countif(array_to_string(pinyin_initials_query_tokens(s), ' ') IS DISTINCT FROM ref_init_tok),
                   countif(pinyin_word_romanize_filtered(s) IS DISTINCT FROM ref_filt),
                   countif(pinyin_english_stem(s) IS DISTINCT FROM ref_stem),
                   countif(pinyin_english_normalize(s, true) IS DISTINCT FROM ref_norm_stem),
                   countif(pinyin_english_normalize(s, false) IS DISTINCT FROM ref_norm_nostem)
            FROM read_csv(?, delim='\t', header=false, quote='', nullstr='[NULL]',
                          columns={'s':'VARCHAR', 'ref_word':'VARCHAR', 'ref_eng_stem':'VARCHAR',
                                   'ref_eng_nostem':'VARCHAR', 'ref_init':'VARCHAR',
                                   'ref_init_tok':'VARCHAR', 'ref_filt':'VARCHAR',
                                   'ref_stem':'VARCHAR', 'ref_norm_stem':'VARCHAR',
                                   'ref_norm_nostem':'VARCHAR'})
        """, [str(sentence_ref)]).fetchone()

        domain_mismatches = 0
        for item in domain_eval:
            actual_reading, matched = con.execute(
                "SELECT pinyin_word_romanize(?), pinyin_matches(pinyin_word_romanize(?), ?, 'full', 2)",
                [item["text"], item["text"], item["query"]],
            ).fetchone()
            terms_matched = all(
                con.execute(
                    "SELECT pinyin_matches(?, ?, 'full')",
                    [actual_reading, term],
                ).fetchone()[0]
                for term in item["query"].split()
            )
            if actual_reading != item["expected"] or not matched or not terms_matched:
                domain_mismatches += 1

        sentence_mismatches = (
            s_word_err
            + s_eng_stem_err
            + s_eng_nostem_err
            + s_init_err
            + s_init_tok_err
            + s_filt_err
            + s_stem_err
            + s_norm_stem_err
            + s_norm_nostem_err
        )
        report = {
            "pg_revision": revision,
            "duckdb": duckdb.__version__,
            "dictionary_rows": rows,
            "char_mismatches": char_errors,
            "word_mismatches": word_errors,
            "word_english_stem_mismatches": eng_stem_errors,
            "word_english_nostem_mismatches": eng_nostem_errors,
            "initials_mismatches": initials_errors,
            "filtered_mismatches": filtered_errors,
            "sentence_cases": sentence_rows,
            "sentence_mismatches": sentence_mismatches,
            "domain_polyphone_cases": len(domain_eval),
            "domain_polyphone_mismatches": domain_mismatches,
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
        return bool(
            char_errors
            or word_errors
            or eng_stem_errors
            or eng_nostem_errors
            or initials_errors
            or filtered_errors
            or sentence_mismatches
            or domain_mismatches
            or any(case["mismatches"] for case in report["query_fixtures"].values())
        )


if __name__ == "__main__":
    raise SystemExit(main())
