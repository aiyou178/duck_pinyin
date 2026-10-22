# duck_pinyin benchmark

Membership validation: 164 recorded comparisons passed.

![Measured throughput and latency](chart.svg)

Chart: conversion throughput by case; search-count median of per-query medians for shared queries at each scale/thread setting. Higher conversion throughput and lower search latency are faster.

## Environment and run settings

| Setting | Value |
| --- | --- |
| Timestamp (UTC) | 2026-10-22T14:33:25.124523+00:00 |
| CPU | Apple M4 Pro |
| Logical CPUs | 14 |
| Memory (GiB) | 24.00 |
| Platform | macOS-27.0.1-arm64-arm-64bit-Mach-O |
| Python | 3.14.8 |
| DuckDB | 2.0.0 |
| FTS | 2266e67d01 |
| Extension SHA-256 | 39d19ae4aa39707b50a8c7537c052525b102017502e96fe53bf869060fd34405 |
| Dataset scales (rows) | 100, 300, 1,000, 100,000, 1,000,000 |
| Thread settings | 1, 4 |
| Warmups / measured repeats | 1 / 5 |
| Seed / top-k | 178 / 10 |
| Maximum FTS query rows | 1,000 |


## First use

Each entry uses a fresh subprocess. SQL time measures the first function call; process time also includes process startup and setup. This is not a disk-cold benchmark.

| Function | First SQL call (ms) | Process wall time (ms) |
| --- | --- | --- |
| char | 17.442 | 252.84 |
| char | 5.153 | 104.82 |
| char | 5.387 | 100.71 |
| word | 32.365 | 131.41 |
| word | 30.312 | 127.08 |
| word | 29.286 | 123.09 |
| parser | 1.710 | 102.21 |
| parser | 1.454 | 104.07 |
| parser | 1.439 | 101.75 |


## Dataset preparation

The corpus is synthetic and derived from dictionary entries. Preparation costs are reported separately from warm query timings.

| Rows | Input (MiB) | Mean characters | Distinct texts | Load (ms) | Materialize (ms) | FTS build (ms) |
| --- | --- | --- | --- | --- | --- | --- |
| 100 | 0.00 | 15.85 | 100 | 11.424 | 28.579 | 31.399 |
| 300 | 0.01 | 15.83 | 300 | 2.929 | 4.391 | 11.844 |
| 1,000 | 0.04 | 15.62 | 1,000 | 4.811 | 5.890 | 14.130 |
| 100,000 | 4.18 | 15.67 | 99,997 | 39.526 | 427.00 | 156.31 |
| 1,000,000 | 41.82 | 15.67 | 999,752 | 293.36 | 1,484.30 | 599.11 |


## Database allocation

Allocated-file growth and used-block growth are separate: FTS can reuse existing free pages. Used blocks include FTS tables and persistent catalog/macro overhead; neither is an exact logical index-size measurement.

| Rows | Before (MiB) | After (MiB) | File growth (MiB) | Used-block growth (MiB) | Vocabulary terms | Postings |
| --- | --- | --- | --- | --- | --- | --- |
| 100 | 0.76 | 2.01 | 1.25 | 1.25 | 289 | 1,167 |
| 300 | 0.76 | 2.01 | 1.25 | 1.25 | 375 | 3,495 |
| 1,000 | 0.76 | 2.01 | 1.25 | 1.25 | 417 | 11,431 |
| 100,000 | 5.76 | 9.01 | 3.25 | 3.25 | 421 | 1,148,683 |
| 1,000,000 | 79.01 | 81.01 | 2.00 | 27.50 | 421 | 11,488,536 |


## Conversion

Throughput uses the median measured SQL duration and includes the work performed by the benchmark query.

| Rows | Threads | Workload | Method | Median (ms) | p95 (ms) | M rows/s | Input MB/s | Samples |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 1 | mixed_text | batch256 | 0.638 | 0.841 | 0.157 | 6.96 | 5 |
| 100 | 1 | mixed_text | char | 0.425 | 0.555 | 0.235 | 10.44 | 5 |
| 100 | 1 | mixed_text | scan_baseline | 0.117 | 0.141 | 0.857 | 38.04 | 5 |
| 100 | 1 | mixed_text | word | 0.598 | 0.654 | 0.167 | 7.42 | 5 |
| 100 | 4 | mixed_text | batch256 | 0.746 | 0.938 | 0.134 | 5.95 | 5 |
| 100 | 4 | mixed_text | char | 0.503 | 0.561 | 0.199 | 8.83 | 5 |
| 100 | 4 | mixed_text | scan_baseline | 0.205 | 0.316 | 0.489 | 21.69 | 5 |
| 100 | 4 | mixed_text | word | 0.729 | 0.780 | 0.137 | 6.09 | 5 |
| 300 | 1 | mixed_text | batch256 | 1.429 | 1.504 | 0.210 | 9.31 | 5 |
| 300 | 1 | mixed_text | char | 0.949 | 1.308 | 0.316 | 14.02 | 5 |
| 300 | 1 | mixed_text | scan_baseline | 0.143 | 0.276 | 2.100 | 93.09 | 5 |
| 300 | 1 | mixed_text | word | 1.319 | 1.928 | 0.227 | 10.09 | 5 |
| 300 | 4 | mixed_text | batch256 | 1.750 | 2.211 | 0.171 | 7.60 | 5 |
| 300 | 4 | mixed_text | char | 1.158 | 1.284 | 0.259 | 11.49 | 5 |
| 300 | 4 | mixed_text | scan_baseline | 0.261 | 0.352 | 1.148 | 50.88 | 5 |
| 300 | 4 | mixed_text | word | 1.679 | 1.910 | 0.179 | 7.92 | 5 |
| 1,000 | 1 | mixed_text | batch256 | 4.525 | 4.708 | 0.221 | 9.65 | 5 |
| 1,000 | 1 | mixed_text | char | 2.786 | 3.043 | 0.359 | 15.68 | 5 |
| 1,000 | 1 | mixed_text | scan_baseline | 0.157 | 0.218 | 6.376 | 278.49 | 5 |
| 1,000 | 1 | mixed_text | word | 4.522 | 4.743 | 0.221 | 9.66 | 5 |
| 1,000 | 4 | mixed_text | batch256 | 4.453 | 5.025 | 0.225 | 9.81 | 5 |
| 1,000 | 4 | mixed_text | char | 2.959 | 3.084 | 0.338 | 14.76 | 5 |
| 1,000 | 4 | mixed_text | scan_baseline | 0.290 | 0.360 | 3.451 | 150.72 | 5 |
| 1,000 | 4 | mixed_text | word | 4.574 | 4.649 | 0.219 | 9.55 | 5 |
| 100,000 | 1 | mixed_text | batch256 | 391.78 | 405.79 | 0.255 | 11.19 | 5 |
| 100,000 | 1 | mixed_text | char | 250.70 | 257.48 | 0.399 | 17.49 | 5 |
| 100,000 | 1 | mixed_text | scan_baseline | 3.719 | 3.880 | 26.892 | 1,179.06 | 5 |
| 100,000 | 1 | mixed_text | word | 388.44 | 393.80 | 0.257 | 11.29 | 5 |
| 100,000 | 4 | mixed_text | batch256 | 388.45 | 405.09 | 0.257 | 11.29 | 5 |
| 100,000 | 4 | mixed_text | char | 252.39 | 259.30 | 0.396 | 17.37 | 5 |
| 100,000 | 4 | mixed_text | scan_baseline | 4.030 | 4.063 | 24.811 | 1,087.83 | 5 |
| 100,000 | 4 | mixed_text | word | 395.65 | 399.57 | 0.253 | 11.08 | 5 |
| 1,000,000 | 1 | mixed_text | batch256 | 4,027.84 | 4,072.85 | 0.248 | 10.89 | 5 |
| 1,000,000 | 1 | mixed_text | char | 2,531.45 | 2,627.77 | 0.395 | 17.32 | 5 |
| 1,000,000 | 1 | mixed_text | scan_baseline | 40.331 | 61.009 | 24.795 | 1,087.25 | 5 |
| 1,000,000 | 1 | mixed_text | word | 3,953.41 | 4,043.88 | 0.253 | 11.09 | 5 |
| 1,000,000 | 4 | mixed_text | batch256 | 3,685.64 | 3,734.85 | 0.271 | 11.90 | 5 |
| 1,000,000 | 4 | mixed_text | char | 763.02 | 778.18 | 1.311 | 57.47 | 5 |
| 1,000,000 | 4 | mixed_text | scan_baseline | 9.545 | 9.666 | 104.762 | 4,593.81 | 5 |
| 1,000,000 | 4 | mixed_text | word | 1,033.84 | 1,110.31 | 0.967 | 42.41 | 5 |


