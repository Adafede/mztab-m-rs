# Benchmarks

Throughput and non-streaming heap profiling were re-measured on 2026-12-03 at commit `ab43b5e` (after the direct typed JSON codec, replacing `1f38d01`); the 1 GB streaming peak measurement remains from commit `e9217d3`. Raw numbers, including where this library is slower.

## Setup

- **Machine:** Apple M1 Pro laptop (8 cores), 16 GB RAM, macOS 27.2.1 (`26B131`), with other work running; Criterion point estimates are reported.
- **Toolchain & profile:** `rustc 1.100.0 (0ef1bc386 2026-11-09)`, Criterion 0.5 at the time of measurement (now 0.8 in `benches/Cargo.toml`) running Cargo's `bench` profile (default optimizations without `lto = "thin"`; `[profile.release]` in `Cargo.toml` sets `lto = "thin"` and `codegen-units = 1`).
- **Commands (2026-12-03 refresh at `ab43b5e`):**
  - `cargo bench -p mztab-m-bench --bench throughput --locked -- --sample-size 10 --warm-up-time 1 --measurement-time 2`
  - `SKIP_STREAM=1 cargo bench -p mztab-m-bench --bench heap --locked` (`dhat` on `medium` and `large`, including direct JSON write/parse)
- **Commands (full default runs):**
  - `cargo bench -p mztab-m-bench --bench throughput` (Criterion 0.8);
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

## Throughput (2026-12-03, commit `ab43b5e`)

Rates are bytes of the stage input per second: TSV input bytes for every stage except `json::parse`, which Criterion measures over the canonical JSON input (`7,819 B` for small, `3,286,756 B` for medium, `14,929,756 B` for large, `112,613,336 B` for synthetic). Median time is shown alongside each rate.

| Stage | small | medium | large | synthetic |
|---|---|---|---|---|
| `lines_std`: split lines and cells, std only (baseline) | 285 MiB/s (21.1 µs) | 961 MiB/s (1.16 ms) | 400 MiB/s (32.4 ms) | 583 MiB/s (175 ms) |
| `lines_memchr`: count tabs and newlines with `memchr` (baseline) | 723 MiB/s (8.32 µs) | 746 MiB/s (1.49 ms) | 737 MiB/s (17.6 ms) | 512 MiB/s (199 ms) |
| `parse` (borrowed model) | 48.7 MiB/s (124 µs) | 53.3 MiB/s (20.9 ms) | 102 MiB/s (126 ms) | 59.4 MiB/s (1.72 s) |
| `parse_owned` (`'static` model) | 64.7 MiB/s (93.0 µs) | 43.4 MiB/s (25.7 ms) | 55.1 MiB/s (235 ms) | 39.7 MiB/s (2.57 s) |
| `stream_64k` (`StreamReader`, 64 KiB chunks, events only) | 55.9 MiB/s (108 µs) | 52.5 MiB/s (21.2 ms) | 82.2 MiB/s (157 ms) | 65.1 MiB/s (1.57 s) |
| `write` (byte-exact, with source layout) | 118 MiB/s (51.1 µs) | 382 MiB/s (2.92 ms) | 327 MiB/s (39.6 ms) | 284 MiB/s (359 ms) |
| `write_canonical` (default layout) | 466 MiB/s (12.9 µs) | 275 MiB/s (4.06 ms) | 407 MiB/s (31.8 ms) | 265 MiB/s (385 ms) |
| `validate::structure` | 373 MiB/s (16.1 µs) | 104 MiB/s (10.7 ms) | 1.70 GiB/s (7.45 ms) | 5.55 GiB/s (18.0 ms) |
| `validate::semantic` (no vocabulary) | 502 MiB/s (12.0 µs) | 865 MiB/s (1.29 ms) | (see below) | 39.3 GiB/s (2.54 ms) |
| `json::to_string` | 312 MiB/s (19.3 µs) | 75.4 MiB/s (14.8 ms) | 226 MiB/s (57.1 ms) | 239 MiB/s (427 ms) |
| `json::parse` (over JSON input) | 132 MiB/s (56.6 µs) | 48.9 MiB/s (64.2 ms) | 51.0 MiB/s (279 ms) | 58.2 MiB/s (1.84 s) |

### Direct JSON codec vs TSV-intermediate (`1f38d01` → `ab43b5e`)

