#!/usr/bin/env python3
"""Render benchmark JSON as a portable HTML report, Markdown, and SVG.

This module intentionally uses only the Python standard library. It does not
run a benchmark or infer PostgreSQL performance from DuckDB measurements.
"""

from __future__ import annotations

import argparse
import html
import json
import math
import statistics
from collections import defaultdict
from pathlib import Path
from typing import Any, Iterable


METHOD_NAMES = {
    "matcher_scan": "Matcher scan",
    "regex_scan": "Regex scan",
    "fts_search": "FTS candidate search",
}
METHOD_COLORS = {
    "matcher_scan": "#4f46e5",
    "regex_scan": "#e58a19",
    "fts_search": "#0d9488",
}
COLORS = ("#4f46e5", "#0d9488", "#e58a19", "#db2777", "#0284c7", "#7c3aed")


def _number(value: Any) -> float | None:
    if value is None or isinstance(value, bool):
        return None
    try:
        number = float(value)
    except (TypeError, ValueError, OverflowError):
        return None
    return number if math.isfinite(number) else None


def _fmt(value: Any, digits: int = 2) -> str:
    number = _number(value)
    return "—" if number is None else f"{number:,.{digits}f}"


def _integer(value: Any) -> str:
    return _fmt(value, 0)


def _ms(value: Any) -> str:
    number = _number(value)
    if number is None:
        return "—"
    return _fmt(number, 3 if abs(number) < 100 else 2)


def _mib(value: Any) -> str:
    number = _number(value)
    return "—" if number is None else _fmt(number / 1024**2)


def _compact(value: Any) -> str:
    if value is None:
        return "—"
    if isinstance(value, (dict, list, tuple)):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    return str(value)


def _method(value: Any) -> str:
    key = str(value or "unspecified")
    return METHOD_NAMES.get(key, key)


def _workload(item: dict[str, Any]) -> str:
    return str(item.get("query_name", item.get("workload", "unspecified")))


def _samples(item: dict[str, Any]) -> list[float]:
    return [n for value in item.get("samples_ms", []) if (n := _number(value)) is not None]


def _stat(item: dict[str, Any], key: str) -> float | None:
    value = _number(item.get(key))
    if value is not None:
        return value
    samples = sorted(_samples(item))
    if not samples:
        return None
    if key == "median_ms":
        return statistics.median(samples)
    if key == "p95_ms":
        return samples[max(0, math.ceil(len(samples) * 0.95) - 1)]
    if key == "min_ms":
        return samples[0]
    if key == "max_ms":
        return samples[-1]
    return None


def _rate(item: dict[str, Any]) -> float | None:
    value = _number(item.get("rows_per_second"))
    if value is not None:
        return value
    rows, elapsed = _number(item.get("rows")), _stat(item, "median_ms")
    if rows is not None and elapsed is not None and elapsed > 0:
        return rows * 1000 / elapsed
    return None


def _sort_measurements(items: Iterable[dict[str, Any]]) -> list[dict[str, Any]]:
    return sorted(
        items,
        key=lambda item: (
            _number(item.get("rows")) or 0,
            _number(item.get("threads")) or 0,
            _workload(item),
            str(item.get("method", "")),
        ),
    )


def _comparison(value: Any) -> str:
    if value is True:
        return "PASS"
    if value is False:
        return "FAIL"
    return "n/a"


def _html_table(headers: list[str], rows: list[list[Any]]) -> str:
    if not rows:
        return '<p class="empty">No measurements recorded.</p>'
    head = "".join(f"<th>{html.escape(str(value))}</th>" for value in headers)
    body = []
    for row in rows:
        cells = []
        for value in row:
            text = str(value)
            cls = ' class="pass"' if text == "PASS" else ' class="fail"' if text == "FAIL" else ""
            cells.append(f"<td{cls}>{html.escape(text)}</td>")
        body.append("<tr>" + "".join(cells) + "</tr>")
    return '<div class="table-scroll"><table><thead><tr>' + head + "</tr></thead><tbody>" + "".join(body) + "</tbody></table></div>"


