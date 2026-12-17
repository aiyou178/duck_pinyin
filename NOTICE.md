# duck_pinyin attribution and port notice

The Rust extension code is MIT licensed; see [LICENSE](LICENSE). It includes
code adapted from [aiyou178/pg_pinyin](https://github.com/aiyou178/pg_pinyin)
at commit `1ade69411633f7fafca8c7fe98afe56d9982aefb` (Copyright 2026 Liang Zhanzhao).

The generated runtime dictionaries and all accompanying data license notices
are copied byte for byte from that revision into `data/`. Their exact source
paths, byte counts, and SHA-256 hashes are recorded in [data/import.json](data/import.json).
[The original manifest](data/manifest.json) records the upstream generation
counts and source revisions. [data/sources.lock.json](data/sources.lock.json)
retains the original generation source lock; paths in that lock and manifest
refer to the pg_pinyin source tree, including audit reports and raw inputs that
are not bundled in this runtime port.

The character data uses the notices in [data/MIT-sources.txt](data/MIT-sources.txt).
The combined phrase dictionary contains adapted CC-CEDICT material and is
licensed under CC-BY-SA-4.0. The original full [data/NOTICE.md](data/NOTICE.md),
[CC-BY-SA-3.0](data/CC-BY-SA-3.0.txt), and
[CC-BY-SA-4.0](data/CC-BY-SA-4.0.txt) licenses accompany this port. No further
changes have been made to the dictionary data.

The portable parsers in `src/regex_phrase.rs` and `src/query_modes.rs` use
the upstream algorithms with local test dictionary paths. `src/romanization.rs`
uses the compact character dictionary, longest-phrase trie, English stemming,
positional initials, and conservative particle filtering from the same revision.
`src/english.rs` adapts the Latin diacritic/fullwidth folder and Snowball Porter2
stemmer with reusable scratch buffers. `src/frozen_dict.rs` and `build.rs` compile
the embedded character and phrase CSVs into a zero-copy frozen binary bundle at
build time. This port preserves DuckDB's explicit MAP overrides and segmented
token boundaries. `src/romanize.rs` decodes the embedded frozen bundle and adapts
the scalar, token, and document-batch APIs. The search module preserves upstream
token query parsing, adds positional-initials phrase regexes, and evaluates
bounded token-stream matching. Positive phrase slope is supported by dynamic
programming in `pinyin_matches`, while exported phrase regular expressions
support slope zero only.

This port does not bundle pg_search, PostgreSQL table/index APIs, or mutable
PostgreSQL dictionary-cache invalidation functions. Data-generation reports,
generator scripts, and raw third-party archives remain available at the pinned
upstream commit instead of being duplicated in this runtime package.
