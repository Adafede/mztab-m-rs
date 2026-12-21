# Command-Line Guide

The `mztab-m` CLI validates, formats, converts, and inspects TSV and JSCH JSON
mzTab-M files.

```sh
mztab-m validate third_party/mzTab-M/examples/2.1/example_study_variable_group.mztab
```

Findings print to standard output and the count summary prints to standard
error:

```text
warning[MZT-S013] line 65, column 67, cell 3: leading or trailing spaces
...
info[MZT-T011] document: profile inferred from the tables present: profile `M+S`
info[MZT-T016] line 108, column 5, cell 2: field describes a table that is not present: `small_molecule_feature-quantification_unit`
warning[MZT-X001] line 110, column 17, cell 3: CV label is not declared: `MIRIAM`
0 errors, 11 warnings, 2 infos
```

Pass `-` as `FILE` to read from standard input. JSON input is detected from a
`.json` suffix or a leading `{`; pass `--input tsv|json` to override.

## Validating one file or a batch

```sh
# Check controlled-vocabulary terms against local OBO files (repeatable)
mztab-m validate --cv psi-ms.obo --cv uo.obo study.mztab

# Batch validation: OBO files are parsed once and shared across every FILE
mztab-m validate --cv psi-ms.obo study1.mztab study2.mztab

# Stop at a layer, tighten the failure threshold, or override individual codes
mztab-m validate --layer structure --fail-on warning study.mztab
mztab-m validate --severity MZT-S013=info --severity MZT-X002=off study.mztab

# Emit machine-readable JSON findings
mztab-m validate --format json --cv psi-ms.obo study.mztab
mztab-m validate --format json --cv psi-ms.obo study1.mztab study2.mztab
```

With one `FILE`, output matches single-file format directly. With multiple
`FILE` arguments:

- `--format human` prefixes each finding and per-file summary with `<file>: `.
- `--format json` wraps results in `[{"file": "...", "findings": [...]}]`.
- The exit code is `1` if any file hits `--fail-on` (default: `error`).

## Formatting, converting, and inspecting

`fmt`, `convert`, and `inspect` operate on a single `FILE` (or `-` for stdin):

```sh
# Verify canonical formatting (exit 1 if changes would be made) or rewrite
mztab-m fmt --check study.mztab
mztab-m fmt -o canonical.mztab study.mztab

# Convert between TSV and JSON (add --lossy to drop non-schema metadata/columns)
mztab-m convert --to json -o study.json study.mztab
mztab-m convert --to tsv -o study.mztab study.json

# Print version, profile, element counts, and table row counts (human or JSON)
mztab-m inspect study.mztab
mztab-m inspect --format json study.mztab
```

When `--lossy` drops metadata, columns, or cells that the target format cannot
carry, counts are reported to standard error.

## JSON findings schema

For single-file `validate --format json`, stdout is a JSON array of objects:

```json
{
  "code": "MZT-S003",
  "severity": "error",
  "layer": "syntax",
  "location": {"line": 3, "column": 5, "cell": 2},
  "summary": "invalid number",
  "detail": "...",
  "spec": "https://github.com/HUPO-PSI/mzTab-M/blob/...",
  "jmztab": [1018]
}
```

- `location` is `{"line", "column", "cell"}` (`cell` may be `null`) for TSV,
  `{"pointer": "/..."}` (RFC 6901) for JSON input, `{"path": "..."}` for a
  model built in code, or `null` for the whole document.
- `detail` is `null` when `summary` carries the full message.
- Multi-file `validate --format json` emits an array of
  `{"file": "<path>", "findings": [...]}`.

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success: no finding at or above `--fail-on` (default: `error`), and `fmt --check` matched canonical output |
| `1` | Findings at or above `--fail-on`, or `fmt --check` would modify the file |
| `2` | Invalid command-line arguments |
| `3` | I/O error, or the model cannot be represented in the requested format |

Run `mztab-m --help` for the full option list.

## Embedding the runner

All CLI logic lives in `mztab_m_cli::run` over the fallible `Io` trait, so
tests and hosts can run the CLI in memory without spawning a process. See the
[`mztab-m-cli` API docs](api/mztab_m_cli/index.html).
