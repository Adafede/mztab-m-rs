# The cross-binding parity cases (bindings/parity/cases.tsv): the Rust
# facade and the Python package read the same file and must report the
# same results. Skipped outside the repository (as under R CMD check).

find_root <- function() {
  dir <- normalizePath(getwd(), mustWork = FALSE)
  repeat {
    if (file.exists(file.path(dir, "bindings", "parity", "cases.tsv"))) {
      return(dir)
    }
    parent <- dirname(dir)
    if (identical(parent, dir)) {
      return(NULL)
    }
    dir <- parent
  }
}

test_that("validate matches the parity cases", {
  root <- find_root()
  skip_if(is.null(root), "not inside the repository")
  cases <- utils::read.delim(
    file.path(root, "bindings", "parity", "cases.tsv"),
    colClasses = "character", na.strings = character(), quote = ""
  )
  expect_gte(nrow(cases), 8L)
  for (i in seq_len(nrow(cases))) {
    case <- cases[i, ]
    pairs <- strsplit(strsplit(case$severities, " ", fixed = TRUE)[[1]], "=", fixed = TRUE)
    severities <- vapply(pairs, `[`, character(1), 2L)
    names(severities) <- vapply(pairs, `[`, character(1), 1L)
    path <- file.path(root, case$input)
    text <- readBin(path, "raw", file.size(path))
    findings <- validate(
      text,
      layer = case$layer, severities = severities,
      format = if (nzchar(case$format)) case$format else NULL
    )
    codes <- paste(sort(unique(findings$code), method = "radix"), collapse = " ")
    expect_identical(
      c(as.character(nrow(findings)), as.character(sum(findings$severity == "error")), codes),
      c(case$findings, case$errors, case$codes),
      label = case$name
    )
  }
})
