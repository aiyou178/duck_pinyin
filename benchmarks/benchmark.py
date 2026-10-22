#!/usr/bin/env python3
"""Reproducible local benchmark of the shipped native extension and FTS SQL.

Requires only duckdb and the Python standard library. No remote database,
PostgreSQL checkout, or generated expected values from the extension are used.
"""

import argparse
import csv
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import platform
import random
import re
import shutil
import statistics
import struct
import subprocess
import sys
import time

import duckdb

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_EXTENSION = ROOT / "build/release/duck_pinyin.duckdb_extension"


@dataclass(frozen=True)
class Query:
    name: str
    text: str
    mode: str
    tokens: tuple
    slope: int = 0


# Literal token expectations are independent of the extension parser.
QUERIES = (
    Query("full_bank", "chongqingyinhang", "full", (("chong", False), ("qing", False), ("yin", False), ("hang", False))),
    Query("initials_bank", "cqyh", "initials", (("c", True), ("q", True), ("y", True), ("h", True))),
    Query("compat_whh", "whh", "compat", (("w", True), ("h", True), ("h", True))),
    Query("autocomplete_wu", "wu h", "autocomplete", (("wu", False), ("h", True))),
    Query("xi_boundary", "xi'an", "full", (("xi", False), ("an", False))),
    Query("xian", "xian", "full", (("xian", False),)),
    Query("music", "yin yue", "full", (("yin", False), ("yue", False))),
    Query("repeated", "ni ni", "full", (("ni", False), ("ni", False))),
    Query("slop2_bank", "chongqingyinhang", "full", (("chong", False), ("qing", False), ("yin", False), ("hang", False)), 2),
    Query("auto_whh", "whh", "auto", (("w", True), ("h", True), ("h", True))),
    Query("broad_initial", "w", "initials", (("w", True),)),
    Query("invalid", "ni!hao", "compat", ()),
    Query("rare_phrase", "zhei zhei zhei", "full", (("zhei", False), ("zhei", False), ("zhei", False))),
)

ANCHORS = ("重庆银行", "重庆商业银行", "武汉黄鹤楼", "西安", "先安", "银行重庆",
           "音乐", "重阳", "你好中国", "小米科技", "旅游酒店", "上海银行")


def log(message):
    print(message, flush=True)


def sql_string(value):
    return "'" + str(value).replace("'", "''") + "'"


def connect(path, extension, threads):
    con = duckdb.connect(str(path), config={"allow_unsigned_extensions": "true"})
    con.execute("SET threads = " + str(threads))
    con.execute("LOAD " + sql_string(extension))
    return con


def once(con, sql, parameters=None):
    start = time.perf_counter_ns()
    rows = con.execute(sql, parameters or []).fetchall()
    return (time.perf_counter_ns() - start) / 1e6, rows


def percentile(values, fraction):
    values = sorted(values)
    position = (len(values) - 1) * fraction
    low = math.floor(position)
    return values[low] + (values[math.ceil(position)] - values[low]) * (position - low)


def measurement(section, rows, threads, method, workload, samples, input_bytes=None, checksum=None):
    median = statistics.median(samples)
    result = dict(section=section, rows=rows, threads=threads, method=method, workload=workload,
                  samples_ms=samples, median_ms=median, p95_ms=percentile(samples, 0.95),
                  min_ms=min(samples), max_ms=max(samples), rows_per_second=rows / (median / 1000))
    if input_bytes is not None:
        result["input_mb_per_second"] = input_bytes / 1e6 / (median / 1000)
    if checksum is not None:
        result["checksum"] = checksum
    return result


def input_corpus(path, count, seed):
    pool = []
    with (ROOT / "data/pinyin_words.csv").open(encoding="utf-8", newline="") as source:
        for word, _ in csv.reader(source):
            if 2 <= len(word) <= 6 and all("\u3400" <= ch <= "\u9fff" for ch in word):
                pool.append(word)
    rng = random.Random(seed)
    pool = rng.sample(pool, min(4096, len(pool)))
    with path.open("w", encoding="utf-8", newline="") as destination:
        writer = csv.writer(destination, lineterminator="\n")
        writer.writerow(("id", "content"))
        for index in range(count):
            group = index % 32
            anchor = ANCHORS[group] if group < len(ANCHORS) else rng.choice(pool)
            pieces = [rng.choice(pool), anchor, rng.choice(pool)]
            if index % 10 == 0:
                pieces.extend(rng.choices(pool, k=8))
            if index % 10 == 1:
                pieces.append(f"SDK{index % 64} API client")
            writer.writerow((index, "，".join(pieces)))
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    return digest


