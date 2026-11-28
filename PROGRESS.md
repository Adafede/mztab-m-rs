> Provenance: Goal-driven engineering ledger maintained by an AI coding agent on branch `audit/pass-2` (baseline `463adfb`).

# Progress

## 1. Goal and roadmap

### Ultimate goal

`mztab-m-rs` is a pure, `#![no_std]` + `alloc`, zero-dependency Rust core library (`mztab-m`), OBO 1.4 vocabulary adapter (`mztab-m-obo`), internal shared API (`mztab-m-api`), CLI tool (`mztab-m-cli`), browser WebAssembly validator (`mztab-m-wasm`), and Python/R bindings (`mztab_m`, `mztabm`) for reading, writing, formatting, converting, inspecting, and validating HUPO-PSI mzTab-M (`2.1.0-M` draft and `2.0.0-M`) metabolomics and lipidomics result files without panics, I/O in the core, or loss of original formatting.

### Intended scientific specification

- **Target specification:** HUPO-PSI / MSI mzTab-M `2.1.0-M` draft at pinned commit `e66c19e1d5c2e61cd721cb3bd6134389184cf778` (`third_party/mzTab-M`), plus backwards-compatible `2.0.0-M` validation (`RuleSet::V2_0` vs `RuleSet::V2_1`). Normative precedence (`DECISIONS.md` D-002): specification prose (`mzTab_format_specification_2_1-M.adoc`), then field reference (`mzTab_m_2_1_schema.adoc`), then JSON Schema 2020-12 (`schema/mzTab_2_1-M.json`). Behavioral oracle: `third_party/jmzTab-m` at `182e909a496f60d3d7866ecc2e1fad0e68d36e35`.
- **Number and nullability conventions:** Exact lexical `xs:decimal` (`.` decimal separator, no thousands separators) plus `NaN` and case-sensitive `null`; scientific notation (`e`/`E`) and `INF`/`Infinity` are prohibited (`MZT-S004`) while parsed losslessly. Empty cells inside table width are forbidden (`MZT-S005`).
- **Study profiles and section order:** Valid profiles `M`, `M+S`, `M+F`, `M+F+E`, `M+S+F+E`, discouraged `M+S+F` (`MZT-T014`), prohibited `M+E` and `M+S+E` (`MZT-T013`). Sections MUST appear in order `MTD -> SML -> SMF -> SME`, separated by blank lines.
- **Validation layers:**
  1. `Syntax` (`MZT-S001`..`MZT-S018`): line prefixes, UTF-8/BOM, cell counts, trailing empty cells, cell whitespace, cell grammars (`Decimal`, `Param`, `Text`, `Version`, `SpectraRef`, `ColUnit`, `PublicationItem`), RFC 8259 JSON syntax/shape.
  2. `Structure` (`MZT-T001`..`MZT-T038`): mandatory and profile-dependent metadata, contiguous 1-based IDs, cross-references (`SMF_ID_REFS`, `SME_ID_REFS`, `SME_ID_REF_ambiguity_code` in `{1,2,3}`), table columns/order/`opt_` placement, nullability, adduct pattern `^\[\d*M([+-][\w\d]+)*\]\d*[+-]$`, ORCID pattern, RFC 3986 URI, e-mail, native spectrum ID formats (SPEC Table 1), `study_variable_group` membership and XSD/`Parameter` datatype conformance, `colunit-*` matching.
  3. `Semantic` (`MZT-X001`..`MZT-X011`): CV declaration/usage, `PREFIX:LOCAL` accession syntax, vocabulary term existence, primary name and `EXACT` synonym matching, obsolescence, `has_value_type`/`xref: value-type:` XSD value checking, CV version checks, and the 31 CV-mapping rules (`mzTab_2_1-M_mapping.xml` + D-068/D-077 prose corrections).
- **JSON (`feature = "json"`):** JSCH 2020-12 dialect routed via canonical TSV text, preserving numeric lexemes and relocating findings to RFC 6901 JSON pointers.

### Canonical domain glossary

