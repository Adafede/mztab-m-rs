# Benchmarks

Raw measurements for throughput, heap usage, and WASM bundle size, including
where `mztab-m-rs` is slower. Results from different machines are kept in
separate tables so rates are never mixed.

## Inputs

| Name | Source | Size |
|---|---|---|
| `small` | `2.1/example_study_variable_group.mztab` | 6,340 B (6.3 KB) |
| `medium` | `2.0/LDA_v2.11.1_MTBLS396.mzTab` | 1,169,403 B (1.17 MB) |
| `large` | `2.1/xcms+MsIO_0.0.11_MTBLS4381_onlySMF_v2.1.mztab` | 13,505,338 B (13.5 MB) |
| `synthetic` | `Spec { assays: 1000, rows: 4800, seed: 1 }` (`benches/src/lib.rs`) | ~102 MiB |
| `synthetic (streamed)` | `Spec { assays: 1000, rows: 48000, seed: 1 }`, generated chunk by chunk | ~1 GB |

The three files are the specification examples at pin `cfc0e33`. The
synthetic documents are valid mzTab-M 2.1 (`M+S+F+E`) with 1,000 assays
(~10 KB per SML/SMF row), built deterministically with `SplitMix64`
(`benches/golden.mztab` pins a small fixture).

Both suites below were measured on 2026-12-23 at commit `96d7ae3` on a Linux
x86_64 cloud container (4 vCPUs of an Intel Xeon at 2.10 GHz, 15 GB RAM,
Ubuntu 24.04, `rustc 1.100.1`). The host is shared, so the timings carry
more noise than a dedicated machine would give; the heap figures are
deterministic.

## Memory (`dhat`)

Peak heap is net of memory allocated before the stage; the input text itself
is excluded.

Command: `cargo bench -p mztab-m-bench --bench heap --locked`.

| Input | Stage | Peak heap (bytes) | Peak / input | Allocations |
|---|---|---:|---:|---:|
| `medium` | `parse` | 6,939,624 | 5.93× | 15,462 |
| `medium` | `parse_owned` | 7,683,160 | 6.57× | 88,830 |
| `medium` | `write` | 2,250,444 | 1.92× | 66 |
| `medium` | `structure` | 851,968 | 0.73× | 1,102 |
| `medium` | `semantic` | 1,530,320 | 1.31× | 511 |
| `medium` | `json_write` | 3,542,600 | 3.03× | 95 |
| `medium` | `json_parse` | 5,475,226 | 1.67× | 23,646 |
| `medium` | `stream_64k` | 13,506 | 0.01× | 15,360 |
| `large` | `parse` | 28,873,640 | 2.14× | 9,957 |
| `large` | `parse_owned` | 40,946,797 | 3.03× | 775,735 |
| `large` | `write` | 18,207,064 | 1.35× | 680 |
| `large` | `structure` | 406,072 | 0.03× | 1,906 |
| `large` | `semantic` | 165,888 | 0.01× | 74 |
| `large` | `json_write` | 28,314,304 | 2.10× | 100 |
| `large` | `json_parse` | 27,713,752 | 1.86× | 36,698 |
| `large` | `stream_64k` | 226,790 | 0.02× | 9,686 |
| `synthetic (streamed)` | `generate+stream_64k` | 436,354 | 0.00× | 1,434,801 |

- **Streaming TSV memory is bounded by line width, not file size:** ~1 GB
  streams in 436,354 B of peak heap.
- **Whole-document TSV models cost 2.1–6.6× the input size**, because every
  cell is kept as a typed `Cell<T>` with its original lexeme.
- **JSON parsing peaks below TSV parsing** on both files (5.48 MB against
  6.94 MB, 27.7 MB against 28.9 MB): table rows are decoded one at a time
  without a table DOM. The `json_parse` ratio is against the JSON bytes.

## Throughput (Criterion)

Command: `cargo bench -p mztab-m-bench --bench throughput --locked --
--sample-size 10 --warm-up-time 1 --measurement-time 3`. Rates are input
bytes per second (TSV bytes for every stage except `json::parse`, which uses
the canonical JSON bytes: 7,832 B, 3.29 MB, 14.9 MB and 112.6 MB). The
median time is in parentheses.