def oracle_pattern(query):
    if not query.tokens:
        return re.compile(r"a^")
    tokens = [re.escape(value) + ("[^ ]*" if prefix else "") for value, prefix in query.tokens]
    choices = []
    for gaps in itertools.product(range(query.slope + 1), repeat=max(0, len(tokens) - 1)):
        if sum(gaps) > query.slope:
            continue
        value = tokens[0]
        for gap, token in zip(gaps, tokens[1:]):
            value += ("(?: [^ ]+){" + str(gap) + "}" if gap else "") + " " + token
        choices.append(value)
    return re.compile("(?:^| )(?:" + "|".join(choices) + ")(?:$| )")


def expected_ids(con):
    compiled = [(query.name, oracle_pattern(query)) for query in QUERIES]
    ids = {query.name: [] for query in QUERIES}
    cursor = con.execute("SELECT id,pinyin FROM pinyin_documents ORDER BY id")
    while rows := cursor.fetchmany(8192):
        for identifier, pinyin in rows:
            for name, pattern in compiled:
                if pattern.search(pinyin):
                    ids[name].append(identifier)
    return ids


def id_hash(ids):
    digest = hashlib.sha256()
    for identifier in ids:
        digest.update(struct.pack("<Q", identifier))
    return digest.hexdigest()


def search_statement(query, method, select="count(*)"):
    parameters = [query.text, query.mode, query.slope]
    if method == "matcher_scan":
        return (f"SELECT {select} FROM pinyin_documents WHERE pinyin_matches(pinyin, ?, ?, ?)", parameters)
    if method == "regex_scan":
        assert query.slope == 0
        return (f"SELECT {select} FROM pinyin_documents WHERE regexp_matches(pinyin, pinyin_regex_phrase_mode(?, ?))", parameters[:2])
    return (f"SELECT {select} FROM pinyin_search(?, ?, ?)", parameters)


def expansion(con, query):
    return con.execute("""
        SELECT coalesce(string_agg(term, ' ' ORDER BY term), ''), count(*)
        FROM fts_main_pinyin_documents.dict AS d
        WHERE EXISTS (
            SELECT 1 FROM unnest(pinyin_regex_phrase_patterns_mode(?, ?)) AS p(pattern)
            WHERE regexp_full_match(d.term, p.pattern)
        )
    """, [query.text, query.mode]).fetchone()


def validate(con, rows, expected, result, fts_enabled):
    for query in QUERIES:
        item = dict(rows=rows, query_name=query.name, query=query.text, mode=query.mode,
                    slope=query.slope, expected_hits=len(expected[query.name]),
                    expected_id_sha256=id_hash(expected[query.name]), regex_equal=None,
                    fts_equal=None, fts_skip_reason=None if fts_enabled else "above measured FTS safety bound")
        for method in ("matcher_scan", "fts_search", "regex_scan"):
            if method == "fts_search" and not fts_enabled:
                continue
            if method == "regex_scan" and query.slope:
                continue
            sql, parameters = search_statement(query, method, "id")
            found = [row[0] for row in con.execute(sql + " ORDER BY id", parameters).fetchall()]
            key = {"matcher_scan": "scan_equal", "regex_scan": "regex_equal", "fts_search": "fts_equal"}[method]
            item[key] = found == expected[query.name]
            if not item[key]:
                raise AssertionError(f"{rows}/{query.name}/{method}: expected {len(expected[query.name])}, got {len(found)} (exact IDs differ)")
        terms, count = expansion(con, query)
        item["expanded_terms"] = count
        item["candidate_count"] = con.execute("""
            SELECT count(*) FROM pinyin_documents
            WHERE fts_main_pinyin_documents.match_bm25(id, ?) IS NOT NULL
        """, [terms]).fetchone()[0] if terms and fts_enabled else (0 if not terms else None)
        result["correctness"].append(item)
    methods = "matcher/regex/FTS" if fts_enabled else "matcher/regex; FTS skipped by scale bound"
    log(f"  correctness: {len(QUERIES)} queries match independent oracle (exact IDs; {methods})")