- **`m/z` (`exp_mass_to_charge`, `theoretical_mass_to_charge`):** Mass-to-charge ratio of a precursor or adduct ion (dimensionless `m/z`, Thomson; positive decimal).
- **`theoretical_neutral_mass`:** Monoisotopic neutral mass of the uncharged molecule in Dalton (Da); `|`-separated list parallel to `database_identifier`.
- **`charge`:** Integer ion charge state.
- **`adduct_ion` / `adduct_ions`:** IUPAC 2013 adduct string matching `^\[\d*M([+-][\w\d]+)*\]\d*[+-]$`.
- **`retention_time_in_seconds` (`_start`, `_end`):** Chromatographic peak apex and retention window bounds in seconds (s).
- **`abundance_*`:** Quantitative abundance, group aggregate (`average_function`), and dispersion (`variation_function`) in the declared `small_molecule*-quantification_unit`.
- **`reliability`:** Identification confidence tier (`1`–`4` by default unless `small_molecule-identification_reliability` overrides).
- **`SME_ID_REF_ambiguity_code`:** Disambiguation code (`1`, `2`, `3`) required when `SME_ID_REFS` has more than one entry.
- **`Profile`:** Document table-presence profile (`M`, `M+S`, `M+F`, `M+F+E`, `M+S+F+E`, tolerated `M+S+F`; prohibited `M+E`, `M+S+E`).
- **`Section` / `TableSection`:** Document sections (`Mtd`, `Sml`, `Smf`, `Sme`) vs data tables (`Sml`, `Smf`, `Sme`).
- **`Finding` / `Code` / `Layer` / `Severity`:** Diagnostic `(Code, Severity, Location, Detail)` across `{Syntax, Structure, Semantic}` at `{Info, Warning, Error}`.
- **`Param` / `Accession`:** `[CV label, accession, name, value]` (both label and accession for `Cv`, neither for `User`, non-empty `name`) and `PREFIX:LOCAL` CURIE.
- **`Ontology` / `TermLookup`:** Zero-copy OBO 1.4 term store (`mztab-m-obo`) implementing `mztab_m::cv::TermLookup` over `is_a` and `relationship: part_of`.
- **`SpectraRef` / `ColUnit` / `SourceLayout`:** `ms_run[n]:nativeID`, `column_name=[param]`, and per-line source provenance for byte-exact round trips.

### Module and data-flow map

- **Layer 0 (`crates/mztab-m`, `#![no_std]` + `alloc`, zero deps, zero I/O):** Tier 1 (`id`, `value`, `param`, `vocab`) -> Tier 2 (`meta`, `model`, `diag`, `cv`) -> Tier 3 (`tsv`, `write`, `read`, `owned`, optional `json`) -> Tier 4 (`validate`).
- **Layer 1 (`crates/mztab-m-obo`, `#![no_std]` + `alloc`):** `Ontology::parse(&str)` implementing `TermLookup`.
- **Layer 2 (`crates/mztab-m-api`, `#![no_std]` + `alloc`):** Stateless facade (`Format`, `read`, `read_borrowed`, `check`, `validate`, `validate_json`, `write`, `convert`, `facts`, `facts_json`, `codes`, `findings_json`, `vocabulary_size`, `Settings`).
- **Layer 3 (Adapters):** `crates/mztab-m-cli` (`mztab-m`), `crates/mztab-m-wasm` (`wasm-bindgen` + `www/index.html`), `bindings/python` (`mztab_m` via PyO3), `bindings/r` (`mztabm` via extendr).
- **Support crates:** `benches/` (`mztab-m-bench` Criterion + `dhat`), `fuzz/` (6 `cargo-fuzz` targets).

### Roadmap

