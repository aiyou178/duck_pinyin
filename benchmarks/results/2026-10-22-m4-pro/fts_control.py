#!/usr/bin/env python3
"""Isolate the FTS scalar macro's dynamic-query correlation from constant terms.

This is an additional benchmark, not a change to the shipped pinyin_search.
Each scale/thread case runs in a disposable subprocess with a wall-time limit.
Vocabulary expansion is outside measured latency; the report labels that limit.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import time

from benchmark import QUERIES, connect, expansion, id_hash, measurement, once


def child(args):
    data = json.loads((args.run / "results.json").read_text())
    con = connect(args.run / str(args.rows) / "indexed.duckdb", data["environment"]["extension"], args.threads)
    con.execute("LOAD fts")
    records = []
    for query in (q for q in QUERIES if q.name in ("full_bank", "compat_whh")):
        expected = next(c for c in data["correctness"] if c["rows"] == args.rows and c["query_name"] == query.name)
        start = time.perf_counter_ns()
        terms, term_count = expansion(con, query)
        expansion_ms = (time.perf_counter_ns() - start) / 1e6
        predicate = """ FROM pinyin_documents
            WHERE fts_main_pinyin_documents.match_bm25(id, ?) IS NOT NULL
              AND pinyin_matches(pinyin, ?, ?, ?)"""
        parameters = [terms, query.text, query.mode, query.slope]
        ids = [row[0] for row in con.execute("SELECT id" + predicate + " ORDER BY id", parameters).fetchall()]
        assert len(ids) == expected["expected_hits"] and id_hash(ids) == expected["expected_id_sha256"]
        sql = "SELECT count(*)" + predicate
        once(con, sql, parameters)
        timings = []
        for _ in range(args.repeats):
            elapsed, rows = once(con, sql, parameters)
            assert rows[0][0] == len(ids)
            timings.append(elapsed)
        entry = measurement("fts_control", args.rows, args.threads, "fts_constant_terms", query.name, timings)
        entry.update(expansion_ms_excluded=expansion_ms, expanded_terms=term_count, exact_ids_equal=True)
        records.append(entry)
        plan = con.execute("EXPLAIN ANALYZE SELECT count(*)" + predicate, parameters).fetchall()
        (args.run / f"plan_control_{args.rows}_{args.threads}_{query.name}.txt").write_text("\n".join(str(row[-1]) for row in plan))
    con.close()
    print(json.dumps(records))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    parser.add_argument("--timeout", type=float, default=20)
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--rows", type=int)
    parser.add_argument("--threads", type=int)
    parser.add_argument("--child", action="store_true")
    args = parser.parse_args()
    args.run = args.run.resolve()
    if args.child:
        child(args)
        return
    path = args.run / "results.json"
    result = json.loads(path.read_text())
    supplement = dict(source_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                      timeout_seconds=args.timeout, records=[], timeouts=[])
    for rows in (1000, 100000, 1000000):
        for threads in (1, 4):
            command = [sys.executable, str(Path(__file__).resolve()), str(args.run), "--child", "--rows", str(rows),
                       "--threads", str(threads), "--repeats", str(args.repeats)]
            try:
                completed = subprocess.run(command, capture_output=True, text=True, timeout=args.timeout, check=True)
                values = json.loads(completed.stdout)
                supplement["records"].extend(values)
                print(rows, threads, [(v["workload"], round(v["median_ms"], 3)) for v in values], flush=True)
            except subprocess.TimeoutExpired:
                supplement["timeouts"].append(dict(rows=rows, threads=threads, wall_seconds=args.timeout))
                print(f"timeout: {rows} rows, {threads} threads", flush=True)
    supplement["completed_utc"] = datetime.now(timezone.utc).isoformat()
    result["fts_constant_control"] = supplement
    result["notes"].append("Constant-term FTS control pre-expands the vocabulary outside timed SQL, validates exact IDs, and does not change the shipped dynamic-term search macro.")
    path.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    from render_report import render
    render(result, args.run)


if __name__ == "__main__":
    main()