def benchmark_queries(con, rows, threads, repeats, result, expected, output, top_k, fts_enabled):
    jobs = []
    for query in QUERIES:
        for method in ("matcher_scan", "regex_scan", "fts_search"):
            if method == "fts_search" and not fts_enabled:
                continue
            if method == "regex_scan" and query.slope:
                continue
            sql, parameters = search_statement(query, method)
            jobs.append(("search_count", query, method, sql, parameters))
        if fts_enabled and query.name in ("full_bank", "compat_whh", "broad_initial"):
            sql = f"SELECT id,score FROM pinyin_search(?, ?, ?) ORDER BY score DESC,id LIMIT {top_k}"
            jobs.append(("search_topk", query, "fts_topk", sql, [query.text, query.mode, query.slope]))
    samples = {(section, query.name, method): [] for section, query, method, _, _ in jobs}
    # A warmup for each query/strategy. Rotate and alternate order each round.
    for _, _, _, sql, parameters in jobs:
        once(con, sql, parameters)
    for round_index in range(repeats):
        order = jobs[round_index % len(jobs):] + jobs[:round_index % len(jobs)]
        if round_index % 2:
            order = list(reversed(order))
        for section, query, method, sql, parameters in order:
            elapsed, response = once(con, sql, parameters)
            if section == "search_count":
                assert response[0][0] == len(expected[query.name]), (query.name, method, response)
            else:
                expected_set = set(expected[query.name])
                assert all(row[0] in expected_set and math.isfinite(row[1]) for row in response)
                assert response == sorted(response, key=lambda row: (-row[1], row[0]))
                assert len(response) == min(top_k, len(expected_set))
            samples[section, query.name, method].append(elapsed)
        log(f"  search {rows:,} rows / {threads} threads: round {round_index + 1}/{repeats}")
    for (section, workload, method), timings in samples.items():
        result["measurements"].append(measurement(section, rows, threads, method, workload, timings))
    # Capture a real executed plan after measurement; do not conflate it with timings.
    for name in (("full_bank", "compat_whh") if fts_enabled else ()):
        query = next(q for q in QUERIES if q.name == name)
        sql, parameters = search_statement(query, "fts_search")
        plan = con.execute("EXPLAIN ANALYZE " + sql, parameters).fetchall()
        (output / f"plan_{rows}_{threads}_{name}.txt").write_text("\n".join(str(row[-1]) for row in plan))


def throughput(con, rows, threads, repeats, input_bytes, expected_word_checksum, result):
    jobs = [
        ("conversion", "scan_baseline", "mixed_text", "SELECT sum(length(content)) FROM pinyin_documents"),
        ("conversion", "char", "mixed_text", "SELECT sum(length(pinyin_char_romanize(content))) FROM pinyin_documents"),
        ("conversion", "word", "mixed_text", "SELECT sum(length(pinyin_word_romanize(content))) FROM pinyin_documents"),
        ("conversion", "batch256", "mixed_text", "SELECT sum(list_sum(list_transform(pinyin_word_romanize_batch(documents), lambda value: length(value)))) FROM document_batches"),
        ("parser", "mode_patterns", "mixed_queries", "SELECT sum(len(pinyin_regex_phrase_patterns_mode(query,mode))) FROM parser_input"),
        ("parser", "phrase_regex", "mixed_queries", "SELECT sum(length(pinyin_regex_phrase_mode(query,mode))) FROM parser_input"),
    ]
    checksums, samples = {}, {method: [] for _, method, _, _ in jobs}
    for _, method, _, sql in jobs:
        _, response = once(con, sql)
        checksums[method] = response[0][0]
    assert checksums["word"] == checksums["batch256"] == expected_word_checksum
    parser_rows = con.execute("SELECT count(*) FROM parser_input").fetchone()[0]
    expected_tokens = sum(len(QUERIES[i % len(QUERIES)].tokens) for i in range(parser_rows))
    assert checksums["mode_patterns"] == expected_tokens
    for round_index in range(repeats):
        ordered = jobs[round_index % len(jobs):] + jobs[:round_index % len(jobs)]
        for _, method, _, sql in ordered:
            elapsed, response = once(con, sql)
            assert response[0][0] == checksums[method], method
            samples[method].append(elapsed)
    for section, method, workload, _ in jobs:
        count = rows if section == "conversion" else parser_rows
        result["measurements"].append(measurement(section, count, threads, method, workload, samples[method],
                                                 input_bytes if section == "conversion" else None, checksums[method]))
    log(f"  throughput {rows:,} rows / {threads} threads complete")


