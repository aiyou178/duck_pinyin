# Native extension benchmark

```sh
.venv/bin/python benchmarks/benchmark.py
# Optional constant-term diagnostic control after the main run:
.venv/bin/python benchmarks/fts_control.py build/benchmarks/<run-directory>
# Smaller protocol smoke run:
.venv/bin/python benchmarks/benchmark.py --rows 1000 --threads 1 --repeats 1 --cold-runs 1
```

Defaults: deterministic 100 / 300 / 1,000 / 100,000 / 1,000,000 document corpora, 1/4 DuckDB threads,
one warmup per operation and five measured repetitions, three fresh processes
per first-use measurement. Runs are serial; repeated query/strategy order is
rotated. The output directory is unique under `build/benchmarks/` and retains
input CSVs, baseline/indexed databases, hashes, raw JSON timing samples, executed
query plans, and HTML/Markdown/SVG reports. Existing output directories are
rejected. The harness needs only the project's pinned DuckDB Python dependency.

The synthetic corpus combines 4,096 sampled embedded dictionary phrases with
named search anchors, 10% longer documents, and 10% mixed ASCII documents.
Seed and input SHA-256 are recorded. It is not a production or relevance dataset.

Conversion materializes function outputs via length aggregates (including all
batch members). Parser inputs are materialized varying query/mode columns,
avoiding constant folding. Batch256 measures prebatched independent documents;
constructing the lists is excluded. Scalar and batch word checksums must agree.

Search-count timings compare identical result membership: exhaustive native
matcher, canonical-stream RE2 (slope zero), and the exact `sql/fts.sql` macro.
Top-10 BM25 search is measured separately. Literal query token expectations and
an independent Python regex oracle validate every returned ID before timing;
counts are checked on all repetitions. Full-phrase, initials, autocomplete,
explicit apostrophe boundaries, repeated syllables, total-gap slope 2, broad
initials, invalid input, and rare/no-hit queries are covered. There are no
PostgreSQL speed comparisons or relevance-quality claims.

First-use SQL includes Rust process-global dictionary initialization in a fresh
subprocess; process time additionally includes Python startup/import/LOAD. This
does not evict OS disk caches. The measured warm query timings include Python
execute/fetch, SQL binding/planning, parsing, matching, and any ranking required
by that operation. They are single-client latencies, not concurrent QPS.

Index storage is the checkpointed allocated-file growth of an indexed database
copied from the checkpointed baseline. It is not exact logical index bytes.
Used-block differences are also recorded: indexes can reuse free pages, so
allocated-file growth alone can understate occupied pages. Used-block growth
includes persistent FTS tables and catalog/macro overhead.
Index build timing excludes CHECKPOINT and the baseline copy. CSV generation,
table loading, pinyin materialization, and independent correctness validation
are outside query timings. Do not assume FTS avoids a table scan; examine the
retained `EXPLAIN ANALYZE` plans.

The current FTS SQL produced 11,431,000 intermediate rows for only 1,000 input
documents. Its correlated BM25 plan multiplies postings by document IDs. An
initial 100,000-row FTS validation run was interrupted after about 85 seconds
of total process time. Accordingly, `--fts-max-rows 1000` is the default guard:
FTS query correctness/latency is measured only at small scales, while conversion,
parser, exhaustive matcher, RE2 and index-build/storage are measured through
one million rows. Skipped large-scale FTS timings are absent, never zero.
