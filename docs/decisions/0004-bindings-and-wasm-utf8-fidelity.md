> Provenance: recorded by an AI engineering pass summarizing shared API, bindings, and WASM demo decisions from `DECISIONS.md` (`D-072`, `D-076`).

# ADR 0004: Thin Delivery Adapters over `mztab-m-api` and Raw-Byte Browser Input

## Context

The CLI (`mztab-m-cli`), browser demo (`mztab-m-wasm`), Python package (`bindings/python`), and R package (`bindings/r`) all expose the same parsing, validation, canonical formatting, conversion, and inspection operations. Duplicating layer filtering, `CODE=LEVEL|off` parsing, or format sniffing across four front ends risks semantic drift.

## Decision

1. **Single shared facade (`mztab-m-api`):** All Layer 3 adapters depend on `mztab-m-api` (never directly on `mztab-m` or `mztab-m-obo`). Python and R remain outside the Cargo workspace because they require Python/R headers, and both enforce the same panic/lint rules and CI `cargo deny` checks.
2. **Raw-byte ingestion at every boundary:** All adapters—including the WASM demo (`&[u8]` via `File.arrayBuffer()`)—pass raw bytes to `mztab-m-api` instead of pre-decoding UTF-8 in the host language, so invalid UTF-8 inputs trigger `MZT-S001`/`MZT-S008` consistently everywhere.
3. **Canonical JSON trailing newline in CLI outputs:** All CLI JSON commands (`validate --format json`, `inspect --format json`, `fmt`, `convert --to json`) emit a trailing `\n` matching canonical TSV and `tests/golden/full.json`.

## Consequences

- **Positive:** Identical diagnostic codes, locations, exit behavior, and invalid-UTF-8 handling across CLI, WASM, Python, and R.
- **Negative:** `mztab-m-wasm` JS glue decodes OBO files separately with `TextDecoder("utf-8", { fatal: true })` and stages raw `Uint8Array` buffers for mzTab-M inputs.

## Alternatives Rejected

- **Using browser `File.text()` in `mztab-m-wasm`:** Silently replaces invalid UTF-8 with `U+FFFD`, hiding `MZT-S008` and corrupting exported files.
- **Putting Python/R crates inside the root workspace:** Breaks standard Cargo workspace checks on hosts lacking Python dev headers or R/testthat.