## Query parser

Parser timings are separate from text conversion and search.

| Rows | Threads | Workload | Method | Median (ms) | p95 (ms) | M rows/s | Input MB/s | Samples |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 1 | mixed_queries | mode_patterns | 0.201 | 0.270 | 0.497 | — | 5 |
| 100 | 1 | mixed_queries | phrase_regex | 0.208 | 0.286 | 0.480 | — | 5 |
| 100 | 4 | mixed_queries | mode_patterns | 0.341 | 0.377 | 0.294 | — | 5 |
| 100 | 4 | mixed_queries | phrase_regex | 0.301 | 0.402 | 0.332 | — | 5 |
| 300 | 1 | mixed_queries | mode_patterns | 0.324 | 0.340 | 0.927 | — | 5 |
| 300 | 1 | mixed_queries | phrase_regex | 0.340 | 1.056 | 0.884 | — | 5 |
| 300 | 4 | mixed_queries | mode_patterns | 0.508 | 0.552 | 0.591 | — | 5 |
| 300 | 4 | mixed_queries | phrase_regex | 0.454 | 0.570 | 0.661 | — | 5 |
| 1,000 | 1 | mixed_queries | mode_patterns | 0.742 | 0.755 | 1.348 | — | 5 |
| 1,000 | 1 | mixed_queries | phrase_regex | 0.840 | 0.914 | 1.190 | — | 5 |
| 1,000 | 4 | mixed_queries | mode_patterns | 0.802 | 0.902 | 1.248 | — | 5 |
| 1,000 | 4 | mixed_queries | phrase_regex | 0.986 | 1.081 | 1.014 | — | 5 |
| 100,000 | 1 | mixed_queries | mode_patterns | 40.060 | 40.784 | 2.496 | — | 5 |
| 100,000 | 1 | mixed_queries | phrase_regex | 64.441 | 65.177 | 1.552 | — | 5 |
| 100,000 | 4 | mixed_queries | mode_patterns | 39.886 | 40.422 | 2.507 | — | 5 |
| 100,000 | 4 | mixed_queries | phrase_regex | 65.021 | 65.616 | 1.538 | — | 5 |
| 1,000,000 | 1 | mixed_queries | mode_patterns | 396.29 | 421.74 | 2.523 | — | 5 |
| 1,000,000 | 1 | mixed_queries | phrase_regex | 648.60 | 764.74 | 1.542 | — | 5 |
| 1,000,000 | 4 | mixed_queries | mode_patterns | 125.27 | 162.47 | 7.983 | — | 5 |
| 1,000,000 | 4 | mixed_queries | phrase_regex | 178.60 | 181.99 | 5.599 | — | 5 |


## Search membership / count

These methods validate the same final membership. The chart uses only query names present in every method at each scale/thread setting; the table includes all recorded queries. Regex can be unavailable for positive slop.