| ID | Milestone | Status | Dependencies | Notes |
|---|---|---|---|---|
| M0–M9 | Core scaffold, model, TSV reader/writer, structure & semantic validators, JSON, CLI/WASM, benchmarks, release prep | done | — | `d35566b`..`9378f48` |
| Post-M9 | Remaining format checks, `mztab-m-api`, Python/R packages, PSI-MS 4.2.17 check, scientific & debt audit passes | done | M0–M9 | `5eb36a0`..`463adfb` |
| M10 | SML parallel identification list length validation (`MZT-T039`, jmzTab-m `2046`) | done | M4 | Slice 1 (`GAP-02`) |
| M11 | jmzTab-m oracle outputs committed and `tests/oracle.rs` enabled | done | M4 | Slice 2 (`GAP-01`) |
| M12 | Pin and validate UO ontology against corpus (`uo.txt`) | done | M5 | Slice 3 (`GAP-03`) |
| M13 | Bindings `cargo deny` gates, `R CMD check` hardening, Python OS CI matrix | done | Post-M9 | Slice 4 (`GAP-04`, `GAP-05`) |
| M14 | Throughput benchmark refresh (`docs/BENCHMARKS.md`) and status sync | done | M10–M13 | Slice 5 (`GAP-06`) |
| M15 | Direct JSON <-> model codec (replacing TSV intermediate) | blocked | Design decision | Large architectural milestone; out of scope here |
| M16 | External real-world mzTab-M corpus beyond spec examples | blocked | Maintainer curation | Requires licensed external tool exports |
| M17 | Publishing to crates.io, PyPI, CRAN | blocked | Maintainer approval | Forbidden without explicit approval |

---

## 2. Gap ledger

