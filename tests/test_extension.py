"""Public SQL contracts for the native DuckDB extension.

Run with ``python -m unittest discover -s tests -v`` after building the extension.
Set DUCK_PINYIN_EXTENSION to use another build, and DUCK_PINYIN_TEST_FTS=1 to
include the FTS example (which installs DuckDB's official fts extension).

Dictionary expectations below are literal readings from pg_pinyin's bundled
pinyin_mapping.csv and pinyin_words.csv, rather than extension-generated oracles.
"""

import os
from pathlib import Path
import platform
import sys
import unittest

import duckdb


ROOT = Path(__file__).resolve().parents[1]
EXTENSION = Path(
    os.environ.get(
        "DUCK_PINYIN_EXTENSION",
        str(ROOT / "build/release/duck_pinyin.duckdb_extension"),
    )
).resolve()


class ExtensionTestCase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not EXTENSION.is_file():
            raise FileNotFoundError(
                f"Build duck_pinyin first or set DUCK_PINYIN_EXTENSION: {EXTENSION}"
            )
        config = {"allow_unsigned_extensions": "true"}
        if os.environ.get("DUCK_PINYIN_ALLOW_PLATFORM_MISMATCH") == "1":
            # Official portable Linux builds and PyPI wheels use distinct
            # compiler labels. Only this checked pair may override metadata.
            footer = EXTENSION.read_bytes()[-512:]
            extension_platform = footer[192:224].rstrip(b"\0").decode("ascii")
            engine_platform = duckdb.sql("PRAGMA platform").fetchall()[0][0]
            if not (sys.platform == "linux"
                    and platform.machine().lower() in ("x86_64", "amd64")
                    and extension_platform == "linux_amd64"
                    and engine_platform == "linux_amd64_gcc4"
                    and footer[96:128].rstrip(b"\0") == b"C_STRUCT"
                    and footer[160:192].rstrip(b"\0") == b"v1.5.6"
                    and duckdb.__version__ == "2.0.1"):
                raise RuntimeError(f"Refusing metadata override: {extension_platform} vs {engine_platform}")
            print("Community test: same-architecture linux_amd64 binary loaded in linux_amd64_gcc4 wheel with explicit metadata override", file=sys.stderr)
            config["allow_extensions_metadata_mismatch"] = "true"
        cls.db = duckdb.connect(config=config)
        cls.db.execute("LOAD '" + str(EXTENSION).replace("'", "''") + "'")

    @classmethod
    def tearDownClass(cls):
        cls.db.close()

    def scalar(self, sql, parameters=None):
        return self.db.execute(sql, parameters or []).fetchone()[0]