| Rows | Threads | Query name | Method | Median (ms) | p95 (ms) | Min (ms) | Max (ms) | Samples | Checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 1 | auto_whh | FTS candidate search | 15.081 | 20.189 | 14.679 | 21.427 | 5 | — |
| 100 | 1 | auto_whh | Matcher scan | 0.464 | 0.546 | 0.317 | 0.557 | 5 | — |
| 100 | 1 | auto_whh | Regex scan | 0.298 | 0.683 | 0.255 | 0.703 | 5 | — |
| 100 | 1 | autocomplete_wu | FTS candidate search | 13.492 | 15.552 | 12.520 | 15.879 | 5 | — |
| 100 | 1 | autocomplete_wu | Matcher scan | 0.542 | 0.726 | 0.268 | 0.767 | 5 | — |
| 100 | 1 | autocomplete_wu | Regex scan | 0.366 | 0.667 | 0.287 | 0.703 | 5 | — |
| 100 | 1 | broad_initial | FTS candidate search | 10.399 | 14.083 | 10.201 | 14.979 | 5 | — |
| 100 | 1 | broad_initial | Matcher scan | 0.492 | 0.530 | 0.254 | 0.533 | 5 | — |
| 100 | 1 | broad_initial | Regex scan | 0.318 | 0.546 | 0.246 | 0.556 | 5 | — |
| 100 | 1 | compat_whh | FTS candidate search | 16.358 | 17.870 | 14.931 | 18.195 | 5 | — |
| 100 | 1 | compat_whh | Matcher scan | 0.541 | 0.711 | 0.268 | 0.734 | 5 | — |
| 100 | 1 | compat_whh | Regex scan | 0.455 | 0.553 | 0.305 | 0.564 | 5 | — |
| 100 | 1 | full_bank | FTS candidate search | 14.115 | 15.464 | 11.838 | 15.614 | 5 | — |
| 100 | 1 | full_bank | Matcher scan | 0.509 | 0.597 | 0.276 | 0.610 | 5 | — |
| 100 | 1 | full_bank | Regex scan | 0.443 | 0.955 | 0.296 | 1.055 | 5 | — |
| 100 | 1 | initials_bank | FTS candidate search | 26.031 | 35.357 | 24.996 | 35.923 | 5 | — |
| 100 | 1 | initials_bank | Matcher scan | 0.584 | 0.661 | 0.286 | 0.680 | 5 | — |
| 100 | 1 | initials_bank | Regex scan | 0.359 | 0.675 | 0.296 | 0.710 | 5 | — |
| 100 | 1 | invalid | FTS candidate search | 7.188 | 9.867 | 6.998 | 10.535 | 5 | — |
| 100 | 1 | invalid | Matcher scan | 0.439 | 0.549 | 0.201 | 0.575 | 5 | — |
| 100 | 1 | invalid | Regex scan | 0.251 | 0.566 | 0.239 | 0.599 | 5 | — |
| 100 | 1 | music | FTS candidate search | 9.919 | 11.002 | 9.495 | 11.132 | 5 | — |
| 100 | 1 | music | Matcher scan | 0.492 | 0.524 | 0.239 | 0.525 | 5 | — |
| 100 | 1 | music | Regex scan | 0.276 | 0.514 | 0.267 | 0.530 | 5 | — |
| 100 | 1 | rare_phrase | FTS candidate search | 8.862 | 9.501 | 8.305 | 9.593 | 5 | — |
| 100 | 1 | rare_phrase | Matcher scan | 0.385 | 0.450 | 0.325 | 0.456 | 5 | — |
| 100 | 1 | rare_phrase | Regex scan | 0.258 | 0.580 | 0.231 | 0.587 | 5 | — |
| 100 | 1 | repeated | FTS candidate search | 8.834 | 11.113 | 8.373 | 11.673 | 5 | — |
| 100 | 1 | repeated | Matcher scan | 0.439 | 0.526 | 0.269 | 0.529 | 5 | — |
| 100 | 1 | repeated | Regex scan | 0.259 | 0.665 | 0.242 | 0.705 | 5 | — |
| 100 | 1 | slop2_bank | FTS candidate search | 13.008 | 15.231 | 11.702 | 15.259 | 5 | — |
| 100 | 1 | slop2_bank | Matcher scan | 0.524 | 0.607 | 0.451 | 0.609 | 5 | — |
| 100 | 1 | xi_boundary | FTS candidate search | 10.188 | 12.822 | 9.685 | 13.198 | 5 | — |
| 100 | 1 | xi_boundary | Matcher scan | 0.465 | 0.576 | 0.251 | 0.579 | 5 | — |
| 100 | 1 | xi_boundary | Regex scan | 0.487 | 0.516 | 0.246 | 0.522 | 5 | — |
| 100 | 1 | xian | FTS candidate search | 9.137 | 12.179 | 8.735 | 12.605 | 5 | — |
| 100 | 1 | xian | Matcher scan | 0.473 | 0.541 | 0.231 | 0.545 | 5 | — |
| 100 | 1 | xian | Regex scan | 0.288 | 0.575 | 0.250 | 0.604 | 5 | — |
| 100 | 4 | auto_whh | FTS candidate search | 14.037 | 14.146 | 12.656 | 14.173 | 5 | — |
| 100 | 4 | auto_whh | Matcher scan | 0.560 | 0.624 | 0.457 | 0.631 | 5 | — |
| 100 | 4 | auto_whh | Regex scan | 0.514 | 0.627 | 0.396 | 0.629 | 5 | — |
| 100 | 4 | autocomplete_wu | FTS candidate search | 12.171 | 12.507 | 12.098 | 12.543 | 5 | — |
| 100 | 4 | autocomplete_wu | Matcher scan | 0.544 | 0.573 | 0.342 | 0.573 | 5 | — |
| 100 | 4 | autocomplete_wu | Regex scan | 0.367 | 0.622 | 0.331 | 0.643 | 5 | — |
| 100 | 4 | broad_initial | FTS candidate search | 11.349 | 12.327 | 10.146 | 12.525 | 5 | — |
| 100 | 4 | broad_initial | Matcher scan | 0.585 | 0.623 | 0.306 | 0.630 | 5 | — |
| 100 | 4 | broad_initial | Regex scan | 0.442 | 0.584 | 0.408 | 0.593 | 5 | — |
| 100 | 4 | compat_whh | FTS candidate search | 13.553 | 13.794 | 12.711 | 13.851 | 5 | — |
| 100 | 4 | compat_whh | Matcher scan | 0.537 | 0.559 | 0.434 | 0.564 | 5 | — |
| 100 | 4 | compat_whh | Regex scan | 0.449 | 0.592 | 0.333 | 0.595 | 5 | — |
| 100 | 4 | full_bank | FTS candidate search | 11.331 | 12.478 | 10.776 | 12.624 | 5 | — |
| 100 | 4 | full_bank | Matcher scan | 0.565 | 0.595 | 0.422 | 0.600 | 5 | — |
| 100 | 4 | full_bank | Regex scan | 0.396 | 0.697 | 0.378 | 0.720 | 5 | — |
| 100 | 4 | initials_bank | FTS candidate search | 20.620 | 25.587 | 20.081 | 26.687 | 5 | — |
| 100 | 4 | initials_bank | Matcher scan | 0.544 | 0.638 | 0.481 | 0.648 | 5 | — |
| 100 | 4 | initials_bank | Regex scan | 0.616 | 0.956 | 0.454 | 1.027 | 5 | — |
| 100 | 4 | invalid | FTS candidate search | 7.650 | 8.059 | 7.012 | 8.064 | 5 | — |
| 100 | 4 | invalid | Matcher scan | 0.467 | 0.551 | 0.412 | 0.564 | 5 | — |
| 100 | 4 | invalid | Regex scan | 0.432 | 0.497 | 0.260 | 0.502 | 5 | — |
| 100 | 4 | music | FTS candidate search | 10.543 | 15.058 | 9.819 | 16.166 | 5 | — |
| 100 | 4 | music | Matcher scan | 0.561 | 0.587 | 0.357 | 0.588 | 5 | — |
| 100 | 4 | music | Regex scan | 0.443 | 0.629 | 0.297 | 0.630 | 5 | — |
| 100 | 4 | rare_phrase | FTS candidate search | 8.001 | 8.580 | 7.740 | 8.698 | 5 | — |
| 100 | 4 | rare_phrase | Matcher scan | 0.476 | 0.630 | 0.392 | 0.643 | 5 | — |
| 100 | 4 | rare_phrase | Regex scan | 0.529 | 0.561 | 0.308 | 0.568 | 5 | — |
| 100 | 4 | repeated | FTS candidate search | 9.695 | 10.128 | 8.664 | 10.229 | 5 | — |
| 100 | 4 | repeated | Matcher scan | 0.511 | 0.669 | 0.480 | 0.686 | 5 | — |
| 100 | 4 | repeated | Regex scan | 0.563 | 0.797 | 0.387 | 0.835 | 5 | — |
| 100 | 4 | slop2_bank | FTS candidate search | 12.017 | 16.412 | 11.372 | 17.356 | 5 | — |
| 100 | 4 | slop2_bank | Matcher scan | 0.632 | 0.720 | 0.506 | 0.737 | 5 | — |
| 100 | 4 | xi_boundary | FTS candidate search | 9.889 | 10.253 | 9.757 | 10.272 | 5 | — |
| 100 | 4 | xi_boundary | Matcher scan | 0.525 | 0.612 | 0.400 | 0.625 | 5 | — |
| 100 | 4 | xi_boundary | Regex scan | 0.383 | 0.601 | 0.305 | 0.633 | 5 | — |
| 100 | 4 | xian | FTS candidate search | 9.866 | 10.388 | 9.284 | 10.458 | 5 | — |
| 100 | 4 | xian | Matcher scan | 0.553 | 0.610 | 0.315 | 0.613 | 5 | — |
| 100 | 4 | xian | Regex scan | 0.541 | 0.601 | 0.388 | 0.611 | 5 | — |
| 300 | 1 | auto_whh | FTS candidate search | 60.680 | 63.127 | 59.499 | 63.278 | 5 | — |
| 300 | 1 | auto_whh | Matcher scan | 0.718 | 1.032 | 0.454 | 1.097 | 5 | — |
| 300 | 1 | auto_whh | Regex scan | 0.479 | 0.573 | 0.303 | 0.574 | 5 | — |
| 300 | 1 | autocomplete_wu | FTS candidate search | 50.094 | 51.013 | 46.987 | 51.095 | 5 | — |
| 300 | 1 | autocomplete_wu | Matcher scan | 0.671 | 0.694 | 0.379 | 0.695 | 5 | — |
| 300 | 1 | autocomplete_wu | Regex scan | 0.334 | 0.543 | 0.302 | 0.550 | 5 | — |
| 300 | 1 | broad_initial | FTS candidate search | 24.563 | 28.450 | 23.824 | 29.236 | 5 | — |
| 300 | 1 | broad_initial | Matcher scan | 0.635 | 0.833 | 0.387 | 0.871 | 5 | — |
| 300 | 1 | broad_initial | Regex scan | 0.371 | 0.665 | 0.286 | 0.691 | 5 | — |
| 300 | 1 | compat_whh | FTS candidate search | 60.902 | 70.215 | 60.013 | 71.748 | 5 | — |
| 300 | 1 | compat_whh | Matcher scan | 0.683 | 0.730 | 0.409 | 0.738 | 5 | — |
| 300 | 1 | compat_whh | Regex scan | 0.485 | 0.592 | 0.345 | 0.595 | 5 | — |
| 300 | 1 | full_bank | FTS candidate search | 29.556 | 30.126 | 28.179 | 30.236 | 5 | — |
| 300 | 1 | full_bank | Matcher scan | 0.637 | 0.775 | 0.470 | 0.798 | 5 | — |
| 300 | 1 | full_bank | Regex scan | 0.454 | 0.637 | 0.275 | 0.650 | 5 | — |
| 300 | 1 | initials_bank | FTS candidate search | 143.94 | 148.51 | 141.27 | 149.50 | 5 | — |
| 300 | 1 | initials_bank | Matcher scan | 0.765 | 0.889 | 0.477 | 0.912 | 5 | — |
| 300 | 1 | initials_bank | Regex scan | 0.381 | 0.608 | 0.351 | 0.614 | 5 | — |
| 300 | 1 | invalid | FTS candidate search | 7.256 | 7.475 | 6.819 | 7.503 | 5 | — |
| 300 | 1 | invalid | Matcher scan | 0.485 | 0.548 | 0.205 | 0.560 | 5 | — |
| 300 | 1 | invalid | Regex scan | 0.289 | 0.498 | 0.246 | 0.542 | 5 | — |
| 300 | 1 | music | FTS candidate search | 18.537 | 18.851 | 17.482 | 18.927 | 5 | — |
| 300 | 1 | music | Matcher scan | 0.576 | 0.660 | 0.396 | 0.668 | 5 | — |
| 300 | 1 | music | Regex scan | 0.305 | 0.585 | 0.251 | 0.615 | 5 | — |
| 300 | 1 | rare_phrase | FTS candidate search | 8.908 | 9.907 | 8.293 | 10.037 | 5 | — |
| 300 | 1 | rare_phrase | Matcher scan | 0.590 | 0.768 | 0.450 | 0.811 | 5 | — |
| 300 | 1 | rare_phrase | Regex scan | 0.479 | 0.884 | 0.269 | 0.973 | 5 | — |
| 300 | 1 | repeated | FTS candidate search | 10.441 | 11.145 | 9.991 | 11.272 | 5 | — |
| 300 | 1 | repeated | Matcher scan | 0.587 | 0.714 | 0.386 | 0.720 | 5 | — |
| 300 | 1 | repeated | Regex scan | 0.327 | 0.550 | 0.267 | 0.572 | 5 | — |
| 300 | 1 | slop2_bank | FTS candidate search | 29.333 | 29.514 | 28.252 | 29.533 | 5 | — |
| 300 | 1 | slop2_bank | Matcher scan | 0.695 | 0.717 | 0.622 | 0.720 | 5 | — |
| 300 | 1 | xi_boundary | FTS candidate search | 16.857 | 17.160 | 16.557 | 17.215 | 5 | — |
| 300 | 1 | xi_boundary | Matcher scan | 0.643 | 0.688 | 0.397 | 0.689 | 5 | — |
| 300 | 1 | xi_boundary | Regex scan | 0.307 | 0.630 | 0.303 | 0.667 | 5 | — |
| 300 | 1 | xian | FTS candidate search | 13.719 | 14.140 | 12.447 | 14.159 | 5 | — |
| 300 | 1 | xian | Matcher scan | 0.610 | 0.705 | 0.336 | 0.719 | 5 | — |
| 300 | 1 | xian | Regex scan | 0.458 | 0.511 | 0.282 | 0.513 | 5 | — |
| 300 | 4 | auto_whh | FTS candidate search | 47.004 | 50.357 | 46.327 | 50.694 | 5 | — |
| 300 | 4 | auto_whh | Matcher scan | 0.759 | 0.770 | 0.543 | 0.772 | 5 | — |
| 300 | 4 | auto_whh | Regex scan | 0.491 | 0.669 | 0.438 | 0.683 | 5 | — |
| 300 | 4 | autocomplete_wu | FTS candidate search | 38.138 | 38.675 | 37.668 | 38.735 | 5 | — |
| 300 | 4 | autocomplete_wu | Matcher scan | 0.735 | 0.829 | 0.525 | 0.848 | 5 | — |
| 300 | 4 | autocomplete_wu | Regex scan | 0.531 | 0.616 | 0.406 | 0.633 | 5 | — |
| 300 | 4 | broad_initial | FTS candidate search | 22.219 | 25.355 | 21.564 | 26.110 | 5 | — |
| 300 | 4 | broad_initial | Matcher scan | 0.674 | 0.741 | 0.418 | 0.756 | 5 | — |
| 300 | 4 | broad_initial | Regex scan | 0.519 | 0.674 | 0.371 | 0.691 | 5 | — |
| 300 | 4 | compat_whh | FTS candidate search | 47.230 | 48.633 | 46.047 | 48.725 | 5 | — |
| 300 | 4 | compat_whh | Matcher scan | 0.721 | 0.770 | 0.568 | 0.778 | 5 | — |
| 300 | 4 | compat_whh | Regex scan | 0.481 | 0.669 | 0.411 | 0.671 | 5 | — |
| 300 | 4 | full_bank | FTS candidate search | 25.205 | 26.571 | 24.456 | 26.812 | 5 | — |
| 300 | 4 | full_bank | Matcher scan | 0.734 | 0.761 | 0.676 | 0.762 | 5 | — |
| 300 | 4 | full_bank | Regex scan | 0.452 | 0.672 | 0.371 | 0.685 | 5 | — |
| 300 | 4 | initials_bank | FTS candidate search | 101.79 | 106.59 | 96.203 | 107.77 | 5 | — |
| 300 | 4 | initials_bank | Matcher scan | 0.782 | 1.187 | 0.499 | 1.252 | 5 | — |
| 300 | 4 | initials_bank | Regex scan | 0.582 | 0.653 | 0.521 | 0.659 | 5 | — |
| 300 | 4 | invalid | FTS candidate search | 7.757 | 8.314 | 7.347 | 8.404 | 5 | — |
| 300 | 4 | invalid | Matcher scan | 0.550 | 0.589 | 0.310 | 0.599 | 5 | — |
| 300 | 4 | invalid | Regex scan | 0.389 | 0.637 | 0.314 | 0.668 | 5 | — |
| 300 | 4 | music | FTS candidate search | 16.308 | 17.701 | 15.855 | 17.878 | 5 | — |
| 300 | 4 | music | Matcher scan | 0.744 | 0.764 | 0.604 | 0.765 | 5 | — |
| 300 | 4 | music | Regex scan | 0.534 | 0.684 | 0.400 | 0.699 | 5 | — |
| 300 | 4 | rare_phrase | FTS candidate search | 8.433 | 9.544 | 8.301 | 9.720 | 5 | — |
| 300 | 4 | rare_phrase | Matcher scan | 0.746 | 0.835 | 0.687 | 0.842 | 5 | — |
| 300 | 4 | rare_phrase | Regex scan | 0.592 | 0.688 | 0.466 | 0.692 | 5 | — |
| 300 | 4 | repeated | FTS candidate search | 10.204 | 10.291 | 9.924 | 10.293 | 5 | — |
| 300 | 4 | repeated | Matcher scan | 0.667 | 0.764 | 0.499 | 0.771 | 5 | — |
| 300 | 4 | repeated | Regex scan | 0.446 | 0.538 | 0.335 | 0.542 | 5 | — |
| 300 | 4 | slop2_bank | FTS candidate search | 25.950 | 26.951 | 24.777 | 27.167 | 5 | — |
| 300 | 4 | slop2_bank | Matcher scan | 0.737 | 0.750 | 0.699 | 0.752 | 5 | — |
| 300 | 4 | xi_boundary | FTS candidate search | 15.551 | 15.669 | 14.950 | 15.675 | 5 | — |
| 300 | 4 | xi_boundary | Matcher scan | 0.697 | 0.732 | 0.454 | 0.735 | 5 | — |
| 300 | 4 | xi_boundary | Regex scan | 0.457 | 0.594 | 0.378 | 0.616 | 5 | — |
| 300 | 4 | xian | FTS candidate search | 12.213 | 12.345 | 11.391 | 12.376 | 5 | — |
| 300 | 4 | xian | Matcher scan | 0.618 | 0.800 | 0.443 | 0.822 | 5 | — |
| 300 | 4 | xian | Regex scan | 0.471 | 0.602 | 0.336 | 0.615 | 5 | — |
| 1,000 | 1 | auto_whh | FTS candidate search | 659.01 | 895.98 | 641.87 | 898.13 | 5 | — |
| 1,000 | 1 | auto_whh | Matcher scan | 1.374 | 1.453 | 1.058 | 1.457 | 5 | — |
| 1,000 | 1 | auto_whh | Regex scan | 0.618 | 1.143 | 0.476 | 1.259 | 5 | — |
| 1,000 | 1 | autocomplete_wu | FTS candidate search | 538.45 | 712.62 | 508.96 | 750.87 | 5 | — |
| 1,000 | 1 | autocomplete_wu | Matcher scan | 1.310 | 1.529 | 0.928 | 1.577 | 5 | — |
| 1,000 | 1 | autocomplete_wu | Regex scan | 0.672 | 0.709 | 0.387 | 0.716 | 5 | — |
| 1,000 | 1 | broad_initial | FTS candidate search | 238.30 | 262.02 | 222.04 | 265.15 | 5 | — |
| 1,000 | 1 | broad_initial | Matcher scan | 1.039 | 1.712 | 0.778 | 1.861 | 5 | — |
| 1,000 | 1 | broad_initial | Regex scan | 0.638 | 0.707 | 0.512 | 0.724 | 5 | — |
| 1,000 | 1 | compat_whh | FTS candidate search | 694.09 | 842.48 | 670.67 | 849.44 | 5 | — |
| 1,000 | 1 | compat_whh | Matcher scan | 1.467 | 2.190 | 0.889 | 2.294 | 5 | — |
| 1,000 | 1 | compat_whh | Regex scan | 0.709 | 0.843 | 0.409 | 0.869 | 5 | — |
| 1,000 | 1 | full_bank | FTS candidate search | 315.30 | 357.48 | 269.16 | 357.96 | 5 | — |
| 1,000 | 1 | full_bank | Matcher scan | 1.221 | 1.458 | 1.175 | 1.502 | 5 | — |
| 1,000 | 1 | full_bank | Regex scan | 0.597 | 0.901 | 0.393 | 0.942 | 5 | — |
| 1,000 | 1 | initials_bank | FTS candidate search | 2,113.89 | 2,321.50 | 1,922.12 | 2,321.94 | 5 | — |
| 1,000 | 1 | initials_bank | Matcher scan | 1.314 | 1.479 | 1.144 | 1.501 | 5 | — |
| 1,000 | 1 | initials_bank | Regex scan | 0.637 | 1.027 | 0.410 | 1.043 | 5 | — |
| 1,000 | 1 | invalid | FTS candidate search | 7.486 | 7.861 | 6.688 | 7.925 | 5 | — |
| 1,000 | 1 | invalid | Matcher scan | 0.608 | 0.622 | 0.305 | 0.623 | 5 | — |
| 1,000 | 1 | invalid | Regex scan | 0.345 | 0.501 | 0.323 | 0.514 | 5 | — |
| 1,000 | 1 | music | FTS candidate search | 133.59 | 260.93 | 131.98 | 291.82 | 5 | — |
| 1,000 | 1 | music | Matcher scan | 1.179 | 1.748 | 0.962 | 1.881 | 5 | — |
| 1,000 | 1 | music | Regex scan | 0.547 | 0.689 | 0.368 | 0.701 | 5 | — |
| 1,000 | 1 | rare_phrase | FTS candidate search | 8.900 | 9.566 | 8.699 | 9.585 | 5 | — |
| 1,000 | 1 | rare_phrase | Matcher scan | 1.178 | 1.233 | 1.027 | 1.236 | 5 | — |
| 1,000 | 1 | rare_phrase | Regex scan | 0.418 | 0.537 | 0.320 | 0.537 | 5 | — |
| 1,000 | 1 | repeated | FTS candidate search | 25.322 | 34.923 | 24.437 | 36.092 | 5 | — |
| 1,000 | 1 | repeated | Matcher scan | 1.132 | 1.231 | 0.898 | 1.249 | 5 | — |
| 1,000 | 1 | repeated | Regex scan | 0.447 | 0.594 | 0.349 | 0.596 | 5 | — |
| 1,000 | 1 | slop2_bank | FTS candidate search | 276.55 | 408.07 | 263.42 | 436.24 | 5 | — |
| 1,000 | 1 | slop2_bank | Matcher scan | 1.268 | 1.303 | 1.225 | 1.310 | 5 | — |
| 1,000 | 1 | xi_boundary | FTS candidate search | 115.95 | 234.75 | 108.87 | 263.88 | 5 | — |
| 1,000 | 1 | xi_boundary | Matcher scan | 1.223 | 2.040 | 0.888 | 2.232 | 5 | — |
| 1,000 | 1 | xi_boundary | Regex scan | 0.609 | 0.733 | 0.396 | 0.756 | 5 | — |
| 1,000 | 1 | xian | FTS candidate search | 53.836 | 126.25 | 52.632 | 143.28 | 5 | — |
| 1,000 | 1 | xian | Matcher scan | 1.010 | 2.464 | 0.809 | 2.816 | 5 | — |
| 1,000 | 1 | xian | Regex scan | 0.684 | 1.014 | 0.352 | 1.094 | 5 | — |
| 1,000 | 4 | auto_whh | FTS candidate search | 419.66 | 422.58 | 401.54 | 423.21 | 5 | — |
| 1,000 | 4 | auto_whh | Matcher scan | 1.336 | 1.419 | 1.224 | 1.432 | 5 | — |
| 1,000 | 4 | auto_whh | Regex scan | 0.566 | 0.804 | 0.563 | 0.822 | 5 | — |
| 1,000 | 4 | autocomplete_wu | FTS candidate search | 320.02 | 349.52 | 315.39 | 355.13 | 5 | — |
| 1,000 | 4 | autocomplete_wu | Matcher scan | 1.233 | 1.345 | 1.107 | 1.355 | 5 | — |
| 1,000 | 4 | autocomplete_wu | Regex scan | 0.553 | 0.752 | 0.518 | 0.760 | 5 | — |
| 1,000 | 4 | broad_initial | FTS candidate search | 167.92 | 178.47 | 164.51 | 178.92 | 5 | — |
| 1,000 | 4 | broad_initial | Matcher scan | 1.057 | 1.189 | 0.965 | 1.220 | 5 | — |
| 1,000 | 4 | broad_initial | Regex scan | 0.593 | 0.740 | 0.423 | 0.752 | 5 | — |
| 1,000 | 4 | compat_whh | FTS candidate search | 439.86 | 507.46 | 404.30 | 522.83 | 5 | — |
| 1,000 | 4 | compat_whh | Matcher scan | 1.344 | 1.555 | 1.010 | 1.607 | 5 | — |
| 1,000 | 4 | compat_whh | Regex scan | 0.646 | 0.733 | 0.526 | 0.734 | 5 | — |
| 1,000 | 4 | full_bank | FTS candidate search | 195.12 | 198.43 | 191.76 | 199.10 | 5 | — |
| 1,000 | 4 | full_bank | Matcher scan | 1.234 | 1.285 | 1.087 | 1.288 | 5 | — |
| 1,000 | 4 | full_bank | Regex scan | 0.520 | 0.697 | 0.434 | 0.703 | 5 | — |
| 1,000 | 4 | initials_bank | FTS candidate search | 1,111.62 | 1,185.29 | 1,051.01 | 1,196.67 | 5 | — |
| 1,000 | 4 | initials_bank | Matcher scan | 1.420 | 1.572 | 1.179 | 1.610 | 5 | — |
| 1,000 | 4 | initials_bank | Regex scan | 0.617 | 0.843 | 0.472 | 0.851 | 5 | — |
| 1,000 | 4 | invalid | FTS candidate search | 7.636 | 9.183 | 7.146 | 9.551 | 5 | — |
| 1,000 | 4 | invalid | Matcher scan | 0.691 | 0.707 | 0.458 | 0.709 | 5 | — |
| 1,000 | 4 | invalid | Regex scan | 0.478 | 0.566 | 0.344 | 0.584 | 5 | — |
| 1,000 | 4 | music | FTS candidate search | 103.05 | 113.41 | 96.765 | 115.61 | 5 | — |
| 1,000 | 4 | music | Matcher scan | 1.196 | 1.373 | 1.140 | 1.405 | 5 | — |
| 1,000 | 4 | music | Regex scan | 0.632 | 0.715 | 0.481 | 0.724 | 5 | — |
| 1,000 | 4 | rare_phrase | FTS candidate search | 8.639 | 8.807 | 8.304 | 8.837 | 5 | — |
| 1,000 | 4 | rare_phrase | Matcher scan | 1.301 | 1.687 | 1.153 | 1.782 | 5 | — |
| 1,000 | 4 | rare_phrase | Regex scan | 0.560 | 0.603 | 0.404 | 0.604 | 5 | — |
| 1,000 | 4 | repeated | FTS candidate search | 20.477 | 21.464 | 19.961 | 21.683 | 5 | — |
| 1,000 | 4 | repeated | Matcher scan | 1.192 | 1.305 | 1.072 | 1.316 | 5 | — |
| 1,000 | 4 | repeated | Regex scan | 0.625 | 0.689 | 0.445 | 0.695 | 5 | — |
| 1,000 | 4 | slop2_bank | FTS candidate search | 194.75 | 211.79 | 191.13 | 214.53 | 5 | — |
| 1,000 | 4 | slop2_bank | Matcher scan | 1.339 | 1.395 | 1.332 | 1.398 | 5 | — |
| 1,000 | 4 | xi_boundary | FTS candidate search | 87.927 | 98.337 | 85.674 | 100.53 | 5 | — |
| 1,000 | 4 | xi_boundary | Matcher scan | 1.199 | 1.336 | 0.984 | 1.366 | 5 | — |
| 1,000 | 4 | xi_boundary | Regex scan | 0.619 | 0.754 | 0.541 | 0.756 | 5 | — |
| 1,000 | 4 | xian | FTS candidate search | 39.076 | 46.898 | 38.136 | 48.323 | 5 | — |
| 1,000 | 4 | xian | Matcher scan | 1.092 | 1.166 | 0.808 | 1.179 | 5 | — |
| 1,000 | 4 | xian | Regex scan | 0.592 | 0.688 | 0.513 | 0.694 | 5 | — |
| 100,000 | 1 | auto_whh | Matcher scan | 89.261 | 92.980 | 87.824 | 93.609 | 5 | — |
| 100,000 | 1 | auto_whh | Regex scan | 12.661 | 12.845 | 12.480 | 12.869 | 5 | — |
| 100,000 | 1 | autocomplete_wu | Matcher scan | 74.555 | 76.089 | 74.290 | 76.395 | 5 | — |
| 100,000 | 1 | autocomplete_wu | Regex scan | 12.718 | 13.117 | 12.484 | 13.162 | 5 | — |
| 100,000 | 1 | broad_initial | Matcher scan | 60.328 | 60.856 | 59.406 | 60.862 | 5 | — |
| 100,000 | 1 | broad_initial | Regex scan | 11.836 | 11.875 | 11.650 | 11.879 | 5 | — |
| 100,000 | 1 | compat_whh | Matcher scan | 73.718 | 74.460 | 73.572 | 74.545 | 5 | — |
| 100,000 | 1 | compat_whh | Regex scan | 12.848 | 12.924 | 12.411 | 12.942 | 5 | — |
| 100,000 | 1 | full_bank | Matcher scan | 84.750 | 85.005 | 82.795 | 85.024 | 5 | — |
| 100,000 | 1 | full_bank | Regex scan | 12.973 | 13.430 | 12.499 | 13.517 | 5 | — |
| 100,000 | 1 | initials_bank | Matcher scan | 92.595 | 93.346 | 89.254 | 93.432 | 5 | — |
| 100,000 | 1 | initials_bank | Regex scan | 12.807 | 13.117 | 12.701 | 13.149 | 5 | — |
| 100,000 | 1 | invalid | Matcher scan | 17.986 | 18.578 | 17.875 | 18.677 | 5 | — |
| 100,000 | 1 | invalid | Regex scan | 9.541 | 9.760 | 9.250 | 9.779 | 5 | — |
| 100,000 | 1 | music | Matcher scan | 75.742 | 76.888 | 73.950 | 77.143 | 5 | — |
| 100,000 | 1 | music | Regex scan | 12.950 | 13.173 | 12.838 | 13.211 | 5 | — |
| 100,000 | 1 | rare_phrase | Matcher scan | 89.216 | 91.314 | 88.713 | 91.786 | 5 | — |
| 100,000 | 1 | rare_phrase | Regex scan | 12.909 | 13.020 | 12.484 | 13.040 | 5 | — |
| 100,000 | 1 | repeated | Matcher scan | 73.886 | 74.538 | 72.713 | 74.587 | 5 | — |
| 100,000 | 1 | repeated | Regex scan | 13.007 | 13.239 | 12.744 | 13.244 | 5 | — |
| 100,000 | 1 | slop2_bank | Matcher scan | 85.323 | 85.477 | 84.195 | 85.499 | 5 | — |
| 100,000 | 1 | xi_boundary | Matcher scan | 72.099 | 72.466 | 70.520 | 72.549 | 5 | — |
| 100,000 | 1 | xi_boundary | Regex scan | 12.861 | 13.111 | 12.556 | 13.124 | 5 | — |
| 100,000 | 1 | xian | Matcher scan | 60.214 | 61.399 | 59.031 | 61.567 | 5 | — |
| 100,000 | 1 | xian | Regex scan | 12.433 | 13.425 | 12.200 | 13.612 | 5 | — |
| 100,000 | 4 | auto_whh | Matcher scan | 89.955 | 90.164 | 88.368 | 90.210 | 5 | — |
| 100,000 | 4 | auto_whh | Regex scan | 12.809 | 13.036 | 12.347 | 13.078 | 5 | — |
| 100,000 | 4 | autocomplete_wu | Matcher scan | 73.948 | 74.614 | 73.164 | 74.703 | 5 | — |
| 100,000 | 4 | autocomplete_wu | Regex scan | 12.877 | 13.144 | 12.465 | 13.190 | 5 | — |
| 100,000 | 4 | broad_initial | Matcher scan | 60.561 | 60.653 | 59.959 | 60.655 | 5 | — |
| 100,000 | 4 | broad_initial | Regex scan | 11.990 | 12.161 | 11.688 | 12.165 | 5 | — |
| 100,000 | 4 | compat_whh | Matcher scan | 74.125 | 75.234 | 73.160 | 75.387 | 5 | — |
| 100,000 | 4 | compat_whh | Regex scan | 12.928 | 13.199 | 12.442 | 13.216 | 5 | — |
| 100,000 | 4 | full_bank | Matcher scan | 84.176 | 85.366 | 83.140 | 85.401 | 5 | — |
| 100,000 | 4 | full_bank | Regex scan | 13.067 | 13.226 | 12.922 | 13.254 | 5 | — |
| 100,000 | 4 | initials_bank | Matcher scan | 92.090 | 92.710 | 90.698 | 92.816 | 5 | — |
| 100,000 | 4 | initials_bank | Regex scan | 12.862 | 13.093 | 12.609 | 13.133 | 5 | — |
| 100,000 | 4 | invalid | Matcher scan | 17.935 | 18.695 | 17.649 | 18.833 | 5 | — |
| 100,000 | 4 | invalid | Regex scan | 9.762 | 10.029 | 9.559 | 10.058 | 5 | — |
| 100,000 | 4 | music | Matcher scan | 75.201 | 76.220 | 74.217 | 76.459 | 5 | — |
| 100,000 | 4 | music | Regex scan | 13.110 | 13.202 | 12.907 | 13.204 | 5 | — |
| 100,000 | 4 | rare_phrase | Matcher scan | 90.058 | 91.708 | 89.117 | 92.017 | 5 | — |
| 100,000 | 4 | rare_phrase | Regex scan | 13.018 | 13.526 | 12.890 | 13.601 | 5 | — |
| 100,000 | 4 | repeated | Matcher scan | 74.834 | 75.381 | 73.724 | 75.475 | 5 | — |
| 100,000 | 4 | repeated | Regex scan | 13.110 | 13.175 | 12.893 | 13.182 | 5 | — |
| 100,000 | 4 | slop2_bank | Matcher scan | 84.396 | 85.619 | 83.459 | 85.743 | 5 | — |
| 100,000 | 4 | xi_boundary | Matcher scan | 72.531 | 73.176 | 71.567 | 73.203 | 5 | — |
| 100,000 | 4 | xi_boundary | Regex scan | 13.165 | 13.393 | 12.650 | 13.444 | 5 | — |
| 100,000 | 4 | xian | Matcher scan | 60.717 | 61.071 | 59.537 | 61.157 | 5 | — |
| 100,000 | 4 | xian | Regex scan | 12.538 | 14.052 | 12.198 | 14.392 | 5 | — |
| 1,000,000 | 1 | auto_whh | Matcher scan | 880.22 | 899.59 | 867.92 | 901.58 | 5 | — |
| 1,000,000 | 1 | auto_whh | Regex scan | 119.53 | 121.15 | 117.82 | 121.33 | 5 | — |
| 1,000,000 | 1 | autocomplete_wu | Matcher scan | 729.92 | 733.21 | 720.35 | 733.70 | 5 | — |
| 1,000,000 | 1 | autocomplete_wu | Regex scan | 117.77 | 119.78 | 117.07 | 120.22 | 5 | — |
| 1,000,000 | 1 | broad_initial | Matcher scan | 595.48 | 606.98 | 586.07 | 607.31 | 5 | — |
| 1,000,000 | 1 | broad_initial | Regex scan | 111.53 | 112.56 | 108.95 | 112.66 | 5 | — |
| 1,000,000 | 1 | compat_whh | Matcher scan | 717.78 | 726.74 | 709.81 | 728.80 | 5 | — |
| 1,000,000 | 1 | compat_whh | Regex scan | 120.09 | 122.00 | 117.37 | 122.16 | 5 | — |
| 1,000,000 | 1 | full_bank | Matcher scan | 828.43 | 881.77 | 815.62 | 890.55 | 5 | — |
| 1,000,000 | 1 | full_bank | Regex scan | 119.69 | 121.25 | 119.34 | 121.36 | 5 | — |
| 1,000,000 | 1 | initials_bank | Matcher scan | 893.20 | 905.32 | 885.01 | 906.26 | 5 | — |
| 1,000,000 | 1 | initials_bank | Regex scan | 120.08 | 121.90 | 117.99 | 122.24 | 5 | — |
| 1,000,000 | 1 | invalid | Matcher scan | 170.17 | 171.06 | 164.48 | 171.14 | 5 | — |
| 1,000,000 | 1 | invalid | Regex scan | 90.904 | 92.098 | 90.581 | 92.224 | 5 | — |
| 1,000,000 | 1 | music | Matcher scan | 743.85 | 797.79 | 733.97 | 808.31 | 5 | — |
| 1,000,000 | 1 | music | Regex scan | 120.21 | 130.23 | 118.62 | 132.22 | 5 | — |
| 1,000,000 | 1 | rare_phrase | Matcher scan | 884.43 | 903.64 | 882.98 | 904.91 | 5 | — |
| 1,000,000 | 1 | rare_phrase | Regex scan | 119.06 | 123.49 | 118.12 | 124.23 | 5 | — |
| 1,000,000 | 1 | repeated | Matcher scan | 749.59 | 843.33 | 735.35 | 847.26 | 5 | — |
| 1,000,000 | 1 | repeated | Regex scan | 121.75 | 125.52 | 118.69 | 125.70 | 5 | — |
| 1,000,000 | 1 | slop2_bank | Matcher scan | 831.28 | 836.59 | 828.68 | 837.37 | 5 | — |
| 1,000,000 | 1 | xi_boundary | Matcher scan | 705.59 | 713.25 | 702.49 | 714.46 | 5 | — |
| 1,000,000 | 1 | xi_boundary | Regex scan | 120.44 | 121.93 | 119.50 | 122.12 | 5 | — |
| 1,000,000 | 1 | xian | Matcher scan | 596.55 | 601.23 | 594.23 | 602.05 | 5 | — |
| 1,000,000 | 1 | xian | Regex scan | 115.92 | 117.00 | 114.79 | 117.15 | 5 | — |
| 1,000,000 | 4 | auto_whh | Matcher scan | 248.53 | 251.56 | 240.60 | 251.59 | 5 | — |
| 1,000,000 | 4 | auto_whh | Regex scan | 32.746 | 32.973 | 32.315 | 32.977 | 5 | — |
| 1,000,000 | 4 | autocomplete_wu | Matcher scan | 204.71 | 213.87 | 200.55 | 216.12 | 5 | — |
| 1,000,000 | 4 | autocomplete_wu | Regex scan | 32.347 | 33.436 | 31.678 | 33.557 | 5 | — |
| 1,000,000 | 4 | broad_initial | Matcher scan | 167.21 | 174.47 | 162.98 | 176.00 | 5 | — |
| 1,000,000 | 4 | broad_initial | Regex scan | 30.246 | 30.884 | 29.524 | 30.956 | 5 | — |
| 1,000,000 | 4 | compat_whh | Matcher scan | 207.03 | 212.23 | 202.48 | 213.41 | 5 | — |
| 1,000,000 | 4 | compat_whh | Regex scan | 32.945 | 35.573 | 31.581 | 36.211 | 5 | — |
| 1,000,000 | 4 | full_bank | Matcher scan | 225.71 | 267.77 | 223.92 | 277.14 | 5 | — |
| 1,000,000 | 4 | full_bank | Regex scan | 32.693 | 33.143 | 31.594 | 33.147 | 5 | — |
| 1,000,000 | 4 | initials_bank | Matcher scan | 247.89 | 255.41 | 245.88 | 256.18 | 5 | — |
| 1,000,000 | 4 | initials_bank | Regex scan | 32.346 | 32.832 | 32.047 | 32.940 | 5 | — |
| 1,000,000 | 4 | invalid | Matcher scan | 47.824 | 49.755 | 47.012 | 50.238 | 5 | — |
| 1,000,000 | 4 | invalid | Regex scan | 24.906 | 26.956 | 24.520 | 27.319 | 5 | — |
| 1,000,000 | 4 | music | Matcher scan | 201.63 | 206.10 | 197.39 | 206.71 | 5 | — |
| 1,000,000 | 4 | music | Regex scan | 32.885 | 34.668 | 31.938 | 34.987 | 5 | — |
| 1,000,000 | 4 | rare_phrase | Matcher scan | 243.82 | 248.67 | 238.25 | 249.68 | 5 | — |
| 1,000,000 | 4 | rare_phrase | Regex scan | 32.914 | 34.526 | 32.303 | 34.639 | 5 | — |
| 1,000,000 | 4 | repeated | Matcher scan | 198.40 | 203.03 | 194.18 | 203.66 | 5 | — |
| 1,000,000 | 4 | repeated | Regex scan | 32.626 | 32.852 | 32.048 | 32.876 | 5 | — |
| 1,000,000 | 4 | slop2_bank | Matcher scan | 226.60 | 231.16 | 222.93 | 231.99 | 5 | — |
| 1,000,000 | 4 | xi_boundary | Matcher scan | 192.15 | 243.40 | 188.33 | 253.74 | 5 | — |
| 1,000,000 | 4 | xi_boundary | Regex scan | 32.369 | 45.078 | 32.052 | 48.238 | 5 | — |
| 1,000,000 | 4 | xian | Matcher scan | 165.17 | 179.02 | 160.91 | 181.06 | 5 | — |
| 1,000,000 | 4 | xian | Regex scan | 31.499 | 32.839 | 30.981 | 33.145 | 5 | — |


