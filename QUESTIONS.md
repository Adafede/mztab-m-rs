> Provenance: synthesized by an AI engineering pass from the open specification and release questions in [DECISIONS.md](DECISIONS.md) and [CITATION.cff](CITATION.cff).

# Open Human and Domain Questions

Each entry below requires a maintainer or HUPO-PSI community decision that cannot be proved from the pinned `2.1.0-M` specification (`e66c19e`) alone. Code never chooses silently where an entry remains open: every validation rule emits a typed `Code` whose severity or inclusion is explicitly configurable via `mztab_m::validate::Config` (`--severity CODE=LEVEL|off` on the CLI, `severities` in Python and R), and publication/release metadata remains blocked on explicit maintainer approval.

| ID | Topic | Source | Affected code path | Explicit control |
|---|---|---|---|---|
| `H-01` | Normative precedence among SPEC prose, FREF, and JSCH | `DECISIONS.md` D-002 | `crates/mztab-m/src/validate/` | `Config::with_severity` / `Config::without` |
| `H-02` | Table column mandatoriness, column order, and `opt_` placement | `DECISIONS.md` D-010, J-14 | `crates/mztab-m/src/validate/tables/shape.rs` | `Code::MissingColumn` (`MZT-T024`), `Code::ColumnOrder` (`MZT-T025`), `Code::OptColumnPosition` (`MZT-T026`) |
| `H-03` | Nullability and scheme checking for SMF `charge`, SML `best_id_confidence_value`, and `reliability` | `DECISIONS.md` D-011, D-012, D-015 | `crates/mztab-m/src/validate/tables/{smf,sml}.rs` | `Code::BestIdConfidenceValue` (`MZT-T027`), `Code::ReliabilityNull` (`MZT-T029`), `Code::ReliabilityValue` (`MZT-T030`) |
| `H-04` | Mandatory 2.1 MTD field set and `MUST` vs `SHOULD` levels | `DECISIONS.md` D-013, D-014, J-11 | `crates/mztab-m/src/validate/metadata/{mandatory,refs,values}.rs` | `Code::MissingField` (`MZT-T009`), `Code::NoStudyVariableGroup` (`MZT-T021`), `Code::HashMethod` (`MZT-T019`) |
| `H-05` | Header-only tables in 2.1 and MTD field ordering | `DECISIONS.md` D-019, D-020, J-09 | `crates/mztab-m/src/validate/tables/shape.rs`, `metadata.rs` | `Code::EmptyTable` (`MZT-T015`), `Code::MtdOrder` (`MZT-T010`) |
| `H-06` | Signed ion `charge` (`-1` vs positive-only) and row ID `0` legality | `DECISIONS.md` D-051, D-080 | `crates/mztab-m/src/model/rows.rs`, `validate/tables/{smf,sme}.rs` | `Code::ChargeZero` (`MZT-T040`); row ID type `u32` |
| `H-07` | Release metadata (`version`, `date-released`, Zenodo DOI) and registry publishing | `DECISIONS.md` D-074, D-076; `CITATION.cff` | `CITATION.cff`, `Cargo.toml`, `bindings/` | Maintainer approval required before publishing or tagging |

## H-01: Normative precedence among SPEC prose, FREF, and JSCH (`D-002`)

- **Question:** When `mzTab_format_specification_2_1-M.adoc` (SPEC), `mzTab_m_2_1_schema.adoc` (FREF), and `mzTab_2_1-M.json` (JSCH) contradict each other, which artefact governs?
- **Options:**
  1. **SPEC prose > FREF > JSCH** (current default).
  2. **JSCH > SPEC prose > FREF** (machine schema first).
- **Consequence:** Reverses defaults on mandatory metadata sets (`D-014`), `study_variable_group` (`D-013`), `reliability` (`D-015`), and nullability (`D-011`, `D-012`).
- **Recommendation:** Keep **SPEC prose > FREF > JSCH**, because JSCH contains known generator/regex defects (`D-016`) and FREF carries generator artefacts (`publication[1-n]` mandatory).

## H-02: Table column mandatoriness, order, and `opt_` placement (`D-010`, `J-14`)

- **Question:** Should missing stable columns (`MZT-T024`), out-of-order columns (`MZT-T025`), and non-trailing `opt_` columns (`MZT-T026`) stay `Error` / `Warning` / `Warning` when FREF's per-field tables mark `Mandatory: False` and official examples violate column order?
- **Options:**
  1. Keep `MZT-T024` as `Error`, `MZT-T025` as `Warning`, `MZT-T026` as `Warning`.
  2. Demote `MZT-T024` to `Warning` or promote `MZT-T025`/`MZT-T026` to `Error`.
