# The package's functions: defaults and data frames around the Rust routines.

as_text <- function(text) {
  if (is.raw(text)) {
    return(text)
  }
  if (!is.character(text) || length(text) != 1L || is.na(text)) {
    stop("`text` must be one non-NA character string or a raw vector", call. = FALSE)
  }
  enc2utf8(text)
}

check_scalar_string <- function(x, arg) {
  if (!is.character(x) || length(x) != 1L || is.na(x)) {
    stop(sprintf("`%s` must be one non-NA character string", arg), call. = FALSE)
  }
  enc2utf8(x)
}

check_opt_string <- function(x, arg) {
  if (is.null(x)) {
    return(NULL)
  }
  check_scalar_string(x, arg)
}

check_format <- function(format) check_opt_string(format, "format")

as_doc_list <- function(raw) {
  list(
    metadata = as.data.frame(raw$metadata, stringsAsFactors = FALSE),
    sml = if (is.null(raw$sml)) NULL else as.data.frame(raw$sml, stringsAsFactors = FALSE, check.names = FALSE),
    smf = if (is.null(raw$smf)) NULL else as.data.frame(raw$smf, stringsAsFactors = FALSE, check.names = FALSE),
    sme = if (is.null(raw$sme)) NULL else as.data.frame(raw$sme, stringsAsFactors = FALSE, check.names = FALSE),
    comments = raw$comments,
    findings = as.data.frame(raw$findings, stringsAsFactors = FALSE)
  )
}

prepare_metadata <- function(metadata) {
  if (is.data.frame(metadata) && all(c("key", "value") %in% names(metadata))) {
    keys <- enc2utf8(as.character(metadata$key))
    vals <- enc2utf8(as.character(metadata$value))
  } else if (is.character(metadata) && !is.null(names(metadata))) {
    keys <- enc2utf8(names(metadata))
    vals <- enc2utf8(unname(metadata))
  } else {
    stop("`metadata` must be a data.frame with `key` and `value` columns or a named character vector", call. = FALSE)
  }
  list(keys = keys, values = vals)
}

prepare_table <- function(df, arg) {
  if (is.null(df)) {
    return(NULL)
  }
  if (!is.data.frame(df) && !is.list(df)) {
    stop(sprintf("`%s` must be a data.frame, named list, or NULL", arg), call. = FALSE)
  }
  nms <- names(df)
  if (length(df) > 0L && (is.null(nms) || anyNA(nms) || any(!nzchar(nms)))) {
    stop(sprintf("`%s` columns must have non-empty names", arg), call. = FALSE)
  }
  cols <- lapply(df, function(col) {
    if (!is.object(col) && (is.double(col) || is.integer(col))) {
      return(col)
    }
    enc2utf8(as.character(col))
  })
  names(cols) <- if (length(cols) > 0L) enc2utf8(nms) else character()
  cols
}

#' Validate an mzTab-M document
#'
#' @param text The document (TSV or JSON) as one string or a raw vector.
#' @param vocabularies OBO texts (such as the contents of `psi-ms.obo`) or a
#'   pre-parsed object from [vocabularies()] for the semantic layer.
#' @param layer The last layer to run: `"syntax"`, `"structure"` or
#'   `"semantic"`.
#' @param severities Named character vector: code to `"error"`,
#'   `"warning"`, `"info"` or `"off"`.
#' @param format `"tsv"`, `"json"`, or `NULL` to detect it.
#' @return A data frame, one row per finding: `code`, `severity`, `layer`,
#'   `line`, `column`, `cell`, `location`, `summary`, `detail`, `spec`.
#' @export
validate <- function(text, vocabularies = character(), layer = "semantic",
                     severities = character(), format = NULL) {
  if (!inherits(vocabularies, "mztabm_vocabularies")) {
    if (!is.character(vocabularies) || anyNA(vocabularies)) {
      stop("`vocabularies` must be a character vector without NA or an `mztabm_vocabularies` object", call. = FALSE)
    }
    vocabularies <- enc2utf8(vocabularies)
  }
  layer <- check_scalar_string(layer, "layer")
  if (!is.character(severities) || anyNA(severities)) {
    stop("`severities` must be a named character vector without NA", call. = FALSE)
  }
  if (length(severities)) {
    codes <- names(severities)
    if (is.null(codes) || anyNA(codes) || any(!nzchar(codes))) {
      stop("`severities` must be a named character vector with non-empty, non-NA names", call. = FALSE)
    }
    codes <- enc2utf8(codes)
    levels <- enc2utf8(unname(severities))
  } else {
    codes <- character()
    levels <- character()
  }
  columns <- mztabm_validate(as_text(text), vocabularies, layer, codes, levels, check_format(format))
  as.data.frame(columns, stringsAsFactors = FALSE)
}