class RomanizationTests(ExtensionTestCase):
    def test_embedded_char_and_longest_word_readings(self):
        fixtures = [
            ("重庆", "zhong qing", "chong qing"),
            ("银行", "yin xing", "yin hang"),
            ("音乐", "yin le", "yin yue"),
            ("重庆市", "zhong qing shi", "chong qing shi"),
            ("人从众𠈌", "ren cong zhong", "ren cong zhong yu"),
            ("我ABC们123，银行!", "wo abc men 123 yin xing", "wo abc men 123 yin hang"),
            ("  你好\t中国\n", "ni hao zhong guo", "ni hao zhong guo"),
        ]
        for source, chars, words in fixtures:
            with self.subTest(source=source):
                self.assertEqual(
                    self.db.execute(
                        "SELECT pinyin_char_romanize(?), pinyin_word_romanize(?)",
                        [source, source],
                    ).fetchone(),
                    (chars, words),
                )

    def test_empty_and_sql_null_results(self):
        for source in ["", " \t\n", "，!?🙂"]:
            with self.subTest(source=source):
                self.assertEqual(
                    self.db.execute(
                        "SELECT pinyin_char_romanize(?), pinyin_word_romanize(?)",
                        [source, source],
                    ).fetchone(),
                    ("", ""),
                )
        self.assertEqual(
            self.db.execute(
                "SELECT pinyin_char_romanize(NULL::VARCHAR), "
                "pinyin_word_romanize(NULL::VARCHAR), "
                "pinyin_word_romanize_tokens(NULL::VARCHAR[]), "
                "pinyin_word_romanize_batch(NULL::VARCHAR[])"
            ).fetchone(),
            (None, None, None, None),
        )
        self.assertEqual(
            self.db.execute(
                "SELECT pinyin_word_romanize_tokens([]::VARCHAR[]), "
                "pinyin_word_romanize_batch([]::VARCHAR[])"
            ).fetchone(),
            ("", []),
        )

    def test_tokens_are_one_document_and_batch_members_are_independent(self):
        self.assertEqual(
            self.scalar(
                "SELECT pinyin_word_romanize_tokens(?::VARCHAR[])",
                [["重庆", "", "银行", "音乐", "ABC"]],
            ),
            "chong qing yin hang yin yue abc",
        )
        self.assertEqual(
            self.scalar(
                "SELECT pinyin_word_romanize_batch(?::VARCHAR[])",
                [["重庆", None, "", "银行", "音乐", "ABC"]],
            ),
            ["chong qing", None, "", "yin hang", "yin yue", "abc"],
        )
        self.assertEqual(
            self.scalar("SELECT pinyin_word_romanize_tokens(['重', '庆ABC', '！'])"),
            "chong qing abc",
        )
        with self.assertRaisesRegex(duckdb.Error, "(?i)null"):
            self.scalar(
                "SELECT pinyin_word_romanize_tokens(?::VARCHAR[])", [["重庆", None]]
            )

    def test_large_nested_lists_preserve_offsets_and_null_members(self):
        # A single LIST has more elements than DuckDB's standard vector size.
        # Outer NULL/empty lists and inner NULLs exercise distinct validity masks.
        documents = [None if i % 11 == 0 else "银行" for i in range(4103)]
        expected = [None if i % 11 == 0 else "yin hang" for i in range(4103)]
        rows = self.db.execute(
            "SELECT pinyin_word_romanize_batch(documents) "
            "FROM (VALUES (?::VARCHAR[]), (NULL::VARCHAR[]), "
            "([]::VARCHAR[]), (['音乐', NULL])) AS v(documents)",
            [documents],
        ).fetchall()
        self.assertEqual(rows, [(expected,), (None,), ([],), (["yin yue", None],)])
        self.assertEqual(
            self.scalar(
                "SELECT pinyin_word_romanize_tokens(?::VARCHAR[])",
                [["银行"] * 2051],
            ),
            " ".join(["yin hang"] * 2051),
        )

    def test_explicit_maps_override_and_retain_default_dictionary(self):
        self.assertEqual(
            self.scalar(
                "SELECT pinyin_char_romanize('重庆银行', "
                "map(['重'], ['|tong|zhong|']))"
            ),
            "tong qing yin xing",
        )
        self.assertEqual(
            self.scalar(
                "SELECT pinyin_word_romanize('重庆银行我', "
                "map(['我'], ['|wooo|']), "
                "map(['重庆'], ['custom reading']))"
            ),
            "custom reading yin hang wooo",
        )
        for expression in [
            "pinyin_char_romanize('重', map(['重'], [NULL::VARCHAR]))",
            "pinyin_word_romanize('重庆', map(['重'], [NULL::VARCHAR]), "
            "map([]::VARCHAR[], []::VARCHAR[]))",
            "pinyin_word_romanize('重庆', map([]::VARCHAR[], []::VARCHAR[]), "
            "map(['重庆'], [NULL::VARCHAR]))",
        ]:
            with self.subTest(expression=expression):
                with self.assertRaisesRegex(duckdb.Error, "(?i)null"):
                    self.scalar("SELECT " + expression)
        # Errors must leave the connection usable.
        self.assertEqual(self.scalar("SELECT pinyin_word_romanize('银行')"), "yin hang")

    def test_sql_overlays_choose_longest_reading_even_without_a_character_entry(self):
        for source, chars, words, expected in [
            ("葛优", {}, {"葛": "single", "葛优": "family name"}, "family name"),
            ("𰀂甲", {}, {"𰀂甲": "rare jia"}, "rare jia"),
            ("重庆市", {}, {"重庆": "shorter"}, "chong qing shi"),
            ("甲乙丁", {}, {"甲乙": "|||"}, "ding"),
            ("SDK!我", {"!": "bang"}, {"sdk": "kit"}, "kit bang wo"),
        ]:
            with self.subTest(source=source):
                self.assertEqual(self.scalar(
                    "SELECT pinyin_word_romanize(?, ?::MAP(VARCHAR,VARCHAR), "
                    "?::MAP(VARCHAR,VARCHAR))",
                    [source, {"key": list(chars), "value": list(chars.values())},
                     {"key": list(words), "value": list(words.values())}],
                ), expected)

    def test_filtered_multiple_chunks_keep_sql_nulls_aligned(self):
        expected = []
        for i in range(12_289):
            if i % 3 == 0:
                continue
            value = None if i % 5 == 0 else "yin hang"
            patterns = None if i % 5 == 0 else ["xi.*", "an.*"]
            expected.append((i, value, patterns))
        actual = self.db.execute(
            "SELECT i, "
            "pinyin_word_romanize(CASE WHEN i % 5 = 0 THEN NULL ELSE '银行' END), "
            "pinyin_regex_phrase_patterns("
            "CASE WHEN i % 5 = 0 THEN NULL ELSE 'xi''an' END) "
            "FROM range(12289) AS t(i) WHERE i % 3 <> 0 ORDER BY i"
        ).fetchall()
        self.assertEqual(actual, expected)

    def test_parallel_table_scan_uses_dictionary_and_row_validity_safely(self):
        count = 270_007  # More than two default DuckDB row groups.
        self.db.execute("SET threads = 4")
        try:
            self.db.execute(
                "CREATE TEMP TABLE pinyin_parallel_input AS "
                "SELECT i, CASE WHEN i % 7 = 0 THEN NULL "
                "WHEN i % 2 = 0 THEN '重庆' ELSE '音乐' END AS source "
                "FROM range(?) AS t(i)",
                [count],
            )
            actual = self.db.execute(
                "SELECT count(*) FILTER (WHERE result IS NULL), "
                "count(*) FILTER (WHERE result = 'chong qing'), "
                "count(*) FILTER (WHERE result = 'yin yue') "
                "FROM (SELECT pinyin_word_romanize(source) AS result "
                "FROM pinyin_parallel_input)"
            ).fetchone()
            expected = (
                sum(i % 7 == 0 for i in range(count)),
                sum(i % 7 != 0 and i % 2 == 0 for i in range(count)),
                sum(i % 7 != 0 and i % 2 != 0 for i in range(count)),
            )
            self.assertEqual(actual, expected)
        finally:
            self.db.execute("DROP TABLE IF EXISTS pinyin_parallel_input")


