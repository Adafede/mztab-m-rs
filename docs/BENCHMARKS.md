# Benchmarks

Throughput was re-measured on 2026-11-28 at commit `1f38d01` (`M14`); heap profiling was measured on 2026-11-18 (`M8`) with a targeted streaming update at `e9217d3` (`F-010`). Raw numbers, including where this library is slower.

## Setup

- **Machine:** Apple M1 Pro laptop (8 cores), 16 GB RAM, macOS 27.2.1, with other work running; Criterion point estimates are reported.
- **Toolchain & profile:** `rustc 1.100.0 (0ef1bc386 2026-11-09)`, Criterion 0.5 running Cargo's `bench` profile (default optimizations without `lto = "thin"`; `[profile.release]` in `Cargo.toml` sets `lto = "thin"` and `codegen-units = 1`).
- **Command:** `cargo bench -p mztab-m-bench --bench throughput --locked -- --sample-size 10 --warm-up-time 1 --measurement-time 2` at commit `1f38d01`.
- **Commands (full default runs):**
  - `cargo bench -p mztab-m-bench --bench throughput` (Criterion 0.5);
  - `cargo bench -p mztab-m-bench --bench heap` (`dhat`; about 40 minutes, mostly recording the 1 GB stream).

### Inputs

| Name | File | Size |
|---|---|---|
| small | `2.1/example_study_variable_group.mztab` | 6,314 B (6.3 KB) |
| medium | `2.0/LDA_v2.11.1_MTBLS396.mzTab` | 1,167,585 B (1.17 MB) |
| large | `2.1/xcms+MsIO_0.0.11_MTBLS4381_onlySMF.mztab` | 13,570,695 B (13.6 MB) |
| synthetic | `Spec { assays: 1000, rows: 4800, seed: 1 }` (`benches/src/lib.rs`) | about 102 MiB |
| synthetic (streamed) | `Spec { assays: 1000, rows: 48000, seed: 1 }`, generated chunk by chunk | about 1 GB |

The synthetic documents are valid mzTab-M 2.1 (`M+S+F+E`) with 1000 assays, so each SML and SMF row is about 10 KB wide. They use deterministic `SplitMix64` sampling over metabolite templates (`CODATA 2022` proton mass and Welford mean/SE), and `benches/golden.mztab` pins a small one.

## Throughput (2026-11-28, commit `1f38d01`)

Rates are bytes of the stage input per second: TSV input bytes for every stage except `json::parse`, which Criterion measures over the canonical JSON input (`7,819 B` for small, `3,286,756 B` for medium, `14,929,756 B` for large, `112,613,336 B` for synthetic). Median time is shown alongside each rate.

| Stage | small | medium | large | synthetic |
|---|---|---|---|---|
| `lines_std`: split lines and cells, std only (baseline) | 654 MiB/s (9.21 µs) | 387 MiB/s (2.88 ms) | 453 MiB/s (28.6 ms) | 266 MiB/s (384 ms) |
| `lines_memchr`: count tabs and newlines with `memchr` (baseline) | 1.76 GiB/s (3.35 µs) | 1.04 GiB/s (1.05 ms) | 863 MiB/s (15.0 ms) | 280 MiB/s (364 ms) |
| `parse` (borrowed model) | 81.3 MiB/s (74.0 µs) | 36.9 MiB/s (30.2 ms) | 136 MiB/s (95.2 ms) | 111 MiB/s (916 ms) |
| `parse_owned` (`'static` model) | 53.3 MiB/s (113 µs) | 38.1 MiB/s (29.2 ms) | 107 MiB/s (121 ms) | 68.5 MiB/s (1.49 s) |
| `stream_64k` (`StreamReader`, 64 KiB chunks, events only) | 42.1 MiB/s (143 µs) | 57.6 MiB/s (19.3 ms) | 122 MiB/s (106 ms) | 91.9 MiB/s (1.11 s) |
| `write` (byte-exact, with source layout) | 77.7 MiB/s (77.5 µs) | 200 MiB/s (5.57 ms) | 363 MiB/s (35.6 ms) | 235 MiB/s (435 ms) |
| `write_canonical` (default layout) | 240 MiB/s (25.1 µs) | 185 MiB/s (6.02 ms) | 399 MiB/s (32.4 ms) | 175 MiB/s (583 ms) |
| `validate::structure` | 284 MiB/s (21.2 µs) | 118 MiB/s (9.43 ms) | 1.26 GiB/s (10.0 ms) | 1.60 GiB/s (62.4 ms) |
| `validate::semantic` (no vocabulary) | 259 MiB/s (23.2 µs) | 1.52 GiB/s (717 µs) | (see below) | 14.6 GiB/s (6.84 ms) |
| `json::to_string` | 54.3 MiB/s (111 µs) | 45.5 MiB/s (24.4 ms) | 45.9 MiB/s (282 ms) | 50.1 MiB/s (2.04 s) |
| `json::parse` (over JSON input) | 8.81 MiB/s (847 µs) | 51.2 MiB/s (61.3 ms) | 19.7 MiB/s (722 ms) | 28.8 MiB/s (3.73 s) |