| ID | Type | Location | Evidence | Blocks | Status | Commit |
|---|---|---|---|---|---|---|
| GAP-01 | MISSING | `crates/mztab-m/tests/oracle.rs`, `crates/mztab-m/tests/oracle/` | `disagreements_with_jmztab_are_explained` is `#[ignore]`; zero `*.txt` outputs committed | M11 | done | Slice 2 |
| GAP-02 | FINDING | `crates/mztab-m/src/validate/tables/sml.rs`, `src/diag/code.rs` | Spec `MUST` (SML parallel `\|`-lists equal `database_identifier` length) and jmzTab-m `2046` not enforced (`AUDIT.md` §5.2) | M10 | done | Slice 1 |
| GAP-03 | MISSING | `mk.local`, `crates/mztab-m-api/tests/vocabulary.rs`, `tests/golden/` | Only PSI-MS is pinned and checked; UO terms only checked for form (`docs/proposed-issues.md` #2) | M12 | done | Slice 3 |
| GAP-04 | MISSING | `mk.local`, `.github/workflows/bindings.yml`, `bindings/r/src/rust/` | Bindings lockfiles not checked by `cargo deny`; `bindings/r` fails on `extendr-api 0.9.0` transitive `syn` duplicate and `paste` `RUSTSEC-2024-0436` | M13 | done | Slice 4 |
| GAP-05 | MISSING | `bindings/r/`, `.github/workflows/bindings.yml` | `R CMD check` not verified/automated; `.github/workflows/bindings.yml` tests Python only on `ubuntu-latest` (`docs/proposed-issues.md` #4–5) | M13 | done | Slice 4 |
| GAP-06 | INCOMPLETE | `docs/BENCHMARKS.md` | Throughput numbers measured 2026-11-18 (pre-LTO, pre-generator fix, pre-`audit/pass-2` optimizations) | M14 | done | Slice 5 |
| GAP-07 | FINDING | `crates/mztab-m/src/validate/tables/{smf,sme}.rs`, `src/model/rows.rs` | Spec prose requires positive `charge`, while 5 corpus files emit `-1`/`-2` (`AUDIT.md` §5.1) | Open question | open | — |
| GAP-08 | INCOMPLETE | `crates/mztab-m/src/model/colunit.rs` | Bare `ms_run[n]` without `:nativeID` rejected; changing `SpectraRef::reference` to `Option<Text>` is a breaking API change (`AUDIT.md` §5.3) | Open question | open | — |
| GAP-09 | INCOMPLETE | `crates/mztab-m/src/tsv/table.rs`, `src/validate/patterns.rs`, `src/validate/tables/colunit.rs` | `opt_` strict charset, `opt_*_null`, ORCID Mod 11-2 check digit, and `colunit-*` without table (`AUDIT.md` §5.4, §5.7) | Open question | open | — |
| GAP-10 | INCOMPLETE | `crates/mztab-m/src/json/` | Direct JSON <-> model path (`D-071`), nested `ExtendedParameter` (`AUDIT.md` §5.5), strict JSCH `Parameter.value` (`""` vs `null`, §5.6) | M15 | blocked | — |
| GAP-11 | MISSING | `third_party/`, `tests/` | Real-world tool exports beyond the 23 spec examples (`docs/proposed-issues.md` #7) | M16 | blocked | — |
| GAP-12 | DEBT-OTHER | `DECISIONS.md` (`12 OPEN`), `CITATION.cff` (`TODO(human)`), `benches/`, `fuzz/` | Maintainer spec sign-off, release DOI/dates, continuous nightly fuzzing, Windows R CI | M17 | blocked | — |

---

## 3. Slice log

| Slice | Goal | Acceptance criteria | Tests added | Docs updated | Gates passed | Commit(s) |
|---|---|---|---|---|---|---|
| — | Phase 0 orient and ledger setup | `PROGRESS.md` created with baseline and plan | — | `PROGRESS.md` | Baseline verified | `f83a7e5` |
| 1 | Enforce SML parallel identification list lengths (`MZT-T039`) | `MZT-T039` emitted when non-null `chemical_formula`, `smiles`, `inchi`, `chemical_name`, `uri`, or `theoretical_neutral_mass` differs in item count from `database_identifier`; zero corpus changes | `rules.rs`, `validate.rs`, `properties.rs` (`sml_parallel_list_lengths`, `sml_parallel_list_length_invariant`) | `docs/findings.md`, `DECISIONS.md` (`D-078`), `crates/mztab-m/src/diag.rs`, `crates/mztab-m/src/diag/severity.rs` | `./mk check`, `./mk test`, `./mk coverage` (100%), `./mk wasm`, `./mk echoes`, `./mk refquiem`, `mutants-diff` (6 caught, 1 unviable, 0 missed) | `3fce17d` |
| 2 | Run jmzTab-m oracle and enable differential test | 23 jmzTab-m outputs committed; `tests/oracle.rs` enabled (`0` ignored); fixed swapped `2056`/`2057` and missing `1002`/`2012`/`2058`/`1015`/`1017`/`2021`/`2050`/`2051` mappings in `Code::jmztab`; `oracle.yml` fixed to use `mvn` and reproducible output | `tests/oracle.rs` (`disagreements_with_jmztab_are_explained` enabled) | `docs/findings.md`, `DECISIONS.md` (`J-19`, `J-20`, `D-066`), `STATUS.md`, `docs/DESIGN.md`, `docs/proposed-issues.md`, `crates/mztab-m/tests/oracle/README.md` | `cargo test -p mztab-m --test oracle`, `./mk check`, `./mk actions`, `./mk test`, `./mk coverage` (100%), `./mk echoes`, `./mk refquiem`, `mutants-diff` | `d8046bf` |
| 3 | Pin and validate UO ontology (`v2026-10-12`) | Pinned `uo.obo` SHA-256 in `mk.local`; deduplicated `vocabulary.rs` via `check_corpus_against`; committed `uo.txt` golden | `vocabulary.rs` (`corpus_against_uo`) | `DECISIONS.md` (`D-079`), `STATUS.md`, `docs/proposed-issues.md`, `crates/mztab-m-api/tests/golden/README.md` | `./mk local:vocab`, `./mk check`, `./mk shell`, `./mk test`, `./mk coverage` (100%), `./mk echoes`, `./mk refquiem`, `mutants-diff` | `ef460bd` |
| 4 | Harden R packaging, audit bindings deps, and add Python OS matrix | Added `bindings/r/src/rust/deny.toml` (`cargo deny`), POSIX `bindings/r/configure`/`Makevars.in`/`cleanup` (`R CMD check` `Status: OK`), `./mk local:bindings-deny`, `./mk local:r-check`, and `bindings.yml` 3-OS Python matrix | Existing 7 Python tests + doctests and 38 testthat checks | `docs/DEBT.md`, `STATUS.md`, `docs/proposed-issues.md`, `bindings/r/README.md` | `./mk bindings`, `./mk local:bindings-deny`, `./mk local:r-check`, `R CMD check --as-cran` (`Rust compilation ... OK`), `./mk actions`, `./mk shell`, `./mk tombi`, `./mk check`, `./mk test`, `./mk coverage` | `1f38d01` |
| 5 | Refresh throughput benchmarks and sync status/metrics | Re-ran `throughput` benchmarks on `Apple M1 Pro` at `1f38d01`; updated `docs/BENCHMARKS.md`, `STATUS.md`, `docs/proposed-issues.md`, and `PROGRESS.md`; verified all final gates | — | `docs/BENCHMARKS.md`, `STATUS.md`, `docs/proposed-issues.md`, `PROGRESS.md` | `./mk check`, `./mk actions`, `./mk shell`, `./mk test`, `./mk doc`, `./mk deny`, `./mk machete`, `./mk echoes`, `./mk refquiem`, `./mk wasm`, `./mk local:demo`, `./mk local:fuzz`, `MK_BASE=463adfb ./mk mutants-diff`, `./mk coverage`, `./mk site`, `./mk bindings`, `./mk local:bindings-deny`, `./mk local:r-check`, `./mk local:vocab`, `MK_BASE=463adfb ./mk commits` | (this commit) |

---

## 4. Metrics before -> after

**Baseline (`463adfb`, 2026-11-28) -> Post-Slice 5 (2026-11-28):**

| Metric | Before (`463adfb`) | After (Slice 5) | Delta |
|---|---|---|---|
| Tracked files (`git ls-files`) | 280 | 308 | +28 (23 oracle outputs, `uo.txt`, `PROGRESS.md`, `bindings/r/configure`, `cleanup`, `deny.toml`) |
| `tokei` files / lines / code (excl. `third_party`, `target`) | 212 / 35,313 / 25,608 | 241 / 36,315 / 25,869 | +29 / +1,002 / +261 |
| `./mk check` (fmt, tombi, typos, clippy `-D warnings`) | Pass (0 warnings) | Pass (0 warnings) | Maintained |
| `./mk test` (nextest + doctests) | Pass (`./mk test-fast`) | Pass (`196 passed, 2 skipped` + `95` doctests; `2` skipped run in `local:vocab`) | +2 tests + `oracle` enabled |
| `./mk echoes` | 92 doctests, 926 fns, 0 duplicated groups, 0 approximate, 0 reuse | 92 doctests, 931 fns, 0 duplicated groups, 0 approximate, 0 reuse | +5 fns, 0 dup/reuse |
| `./mk refquiem` | Pass (0 stale mentions) | Pass (0 stale mentions) | Maintained |
| `cargo deny` (workspace / Python / R) | Pass / Pass / Fail (`syn` dup, `paste` advisory) | Pass / Pass / Pass (`bindings/r/src/rust/deny.toml`) | Fixed R audit and automated via `local:bindings-deny` |
| `unsafe` / `#[allow(` / `#[expect(` (Rust code) | 0 / 0 / 12 | 0 / 0 / 12 | Maintained |
| `unwrap`/`panic`/`todo!`/`unimplemented!` (`*/src/*.rs`) | 0 | 0 | Maintained |
| Banned-vocabulary sweep | 0 hits | 0 hits | Maintained |
| Line / fn coverage (`cargo llvm-cov`) | 100.00% (`9,337/9,337` lines at `f64a627`) | 100.00% (`9,366/9,366` lines, `1,206/1,206` fns) | +29 covered lines (`100.00%` maintained) |
| `mztab-m` CLI release / WASM gzip | `1,272,624` B / `209,800` B | `1,272,624` B / `208,829` B | `0` B / `-971` B |
| Throughput (`docs/BENCHMARKS.md`) | `parse` large 213 MiB/s; `json::parse` large 49 MiB/s (2026-11-18) | `parse` large 136 MiB/s; `json::parse` large 19.7 MiB/s over JSON bytes (2026-11-28, `1f38d01`) | Refreshed on current `SplitMix64` generator and codebase |

---

## 5. Behavior changes

| Slice | Component | Before | After | Justification |
|---|---|---|---|---|
| 1 | SML validator (`crates/mztab-m/src/validate/tables/sml.rs`) | SML parallel list lengths against `database_identifier` were unchecked | Non-null, valid cells in `chemical_formula`, `smiles`, `inchi`, `chemical_name`, `uri`, `theoretical_neutral_mass` whose `\|`-list length differs from `database_identifier` emit `MZT-T039` (`Code::SmlListLength`, error, jmzTab-m `2046`); zero corpus files affected | Spec FREF `MUST` (`sml-chemical_formula`, etc.) and `jmzTab-m` `2046` |

---

## 6. API changes and migrations

| Slice | Item | Change | Compatibility | Migration |
|---|---|---|---|---|

---

## 7. Open questions

1. **`DECISIONS.md` `OPEN` entries (`D-002`, `D-010`–`D-015`, `D-020`, `D-030`, `J-09`, `J-11`, `J-14`):**
   - Options: (a) keep current `PROPOSED` defaults implemented in `validate/` until upstream 2.1.0-M finalization; (b) override individual rules once HUPO-PSI settles prose vs schema conflicts.
   - Recommendation: keep current defaults and settle via community/maintainer review in `DECISIONS.md`.
2. **SMF/SME negative `charge` values (`AUDIT.md` §5.1):**
   - Options: (a) keep `i32` accepting signed integers as used in 5 corpus files (`LDA`, `MTBLS263`, `msdial_*`); (b) reject negative integers per `mzTab_m_2_1_schema.adoc:1725,2028`.
   - Recommendation: keep `i32` until maintainer/HUPO-PSI clarifies whether negative `charge` is valid in negative polarity mode.
3. **Bare `ms_run[n]` without `:nativeID` in `SpectraRef` (`AUDIT.md` §5.3):**
   - Options: (a) change `SpectraRef::reference` from `Text<'a>` to `Option<Text<'a>>` (breaking API change); (b) keep required `:nativeID` until pre-1.0 API review.
   - Recommendation: defer to an explicit API-breaking milestone or maintainer sign-off.
4. **Strict `opt_` column charset `[A-Za-z0-9_\-\[\]:]` and `opt_*_null` (`AUDIT.md` §5.4):**
   - Options: (a) enforce regex and allow `null` suffix explicitly; (b) keep current permissive `Text::new` parsing.
   - Recommendation: verify against real-world files and jmzTab-m oracle outputs first.
5. **Nested `Parameter` in JSON `ExtendedParameter.value` and strict JSCH `Parameter.value` (`AUDIT.md` §5.5–5.6):**
   - Options: (a) defer to M15 direct JSON codec; (b) keep TSV intermediate semantics (`D-071`).
   - Recommendation: address together in M15.
6. **ORCID Mod 11-2 check digit and orphan `colunit-*` (`AUDIT.md` §5.7):**
   - Options: (a) add Mod 11-2 check digit validation and warn on `colunit-*` when target table is absent; (b) keep pattern-only ORCID and ignore absent-table `colunit-*`.
   - Recommendation: check jmzTab-m oracle behavior in Slice 2 before deciding.
7. **Disposition of `docs/proposed-issues.md` and frozen `docs/agents/` (`AUDIT.md` §5.9):**
   - Options: (a) keep until issues are filed/closed and maintainer archives; (b) archive after M10–M14 close #1–#6.
   - Recommendation: update status in `docs/proposed-issues.md` as items close; let maintainer delete once #7 is filed.

---

## 8. Deliberately not done

- **Direct JSON <-> model codec (M15):** Rewriting `json` without the canonical TSV intermediate (`D-071`) is a multi-milestone architectural change outside this pass.
- **External real-world corpus collection (M16):** Requires maintainer selection and license verification of external tool exports.
- **Publishing to crates.io, PyPI, CRAN (M17):** Forbidden without explicit maintainer approval (`AGENTS.md`).
- **Changing `DECISIONS.md` entries to `DECIDED` or editing `mk` / `mk.versions`:** Explicitly reserved for the maintainer and `rusti-graben` template sync.

---

## 9. Residual risk and debt

- `mzTab-M` `2.1.0-M` remains an unreleased HUPO-PSI draft (`e66c19e`).
- `cargo-fuzz` targets compile in CI (`./mk local:fuzz`), while continuous libFuzzer runs require nightly Rust outside regular PR gates.
- Windows R `R CMD check` and CRAN `crates.io` offline vendoring (`D-076`) remain outside macOS/Linux local execution.