## Search top-k

Top-k is reported separately because its result semantics and amount of returned work differ from full membership/count. No relative speed claim is made against count queries.

| Rows | Threads | Query name | Method | Median (ms) | p95 (ms) | Min (ms) | Max (ms) | Samples | Checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 1 | broad_initial | fts_topk | 10.804 | 13.347 | 10.388 | 13.627 | 5 | — |
| 100 | 1 | compat_whh | fts_topk | 16.820 | 17.243 | 15.250 | 17.323 | 5 | — |
| 100 | 1 | full_bank | fts_topk | 11.831 | 13.264 | 11.358 | 13.371 | 5 | — |
| 100 | 4 | broad_initial | fts_topk | 11.117 | 12.108 | 9.872 | 12.232 | 5 | — |
| 100 | 4 | compat_whh | fts_topk | 13.621 | 14.664 | 13.040 | 14.913 | 5 | — |
| 100 | 4 | full_bank | fts_topk | 11.606 | 12.817 | 11.501 | 13.107 | 5 | — |
| 300 | 1 | broad_initial | fts_topk | 24.895 | 25.135 | 23.785 | 25.169 | 5 | — |
| 300 | 1 | compat_whh | fts_topk | 60.672 | 66.443 | 60.175 | 67.389 | 5 | — |
| 300 | 1 | full_bank | fts_topk | 30.009 | 30.973 | 28.949 | 31.112 | 5 | — |
| 300 | 4 | broad_initial | fts_topk | 21.948 | 23.033 | 21.524 | 23.249 | 5 | — |
| 300 | 4 | compat_whh | fts_topk | 47.058 | 50.746 | 45.937 | 51.615 | 5 | — |
| 300 | 4 | full_bank | fts_topk | 25.930 | 27.505 | 24.552 | 27.895 | 5 | — |
| 1,000 | 1 | broad_initial | fts_topk | 229.24 | 262.24 | 222.25 | 270.11 | 5 | — |
| 1,000 | 1 | compat_whh | fts_topk | 672.45 | 854.05 | 655.06 | 897.66 | 5 | — |
| 1,000 | 1 | full_bank | fts_topk | 290.24 | 420.52 | 270.59 | 452.31 | 5 | — |
| 1,000 | 4 | broad_initial | fts_topk | 174.19 | 178.76 | 164.71 | 179.29 | 5 | — |
| 1,000 | 4 | compat_whh | fts_topk | 419.26 | 444.50 | 400.04 | 447.26 | 5 | — |
| 1,000 | 4 | full_bank | fts_topk | 199.03 | 203.34 | 192.03 | 204.25 | 5 | — |