class QueryTests(ExtensionTestCase):
    def test_full_pinyin_recovers_when_the_longest_syllable_leaves_no_parse(self):
        refund_rules = ["tui", "kuan", "gui", "ze"]
        fixtures = [
            ("退款规则", "tuikuanguize", refund_rules, True),
            ("退款规则", "tui kuanguize", refund_rules, True),
            ("退款规则", "tuikuan'guize", refund_rules, True),
            ("退款规则", "tuìkuǎnguīze2", refund_rules, True),
            ("退款规则", "tuìkuǎnguīzé2", [], False),
            ("退款规则", "tui kuang'uize", [], False),
            ("退款规则", "tuikuanguizeh", [], False),
            ("退款流程", "tuikuanliucheng", ["tui", "kuan", "liu", "cheng"], True),
            ("重庆银行", "chongqingyinhang", ["chong", "qing", "yin", "hang"], True),
            ("西安", "xian", ["xian"], False),
            ("西安", "xi'an", ["xi", "an"], True),
        ]
        for source, query, patterns, matches in fixtures:
            with self.subTest(source=source, query=query):
                self.assertEqual(
                    self.db.execute(
                        "SELECT pinyin_regex_phrase_patterns_mode(?, 'full'), "
                        "pinyin_matches(pinyin_word_romanize(?), ?, 'full')",
                        [query, source, query],
                    ).fetchone(),
                    (patterns, matches),
                )

    def test_full_pinyin_fallback_obeys_input_and_token_limits(self):
        # Each xian could split as xi + an. The last four syllables require
        # recovery even when the preceding syllables used the longest match.
        query = ("xian" * 60 + "tuikuanguize").ljust(256, "\u2003")
        tokens = ["xian"] * 60 + ["tui", "kuan", "gui", "ze"]
        pinyin = " ".join(tokens)
        for text, document, patterns in [
            (query, pinyin, tokens),
            (" " + query, pinyin, []),  # 257 input characters
            ("a " + query.rstrip(), "a " + pinyin, []),  # 65 syllables
        ]:
            with self.subTest(input_length=len(text), document_tokens=len(document.split())):
                self.assertEqual(
                    self.db.execute(
                        "SELECT pinyin_regex_phrase_patterns_mode(?, 'full'), "
                        "pinyin_matches(?, ?, 'full')",
                        [text, document, text],
                    ).fetchone(),
                    (patterns, bool(patterns)),
                )

    def test_public_patterns_keep_compat_and_explicit_mode_contracts(self):
        fixtures = [
            ("xian", "compat", ["xian.*"]),
            ("xi'an", "compat", ["xi.*", "an.*"]),
            ("whh", "initials", ["w.*", "h.*", "h.*"]),
            ("hangong2", "initials", ["h.*", "a.*", "n.*", "g.*", "o.*", "n.*", "g.*"]),
            ("xi'an", "full", ["xi", "an"]),
            ("xi a", "autocomplete", ["xi", "a.*"]),
            ("tuikuanguize", "autocomplete", ["tui", "kuan", "gui", "ze.*"]),
            ("tuikuanguize xi", "autocomplete", ["tui", "kuan", "gui", "ze", "xi.*"]),
            ("LǛ LÜÈ", "full", ["lv", "lve"]),
            ("LU:4LU:E0", "full", ["lv", "lve"]),
            ("ńg", "full", ["ng"]),
            ("ng2", "full", ["ng"]),
            ("wúh", "auto", ["wu", "h.*"]),
            ("ni3 whh", "auto", ["ni", "w.*", "h.*", "h.*"]),
            ("wúh whh", "auto", []),
            ("tuikuanguize", "auto", ["tui", "kuan", "gui", "ze.*"]),
            ("tuikuanguize2", "auto", ["tui", "kuan", "gui", "ze"]),
        ]
        for query, mode, expected in fixtures:
            with self.subTest(query=query, mode=mode):
                self.assertEqual(
                    self.scalar(
                        "SELECT pinyin_regex_phrase_patterns_mode(?, ?)", [query, mode]
                    ),
                    expected,
                )
        self.assertEqual(
            self.scalar("SELECT pinyin_regex_phrase_patterns('whh')"),
            ["w.*", "h.*", "h.*"],
        )
        self.assertEqual(
            self.scalar("SELECT pinyin_regex_phrase_patterns('xi''an', true)"),
            [r".*\|xi.*", r".*\|an.*"],
        )
        self.assertEqual(
            self.scalar(
                "SELECT pinyin_regex_phrase_patterns_mode('an lv', 'full', true)"
            ),
            [r"(an|.*\|an\|.*)", r"(lv|.*\|lv\|.*)"],
        )

    def test_null_empty_invalid_queries_and_modes(self):
        self.assertEqual(
            self.db.execute(
                "SELECT pinyin_regex_phrase_patterns(NULL::VARCHAR), "
                "pinyin_regex_phrase_patterns_mode(NULL::VARCHAR, 'full'), "
                "pinyin_regex_phrase(NULL::VARCHAR), "
                "pinyin_phrase(NULL::VARCHAR), "
                "pinyin_matches(NULL::VARCHAR, 'an'), "
                "pinyin_matches('an', NULL::VARCHAR)"
            ).fetchone(),
            (None, None, None, None, None, None),
        )
        for query in ["", " \t'’", "ni!hao", "whh"]:
            with self.subTest(query=query):
                self.assertEqual(
                    self.scalar(
                        "SELECT pinyin_regex_phrase_patterns_mode(?, 'full')", [query]
                    ),
                    [],
                )
                self.assertFalse(
                    self.scalar("SELECT pinyin_matches('ni hao', ?, 'full')", [query])
                )
                # The emitted empty-query regex must be accepted by RE2 and match nothing.
                self.assertFalse(
                    self.scalar(
                        "SELECT regexp_matches('ni hao', pinyin_regex_phrase_mode(?, 'full'))",
                        [query],
                    )
                )
        with self.assertRaisesRegex(duckdb.Error, "(?i)mode"):
            self.scalar("SELECT pinyin_regex_phrase_patterns_mode('an', 'unknown')")
        self.assertEqual(self.scalar("SELECT pinyin_regex_phrase_patterns('an')"), ["an.*"])

    def test_re2_phrases_respect_tokens_and_expand_only_allowed_positions(self):
        # Literal truth fixtures cover regex construction at DuckDB's RE2 boundary.
        fixtures = [
            ("xi an", "xi'an", "compat", True),
            ("xian", "xi'an", "compat", False),
            ("xian", "xian", "compat", True),
            ("beixi an", "xi an", "compat", False),
            ("xi other an", "xi an", "compat", False),
            ("xi anger", "xi an", "full", False),
            ("before xi an after", "xi an", "full", True),
            ("xi an", "xi a", "autocomplete", True),
            ("xian an", "xi a", "autocomplete", False),
            ("wu han hao", "whh", "initials", True),
            ("wu other han hao", "whh", "initials", False),
            ("lv lve", "lǜ lüè", "full", True),
        ]
        for text, query, mode, expected in fixtures:
            with self.subTest(text=text, query=query, mode=mode):
                self.assertEqual(
                    self.scalar(
                        "SELECT regexp_matches(?, pinyin_regex_phrase_mode(?, ?))",
                        [text, query, mode],
                    ),
                    expected,
                )
                self.assertEqual(
                    self.scalar("SELECT pinyin_matches(?, ?, ?)", [text, query, mode]),
                    expected,
                )
        self.assertTrue(
            self.scalar("SELECT regexp_matches('xi an', pinyin_phrase('xi an'))")
        )
        self.assertFalse(
            self.scalar("SELECT regexp_matches('xi ang', pinyin_phrase('xi an', 0))")
        )
        self.assertTrue(
            self.scalar("SELECT regexp_matches('wu han hao', pinyin_regex_phrase('whh', 0, false))")
        )
        self.assertTrue(self.scalar("SELECT pinyin_matches('wu han hao', 'whh')"))

    def test_generated_patterns_keep_pipe_readings_inside_one_token(self):
        fixtures = [
            ("an lv", "an lv", "full", True),
            ("|an|ang| |lv|lu|", "an lv", "full", True),
            ("|tui| |kuan|kuang| |gui| |ze|", "tuikuanguize", "full", True),
            ("|ang| |lv|", "an lv", "full", False),
            ("|xian| |lv|", "an lv", "full", False),
            ("|xi| other |an|", "xi an", "compat", False),
            ("xi |ang|", "xi a", "autocomplete", True),
        ]
        for text, query, mode, expected in fixtures:
            with self.subTest(text=text, query=query, mode=mode):
                self.assertEqual(
                    self.scalar(
                        "SELECT regexp_matches(?, pinyin_regex_phrase_mode(?, ?, 0, true))",
                        [text, query, mode],
                    ),
                    expected,
                )
                self.assertEqual(
                    self.scalar(
                        "SELECT pinyin_matches(?, ?, ?, 0, true)", [text, query, mode]
                    ),
                    expected,
                )

    def test_positive_slop_is_a_total_gap_budget(self):
        fixtures = [
            ("ni hao ma", 0, True),
            ("ni x hao ma", 0, False),
            ("ni x hao ma", 1, True),
            ("ni x hao y ma", 1, False),
            ("ni x hao y ma", 2, True),
            ("ni x y hao z ma", 2, False),
            ("ni x y hao z ma", 3, True),
            ("ma hao ni", 5, False),
            # A later candidate can match after an earlier candidate exhausts its budget.
            ("ni x x hao ni hao ma", 0, True),
        ]
        for text, slope, expected in fixtures:
            with self.subTest(text=text, slope=slope):
                self.assertEqual(
                    self.scalar(
                        "SELECT pinyin_matches(?, 'ni hao ma', 'full', ?)", [text, slope]
                    ),
                    expected,
                )
        for expression in [
            "pinyin_regex_phrase('ni hao', 1)",
            "pinyin_regex_phrase_mode('ni hao', 'full', 1)",
            "pinyin_phrase('ni hao', 1)",
            "pinyin_matches('ni hao', 'ni hao', 'full', -1)",
        ]:
            with self.subTest(expression=expression):
                with self.assertRaises(duckdb.Error):
                    self.scalar("SELECT " + expression)