#' Parse an mzTab-M document into structured tables
#'
#' @inheritParams validate
#' @param validate Logical; when `FALSE`, no findings are returned. The data is the same.
#' @return A list with `metadata` (`key`/`value` data frame), `sml`, `smf`,
#'   `sme` (data frames or `NULL`), `comments` (character vector), and
#'   `findings` (data frame).
#' @export
read_mztab <- function(text, format = NULL, validate = TRUE) {
  as_doc_list(mztabm_read(as_text(text), check_format(format), isTRUE(validate)))
}

#' Read and parse an mzTab-M file from disk
#'
#' @param path Path to an mzTab-M TSV or JSON file.
#' @param format `"tsv"`, `"json"`, or `NULL` to detect it.
#' @param validate Logical; when `FALSE`, no findings are returned. The data is the same.
#' @return Same structure as [read_mztab()].
#' @export
read_mztab_file <- function(path, format = NULL, validate = TRUE) {
  as_doc_list(mztabm_read_file(check_scalar_string(path, "path"), check_format(format), isTRUE(validate)))
}

#' Write a structured mzTab-M document to a TSV or JSON string
#'
#' @param metadata Data frame with `key` and `value` columns, or named character vector.
#' @param sml,smf,sme Optional data frames (or named lists) for the three tables.
#' @param comments,trailing_comments Character vectors of `COM` comment bodies.
#' @param format `"tsv"` or `"json"`.
#' @param base Optional base TSV document (string or raw vector) for lossless merge.
#' @return The serialized document as one string.
#' @export
write_mztab <- function(metadata, sml = NULL, smf = NULL, sme = NULL,
                        comments = character(), trailing_comments = character(),
                        format = "tsv", base = NULL) {
  m <- prepare_metadata(metadata)
  mztabm_write(
    m$keys, m$values,
    prepare_table(sml, "sml"),
    prepare_table(smf, "smf"),
    prepare_table(sme, "sme"),
    enc2utf8(as.character(comments)),
    enc2utf8(as.character(trailing_comments)),
    check_scalar_string(format, "format"),
    if (is.null(base)) NULL else as_text(base)
  )
}

#' Stream a structured mzTab-M document directly to a file on disk
#'
#' @param path Output file path.
#' @inheritParams write_mztab
#' @return Invisibly `TRUE` on success.
#' @export
write_mztab_file <- function(path, metadata, sml = NULL, smf = NULL, sme = NULL,
                             comments = character(), trailing_comments = character(),
                             format = "tsv", base = NULL) {
  m <- prepare_metadata(metadata)
  invisible(mztabm_write_file(
    check_scalar_string(path, "path"),
    m$keys, m$values,
    prepare_table(sml, "sml"),
    prepare_table(smf, "smf"),
    prepare_table(sme, "sme"),
    enc2utf8(as.character(comments)),
    enc2utf8(as.character(trailing_comments)),
    check_scalar_string(format, "format"),
    if (is.null(base)) NULL else as_text(base)
  ))
}

#' Parse an mzTab-M parameter string
#'
#' @param text Parameter string such as `"[MS, MS:1001477, SpectraST, 1.0]"`.
#' @return A named list with `cv_label`, `accession`, `name`, and `value`.
#' @export
parse_param <- function(text) {
  mztabm_parse_param(check_scalar_string(text, "text"))
}

