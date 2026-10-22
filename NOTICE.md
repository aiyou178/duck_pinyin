# duck_pinyin attribution and port notice

The Rust extension code is MIT licensed; see [LICENSE](LICENSE). It includes
code adapted from [aiyou178/pg_pinyin](https://github.com/aiyou178/pg_pinyin)
at commit `652702323e0d8874f5609b913985774efe825848` (Copyright 2026 Liang Zhanzhao).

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

`src/regex_phrase.rs` and `src/query_modes.rs` adapt their test dictionary
paths to `../data/pinyin_token.csv`, apply Rust formatting, and make
behavior-preserving Clippy fixes (one redundant borrow and one nested conditional).
The portable romanization
module preserves the upstream character and longest-phrase algorithms, replacing
PostgreSQL SPI, global table-version caches, and suffix tables with immutable
embedded dictionaries plus explicit per-call dictionary overlays. The search
module preserves upstream token query parsing and adds bounded token-stream
matching. Positive phrase slope is supported by dynamic programming in
`pinyin_matches`; exported phrase regular expressions support slope zero only.

This port does not bundle pg_search, PostgreSQL table/index APIs, or mutable
PostgreSQL dictionary-cache invalidation functions. Data-generation reports,
generator scripts, and raw third-party archives remain available at the pinned
upstream commit instead of being duplicated in this runtime package.