Removing the intermediate TSV round-trip (`DECISIONS.md` D-071) and eliminating per-cell `Path` cloning/map lookups sped up JSON serialization and parsing across the workload suite:

| Stage | Input | Before (`1f38d01`) | After (`ab43b5e`) | Speedup |
|---|---|---|---|---|
| `json::to_string` | small | 54.3 MiB/s (111 µs) | 312 MiB/s (19.3 µs) | 5.75× |
| `json::to_string` | medium | 45.5 MiB/s (24.4 ms) | 75.4 MiB/s (14.8 ms) | 1.66× |
| `json::to_string` | large | 45.9 MiB/s (282 ms) | 226 MiB/s (57.1 ms) | 4.94× |
| `json::to_string` | synthetic | 50.1 MiB/s (2.04 s) | 239 MiB/s (427 ms) | 4.78× |
| `json::parse` | small | 8.81 MiB/s (847 µs) | 132 MiB/s (56.6 µs) | 15.0× |
| `json::parse` | medium | 51.2 MiB/s (61.3 ms) | 48.9 MiB/s (64.2 ms) | 0.95× |
| `json::parse` | large | 19.7 MiB/s (722 ms) | 51.0 MiB/s (279 ms) | 2.59× |
| `json::parse` | synthetic | 28.8 MiB/s (3.73 s) | 58.2 MiB/s (1.84 s) | 2.03× |

Notes:

- **Semantic validation on `large`** (`137 GiB/s`, `91.9 µs`) is not meaningful. That file has only an SMF table with almost no parameters to check, so the stage does nearly nothing.
- **TSV baselines vary with background host load.** Notice `lines_std` and `parse` fluctuate somewhat between `1f38d01` and `ab43b5e` under concurrent laptop activity, while direct `json::to_string` approaches canonical TSV writing throughput (`75–312 MiB/s`) and `json::parse` now tracks `parse_owned` (`49–132 MiB/s`).
- **`memchr` remains deferred (`DECISIONS.md` D-073).** Scanning is faster than `lines_std` on `small` and `large` (`1.8–2.5×`) and tied or slightly behind on `medium` and `synthetic`; parsing typed cells still dominates wall-clock time (`49–102 MiB/s`).
- **Not measured: lex-only.** The reader has no public lexing stage; `lines_std` stands in for it.

## Deferred line fingerprint (2026-12-15, D-089)

The reader no longer FNV-hashes a line that renders back to its source.
Measured in a Linux x86_64 cloud container on a shared host, not on the
M1 Pro above, so compare the change and not the absolute rates with the
tables above.

- **Method:** Criterion 0.5 with a shared target directory. The baseline
  was the parent commit and the candidate was this change:
  `cargo bench -p mztab-m-bench --bench throughput --locked -- --save-baseline base` (then `--baseline base`) with
  `--sample-size 10 --warm-up-time 1 --measurement-time 3` and filter
  `'^(small|medium|large|synthetic)/(parse|parse_owned|stream_64k)$'`.
- **Instructions:** callgrind on a release driver calling `parse_bytes`.
  This is stable under host noise.

| Stage | Input | Criterion change in time (95 % CI) | Verdict |
|---|---|---|---|
| `parse` | small | −7.2 % [−11.8 %, −2.0 %] | improved (p = 0.02) |
| `parse_owned` | small | −6.6 % [−11.8 %, −1.6 %] | improved (p = 0.03) |
| `stream_64k` | small | −3.7 % [−9.1 %, +4.1 %] | no change detected |
| `parse` | medium | −7.7 % [−12.8 %, −2.3 %] | improved (p = 0.02) |
| `parse_owned` | medium | −4.9 % [−8.9 %, −0.8 %] | within noise threshold |
| `stream_64k` | medium | −8.7 % [−13.7 %, −3.6 %] | improved (p = 0.01) |
| `parse` | large | −0.2 % [−3.3 %, +3.2 %] | no change detected |
| `parse_owned` | large | −0.1 % [−6.0 %, +6.3 %] | no change detected |
| `stream_64k` | large | −3.3 % [−6.4 %, +0.4 %] | no change detected |
| `parse` | synthetic | −3.2 % [−6.3 %, +0.2 %] | no change detected |
| `parse_owned` | synthetic | −2.0 % [−5.7 %, +1.5 %] | no change detected |
| `stream_64k` | synthetic | −0.0 % [−2.8 %, +2.2 %] | no change detected |

