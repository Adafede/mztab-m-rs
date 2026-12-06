> Provenance: recorded by an AI engineering pass summarizing architectural decisions from `DECISIONS.md` (`D-004`, `D-061`–`D-063`, `D-071`, `D-075`).

# ADR 0001: Direct Typed JSON Codec and Lossless TSV Writability

## Context

`mzTab_2_1-M.json` (JSCH) defines the JSON wire schema for mzTab-M, while the corpus also contains an incompatible snake-case dialect (`MetaboScape`) and non-canonical TSV constructs (unknown metadata keys, unknown/duplicate columns, ragged trailing cells, and layout lines). Initially, `json::parse` and `json::write` lowered through intermediate canonical TSV text. That round-trip allocated full intermediate TSV buffers and lost per-field structural context. Meanwhile, `to_string` and `json::to_string` both promise never to silently drop data that cannot round-trip.

## Decision

1. **JSCH dialect only, no external JSON crate in core:** Hand-roll an RFC 8259 lexer (`MAX_DEPTH = 128`) and direct JSCH <-> `MzTab` typed codec behind the optional `json` feature, keeping `mztab-m` zero-dependency and `#![no_std]`. Reject non-JSCH snake-case documents with `Code::JsonDialect` (`MZT-S017`).
2. **Direct typed conversion (no intermediate TSV):** Construct `Param`, `Decimal`, `Text`, `ColUnit`, `SpectraRef`, typed IDs, and rows directly from JSON values, anchoring findings at RFC 6901 `Location::Json(Path)`. Reserve TSV-text delegation for string-carried fallback values (e.g., invalid cells, exponents, or `Infinity`) so invalid values survive round-trips.
3. **Fail loudly on unwritable models:** Both TSV and JSON writers validate round-trip invariants upfront (tabs/newlines in cells, trailing `\r`, invalid cells with `"null"`, 1-element lists whose sole item is or trims to `""` or `"null"`, unknown keys/columns in JSON, non-matching abundance IDs in JSON) and return `Err(WriteError::Unwritable)` rather than dropping data silently. Lossy conversion requires explicit opt-in via `MzTab::strip_unknown` (`--lossy`).

## Consequences

- **Positive:** `json::to_string` and `json::parse` avoid full TSV serialization/re-lexing overhead while preserving identical domain models and byte-exact TSV round-trips.
- **Negative:** Shared validation rules between TSV and JSON writers must be kept in one helper module to avoid writability drift.

## Alternatives Rejected

- **Intermediate TSV text codec:** Simpler parity, but 3–8× slower and higher peak heap due to double materialization.
- **Depending on `serde` / `serde_json`:** Violates the zero-dependency `#![no_std]` core constraint and inflates WASM bundle size.
