"""Check the public catalog after installing an extension in an isolated repository."""

import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

import duckdb


# Public SQL parameter names and supported arities. The expected inventory is
# independent of the registration code and includes optional and MAP overloads.
SIGNATURES = {
    "pinyin_char_romanize": (("text", "char_overrides"), (1, 2)),
    "pinyin_word_romanize": (("text", "char_overrides", "word_overrides"), (1, 3)),
    "pinyin_word_romanize_tokens": (("tokens",), (1,)),
    "pinyin_word_romanize_batch": (("documents",), (1,)),
    "pinyin_regex_phrase_patterns": (("query", "generated_pinyin"), (1, 2)),
    "pinyin_regex_phrase_patterns_mode": (("query", "mode", "generated_pinyin"), (2, 3)),
    "pinyin_regex_phrase": (("query", "slope", "generated_pinyin"), (1, 2, 3)),
    "pinyin_regex_phrase_mode": (("query", "mode", "slope", "generated_pinyin"), (2, 3, 4)),
    "pinyin_phrase": (("query", "slope"), (1, 2)),
    "pinyin_matches": (("pinyin", "query", "mode", "slope", "generated_pinyin"), (2, 3, 4, 5)),
    "pinyin_english_stem": (("word",), (1,)),
    "pinyin_english_normalize": (("text", "stem"), (1, 2)),
    "pinyin_word_romanize_english": (("text", "stem", "char_overrides", "word_overrides"), (1, 2, 4)),
    "pinyin_word_romanize_english_batch": (("documents", "stem"), (1, 2)),
    "pinyin_initials": (("text", "char_overrides", "word_overrides"), (1, 3)),
    "pinyin_initials_batch": (("documents",), (1,)),
    "pinyin_initials_query_tokens": (("query",), (1,)),
    "pinyin_initials_phrase": (("query", "slope"), (1, 2)),
    "pinyin_word_romanize_filtered": (("text", "char_overrides", "word_overrides"), (1, 3)),
    "pinyin_word_romanize_filtered_batch": (("documents",), (1,)),
}


class InstalledCatalogTests(unittest.TestCase):
    def test_installed_functions_document_each_overload_and_execute_its_example(self):
        directory = Path(os.environ["DUCK_PINYIN_CATALOG_TEST_DIRECTORY"])
        config = {"extension_directories": [str(directory)], "allow_unsigned_extensions": True}
        with duckdb.connect(config=config) as con:
            con.execute("LOAD duck_pinyin")
            installed, loaded, path = con.execute("""
                SELECT installed, loaded, install_path FROM duckdb_extensions()
                WHERE extension_name = 'duck_pinyin'
            """).fetchone()
            self.assertTrue(installed and loaded)
            self.assertTrue(Path(path).resolve().is_relative_to(Path(directory).resolve()))
            rows = con.execute("""
                SELECT function_name, parameters, description, comment, examples
                FROM duckdb_functions()
                WHERE function_type = 'scalar' AND starts_with(function_name, 'pinyin_')
                ORDER BY function_name, len(parameters)
            """).fetchall()
            self.assertCountEqual([(name, len(params)) for name, params, *_ in rows],
                                  [(name, arity) for name, (_, arities) in SIGNATURES.items() for arity in arities])
            for name, params, description, comment, examples in rows:
                with self.subTest(name=name, arity=len(params)):
                    self.assertTrue(description and description.strip(), "missing description")
                    self.assertTrue(comment and comment.strip(), "missing catalog comment")
                    self.assertEqual(list(SIGNATURES[name][0][:len(params)]), params)
                    self.assertTrue(examples, "missing SQL examples")
                    for example in examples:
                        ast = json.loads(con.execute("SELECT json_serialize_sql(?)", [example]).fetchone()[0])
                        item, = ast["statements"][0]["node"]["select_list"]
                        self.assertEqual((name, len(params)), (item["function_name"], len(item["arguments"])))
                        self.assertTrue(con.execute(example).fetchone()[0], example)


if __name__ == "__main__":
    binary = Path(os.environ["DUCK_PINYIN_EXTENSION"]).resolve(strict=True)
    with TemporaryDirectory() as directory:
        with duckdb.connect(config={"extension_directories": [directory], "allow_unsigned_extensions": True}) as installer:
            installer.execute("INSTALL '" + str(binary).replace("'", "''") + "'")
        # A loaded DLL stays mapped on Windows until its process exits. The
        # installer owns the directory and removes it after the reader exits.
        result = subprocess.run(
            [sys.executable, "-m", "unittest", "discover", "-s", str(Path(__file__).parent),
             "-p", Path(__file__).name, *sys.argv[1:]],
            env=dict(os.environ, DUCK_PINYIN_CATALOG_TEST_DIRECTORY=directory),
        )
    raise SystemExit(result.returncode)