## Candidates, expansion, and correctness

Expected hits are the final matching rows. Candidate counts describe FTS recall before final matching; expansion describes query terms. A PASS records equality with the benchmark reference, not a relevance-quality assessment.

| Rows | Query name | Query | Mode | Slop | Final hits | FTS candidates | Expanded terms | Matcher | FTS | Regex |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | auto_whh | whh | auto | 0 | 4 | 65 | 25 | PASS | PASS | PASS |
| 100 | autocomplete_wu | wu h | autocomplete | 0 | 5 | 54 | 18 | PASS | PASS | PASS |
| 100 | broad_initial | w | initials | 0 | 29 | 29 | 8 | PASS | PASS | PASS |
| 100 | compat_whh | whh | compat | 0 | 4 | 65 | 25 | PASS | PASS | PASS |
| 100 | full_bank | chongqingyinhang | full | 0 | 4 | 28 | 4 | PASS | PASS | PASS |
| 100 | initials_bank | cqyh | initials | 0 | 4 | 92 | 64 | PASS | PASS | PASS |
| 100 | invalid | ni!hao | compat | 0 | 0 | 0 | 0 | PASS | PASS | PASS |
| 100 | music | yin yue | full | 0 | 3 | 22 | 2 | PASS | PASS | PASS |
| 100 | rare_phrase | zhei zhei zhei | full | 0 | 0 | 0 | 0 | PASS | PASS | PASS |
| 100 | repeated | ni ni | full | 0 | 0 | 3 | 1 | PASS | PASS | PASS |
| 100 | slop2_bank | chongqingyinhang | full | 2 | 8 | 28 | 4 | PASS | PASS | n/a |
| 100 | xi_boundary | xi'an | full | 0 | 4 | 16 | 2 | PASS | PASS | PASS |
| 100 | xian | xian | full | 0 | 19 | 19 | 1 | PASS | PASS | PASS |
| 300 | auto_whh | whh | auto | 0 | 10 | 191 | 27 | PASS | PASS | PASS |
| 300 | autocomplete_wu | wu h | autocomplete | 0 | 14 | 163 | 19 | PASS | PASS | PASS |
| 300 | broad_initial | w | initials | 0 | 92 | 92 | 9 | PASS | PASS | PASS |
| 300 | compat_whh | whh | compat | 0 | 10 | 191 | 27 | PASS | PASS | PASS |
| 300 | full_bank | chongqingyinhang | full | 0 | 10 | 88 | 4 | PASS | PASS | PASS |
| 300 | initials_bank | cqyh | initials | 0 | 10 | 280 | 72 | PASS | PASS | PASS |
| 300 | invalid | ni!hao | compat | 0 | 0 | 0 | 0 | PASS | PASS | PASS |
| 300 | music | yin yue | full | 0 | 10 | 64 | 2 | PASS | PASS | PASS |
| 300 | rare_phrase | zhei zhei zhei | full | 0 | 0 | 0 | 0 | PASS | PASS | PASS |
| 300 | repeated | ni ni | full | 0 | 0 | 14 | 1 | PASS | PASS | PASS |
| 300 | slop2_bank | chongqingyinhang | full | 2 | 20 | 88 | 4 | PASS | PASS | n/a |
| 300 | xi_boundary | xi'an | full | 0 | 10 | 47 | 2 | PASS | PASS | PASS |
| 300 | xian | xian | full | 0 | 53 | 53 | 1 | PASS | PASS | PASS |
| 1,000 | auto_whh | whh | auto | 0 | 32 | 631 | 28 | PASS | PASS | PASS |
| 1,000 | autocomplete_wu | wu h | autocomplete | 0 | 40 | 543 | 20 | PASS | PASS | PASS |
| 1,000 | broad_initial | w | initials | 0 | 306 | 306 | 9 | PASS | PASS | PASS |
| 1,000 | compat_whh | whh | compat | 0 | 32 | 631 | 28 | PASS | PASS | PASS |
| 1,000 | full_bank | chongqingyinhang | full | 0 | 32 | 282 | 4 | PASS | PASS | PASS |
| 1,000 | initials_bank | cqyh | initials | 0 | 32 | 927 | 80 | PASS | PASS | PASS |
| 1,000 | invalid | ni!hao | compat | 0 | 0 | 0 | 0 | PASS | PASS | PASS |
| 1,000 | music | yin yue | full | 0 | 32 | 209 | 2 | PASS | PASS | PASS |
| 1,000 | rare_phrase | zhei zhei zhei | full | 0 | 0 | 0 | 0 | PASS | PASS | PASS |
| 1,000 | repeated | ni ni | full | 0 | 0 | 55 | 1 | PASS | PASS | PASS |
| 1,000 | slop2_bank | chongqingyinhang | full | 2 | 64 | 282 | 4 | PASS | PASS | n/a |
| 1,000 | xi_boundary | xi'an | full | 0 | 32 | 154 | 2 | PASS | PASS | PASS |
| 1,000 | xian | xian | full | 0 | 146 | 146 | 1 | PASS | PASS | PASS |
| 100,000 | auto_whh | whh | auto | 0 | 3,230 | — | 28 | PASS | n/a | PASS |
| 100,000 | autocomplete_wu | wu h | autocomplete | 0 | 3,643 | — | 20 | PASS | n/a | PASS |
| 100,000 | broad_initial | w | initials | 0 | 29,079 | — | 9 | PASS | n/a | PASS |
| 100,000 | compat_whh | whh | compat | 0 | 3,230 | — | 28 | PASS | n/a | PASS |
| 100,000 | full_bank | chongqingyinhang | full | 0 | 3,125 | — | 4 | PASS | n/a | PASS |
| 100,000 | initials_bank | cqyh | initials | 0 | 3,157 | — | 81 | PASS | n/a | PASS |
| 100,000 | invalid | ni!hao | compat | 0 | 0 | 0 | 0 | PASS | n/a | PASS |
| 100,000 | music | yin yue | full | 0 | 3,218 | — | 2 | PASS | n/a | PASS |
| 100,000 | rare_phrase | zhei zhei zhei | full | 0 | 0 | 0 | 0 | PASS | n/a | PASS |
| 100,000 | repeated | ni ni | full | 0 | 1 | — | 1 | PASS | n/a | PASS |
| 100,000 | slop2_bank | chongqingyinhang | full | 2 | 6,254 | — | 4 | PASS | n/a | n/a |
| 100,000 | xi_boundary | xi'an | full | 0 | 3,133 | — | 2 | PASS | n/a | PASS |
| 100,000 | xian | xian | full | 0 | 14,681 | — | 1 | PASS | n/a | PASS |
| 1,000,000 | auto_whh | whh | auto | 0 | 32,435 | — | 28 | PASS | n/a | PASS |
| 1,000,000 | autocomplete_wu | wu h | autocomplete | 0 | 36,331 | — | 20 | PASS | n/a | PASS |
| 1,000,000 | broad_initial | w | initials | 0 | 291,325 | — | 9 | PASS | n/a | PASS |
| 1,000,000 | compat_whh | whh | compat | 0 | 32,435 | — | 28 | PASS | n/a | PASS |
| 1,000,000 | full_bank | chongqingyinhang | full | 0 | 31,256 | — | 4 | PASS | n/a | PASS |
| 1,000,000 | initials_bank | cqyh | initials | 0 | 31,576 | — | 81 | PASS | n/a | PASS |
| 1,000,000 | invalid | ni!hao | compat | 0 | 0 | 0 | 0 | PASS | n/a | PASS |
| 1,000,000 | music | yin yue | full | 0 | 32,095 | — | 2 | PASS | n/a | PASS |
| 1,000,000 | rare_phrase | zhei zhei zhei | full | 0 | 0 | 0 | 0 | PASS | n/a | PASS |
| 1,000,000 | repeated | ni ni | full | 0 | 33 | — | 1 | PASS | n/a | PASS |
| 1,000,000 | slop2_bank | chongqingyinhang | full | 2 | 62,540 | — | 4 | PASS | n/a | n/a |
| 1,000,000 | xi_boundary | xi'an | full | 0 | 31,345 | — | 2 | PASS | n/a | PASS |
| 1,000,000 | xian | xian | full | 0 | 147,735 | — | 1 | PASS | n/a | PASS |


