> Provenance: recorded by an AI engineering pass summarizing CV/OBO lookup decisions from `DECISIONS.md` (`D-067`–`D-070`, `D-077`, `D-079`, `D-084`).

# ADR 0003: Zero-Copy OBO 1.4 Parsing and Multi-Lookup Resolution

## Context

`mztab-m` performs no network or filesystem I/O, yet semantic validation requires checking CV accessions, term names, exact synonyms, obsolescence, `value-type` constraints, and `is_a`/`part_of` ancestry against real ontologies (`PSI-MS`, `UO`, `BTO`, `CHMO`, `MSIO`, `OBI`, `STATO`), some of which embed foreign-namespace terms (e.g. `psi-ms.obo` includes 53 `UO` and 16 `NCIT` terms).

## Decision

1. **`TermLookup` boundary and non-covered skip rule:** `mztab-m` defines `cv::TermLookup` as a pure trait. Uncovered CV prefixes are never guessed or failed. When combining lookups in `&[T]`, covering lookups are searched in order via `find_map`/`any` rather than stopping on the first lookup claiming a prefix.
2. **Self-namespace OBO coverage (`mztab-m-obo`):** `Ontology::parse` extracts `ontology:` (stripping `/...` subpaths such as `stato/stato`) and covers only its own IDspace prefix by default so embedded foreign stanzas do not shadow full ontologies (e.g. `uo.obo`). Callers can opt into extra prefixes via `Ontology::cover`.
3. **OBO 1.4 header/tag stripping and `XOR` scope rules:** `Ontology::parse` strips unescaped `!` comments on `[Term]` headers and tags, strips `{qualifiers}` on non-synonym targets, ignores empty tag targets, follows `is_a` + `part_of`, and checks `Logic::Xor` CV-mapping rules across all active non-subsumed branches within a scope.

## Consequences

- **Positive:** Offline, deterministic semantic validation across arbitrary subsets of ontologies with zero allocations in `mztab-m` core for term tables.
- **Negative:** Multi-hundred-megabyte ontologies (`NCBITaxon`, `NCIT`) are parsed in-memory when supplied by callers; OBO files lacking an `ontology:` header require explicit `Ontology::cover`.

## Alternatives Rejected

- **Covering every term prefix found in `[Term]` stanzas:** Caused `psi-ms.obo` to claim `UO` and falsely mark 90% of `UO` terms unknown.
- **Stopping on the first covering lookup in `[T]`:** Caused overlapping OBOs like `pride_cv.obo` to shadow `psi-ms.obo`.
