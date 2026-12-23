# mztab-m (Python)

**Status: prototype.** Builds from source and passes tests on macOS (`arm64`),
Linux (`x86_64`), and Windows (`x86_64`) in CI. Not on PyPI yet.

PyO3 bindings over `mztab-m-api`: read, write, validate, convert, and inspect
TSV or JSCH JSON mzTab-M files in process with the same rules as the `mztab-m` CLI.

```python
from pathlib import Path
import mztab_m

# Parse OBO vocabularies once and reuse across files.
obo = Path("psi-ms.obo").read_text()
vocab = mztab_m.Vocabularies([obo])
print(len(vocab), vocab.term_count)

text = Path("study.mztab").read_text()
for f in vocab.validate(text):
    print(f["severity"], f["code"], f["location"], f["summary"], f["detail"])

# One-shot validation also accepts raw OBO strings:
findings = mztab_m.validate(text, vocabularies=[obo], layer="semantic")

json_text = mztab_m.convert(text, "json")             # strict (refuses non-schema fields)
json_text = mztab_m.convert(text, "json", lossy=True) # drops non-schema fields
print(mztab_m.inspect(text)["sml_rows"])
```

## API summary

- `Vocabularies(vocabularies: Sequence[str])` — pre-parses OBO 1.4 texts once.
  Supports `len(v)`, `v.term_count`, and `v.validate(text, *, layer="semantic", severities=None, format=None)`.
- `validate(text, *, vocabularies=None, layer="semantic", severities=None, format=None) -> list[Finding]` —
  `vocabularies` accepts a `Vocabularies` instance or a sequence of OBO strings.
  Each `Finding` dict has keys: `code`, `severity`, `layer`, `line`, `column`,
  `cell`, `location`, `summary`, `detail`, `spec`.
- `convert(text, to, *, lossy=False, format=None) -> str` — converts between `"tsv"` and `"json"`.
- `canonical(text, *, format=None) -> str` — writes canonical form in the input's format.
- `inspect(text, *, format=None) -> InspectResult` — dict with `version`, `id`,
  `title`, `profile`, `tables_profile`, `ms_runs`, `assays`, `study_variables`,
  `samples`, `cvs`, `sml_rows`, `smf_rows`, `sme_rows`, `reader_findings`,
  `reader_errors`.
- `parse(text, *, format=None, validate=True, orient="columns") -> ParsedDocument` —
  dict with `metadata` (list of `(key, value)` pairs in the order of the specification), `sml`,
  `smf`, `sme` (a dict of column lists, or a list of row dicts with
  `orient="rows"`; `None` for an absent table), `comments`, and `findings`.
  Cells are the strings of the file and `None` for `null`.
  `validate=False` returns the same data with no findings.
  `read_file(path, ...)` does the same for a file.
- `write(metadata, *, sml=None, smf=None, sme=None, comments=None, trailing_comments=None, format="tsv", base=None) -> str` —
  writes a document from `(key, value)` pairs and tables given as dicts of
  columns. A number that is `NaN` is written as `NaN`; an infinite one raises
  `ValueError`. `base` is an existing TSV document to
  update instead of starting from an empty one.
  `write_file(path, metadata, ...)` streams to a file.
- `parse_param(text) -> ParamParts` and
  `format_param(name, *, cv_label=None, accession=None, value=None) -> str` —
  split and build one `[label, accession, name, value]` parameter.
- `codes() -> list[CodeInfo]` — catalog of every finding code (`code`, `layer`,
  `requirement`, `summary`, `spec`).
- `vocabulary_size(text: str) -> int` — term count for one OBO 1.4 document.
- Module constants: `SPEC_COMMIT`, `SPEC_VERSION`, `__version__`.

`text` accepts `str`, `bytes`, or `bytearray` (`vocabulary_size` takes `str`).
Format is sniffed (leading `{` selects JSON) unless `format="tsv"` or `"json"`
is passed. Invalid values raise `ValueError`; wrong types raise `TypeError`.

## Install

From the repository root (uses [maturin](https://www.maturin.rs) via
`pyproject.toml`):

```sh
uv pip install .
# or:
pip install .
# or for development:
uv sync
```

Build a wheel with `maturin build --release`. One `abi3` wheel per platform
targets Python 3.9+ and bundles PEP 484 type stubs (`py.typed`).