## Constant-term FTS control

Vocabulary expansion is performed before the timed SQL and its cost is excluded. This control isolates dynamic-term correlation, validates identical IDs, and does not modify the shipped pinyin_search macro. Timeouts: []

| Rows | Threads | Query | Median (ms) | p95 (ms) | Expansion excluded (ms) | Exact IDs |
| --- | --- | --- | --- | --- | --- | --- |
| 1,000 | 1 | full_bank | 5.383 | 5.514 | 28.853 | PASS |
| 1,000 | 1 | compat_whh | 5.697 | 6.156 | 4.169 | PASS |
| 1,000 | 4 | full_bank | 6.098 | 6.223 | 5.329 | PASS |
| 1,000 | 4 | compat_whh | 6.321 | 7.428 | 3.363 | PASS |
| 100,000 | 1 | full_bank | 50.957 | 52.017 | 4.867 | PASS |
| 100,000 | 1 | compat_whh | 83.490 | 87.511 | 3.881 | PASS |
| 100,000 | 4 | full_bank | 28.677 | 29.546 | 4.586 | PASS |
| 100,000 | 4 | compat_whh | 40.630 | 42.110 | 3.088 | PASS |
| 1,000,000 | 1 | full_bank | 501.25 | 521.74 | 5.012 | PASS |
| 1,000,000 | 1 | compat_whh | 880.81 | 916.12 | 4.153 | PASS |
| 1,000,000 | 4 | full_bank | 207.23 | 218.47 | 4.633 | PASS |
| 1,000,000 | 4 | compat_whh | 287.12 | 306.13 | 3.282 | PASS |