#' Format a CV or user parameter into canonical mzTab-M syntax
#'
#' @param name Parameter name.
#' @param cv_label,accession Optional CV label and accession (both or neither).
#' @param value Optional parameter value.
#' @return Canonical parameter string.
#' @export
format_param <- function(name, cv_label = NULL, accession = NULL, value = NULL) {
  mztabm_format_param(
    check_scalar_string(name, "name"),
    check_opt_string(cv_label, "cv_label"),
    check_opt_string(accession, "accession"),
    check_opt_string(value, "value")
  )
}

#' Convert an mzTab-M document between TSV and JSON
#'
#' @inheritParams validate
#' @param to `"tsv"` or `"json"`.
#' @param lossy Drop what the specification does not define instead of
#'   failing.
#' @return The converted document, as one string.
#' @export
convert <- function(text, to, lossy = FALSE, format = NULL) {
  to <- check_scalar_string(to, "to")
  if (!is.logical(lossy) || length(lossy) != 1L || is.na(lossy)) {
    stop("`lossy` must be TRUE or FALSE", call. = FALSE)
  }
  mztabm_convert(as_text(text), to, lossy, check_format(format))
}

#' The canonical form of an mzTab-M document, in its own format
#'
#' @inheritParams validate
#' @return The canonical document, as one string.
#' @export
canonical <- function(text, format = NULL) {
  mztabm_canonical(as_text(text), check_format(format))
}

#' Summarise an mzTab-M document
#'
#' @inheritParams validate
#' @return A named list with 15 entries: character scalars `version`, `id`,
#'   `title`, `profile` (`NA_character_` when missing), and `tables_profile`
#'   (inferred profile or prohibited combination string); count scalars
#'   `ms_runs`, `assays`, `study_variables`, `samples`, `cvs`,
#'   `reader_findings`, and `reader_errors`; and row counts `sml_rows`,
#'   `smf_rows`, and `sme_rows` (`NA_integer_` when a table is absent).
#' @export
inspect <- function(text, format = NULL) {
  mztabm_inspect(as_text(text), check_format(format))
}

#' The finding codes
#'
#' @return A data frame: `code`, `layer`, `requirement`, `summary`, `spec`.
#' @export
codes <- function() as.data.frame(mztabm_codes(), stringsAsFactors = FALSE)

#' The pinned mzTab-M specification commit
#'
#' @return The commit hash, as one string.
#' @export
spec_commit <- function() mztabm_spec_commit()

#' The pinned mzTab-M specification version
#'
#' @return The specification version, as one string.
#' @export
spec_version <- function() mztabm_spec_version()

#' Pre-parse OBO 1.4 vocabularies for repeated validation
#'
#' @param text OBO 1.4 texts (such as the contents of `psi-ms.obo`) as a
#'   character vector without `NA`.
#' @return An `mztabm_vocabularies` object reusable in [validate()] and
#'   [vocabulary_size()].
#' @export
vocabularies <- function(text = character()) {
  if (!is.character(text) || anyNA(text)) {
    stop("`text` must be a character vector without NA", call. = FALSE)
  }
  structure(mztabm_vocabularies(enc2utf8(text)), class = "mztabm_vocabularies")
}

#' @export
length.mztabm_vocabularies <- function(x) {
  mztabm_vocabularies_len(x)
}

#' @export
print.mztabm_vocabularies <- function(x, ...) {
  cat(sprintf(
    "<mztabm_vocabularies: %s vocabularies, %s terms>\n",
    length(x), vocabulary_size(x)
  ))
  invisible(x)
}

#' Count terms in an OBO 1.4 vocabulary or [vocabularies()] object
#'
#' @param text OBO 1.4 text as one non-NA string, or a pre-parsed
#'   [vocabularies()] object.
#' @return The number of unique terms parsed from `text` or held in the
#'   [vocabularies()] object.
#' @export
vocabulary_size <- function(text) {
  if (inherits(text, "mztabm_vocabularies")) {
    return(mztabm_vocabulary_size(text))
  }
  mztabm_vocabulary_size(check_scalar_string(text, "text"))
}
