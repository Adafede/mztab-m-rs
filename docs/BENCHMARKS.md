# Benchmarks

Raw measurements for throughput, heap usage, and WASM bundle size, including
where `mztab-m-rs` is slower. Results from different machines are kept in
separate tables so rates are never mixed.

## Inputs

| Name | Source | Size |
|---|---|---|
| `small` | `2.1/example_study_variable_group.mztab` | 6,314 B (6.3 KB) |
| `medium` | `2.0/LDA_v2.11.1_MTBLS396.mzTab` | 1,167,585 B (1.17 MB) |
| `large` | `2.1/xcms+MsIO_0.0.11_MTBLS4381_onlySMF_v2.1.mztab` | 13,570,695 B (13.6 MB) |
| `synthetic` | `Spec { assays: 1000, rows: 4800, seed: 1 }` (`benches/src/lib.rs`) | ~102 MiB |
| `synthetic (streamed)` | `Spec { assays: 1000, rows: 48000, seed: 1 }`, generated chunk by chunk | ~1 GB |

Sizes and every number below are from the specification pin `e66c19e`. At
the current pin (`cfc0e33`) the three files are 6,340 B, 1,169,403 B and
13,505,338 B, and nothing has been measured again.

The synthetic documents are valid mzTab-M 2.1 (`M+S+F+E`) with 1,000 assays
(~10 KB per SML/SMF row), built deterministically with `SplitMix64`
(`benches/golden.mztab` pins a small fixture).

## Memory (`dhat`, Linux x86_64, commit `76f1177`)

Measured on Ubuntu 24.04 (`x86_64`), `rustc 1.100.1`, after fusing JSON table
validation and column scanning into two streaming passes (`TableScanBuilder` +
row-by-row `ArrayScanner` with `ParsePool`). Peak heap is net of memory
allocated before the stage; input text itself is excluded.

Command: `cargo bench -p mztab-m-bench --bench heap --locked`.

| Input | Stage | Peak heap (bytes) | Peak / input | Allocations |
|---|---|---:|---:|---:|
| `medium` | `parse` | 6,643,080 | 5.69× | 15,453 |
| `medium` | `parse_owned` | 7,387,813 | 6.33× | 88,806 |
| `medium` | `write` | 2,247,727 | 1.93× | 59 |
| `medium` | `structure` | 851,968 | 0.73× | 1,094 |
| `medium` | `semantic` | 1,530,320 | 1.31× | 511 |
| `medium` | `json_write` | 3,542,600 | 3.03× | 95 |
| `medium` | `json_parse` | **5,475,130** | **1.67×** | **23,556** |
| `medium` | `stream_64k` | 11,952 | 0.01× | 15,352 |
| `large` | `parse` | 29,038,856 | 2.14× | 10,230 |
| `large` | `parse_owned` | 41,124,823 | 3.03× | 776,007 |
| `large` | `write` | 18,208,919 | 1.34× | 680 |
| `large` | `structure` | 310,941 | 0.02× | 2,134 |
| `large` | `semantic` | 165,888 | 0.01× | 74 |
| `large` | `json_write` | 28,333,376 | 2.09× | 554 |
| `large` | `json_parse` | **27,830,932** | **1.86×** | **35,094** |
| `large` | `stream_64k` | 487,778 | 0.04× | 9,962 |
| `synthetic (streamed)` | `generate+stream_64k` | **436,354** | **0.00×** | 1,434,801 |

- **Two-pass streaming JSON parsing peaks below TSV parsing** on both `medium`
  (`5.48 MB` vs `6.64 MB`) and `large` (`27.83 MB` vs `29.04 MB`).
- **Streaming TSV memory is bounded by line width, not file size:** ~1 GB
  streams in `436,354 B` peak heap (`0.87 MB` in the earlier `2026-11-18` run
  before lazy chunk generation).
- **Whole-document TSV models cost 2.1–6.3× input size** because every cell is
  kept as a typed `Cell<T>` preserving its original lexeme.

### JSON `json_parse` heap and throughput evolution

Peak heap dropped sharply from the original TSV-intermediate JSON reader, then
again when unescaped string borrowing and two-pass streaming replaced the full
table DOM:

| Input | Direct DOM (`ab43b5e`, M1 Pro) | 2-pass streaming (`76f1177`, Linux x86_64) |
|---|---|---|
| `medium` peak heap / allocs | 20.5 MB / 254,531 | **5.48 MB / 23,556** |
| `large` peak heap / allocs | 77.4 MB / 902,760 | **27.83 MB / 35,094** |

Linux x86_64 Criterion `--quick` timings for `json_parse` at `76f1177`
(`cargo bench -p mztab-m-bench --bench throughput --locked -- json_parse --quick`):

| Input | JSON bytes | Time | Throughput | Change vs 3-pass streaming |
|---|---:|---:|---:|---|
| `small` | 7,819 | 89.7 µs | 83.1 MiB/s | −6.1% (p = 0.05) |
| `medium` | 3,286,756 | 34.2 ms | 91.5 MiB/s | −23.9% (p = 0.07) |
| `large` | 14,929,756 | 170 ms | 83.5 MiB/s | −8.1% (p = 0.07) |
| `synthetic` | 112,613,336 | 2.13 s | 50.4 MiB/s | +7.1% (wide CI `[1.71 s, 3.83 s]`, p = 0.83) |