- **Consequence:** Changing `MZT-T025` to `Error` fails official 2.1 examples (`lipidcompass`, `manual_null_null_lipidomics_v2.1`).
- **Recommendation:** Keep `MZT-T024 = Error`, `MZT-T025 = Warning`, `MZT-T026 = Warning`; callers needing strict ordering override via `Config::with_severity`.

## H-03: Nullability and scheme checking for `charge`, `best_id_confidence_value`, and `reliability` (`D-011`, `D-012`, `D-015`)

- **Question:** Are SMF `charge` and SML `best_id_confidence_value` legally nullable in 2.1, should SML `reliability = null` remain a warning (`MZT-T029`), and should custom `small_molecule-identification_reliability` schemes validate declared level names/numbers?
- **Options:**
  1. Keep SMF `charge` nullable without diagnostic, `best_id_confidence_value = null` as `Info` (`MZT-T027`), `reliability = null` as `Warning` (`MZT-T029`), and skip `1..=4` range check (`MZT-T030`) when a custom reliability scheme is declared.
  2. Enforce `null` prohibition (`Error`) on any of the three, or require explicit level parsing for custom schemes.
- **Consequence:** Making `charge` or `best_id_confidence_value` non-nullable rejects valid corpus files and contradicts JSCH (`integer|null`, `number|null`).
- **Recommendation:** Keep option 1 until the 2.1 draft reconciles `CHG` vs `JSCH` vs `FREF`.

## H-04: Mandatory 2.1 MTD fields and `MUST` vs `SHOULD` levels (`D-013`, `D-014`, `J-11`)

- **Question:** Confirm the 2.1 mandatory metadata set (`software`, `study_variable_group` absence as `Warning` `MZT-T021`, `publication` optional, `ms_run[n]-scan_polarity` optional, `ms_run[n]-hash_method` as `Error` `MZT-T019`, and omitting a `Warning` when `software[n]` has an empty version).
- **Options:**
  1. Keep current `D-013`/`D-014`/`D-065` defaults.
  2. Enforce `study_variable_group` as `Error`, demote `MZT-T019` to `Warning` (`SHOULD`), or add a `Warning` for unversioned `software[n]`.
- **Consequence:** Making `study_variable_group` an `Error` fails official 2.1 examples without groups; making `publication` mandatory fails nearly every file.
- **Recommendation:** Keep `publication` optional and `study_variable_group` `Warning`; align `MZT-T019` with upstream PSI clarification if `SHOULD` is confirmed.

## H-05: Header-only tables in 2.1 and MTD field order (`D-019`, `D-020`, `J-09`)

- **Question:** Should a header-only table in 2.1 (`MZT-T015`) remain `Error` with a declared profile and `Warning` with an inferred profile, and should out-of-order metadata (`MZT-T010`) remain `Warning`?
- **Options:**
  1. Keep split severity on `MZT-T015` and `Warning` on `MZT-T010`.
  2. Make `MZT-T015` unconditional `Error` in 2.1, or `MZT-T010` an `Error` per FREF prose.
- **Consequence:** Unconditional `Error` on `MZT-T010` rejects files with valid keys in non-FREF order.
- **Recommendation:** Keep option 1.

## H-06: Row ID `0` legality and signed `charge` (`D-051`, `D-080`)

- **Question:** Are `SML_ID`/`SMF_ID`/`SME_ID == 0` legal in mzTab-M, and should negative `charge` (e.g. `-1` in negative polarity mode) remain accepted while `0` is rejected (`MZT-T040`)?
- **Options:**
  1. Keep `u32` row IDs (`0` permitted) and signed non-zero `i32` charge (`D-080`).
  2. Require positive (`>= 1`) row IDs and/or positive-only `charge` per FREF prose.
- **Consequence:** Rejecting negative `charge` breaks four official corpus files (`MTBLS263`, `msdial_*`) and disagrees with `jmzTab-m`.
- **Recommendation:** Keep signed non-zero `charge` (`D-080`); confirm upstream whether row ID `0` is prohibited.

## H-07: Release metadata and registry publication (`D-074`, `D-076`, `CITATION.cff`)

- **Question:** Which release version, release date, Zenodo DOI, and registry targets (`crates.io`, PyPI, CRAN with offline Cargo vendoring) are approved for the first release?
- **Options:**
  1. Keep `0.1.0` unpublished until `2.1.0-M` stabilizes or pre-release crates are approved.
  2. Publish `mztab-m`, `mztab-m-obo`, `mztab-m-api`, and `mztab-m-cli` on crates.io, tag `v0.1.0`, populate `CITATION.cff` (`version`, `date-released`, `doi`), and vendor crates for CRAN.
- **Consequence:** No public package or archive exists until approved.
- **Recommendation:** Keep unpublished until the maintainer confirms the release checklist and `2.1.0-M` draft posture.