| Stage | `small` | `medium` | `large` | `synthetic` |
|---|---|---|---|---|
| `lines_std`: split lines and cells, std only (baseline) | 924 MiB/s (6.54 µs) | 742 MiB/s (1.50 ms) | 873 MiB/s (14.7 ms) | 787 MiB/s (130 ms) |
| `lines_memchr`: count tabs/newlines with `memchr` (baseline) | 2.41 GiB/s (2.45 µs) | 1.63 GiB/s (666 µs) | 2.11 GiB/s (5.95 ms) | 1.43 GiB/s (69.6 ms) |
| `parse` (borrowed model) | 125 MiB/s (48.5 µs) | 99.0 MiB/s (11.3 ms) | 177 MiB/s (72.7 ms) | 149 MiB/s (686 ms) |
| `parse_owned` (`'static` model) | 103 MiB/s (58.7 µs) | 73.2 MiB/s (15.2 ms) | 123 MiB/s (105 ms) | 94.9 MiB/s (1.08 s) |
| `stream_64k` (`StreamReader`, 64 KiB chunks) | 124 MiB/s (48.7 µs) | 102 MiB/s (10.9 ms) | 188 MiB/s (68.4 ms) | 164 MiB/s (622 ms) |
| `write` (byte-exact, source layout) | 233 MiB/s (26.0 µs) | 342 MiB/s (3.26 ms) | 820 MiB/s (15.7 ms) | 537 MiB/s (190 ms) |
| `write_canonical` (default layout) | 445 MiB/s (13.6 µs) | 359 MiB/s (3.11 ms) | 923 MiB/s (14.0 ms) | 539 MiB/s (189 ms) |
| `validate::structure` | 639 MiB/s (9.47 µs) | 295 MiB/s (3.78 ms) | 4.24 GiB/s (2.97 ms) | 2.13 GiB/s (46.9 ms) |
| `validate::semantic` (no vocabulary) | 2.08 GiB/s (2.84 µs) | 2.64 GiB/s (412 µs) | (see note) | 64.6 GiB/s (1.54 ms) |
| `json::to_string` | 290 MiB/s (20.9 µs) | 160 MiB/s (6.96 ms) | 422 MiB/s (30.5 ms) | 329 MiB/s (310 ms) |
| `json::parse` | 151 MiB/s (49.5 µs) | 158 MiB/s (19.8 ms) | 139 MiB/s (103 ms) | 104 MiB/s (1.03 s) |

Notes:

- **Reading is 5–8× slower than the bare `lines_std` scan** (`parse` at
  99–177 MiB/s against 742–924 MiB/s): every cell is typed and the layout is
  recorded.
- **`validate::semantic` on `large`** (298 GiB/s, 42.2 µs) is not
  meaningful: that file has only an SMF table with almost no CV terms.
- **`memchr` stays out of the core** (`DECISIONS.md` D-073): the scan is
  not what limits `parse`.

## Deferred line fingerprint (D-089, Linux x86_64 cloud host)

Skipping FNV-1a hashing on lines that already render back to their source bytes
cut instruction counts in `parse_bytes` (callgrind, stable under host noise):

| Input | Before | After | Change |
|---|---:|---:|---:|
| `medium` | 121,166,352 | 117,247,534 | −3.2% |
| `large` | 857,683,456 | 817,046,441 | −4.7% |

Criterion (`--sample-size 10 --warm-up-time 1 --measurement-time 3`) improved
`parse` on `small` (−7.2%, p = 0.02) and `medium` (−7.7%, p = 0.02),
`parse_owned` on `small` (−6.6%, p = 0.03), and `stream_64k` on `medium`
(−8.7%, p = 0.01); all other stages were within noise with zero regressions.
An in-repo SWAR tab scanner was rejected after measuring 2.4× faster on
`medium` (long cells) but 3% slower on `large` (short numeric cells).

## WASM demo bundle (2026-12-03, not measured again)

`./mk demo` builds `crates/mztab-m-wasm` with `[profile.wasm-release]`
(`opt-level = "z"`, `lto = true`, leaving `[profile.release]` unchanged) plus
`wasm-opt -Oz` (Binaryen 133):

| Configuration | Raw `mztab_m_wasm_bg.wasm` | `gzip -9` |
|---|---:|---:|
| Baseline `--release` (`e7000dc`) | 776,783 B | 216,502 B |
| `--profile wasm-release` (`opt-level = "s"`, `lto = true`) + `wasm-opt -Oz` | 460,048 B | 168,134 B |
| `--profile wasm-release` (`opt-level = "z"`, `lto = true`) + `wasm-opt -Oz` | **393,229 B** (−49.4%) | **151,916 B** (−29.8%) |

## Not measured

- **CLI speed against `jmzTab-m`.** `jmzTab-m` is used only as a correctness
  oracle (`crates/mztab-m/tests/oracle.rs`); no speed comparison is claimed.
- **Other machines.** Earlier revisions of this page carried an Apple M1 Pro
  suite; it measured older code on the previous specification pin and was
  removed instead of being mixed with the numbers above.
