# duck_pinyin

**English** · [简体中文](README.zh-CN.md)

Convert Chinese text to Mandarin pinyin and search it with full syllables or initials in DuckDB. The embedded phrase dictionary reads `重庆银行` as `chong qing yin hang`. An initials search for `whh` finds `武汉黄鹤楼`.

## Install

Install the signed community build once for your DuckDB version and platform. Load it in each session where you use the functions.

```sql
INSTALL duck_pinyin FROM community;
LOAD duck_pinyin;

SELECT extension_version FROM duckdb_extensions() WHERE extension_name = 'duck_pinyin';
```

**Version 0.1.3** supports DuckDB **2.0.0 and 2.0.1** on Linux, macOS and Windows, each on x86-64 and ARM64. The query above shows which version the community repository serves for your platform. [Community compatibility matrix](https://duckdb.org/community_extensions/extensions/duck_pinyin)

Applications embedding DuckDB 2.0.1 on macOS can link `duck_pinyin` into their engine for offline use. [Build and consume the static SDK](docs/macos-static-sdk.md)

To load a specific GitHub release, download the native ZIP for your platform, verify it against the accompanying `.sha256` and extract it. The Linux ZIPs are built on Ubuntu 24.04. Start the CLI with `duckdb -unsigned` and load the file by its absolute path. [0.1.3 downloads](https://github.com/aiyou178/duck_pinyin/releases/tag/v0.1.3)

```sql
LOAD '/absolute/path/to/duck_pinyin.duckdb_extension';
```

### DuckDB-Wasm

Download the Wasm ZIP that matches your DuckDB-Wasm engine and bundle. After checking its `.sha256`, serve the extracted `repository/` directory from your application's origin. Open DuckDB-Wasm with `extensionRepository` pointing to that directory's URL and `allowUnsignedExtensions: true`, then run `INSTALL duck_pinyin;` and `LOAD duck_pinyin;`. The `wasm_threads` bundle requires a cross-origin isolated page. [Wasm archives](https://github.com/aiyou178/duck_pinyin/releases/tag/v0.1.3)

The `wasm_eh` and `wasm_threads` targets build browser extensions for DuckDB 2.0.0 and 2.0.1 from the same Rust kernels, dictionaries and documented SQL catalog. Activate Emscripten 6.0.9 and run:

```sh
DUCKDB_PLATFORM=wasm_eh make configure_ci
make wasm_eh wasm_threads
```

The default engine is 2.0.1. Set `DUCKDB_VERSION=2.0.0` in the environment to build and test the earlier patch. The module is saved under `build/wasm/<version>/<platform>/` and staged at `build/<platform>/extension/duck_pinyin/duck_pinyin.duckdb_extension.wasm` for Community CI. The browser test uses the published DuckDB-Wasm engine, a local extension repository and Chromium. Run `npm ci` and `npx playwright-core install chromium` in `tests/wasm`, followed by `node test.mjs wasm_eh` or `node test.mjs wasm_threads`. The threaded bundle runs on a cross-origin isolated page.

## Use

Word conversion picks the longest dictionary phrase, which resolves readings such as `重` in `重庆` and `行` in `银行`. Character conversion picks the first dictionary reading for each character. Both produce lowercase, space-separated pinyin without tone marks.

```sql
SELECT pinyin_char_romanize('重庆银行');                         -- zhong qing yin xing
SELECT pinyin_word_romanize('重庆银行');                         -- chong qing yin hang
SELECT pinyin_word_romanize_batch(['重庆', NULL, '音乐']);       -- ['chong qing', NULL, 'yin yue']
SELECT pinyin_word_romanize_tokens(['重庆', '银行', 'ABC']);     -- chong qing yin hang abc
SELECT pinyin_char_romanize('单', MAP {'单': 'shan'});           -- shan
SELECT pinyin_word_romanize_english('上海 Café 的 running databases 指南'); -- shang hai cafe de run databas zhi nan
SELECT pinyin_initials('中国银行北京分行');                      -- z g y h b j f h
SELECT pinyin_word_romanize_filtered('中国银行的信用卡业务');    -- zhong guo yin hang xin yong ka ye wu
```

Pass the converted field to `pinyin_matches`. It can match a phrase anywhere in the field while preserving syllable order.

```sql
WITH places(name) AS (VALUES ('武汉黄鹤楼'), ('重庆银行'))
SELECT name FROM places
WHERE pinyin_matches(pinyin_word_romanize(name), 'whh', 'initials');
-- 武汉黄鹤楼

SELECT pinyin_matches('chong qing shang ye yin hang', 'chongqingyinhang', 'full', 2);
-- true
```

<details>
<summary>SQL functions and matching rules</summary>

- `pinyin_word_romanize_tokens` accepts the tokens of one document. `pinyin_word_romanize_batch` accepts independent documents and keeps their order and NULL entries. A NULL SQL argument returns NULL. Token elements and dictionary values must be non-NULL.
- Supply custom readings per call with `pinyin_char_romanize(text, chars)` or `pinyin_word_romanize(text, chars, words)`. Both dictionaries are `MAP(VARCHAR, VARCHAR)`. For a phrase of the same length, the custom reading takes precedence. Recompute stored pinyin after changing readings.
- `pinyin_english_stem(word)` and `pinyin_english_normalize(text [, stem])` fold Latin diacritics, ligatures, fullwidth letters and digits, and English possessives, with Snowball Porter2 stemming enabled by default. `pinyin_word_romanize_english(text [, stem [, chars, words]])` and `pinyin_word_romanize_english_batch(documents [, stem])` combine Chinese phrase romanization with English normalization.
- `pinyin_initials(text [, chars, words])` and `pinyin_initials_batch(documents)` emit polyphone-aware space-separated single-character initials for positional matching. `pinyin_initials_query_tokens(query)` converts ASCII, fullwidth, or Han queries into ordered single-character tokens, and `pinyin_initials_phrase(query [, slope])` builds a DuckDB RE2 expression for contiguous positional initials at slope 0.
- `pinyin_word_romanize_filtered(text [, chars, words])` and `pinyin_word_romanize_filtered_batch(documents)` drop standalone structural particles such as `的` and `了` in inputs longer than four tokens while keeping short texts, multi-character phrases, and the leading token intact.
- `pinyin_matches(pinyin, query [, mode [, slope [, generated_pinyin]]])` defaults to `compat` (syllable prefixes). Use `full` for whole syllables, `initials` for first letters, `autocomplete` for a prefix on the last syllable, or `auto` for mixed input. When parsing complete syllables, the parser tries the longest syllable first and tries shorter syllables if it reaches a dead end. For example, `tuikuanguize` becomes `tui kuan gui ze`. Spaces and apostrophes set explicit boundaries, so `xi'an` has two syllables and `xian` has one.
- `slope` is the total number of syllables the match may skip. The default is 0. Queries accept up to 256 Unicode characters and 64 parsed syllables. Empty or invalid input matches nothing. An unknown mode or negative slope raises a SQL error.
- `pinyin_regex_phrase_patterns` and `pinyin_regex_phrase_patterns_mode` return per-syllable patterns. `pinyin_regex_phrase`, `pinyin_regex_phrase_mode` and the full-mode `pinyin_phrase` produce DuckDB RE2 expressions for zero-gap matching. Set `generated_pinyin` to true when matching legacy pipe-encoded readings. [SQL examples](sql/basic.sql)

</details>

### Look up a function in SQL

The Community catalog build, Wasm modules and macOS static SDK register English help and a runnable SQL example for every overload. After loading one of these builds, this query shows the four ways to call `pinyin_matches`. The portable native archives use the stable V1 C API.

```sql
SELECT parameters, description, comment, examples[1] AS example
FROM duckdb_functions()
WHERE function_name = 'pinyin_matches'
ORDER BY len(parameters);
```

### Ranked search with FTS

The core functions work on their own. For BM25 ranking, load `duck_pinyin` in a fresh database and run `.read sql/fts.sql` from the checkout or extracted archive in the DuckDB CLI. The script creates a sample table, an official FTS index and the `pinyin_search` macro. [FTS example](sql/fts.sql)

```sql
SELECT id, content FROM pinyin_search('whh') ORDER BY score DESC, id;
-- 6 | 武汉黄鹤楼
```

Rebuild the example index after editing its documents. The benchmark timed this macro on up to 1,000 documents, where expanding search terms produced 11.4 million intermediate rows. [FTS timings and query plan](https://github.com/aiyou178/duck_pinyin/blob/v0.1.1/benchmarks/RESULTS.md)

## How it compares

| Option | When to use it |
| --- | --- |
| **duck_pinyin** | Convert Han text inside DuckDB, override readings for names and match ordered pinyin syllables or initials in SQL. |
| pg_pinyin | Use the source dictionaries and romanization functions in PostgreSQL, with optional ParadeDB `pg_search` integration. [Project](https://github.com/aiyou178/pg_pinyin) |
| LuaJIT `pinyin.lua` | Generate tone-marked pinyin, joined output or initials through a Lua UDF in DuckDB. [Lua library](https://github.com/alitrack/duckdb-luajit-libs/blob/main/README_cn.md) |
| DuckDB `fts` | Rank tokenized text with BM25. The example above indexes a pinyin column and checks syllable order after retrieval. [Official FTS](https://github.com/duckdb/duckdb-fts) |
| DuckDB `tantivy` | Search Chinese text with jieba segmentation, BM25 and persistent named indexes. [Community extension](https://duckdb.org/community_extensions/extensions/tantivy) |

## Performance

One million synthetic documents on an Apple M4 Pro, DuckDB 2.0.1, four threads. Times are medians of five warm runs with the same input and release builds of both extension versions.

| Operation | 0.1 | 0.1.1 | Speedup |
| --- | ---: | ---: | ---: |
| Character conversion | 811.83 ms | 97.61 ms | 8.32× |
| Word conversion | 1,078.37 ms | 187.15 ms | 5.76× |
| Word conversion in batches of 256 | 3,682.31 ms | 546.80 ms | 6.73× |
| Full-syllable match over a pinyin column | 232.73 ms | 215.90 ms | 1.08× |

The first word conversion in a fresh process took 27.26 ms, up from 26.28 ms. Results matched the pinned pg_pinyin core on 240,623 dictionary inputs and its expected outputs on 123 query fixtures. [Raw timings, parity results and reproduction steps](https://github.com/aiyou178/duck_pinyin/tree/v0.1.1/benchmarks/results/2026-12-02-v0.1.1)

## Build and contribute

From a checkout, use the pinned Rust toolchain (1.96.0), Python 3.12+, Make, CMake and a C++17 compiler.

```sh
make configure
make release
make check test-core test-fts
```

`make release` produces the engine-matched community build at `build/release/duck_pinyin.duckdb_extension`. To test a particular patch, use a Python environment with that version of DuckDB and run `python scripts/build_catalog.py --engine 2.0.1 --test`. This installs the binary in a temporary directory, executes every catalog example and runs the SQL and FTS tests. Use `make portable` to build the stable V1 variant.

To report an incorrect reading, include the input text, expected output, DuckDB version and extension version. [Issues](https://github.com/aiyou178/duck_pinyin/issues) · [CI](https://github.com/aiyou178/duck_pinyin/actions/workflows/ci.yml)

## License and attribution

The extension code is MIT licensed. The bundled phrase dictionary includes adapted CC-CEDICT data and is distributed under CC BY-SA 4.0. Retain the code and data notices when redistributing the binary or dictionaries. [MIT license](LICENSE) · [Port attribution](NOTICE.md) · [Dictionary sources and licenses](data/NOTICE.md)