@unittest.skipUnless(
    os.environ.get("DUCK_PINYIN_TEST_FTS") == "1",
    "Set DUCK_PINYIN_TEST_FTS=1 to exercise the official fts example",
)
class FtsExampleTests(ExtensionTestCase):
    def test_fts_example(self):
        # This remains a real extension integration: failures to install or load
        # fts are failures when explicitly enabled, never an implicit skip.
        self.db.execute((ROOT / "sql/fts.sql").read_text(encoding="utf-8"))
        fixtures = [
            ("chongqingyinhang", "full", 0, [1]),
            ("chongqingyinhang", "full", 2, [1, 8]),
            ("whh", "compat", 0, [6]),
            ("xi'an", "full", 0, [4]),
            ("xian", "full", 0, [5]),
            ("cq", "initials", 0, [1, 3, 7, 8]),
            ("", "full", 0, []),
            ("not!pinyin", "full", 0, []),
        ]
        for query, mode, slope, expected_ids in fixtures:
            with self.subTest(query=query, mode=mode, slope=slope):
                rows = self.db.execute(
                    "SELECT id, score FROM pinyin_search(?, ?, ?) ORDER BY id",
                    [query, mode, slope],
                ).fetchall()
                self.assertEqual([row[0] for row in rows], expected_ids)
                self.assertTrue(all(row[1] > 0 for row in rows))

        # fts is a snapshot: inserts become searchable only after index rebuild.
        self.db.execute(
            "INSERT INTO pinyin_documents "
            "VALUES (9, '重庆银行', pinyin_word_romanize('重庆银行'))"
        )
        self.assertEqual(
            self.db.execute(
                "SELECT id FROM pinyin_search('chongqingyinhang', 'full') ORDER BY id"
            ).fetchall(),
            [(1,)],
        )
        self.db.execute("PRAGMA drop_fts_index('pinyin_documents')")
        self.db.execute(
            "PRAGMA create_fts_index('pinyin_documents', 'id', 'pinyin', "
            "stemmer='none', stopwords='none', ignore='[^a-z0-9]+', "
            "strip_accents=false, lower=true)"
        )
        self.assertEqual(
            self.db.execute(
                "SELECT id FROM pinyin_search('chongqingyinhang', 'full') ORDER BY id"
            ).fetchall(),
            [(1,), (9,)],
        )


if __name__ == "__main__":
    unittest.main()