Callgrind instructions for one `parse_bytes`:

| Input | Before | After | Change |
|---|---|---|---|
| medium | 121,166,352 | 117,247,534 | −3.2 % |
| large | 857,683,456 | 817,046,441 | −4.7 % |

No stage regressed. An in-repo SWAR tab scanner was measured as an
alternative to `str::split('\t')` and rejected: it was 2.4× faster on
medium (long cells) but 3 % slower on large (short numeric cells), so it
was no consistent win for the code it would add.

## Memory (`dhat`, 2026-12-03 `ab43b5e` and 2026-11-18/28 stream)

Peak heap during the stage, net of what existed before it, and the number of allocations. The input text itself is not counted. `medium` and `large` were re-measured at `ab43b5e` (adding direct `json_write` and `json_parse`); the 1 GB streaming row keeps the `2026-11-18` full run (`0.87 MB` / `195,019,834` blocks) and `e9217d3` lazy-generator peak (`436,354 B`).

| Input | Stage | Peak heap | Peak / input | Allocations |
|---|---|---|---|---|
| medium | `parse` | 7.07 MB | 6.05 | 15 453 |
| medium | `parse_owned` | 7.82 MB | 6.69 | 89 699 |
| medium | `write` | 2.26 MB | 1.93 | 233 |
| medium | `validate::structure` | 0.85 MB | 0.73 | 20 864 |
| medium | `validate::semantic` | 1.53 MB | 1.31 | 488 |
| medium | `json_write` | 3.54 MB | 3.03 | 4 557 |
| medium | `json_parse` | 20.5 MB | 6.25 | 254 531 |
| large | `parse` | 29.2 MB | 2.15 | 10 230 |
| large | `parse_owned` | 41.3 MB | 3.04 | 776 246 |
| large | `write` | 18.4 MB | 1.36 | 4 554 |
| large | `validate::structure` | 0.79 MB | 0.06 | 12 526 |
| large | `validate::semantic` | 0.17 MB | 0.01 | 68 |
| large | `json_write` | 28.3 MB | 2.09 | 7 727 |
| large | `json_parse` | 77.4 MB | 5.19 | 902 760 |
| synthetic, about 1 GB, streamed (`2026-11-18` / `e9217d3`) | `StreamReader`, 64 KiB chunks | **0.87 MB** (`436,354 B` at `e9217d3`) | **0.0009** | 195 019 834 |

- **Streaming memory is bounded by the line, not the file:** `0.87 MB` in the initial run and `436,354 B` after `e9217d3` removed eager generator metadata allocations.
- **The model costs 2.2–6.7× its text.** The medium file is dense in short cells (each one a `Cell<T>` with its lexeme), the large file less so. That cost is the price of a typed, lossless model; streaming is the answer for files that do not fit.
- **`parse_owned` allocates once per owned string.** Avoiding that would need an arena, which the zero-dependency, `no_std` core does not have.

## WASM demo bundle (2026-12-03)

`./mk local:demo` builds `crates/mztab-m-wasm` with `[profile.wasm-release]` (`inherits = "release"`, `opt-level = "z"`, `lto = true` — leaving `[profile.release]` unchanged) followed by `wasm-opt -Oz` (Binaryen `wasm-opt version 133`, skipping `strip = true` so `wasm-bindgen` retains `target_features`):

| Configuration | Raw `mztab_m_wasm_bg.wasm` | `gzip -9` |
|---|---|---|
| Baseline `--release` (`e7000dc`) | 776,783 B | 216,502 B |
| `--profile wasm-release` (`opt-level = "s"`, `lto = true`) + `wasm-opt -Oz` | 460,048 B | 168,134 B |
| `--profile wasm-release` (`opt-level = "z"`, `lto = true`) + `wasm-opt -Oz` | **393,229 B** (-49.4%) | **151,916 B** (-29.8%) |

## Not done

- **Speed against `jmzTab-m` (CLI against CLI, e.g. with `hyperfine`).** The pinned `jmzTab-m` CLI builds locally with JDK and Maven for correctness oracle testing (`crates/mztab-m/tests/oracle.rs`), while CLI runtime speed comparison has not been measured and no speed claim is made. In-process JMH is out of scope.
- **Repeated runs and variance across machines.** Single laptop (`Apple M1 Pro`); 10 samples per throughput stage in the 2026-12-03 refresh (`ab43b5e`).
