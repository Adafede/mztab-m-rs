> Provenance: recorded by an AI engineering pass summarizing validation architecture decisions from `DECISIONS.md` (`D-001`, `D-003`, `D-064`–`D-065`, `D-078`–`D-083`).

# ADR 0002: Three-Layer Validation, Version Dispatch, and Spec Null Semantics

## Context

`jmzTab-m` aborts parsing on fatal format errors and skips model-level checks once any error is raised. In contrast, `mztab-m` targets complete diagnostics across `2.0.0-M` and draft `2.1.0-M` documents without panicking or losing invalid source values.

## Decision

1. **Lossless `Cell<T>` model + independent layers:** Readers always return `(MzTab, Findings)` by retaining invalid cells in `Cell::Invalid(Raw)`. Validation splits cleanly into `Syntax` (`MZT-S*`), `Structure` (`MZT-T*`), and `Semantic` (`MZT-X*`), where `validate::parsed` filters findings strictly to `<= up_to` and `validate::Config` allows per-code severity overrides or suppression.
2. **Version-dispatched rule sets (`D-003`):** `mzTab-version` selects `RuleSet::V2_0` or `RuleSet::V2_1`; unknown versions emit `Code::Version` and fall back to `V2_1`. Profile enforcement (`M`, `M+S`, `M+F`, `M+F+E`, `M+S+F+E`, prohibited `M+E`/`M+S+E`) applies to `V2_1` only; `V2_0` infers the profile as `Info` (`MZT-T011`).
3. **Spec-mandated `null` placeholders and list correspondence:**
   - `ms_run[n]-location = null` is accepted when unknown (per `mzTab_m_2_1_schema.adoc`), and `database[n]` with `"no database"` permits `null` for `prefix` and `uri`.
   - SML parallel `|`-list correspondence (`MZT-T039`, `D-078`) compares all non-null reported columns among the six identification columns rather than requiring empty length `0` when `database_identifier` is `null`.
   - Ion `charge` (`D-080`) accepts signed `i32` values (`-1` in negative mode) and rejects `0` (`MZT-T040`); SME `rank` rejects `0` (`MZT-T041`).

## Consequences

- **Positive:** Partial and malformed files yield complete diagnostics in a single pass; valid `"no database"` and level 3–4 SML rows pass without false positives.
- **Negative:** Every `Cell<T>` accessor must account for `Null` and `Invalid` states rather than assuming a pre-validated model.

## Alternatives Rejected

- **Fail-fast parsing (`jmzTab-m` style):** Hides downstream structural and semantic errors in broken files.
- **Enforcing 2.1 profiles on 2.0 files:** Breaks backward compatibility with valid `2.0.0-M` documents.
