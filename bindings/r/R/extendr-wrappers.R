# The registered Rust routines (see src/rust/src/lib.rs). Each returns
# list(value, error); `unwrap()` raises the error as an R error.
#' @useDynLib mztabm, .registration = TRUE
NULL

unwrap <- function(outcome) {
  if (!is.null(outcome$error)) stop(outcome$error, call. = FALSE)
  outcome$value
}

mztabm_validate <- function(text, vocabularies, layer, severity_codes, severity_levels, format) {
  unwrap(.Call(wrap__mztabm_validate, text, vocabularies, layer, severity_codes, severity_levels, format))
}
mztabm_read <- function(text, format, validate) {
  unwrap(.Call(wrap__mztabm_read, text, format, validate))
}
mztabm_read_file <- function(path, format, validate) {
  unwrap(.Call(wrap__mztabm_read_file, path, format, validate))
}
mztabm_write <- function(meta_keys, meta_values, sml, smf, sme, comments, trailing_comments, format, base) {
  unwrap(.Call(wrap__mztabm_write, meta_keys, meta_values, sml, smf, sme, comments, trailing_comments, format, base))
}
mztabm_write_file <- function(path, meta_keys, meta_values, sml, smf, sme, comments, trailing_comments, format, base) {
  unwrap(.Call(wrap__mztabm_write_file, path, meta_keys, meta_values, sml, smf, sme, comments, trailing_comments, format, base))
}
mztabm_parse_param <- function(text) unwrap(.Call(wrap__mztabm_parse_param, text))
mztabm_format_param <- function(name, cv_label, accession, value) {
  unwrap(.Call(wrap__mztabm_format_param, name, cv_label, accession, value))
}
mztabm_convert <- function(text, to, lossy, format) {
  unwrap(.Call(wrap__mztabm_convert, text, to, lossy, format))
}
mztabm_canonical <- function(text, format) unwrap(.Call(wrap__mztabm_canonical, text, format))
mztabm_inspect <- function(text, format) unwrap(.Call(wrap__mztabm_inspect, text, format))
mztabm_codes <- function() .Call(wrap__mztabm_codes)
mztabm_spec_commit <- function() .Call(wrap__mztabm_spec_commit)
mztabm_spec_version <- function() .Call(wrap__mztabm_spec_version)
mztabm_vocabularies <- function(vocabularies) {
  unwrap(.Call(wrap__mztabm_vocabularies, vocabularies))
}
mztabm_vocabularies_len <- function(vocabularies) {
  unwrap(.Call(wrap__mztabm_vocabularies_len, vocabularies))
}
mztabm_vocabulary_size <- function(text) unwrap(.Call(wrap__mztabm_vocabulary_size, text))