def _markdown_table(headers: list[str], rows: list[list[Any]]) -> str:
    if not rows:
        return "No measurements recorded.\n"

    def escape(value: Any) -> str:
        return str(value).replace("|", "\\|").replace("\n", " ").replace("\r", " ")

    lines = ["| " + " | ".join(map(escape, headers)) + " |", "| " + " | ".join("---" for _ in headers) + " |"]
    lines.extend("| " + " | ".join(map(escape, row)) + " |" for row in rows)
    return "\n".join(lines) + "\n"


def _chart_svg(measurements: list[dict[str, Any]]) -> str:
    """Plot measured conversion rates and matched-query search aggregates."""
    conversion: list[tuple[str, float, str]] = []
    conversion_items = [m for m in measurements if m.get("section") == "conversion" and m.get("method") != "scan_baseline"]
    if any((_number(m.get("rows")) or 0) >= 100000 for m in conversion_items):
        conversion_items = [m for m in conversion_items if (_number(m.get("rows")) or 0) >= 100000]
    for item in _sort_measurements(conversion_items):
        rate = _rate(item)
        if rate is None:
            continue
        method = str(item.get("method", "unspecified"))
        workload = _workload(item)
        name = workload if workload == method else f"{workload} / {_method(method)}"
        label = f"{_integer(item.get('rows'))} rows · {_integer(item.get('threads'))} threads · {name}"
        conversion.append((label, rate / 1_000_000, method))

    grouped: dict[tuple[float, float], dict[str, dict[str, float]]] = defaultdict(lambda: defaultdict(dict))
    for item in measurements:
        if item.get("section") != "search_count":
            continue
        elapsed = _stat(item, "median_ms")
        if elapsed is not None:
            group = (_number(item.get("rows")) or 0, _number(item.get("threads")) or 0)
            grouped[group][str(item.get("method", "unspecified"))][_workload(item)] = elapsed
    search: list[tuple[str, float, str]] = []
    for (rows, threads), methods in sorted(grouped.items()):
        if any(scale >= 100000 for scale, _ in grouped) and rows < 100000:
            continue
        shared = set.intersection(*(set(queries) for queries in methods.values())) if methods else set()
        if not shared:
            continue
        for method, queries in sorted(methods.items()):
            value = statistics.median(queries[query] for query in shared)
            label = f"{_integer(rows)} rows · {_integer(threads)} threads · {_method(method)} · {len(shared)} queries"
            search.append((label, value, method))

    fts_curve = []
    for item in _sort_measurements(m for m in measurements if m.get("section") == "search_count"
                                  and m.get("method") == "fts_search" and m.get("threads") == 1
                                  and _workload(m) in ("full_bank", "compat_whh")):
        fts_curve.append((f"{_integer(item.get('rows'))} rows · 1 thread · {_workload(item)}",
                          _stat(item, "median_ms") or 0, _workload(item)))

    width, label_width, bar_width = 1200, 615, 430
    panel_gap, row_height = 58, 27
    height = 42 + sum(95 + max(1, len(rows)) * row_height for rows in (conversion, search, fts_curve)) + 2 * panel_gap
    output = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" role="img" aria-labelledby="chart-title chart-desc">',
        '<title id="chart-title">DuckDB pinyin benchmark measurements</title>',
        '<desc id="chart-desc">Conversion throughput, and search-count median latency for queries shared by all measured methods within each scale and thread setting. Top-k measurements are excluded.</desc>',
        '<rect width="100%" height="100%" fill="#ffffff"/>',
        '<g font-family="system-ui,-apple-system,BlinkMacSystemFont,Segoe UI,sans-serif" fill="#172033">',
    ]
    y = 30
    for title, subtitle, rows, unit in (
        ("Conversion throughput", "Large corpora; scan-only baseline remains in tables. Higher is faster.", conversion, "M rows/s"),
        ("Search count latency", "Median of per-query medians, shared queries only; lower is faster.", search, "ms"),
        ("Current FTS macro scaling", "Full phrase and initials, one thread. Larger FTS execution was deliberately bounded.", fts_curve, "ms"),
    ):
        output.append(f'<text x="24" y="{y}" font-size="20" font-weight="700">{title}</text>')
        output.append(f'<text x="24" y="{y + 24}" font-size="13" fill="#64748b">{subtitle}</text>')
        y += 59
        maximum = max((value for _, value, _ in rows), default=1) or 1
        base_y = y - 10
        for tick in range(5):
            x = label_width + bar_width * tick / 4
            output.append(f'<line x1="{x:.1f}" y1="{base_y}" x2="{x:.1f}" y2="{base_y + max(1, len(rows)) * row_height}" stroke="#e8edf4"/>')
        if not rows:
            output.append(f'<text x="24" y="{y + 7}" font-size="13" fill="#64748b">No measurements recorded.</text>')
        for index, (label, value, method) in enumerate(rows):
            bar_y = y + index * row_height
            color = METHOD_COLORS.get(method, COLORS[index % len(COLORS)])
            output.append(f'<text x="24" y="{bar_y + 7}" font-size="12">{html.escape(label)}</text>')
            output.append(f'<rect x="{label_width}" y="{bar_y - 7}" width="{max(1, bar_width * value / maximum):.2f}" height="18" rx="3" fill="{color}"/>')
            output.append(f'<text x="{label_width + bar_width + 12}" y="{bar_y + 7}" font-size="12" font-weight="600">{html.escape(_fmt(value, 3))} {unit}</text>')
        y += max(1, len(rows)) * row_height + panel_gap
    output.append("</g></svg>")
    return "\n".join(output)