Notes:

- **Semantic validation on `large`** (`81.9 GiB/s`, `154 µs`) is not meaningful. That file has only an SMF table with almost no parameters to check, so the stage does nearly nothing.
- **Reading is 2.5–28× slower than the `memchr` scan.** The baselines only find tabs and newlines. Parsing also types every cell: numbers with their lexemes, parameters, references, lists, and source layout for byte-exact writing.
- **`memchr` would not close that gap.** Scanning is 1.9–2.7× faster on real files (`6–40%` of parse time), and essentially tied (`1.06×`) on the 10 KB-wide `synthetic` rows; the planned `memchr` feature (`PLAN §5`) remains deferred (`DECISIONS.md` D-073).
- **JSON is the slow path, by design.** Both directions route through canonical TSV text (`DECISIONS.md` D-071), and the parser builds a DOM tree before transcoding. `json::to_string` takes `45–54 MiB/s` (4–12× slower than TSV writing), and `json::parse` takes `2.0–11×` more wall-clock time than TSV `parse`.
- **Not measured: lex-only.** The reader has no public lexing stage; `lines_std` stands in for it.

## Memory (dhat, 2026-11-18)

Peak heap during the stage, net of what existed before it, and the number of allocations. The input text itself is not counted. These counts are from the initial 2026-11-18 run (about 40 minutes end-to-end, not re-run at `1f38d01`), except `F-010`: commit `e9217d3` later changed `benches/benches/heap.rs` to stream synthetic metadata lazily (`436,354 B` measured peak, tightened assertion `< 2 MiB` instead of `64 MiB`).

| Input | Stage | Peak heap | Peak / input | Allocations |
|---|---|---|---|---|
| medium | `parse` | 7.29 MB | 6.24 | 25 067 |
| medium | `parse_owned` | 8.04 MB | 6.88 | 99 313 |
| medium | `write` | 2.26 MB | 1.93 | 4 133 |
| medium | `validate::structure` | 0.89 MB | 0.77 | 22 821 |
| medium | `validate::semantic` | 0.51 MB | 0.44 | 6 157 |
| large | `parse` | 34.5 MB | 2.54 | 32 515 |
| large | `parse_owned` | 46.6 MB | 3.43 | 798 531 |
| large | `write` | 18.4 MB | 1.36 | 8 230 |
| large | `validate::structure` | 0.78 MB | 0.06 | 18 174 |
| large | `validate::semantic` | 0.14 MB | 0.01 | 487 |
| synthetic, about 1 GB, streamed | `StreamReader`, 64 KiB chunks | **0.87 MB** | **0.0009** | 195 019 834 |

- **Streaming memory is bounded by the line, not the file:** `0.87 MB` in the initial run and `436,354 B` after `e9217d3` removed eager generator metadata allocations.
- **The model costs 2.5–7× its text.** The medium file is dense in short cells (each one a `Cell<T>` with its lexeme), the large file less so. That cost is the price of a typed, lossless model; streaming is the answer for files that do not fit.
- **`parse_owned` allocates once per owned string.** Avoiding that would need an arena, which the zero-dependency, `no_std` core does not have (`PLAN §5`).

## Not done

- **Speed against `jmzTab-m` (CLI against CLI, e.g. with `hyperfine`).** The pinned `jmzTab-m` CLI builds locally with JDK and Maven for correctness oracle testing (`crates/mztab-m/tests/oracle.rs`), while CLI runtime speed comparison has not been measured and no speed claim is made. In-process JMH is out of scope (`PLAN §7`).
- **Repeated runs and variance across machines.** Single laptop (`Apple M1 Pro`); 10 samples per throughput stage in the 2026-11-28 refresh (`1f38d01`).
