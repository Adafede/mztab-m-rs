# mztabm (R)

**Status: prototype.** Installs from source and passes its tests on macOS
(arm64) and Linux (`x86_64` in CI); Windows is not supported (no `Makevars.win`
or `configure.win`), and it is not on CRAN.

Read, validate, convert and inspect [mzTab-M](https://github.com/HUPO-PSI/mzTab-M)
metabolomics files, as TSV or JSON, from R. It is the Rust library
[`mztab-m`](https://github.com/zamboni-lab/mztab-m-rs/tree/main/crates/mztab-m),
compiled through [extendr](https://extendr.rs/): the same reader,
validator and writer as the `mztab-m` command.

```r
library(mztabm)
text <- paste(readLines("study.mztab", warn = FALSE), collapse = "\n")
findings <- validate(text, vocabularies = paste(readLines("psi-ms.obo", warn = FALSE), collapse = "\n"))
findings[findings$severity == "error", c("code", "location", "summary")]
json <- convert(text, "json", lossy = TRUE)
inspect(text)$sml_rows
```

`validate()` returns a data frame (`code`, `severity`, `layer`, `line`,
`column`, `cell`, `location`, `summary`, `detail`, `spec`); `convert()`,
`canonical()`, `inspect()`, `codes()`, `spec_commit()`, `spec_version()`,
and `vocabulary_size()` complete it.

Install from the repository with `R CMD INSTALL bindings/r` or from R with
`devtools::install("bindings/r")` (needs a Rust toolchain, 1.100 or later;
`bootstrap.R` automatically stages the workspace crates when building a
self-contained source tarball). A tarball is built outside the repository,
where `rust-toolchain.toml` does not apply: with rustup, set
`RUSTUP_TOOLCHAIN` if your default toolchain is older (`./mk bindings r`
and `./mk local:r-check` do this for you).