## Measurement boundaries

- These measurements describe this machine, extension binary, DuckDB version, and synthetic dictionary-derived corpus; they are not production workload guarantees.
- Warm measurements follow 1 warmup(s) and use 5 recorded repetitions per case. p95 is descriptive of this small sample, not a tail-latency guarantee.
- Fresh-subprocess first-use timings do not clear operating-system caches and must not be described as disk-cold results.
- Conversion, parser, full search count, and search top-k perform different work. Their timings should not be used as cross-section speedup claims.
- Database file growth is allocated file growth, not exact logical FTS index size.
- No PostgreSQL / pg_pinyin performance comparison or search relevance-quality claim is established by this benchmark.
- FTS queries above the configured scale bound are deliberately skipped after observing postings-by-document row multiplication; index build costs are still measured.
- Constant-term FTS control pre-expands the vocabulary outside timed SQL, validates exact IDs, and does not change the shipped dynamic-term search macro.
- Post-run PRAGMA database_size reports used-block growth separately from initial allocated-file growth. FTS reuses free pages left by pinyin materialization, so file growth alone understates its occupied pages. Used-block differences include persistent FTS tables and catalog/macro overhead, not exact logical index bytes.

[HTML report](report.html) · [Chart](chart.svg) · [Raw results](results.json)
