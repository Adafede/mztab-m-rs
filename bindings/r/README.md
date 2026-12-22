# mztabm (R)

**Status: prototype.** Installs from source and passes tests on macOS (`arm64`)
and Linux (`x86_64`) in CI. Windows builds target `x86_64-pc-windows-gnu` and
`aarch64-pc-windows-gnullvm` via `src/Makevars.win`. The package is not on CRAN
yet.

[extendr](https://extendr.rs/) bindings over `mztab-m-api`: read, validate,
convert, and inspect TSV or JSCH JSON mzTab-M files from R with the same rules
as the `mztab-m` CLI.

```r
library(mztabm)

read_text <- function(path) paste(readLines(path, warn = FALSE), collapse = "\n")

# Parse OBO vocabularies once and reuse across files.
vocab <- vocabularies(read_text("psi-ms.obo"))
length(vocab)
vocabulary_size(vocab)

text <- read_text("study.mztab")
findings <- validate(text, vocabularies = vocab)
findings[findings$severity == "error", c("code", "location", "summary")]

json <- convert(text, "json", lossy = TRUE)
inspect(text)$sml_rows
```

## Exported functions

- `vocabularies(text = character())` — pre-parses OBO 1.4 texts into a reusable
  `mztabm_vocabularies` object (supports `length()` and `print()`).
- `validate(text, vocabularies = character(), layer = "semantic", severities = character(), format = NULL)` —
  accepts a character vector of OBO texts or an `mztabm_vocabularies` object.
  Returns a data frame with columns: `code`, `severity`, `layer`, `line`,
  `column`, `cell`, `location`, `summary`, `detail`, `spec`.
- `convert(text, to, lossy = FALSE, format = NULL)` — converts between `"tsv"` and `"json"`.
- `canonical(text, format = NULL)` — returns canonical form in the input's format.
- `inspect(text, format = NULL)` — returns a 15-element named list (`version`,
  `id`, `title`, `profile`, `tables_profile`, `ms_runs`, `assays`,
  `study_variables`, `samples`, `cvs`, `reader_findings`, `reader_errors`,
  `sml_rows`, `smf_rows`, `sme_rows`).
- `codes()` — data frame of finding codes (`code`, `layer`, `requirement`, `summary`, `spec`).
- `vocabulary_size(text)` — unique term count for an OBO string or `mztabm_vocabularies` object.
- `spec_commit()`, `spec_version()` — pinned HUPO-PSI specification metadata.

`text` accepts one non-`NA` string or a `raw` vector.

## Install

Requires Rust `>= 1.100`:

```r
devtools::install("bindings/r")
```

Or from a shell:

```sh
R CMD INSTALL bindings/r
```

`bootstrap.R` stages the workspace crates automatically when building a
self-contained source tarball. Tarball builds run outside the repository where
`rust-toolchain.toml` is not read; set `RUSTUP_TOOLCHAIN` if your default
toolchain is older (`./mk bindings r` and `./mk local:r-check` set it
automatically).