def first_use(function, extension):
    con = connect(":memory:", extension, 1)
    queries = {"char": "SELECT pinyin_char_romanize('重庆银行')",
               "word": "SELECT pinyin_word_romanize('重庆银行')",
               "parser": "SELECT pinyin_regex_phrase_patterns_mode('whh','initials')"}
    elapsed, response = once(con, queries[function])
    expected = {"char": [("zhong qing yin xing",)], "word": [("chong qing yin hang",)],
                "parser": [(["w.*", "h.*", "h.*"],)]}
    assert response == expected[function]
    print(json.dumps(dict(function=function, sql_ms=elapsed)))


def machine_value(command):
    try:
        return subprocess.check_output(command, text=True, stderr=subprocess.DEVNULL).strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def save(result, output):
    (output / "results.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")


def storage_blocks(con):
    cursor = con.execute("PRAGMA database_size")
    values = dict(zip([column[0] for column in cursor.description], cursor.fetchone()))
    return {key: values[key] for key in ("block_size", "total_blocks", "used_blocks", "free_blocks")}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rows", default="100,300,1000,100000,1000000")
    parser.add_argument("--threads", default="1,4")
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--cold-runs", type=int, default=3)
    parser.add_argument("--seed", type=int, default=178)
    parser.add_argument("--top-k", type=int, default=10)
    parser.add_argument("--fts-max-rows", type=int, default=1000,
                        help="Skip FTS query execution above this scale; its current correlated plan multiplies postings by document count")
    parser.add_argument("--extension", type=Path, default=DEFAULT_EXTENSION)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--first-use", choices=("char", "word", "parser"), help=argparse.SUPPRESS)
    args = parser.parse_args()
    args.extension = args.extension.resolve()
    if args.first_use:
        first_use(args.first_use, args.extension)
        return
    counts = [int(n) for n in args.rows.split(",")]
    threads = [int(n) for n in args.threads.split(",")]
    if min(counts + threads + [args.repeats, args.cold_runs, args.top_k]) < 1:
        parser.error("row/thread/repeat/first-use/top-k counts must be positive")
    output = (args.output or ROOT / "build/benchmarks" / datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")).resolve()
    output.mkdir(parents=True, exist_ok=False)
    shutil.copyfile(Path(__file__), output / "benchmark.py")
    environment = dict(timestamp_utc=datetime.now(timezone.utc).isoformat(), platform=platform.platform(),
                       cpu=machine_value(["sysctl", "-n", "machdep.cpu.brand_string"]) or platform.processor(),
                       logical_cpus=os.cpu_count(), memory_bytes=machine_value(["sysctl", "-n", "hw.memsize"]),
                       python=platform.python_version(), duckdb=duckdb.__version__, extension=str(args.extension),
                       extension_sha256=hashlib.sha256(args.extension.read_bytes()).hexdigest(),
                       harness_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                       fts_sql_sha256=hashlib.sha256((ROOT / "sql/fts.sql").read_bytes()).hexdigest())
    result = dict(environment=environment, config=dict(rows=counts, threads=threads, repeats=args.repeats,
                  seed=args.seed, top_k=args.top_k, cold_runs=args.cold_runs, fts_max_rows=args.fts_max_rows),
                  first_use=[], datasets=[], measurements=[], correctness=[],
                  notes=["FTS queries above the configured scale bound are deliberately skipped after observing postings-by-document row multiplication; index build costs are still measured."])
    log(f"Output: {output}")
    for function in ("char", "word", "parser"):
        for _ in range(args.cold_runs):
            start = time.perf_counter_ns()
            value = subprocess.check_output([sys.executable, str(Path(__file__).resolve()), "--first-use", function,
                                             "--extension", str(args.extension)], text=True)
            item = json.loads(value)
            item["process_ms"] = (time.perf_counter_ns() - start) / 1e6
            result["first_use"].append(item)
    macro = "CREATE MACRO pinyin_search" + (ROOT / "sql/fts.sql").read_text().split("CREATE MACRO pinyin_search", 1)[1]
    for count in counts:
        log(f"Preparing {count:,} synthetic dictionary-derived documents")
        directory = output / str(count)
        directory.mkdir()
        csv_path = directory / "documents.csv"
        digest = input_corpus(csv_path, count, args.seed)
        baseline = directory / "baseline.duckdb"
        indexed = directory / "indexed.duckdb"
        con = connect(baseline, args.extension, max(threads))
        con.execute("INSTALL fts")
        con.execute("LOAD fts")
        environment["fts_version"] = con.execute("SELECT extension_version FROM duckdb_extensions() WHERE extension_name='fts'").fetchone()[0]
        con.execute("CREATE TABLE pinyin_documents(id BIGINT PRIMARY KEY,content VARCHAR,pinyin VARCHAR)")
        load_ms, _ = once(con, "INSERT INTO pinyin_documents(id,content) SELECT id,content FROM read_csv(?, header=true)", [str(csv_path)])
        materialize_ms, _ = once(con, "UPDATE pinyin_documents SET pinyin=pinyin_word_romanize(content)")
        stats = con.execute("SELECT count(*),sum(octet_length(encode(content))),avg(length(content)),count(DISTINCT content),sum(length(pinyin)) FROM pinyin_documents").fetchone()
        assert stats[0] == count
        con.execute("CHECKPOINT")
        baseline_blocks = storage_blocks(con)
        con.close()
        before = baseline.stat().st_size
        shutil.copy2(baseline, indexed)
        con = connect(indexed, args.extension, max(threads))
        con.execute("LOAD fts")
        index_ms, _ = once(con, """PRAGMA create_fts_index('pinyin_documents','id','pinyin',stemmer='none',
                                 stopwords='none',ignore='[^a-z0-9]+',strip_accents=false,lower=true)""")
        con.execute("CHECKPOINT")
        indexed_blocks = storage_blocks(con)
        con.close()
        after = indexed.stat().st_size
        con = connect(indexed, args.extension, max(threads))
        con.execute("LOAD fts")
        con.execute(macro)
        terms = con.execute("SELECT count(*) FROM fts_main_pinyin_documents.dict").fetchone()[0]
        postings = con.execute("SELECT count(*) FROM fts_main_pinyin_documents.terms").fetchone()[0]
        dataset = dict(rows=count, input_bytes=stats[1], mean_characters=stats[2], distinct_texts=stats[3],
                       input_sha256=digest, load_ms=load_ms, materialize_ms=materialize_ms, index_build_ms=index_ms,
                       file_before_bytes=before, file_after_bytes=after, file_growth_bytes=after-before,
                       vocabulary_terms=terms, postings=postings,
                       storage_blocks={"baseline": baseline_blocks, "indexed": indexed_blocks},
                       used_block_growth_bytes=(indexed_blocks["used_blocks"]-baseline_blocks["used_blocks"])*indexed_blocks["block_size"])
        result["datasets"].append(dataset)
        save(result, output)
        log(f"  materialize {materialize_ms / 1000:.3f}s; FTS build {index_ms / 1000:.3f}s; allocated growth {(after-before)/2**20:.1f} MiB")
        # Independent regex oracle is deliberately outside every timed region.
        expected = expected_ids(con)
        fts_enabled = count <= args.fts_max_rows
        validate(con, count, expected, result, fts_enabled)
        save(result, output)
        con.execute("CREATE TEMP TABLE document_batches AS SELECT id//256 AS batch,list(content ORDER BY id) AS documents FROM pinyin_documents GROUP BY 1")
        con.execute("CREATE TEMP TABLE query_cases(i BIGINT,query VARCHAR,mode VARCHAR)")
        con.executemany("INSERT INTO query_cases VALUES (?,?,?)", [(i,q.text,q.mode) for i,q in enumerate(QUERIES)])
        con.execute("CREATE TEMP TABLE parser_input AS SELECT q.query,q.mode FROM range(?) AS t(i) JOIN query_cases q ON t.i % ? = q.i", [count, len(QUERIES)])
        for thread_count in threads:
            con.execute("SET threads = " + str(thread_count))
            throughput(con, count, thread_count, args.repeats, stats[1], stats[4], result)
            benchmark_queries(con, count, thread_count, args.repeats, result, expected, output, args.top_k, fts_enabled)
            save(result, output)
        con.close()
        save(result, output)
    result["completed_utc"] = datetime.now(timezone.utc).isoformat()
    save(result, output)
    from render_report import render
    render(result, output)
    log(f"Complete: {output / 'report.html'}")


if __name__ == "__main__":
    main()