## Full throughput suite (Apple M1 Pro, commit `ab43b5e`)

Measured on 2026-12-03 on an Apple M1 Pro laptop (8 cores, 16 GB RAM, macOS
27.2.1) with `rustc 1.100.0` and Criterion 0.5 (since bumped to 0.8), using
`--sample-size 10 --warm-up-time 1 --measurement-time 2`. Rates are input bytes
per second (TSV bytes for all stages except `json::parse`, which uses canonical
JSON bytes). Median time is in parentheses.

| Stage | `small` | `medium` | `large` | `synthetic` |
|---|---|---|---|---|
| `lines_std`: split lines and cells, std only (baseline) | 285 MiB/s (21.1 µs) | 961 MiB/s (1.16 ms) | 400 MiB/s (32.4 ms) | 583 MiB/s (175 ms) |
| `lines_memchr`: count tabs/newlines with `memchr` (baseline) | 723 MiB/s (8.32 µs) | 746 MiB/s (1.49 ms) | 737 MiB/s (17.6 ms) | 512 MiB/s (199 ms) |
| `parse` (borrowed model) | 48.7 MiB/s (124 µs) | 53.3 MiB/s (20.9 ms) | 102 MiB/s (126 ms) | 59.4 MiB/s (1.72 s) |
| `parse_owned` (`'static` model) | 64.7 MiB/s (93.0 µs) | 43.4 MiB/s (25.7 ms) | 55.1 MiB/s (235 ms) | 39.7 MiB/s (2.57 s) |
| `stream_64k` (`StreamReader`, 64 KiB chunks) | 55.9 MiB/s (108 µs) | 52.5 MiB/s (21.2 ms) | 82.2 MiB/s (157 ms) | 65.1 MiB/s (1.57 s) |
| `write` (byte-exact, source layout) | 118 MiB/s (51.1 µs) | 382 MiB/s (2.92 ms) | 327 MiB/s (39.6 ms) | 284 MiB/s (359 ms) |
| `write_canonical` (default layout) | 466 MiB/s (12.9 µs) | 275 MiB/s (4.06 ms) | 407 MiB/s (31.8 ms) | 265 MiB/s (385 ms) |
| `validate::structure` | 373 MiB/s (16.1 µs) | 104 MiB/s (10.7 ms) | 1.70 GiB/s (7.45 ms) | 5.55 GiB/s (18.0 ms) |
| `validate::semantic` (no vocabulary) | 502 MiB/s (12.0 µs) | 865 MiB/s (1.29 ms) | (see note) | 39.3 GiB/s (2.54 ms) |
| `json::to_string` | 312 MiB/s (19.3 µs) | 75.4 MiB/s (14.8 ms) | 226 MiB/s (57.1 ms) | 239 MiB/s (427 ms) |
| `json::parse` (direct DOM, pre-streaming) | 132 MiB/s (56.6 µs) | 48.9 MiB/s (64.2 ms) | 51.0 MiB/s (279 ms) | 58.2 MiB/s (1.84 s) |

Notes:

- **`validate::semantic` on `large`** (`137 GiB/s`, `91.9 µs`) is not
  meaningful: that file contains only an SMF table with almost no CV terms.
- **Direct JSON vs TSV-intermediate (`1f38d01` -> `ab43b5e`, same M1 Pro):**
  `json::to_string` sped up `1.66–5.75×` (`24.4 -> 14.8 ms` medium, `282 -> 57.1 ms`
  large, `2.04 s -> 427 ms` synthetic); `json::parse` sped up `15.0×` on small
  (`847 -> 56.6 µs`), `2.59×` on large (`722 -> 279 ms`), and `2.03×` on synthetic
  (`3.73 -> 1.84 s`), with `medium` flat (`61.3 -> 64.2 ms`).
- **`memchr` remains deferred (`DECISIONS.md` D-073).** Per-cell typing still
  dominates parsing wall-clock time (`49–102 MiB/s`).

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

## WASM demo bundle (2026-12-03)

`./mk demo` builds `crates/mztab-m-wasm` with `[profile.wasm-release]`
(`opt-level = "z"`, `lto = true`, leaving `[profile.release]` unchanged) plus
`wasm-opt -Oz` (Binaryen 133):

| Configuration | Raw `mztab_m_wasm_bg.wasm` | `gzip -9` |
|---|---:|---:|
| Baseline `--release` (`e7000dc`) | 776,783 B | 216,502 B |
| `--profile wasm-release` (`opt-level = "s"`, `lto = true`) + `wasm-opt -Oz` | 460,048 B | 168,134 B |
| `--profile wasm-release` (`opt-level = "z"`, `lto = true`) + `wasm-opt -Oz` | **393,229 B** (−49.4%) | **151,916 B** (−29.8%) |

## Not measured

- **CLI speed vs `jmzTab-m` (`hyperfine`).** `jmzTab-m` is used only as a
  correctness oracle (`crates/mztab-m/tests/oracle.rs`); no speed comparison
  claim is made.
- **Full Criterion refresh on `76f1177` across all non-JSON stages.** Only
  `dhat` heap and `json_parse --quick` were re-measured on Linux x86_64 at
  `76f1177`.