def render(result: dict[str, Any], output_dir: Path) -> dict[str, Path]:
    """Write report.html, report.md, and chart.svg into ``output_dir``."""
    output_dir = Path(output_dir).resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    environment = result.get("environment") or {}
    config = result.get("config") or {}
    datasets = result.get("datasets") or []
    measurements = result.get("measurements") or []
    correctness = result.get("correctness") or []
    comparisons = [entry[key] for entry in correctness for key in ("scan_equal", "fts_equal", "regex_equal") if isinstance(entry.get(key), bool)]
    failures = sum(value is False for value in comparisons)
    errors = result.get("errors") or result.get("error") or []
    if failures or errors:
        status, status_class = "Correctness or execution failure: inspect results before using timings.", "bad"
    elif comparisons:
        status, status_class = f"Membership validation: {len(comparisons):,} recorded comparisons passed.", "good"
    else:
        status, status_class = "Correctness validation was not recorded; timings alone do not establish equivalent results.", "warning"

    sections: list[tuple[str, str, list[str], list[list[Any]]]] = []
    env_rows = [
        ["Timestamp (UTC)", _compact(environment.get("timestamp_utc"))],
        ["CPU", _compact(environment.get("cpu"))],
        ["Logical CPUs", _integer(environment.get("logical_cpus"))],
        ["Memory (GiB)", _fmt((_number(environment.get("memory_bytes")) or 0) / 1024**3) if environment.get("memory_bytes") is not None else "—"],
        ["Platform", _compact(environment.get("platform"))],
        ["Python", _compact(environment.get("python"))],
        ["DuckDB", _compact(environment.get("duckdb"))],
        ["FTS", _compact(environment.get("fts_version"))],
        ["Extension SHA-256", _compact(environment.get("extension_sha256"))],
        ["Dataset scales (rows)", ", ".join(_integer(n) for n in config.get("rows", [])) or "—"],
        ["Thread settings", ", ".join(_integer(n) for n in config.get("threads", [])) or "—"],
        ["Warmups / measured repeats", f"{_integer(config.get('warmups', 1))} / {_integer(config.get('repeats'))}"],
        ["Seed / top-k", f"{_compact(config.get('seed'))} / {_integer(config.get('top_k'))}"],
        ["Maximum FTS query rows", _integer(config.get("fts_max_rows"))],
    ]
    sections.append(("Environment and run settings", "", ["Setting", "Value"], env_rows))
    first_rows = [
        [_compact(item.get("function")), _ms(item.get("sql_ms")), _ms(item.get("process_ms"))]
        for item in result.get("first_use", [])
    ]
    sections.append(("First use", "Each entry uses a fresh subprocess. SQL time measures the first function call; process time also includes process startup and setup. This is not a disk-cold benchmark.", ["Function", "First SQL call (ms)", "Process wall time (ms)"], first_rows))
    dataset_rows = [
        [_integer(item.get("rows")), _mib(item.get("input_bytes")), _fmt(item.get("mean_characters")), _integer(item.get("distinct_texts")), _ms(item.get("load_ms")), _ms(item.get("materialize_ms")), _ms(item.get("index_build_ms"))]
        for item in sorted(datasets, key=lambda item: _number(item.get("rows")) or 0)
    ]
    sections.append(("Dataset preparation", "The corpus is synthetic and derived from dictionary entries. Preparation costs are reported separately from warm query timings.", ["Rows", "Input (MiB)", "Mean characters", "Distinct texts", "Load (ms)", "Materialize (ms)", "FTS build (ms)"], dataset_rows))
    storage_rows = [
        [_integer(item.get("rows")), _mib(item.get("file_before_bytes")), _mib(item.get("file_after_bytes")), _mib(item.get("file_growth_bytes")), _mib(item.get("used_block_growth_bytes")), _integer(item.get("vocabulary_terms")), _integer(item.get("postings"))]
        for item in sorted(datasets, key=lambda item: _number(item.get("rows")) or 0)
    ]
    sections.append(("Database allocation", "Allocated-file growth and used-block growth are separate: FTS can reuse existing free pages. Used blocks include FTS tables and persistent catalog/macro overhead; neither is an exact logical index-size measurement.", ["Rows", "Before (MiB)", "After (MiB)", "File growth (MiB)", "Used-block growth (MiB)", "Vocabulary terms", "Postings"], storage_rows))

    for section, title, description in (
        ("conversion", "Conversion", "Throughput uses the median measured SQL duration and includes the work performed by the benchmark query."),
        ("parser", "Query parser", "Parser timings are separate from text conversion and search."),
    ):
        rows = []
        for item in _sort_measurements(m for m in measurements if m.get("section") == section):
            rate = _rate(item)
            rows.append([_integer(item.get("rows")), _integer(item.get("threads")), _workload(item), _method(item.get("method")), _ms(_stat(item, "median_ms")), _ms(_stat(item, "p95_ms")), _fmt(rate / 1_000_000, 3) if rate is not None else "—", _fmt(item.get("input_mb_per_second")), _integer(len(_samples(item)))])
        sections.append((title, description, ["Rows", "Threads", "Workload", "Method", "Median (ms)", "p95 (ms)", "M rows/s", "Input MB/s", "Samples"], rows))

    for section, title, description in (
        ("search_count", "Search membership / count", "These methods validate the same final membership. The chart uses only query names present in every method at each scale/thread setting; the table includes all recorded queries. Regex can be unavailable for positive slop."),
        ("search_topk", "Search top-k", "Top-k is reported separately because its result semantics and amount of returned work differ from full membership/count. No relative speed claim is made against count queries."),
    ):
        rows = []
        for item in _sort_measurements(m for m in measurements if m.get("section") == section):
            rows.append([_integer(item.get("rows")), _integer(item.get("threads")), _workload(item), _method(item.get("method")), _ms(_stat(item, "median_ms")), _ms(_stat(item, "p95_ms")), _ms(_stat(item, "min_ms")), _ms(_stat(item, "max_ms")), _integer(len(_samples(item))), _compact(item.get("checksum"))])
        sections.append((title, description, ["Rows", "Threads", "Query name", "Method", "Median (ms)", "p95 (ms)", "Min (ms)", "Max (ms)", "Samples", "Checksum"], rows))

    correctness_rows = []
    for item in sorted(correctness, key=lambda item: (_number(item.get("rows")) or 0, str(item.get("query_name", "")))):
        correctness_rows.append([_integer(item.get("rows")), _compact(item.get("query_name")), _compact(item.get("query")), _compact(item.get("mode")), _compact(item.get("slop", item.get("slope"))), _integer(item.get("expected_hits")), _integer(item.get("candidate_count")), _compact(item.get("expanded_terms")), _comparison(item.get("scan_equal")), _comparison(item.get("fts_equal")), _comparison(item.get("regex_equal"))])
    sections.append(("Candidates, expansion, and correctness", "Expected hits are the final matching rows. Candidate counts describe FTS recall before final matching; expansion describes query terms. A PASS records equality with the benchmark reference, not a relevance-quality assessment.", ["Rows", "Query name", "Query", "Mode", "Slop", "Final hits", "FTS candidates", "Expanded terms", "Matcher", "FTS", "Regex"], correctness_rows))

    control = result.get("fts_constant_control", {})
    if control:
        control_rows = [[_integer(m.get("rows")), _integer(m.get("threads")), _workload(m),
                         _ms(m.get("median_ms")), _ms(m.get("p95_ms")), _ms(m.get("expansion_ms_excluded")),
                         _comparison(m.get("exact_ids_equal"))] for m in control.get("records", [])]
        sections.append(("Constant-term FTS control", "Vocabulary expansion is performed before the timed SQL and its cost is excluded. This control isolates dynamic-term correlation, validates identical IDs, and does not modify the shipped pinyin_search macro. Timeouts: " + _compact(control.get("timeouts", [])),
                         ["Rows", "Threads", "Query", "Median (ms)", "p95 (ms)", "Expansion excluded (ms)", "Exact IDs"], control_rows))

    limitations = [
        "These measurements describe this machine, extension binary, DuckDB version, and synthetic dictionary-derived corpus; they are not production workload guarantees.",
        f"Warm measurements follow {_integer(config.get('warmups', 1))} warmup(s) and use {_integer(config.get('repeats'))} recorded repetitions per case. p95 is descriptive of this small sample, not a tail-latency guarantee.",
        "Fresh-subprocess first-use timings do not clear operating-system caches and must not be described as disk-cold results.",
        "Conversion, parser, full search count, and search top-k perform different work. Their timings should not be used as cross-section speedup claims.",
        "Database file growth is allocated file growth, not exact logical FTS index size.",
        "No PostgreSQL / pg_pinyin performance comparison or search relevance-quality claim is established by this benchmark.",
    ]
    limitations.extend(str(note) for note in result.get("notes", []))
    chart = _chart_svg(measurements)
    paths = {name: output_dir / filename for name, filename in (("html", "report.html"), ("markdown", "report.md"), ("chart", "chart.svg"))}
    paths["chart"].write_text(chart + "\n", encoding="utf-8")

    markdown = ["# duck_pinyin benchmark", "", status, ""]
    if errors:
        markdown.extend(["**Execution errors:** " + _compact(errors), ""])
    markdown.extend(["![Measured throughput and latency](chart.svg)", "", "Chart: conversion throughput by case; search-count median of per-query medians for shared queries at each scale/thread setting. Higher conversion throughput and lower search latency are faster.", ""])
    for title, description, headers, rows in sections:
        markdown.extend([f"## {title}", ""])
        if description:
            markdown.extend([description, ""])
        markdown.extend([_markdown_table(headers, rows), ""])
    markdown.extend(["## Measurement boundaries", "", *(f"- {item}" for item in limitations), "", "[HTML report](report.html) · [Chart](chart.svg) · [Raw results](results.json)", ""])
    paths["markdown"].write_text("\n".join(markdown), encoding="utf-8")

    css = """
    :root{color-scheme:light;font-family:system-ui,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;color:#172033;background:#f3f6fa}
    *{box-sizing:border-box}body{margin:0}main{max-width:1440px;margin:0 auto;padding:44px 28px 64px}header{margin-bottom:28px}
    h1{font-size:38px;letter-spacing:-1.2px;line-height:1.15;margin:0 0 12px}h2{font-size:22px;letter-spacing:-.3px;margin:0 0 12px}
    p{line-height:1.65;color:#536174;margin:0 0 18px}.eyebrow{text-transform:uppercase;letter-spacing:2px;font-size:12px;font-weight:700;color:#64748b;margin-bottom:10px}
    section,.chart{background:white;border:1px solid #e2e8f0;border-radius:12px;padding:24px;margin:20px 0;box-shadow:0 2px 4px #182b4c03}
    .status{padding:16px 18px;border-radius:8px;line-height:1.5;font-weight:600}.good{background:#e5f6ef;color:#146947;border:1px solid #a6dac2}.bad{background:#fff0f0;color:#a51b2b;border:2px solid #e34b5c}.warning{background:#fff8df;color:#8c6411;border:1px solid #ead18a}
    .error{white-space:pre-wrap;overflow-wrap:anywhere;color:#a51b2b}.chart{padding:14px;overflow-x:auto}.chart svg{display:block;width:100%;min-width:900px;height:auto}
    .table-scroll{overflow-x:auto}table{border-collapse:collapse;width:100%;font-size:13px;font-variant-numeric:tabular-nums}th{text-align:left;color:#536174;background:#f7f9fc;font-size:12px;white-space:nowrap}
    th,td{padding:10px 12px;border-bottom:1px solid #e8edf4;vertical-align:top}td{overflow-wrap:anywhere}tr:last-child td{border-bottom:0}tbody tr:hover{background:#fafbfd}.pass{color:#14724c;font-weight:700}.fail{color:#b91c32;font-weight:800;background:#fff1f2}
    ul{padding-left:22px;line-height:1.7;color:#536174}li{margin:7px 0}a{color:#4338ca;text-decoration:none}a:hover{text-decoration:underline}footer{font-size:13px;color:#64748b;margin-top:24px}.empty{font-style:italic;margin:0}
    @media(max-width:700px){main{padding:24px 14px}h1{font-size:30px}section{padding:18px}th,td{padding:9px}}
    @media print{body{background:white}main{max-width:none;padding:0}section,.chart{box-shadow:none;break-inside:avoid}.table-scroll{overflow:visible}.chart svg{min-width:0}a{color:inherit}}
    """
    body = [
        '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">',
        '<title>duck_pinyin benchmark</title><style>' + css + "</style></head><body><main>",
        '<header><div class="eyebrow">Native DuckDB extension</div><h1>duck_pinyin benchmark</h1><p>Conversion, query parsing, FTS candidate search, and final pinyin matching.</p>',
        f'<div class="status {status_class}">{html.escape(status)}</div>',
    ]
    if errors:
        body.append('<pre class="error">' + html.escape(_compact(errors)) + "</pre>")
    body.extend(["</header>", '<div class="chart">' + chart + "</div>"])
    for title, description, headers, rows in sections:
        body.append("<section><h2>" + html.escape(title) + "</h2>")
        if description:
            body.append("<p>" + html.escape(description) + "</p>")
        body.extend([_html_table(headers, rows), "</section>"])
    body.append('<section><h2>Measurement boundaries</h2><ul>' + "".join("<li>" + html.escape(item) + "</li>" for item in limitations) + "</ul></section>")
    body.append('<footer><a href="report.md">Markdown report</a> · <a href="chart.svg">Standalone chart</a> · <a href="results.json">Raw JSON results</a></footer></main></body></html>')
    paths["html"].write_text("\n".join(body) + "\n", encoding="utf-8")
    return paths


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path, help="Benchmark JSON file")
    parser.add_argument("--output-dir", type=Path, help="Defaults to the JSON file's parent directory")
    args = parser.parse_args()
    result = json.loads(args.results.read_text(encoding="utf-8"))
    paths = render(result, args.output_dir or args.results.parent)
    for name, path in paths.items():
        print(f"{name}: {path}")


if __name__ == "__main__":
    main()
