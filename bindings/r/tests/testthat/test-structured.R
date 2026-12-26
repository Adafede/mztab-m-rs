test_that("param parse and format roundtrip", {
  s <- format_param("SpectraST", cv_label = "MS", accession = "MS:1001477", value = "1.0")
  expect_identical(s, "[MS, MS:1001477, SpectraST, 1.0]")
  p <- parse_param(s)
  expect_identical(p$cv_label, "MS")
  expect_identical(p$accession, "MS:1001477")
  expect_identical(p$name, "SpectraST")
  expect_identical(p$value, "1.0")
  expect_identical(format_param("a, b", value = "x"), '[, , "a, b", x]')
  expect_error(format_param("bad", cv_label = "MS"))
  expect_error(parse_param("not-a-param"))
})

test_that("vocabularies handle reuses parsed OBO", {
  obo <- paste(
    "format-version: 1.2",
    "ontology: ms",
    "[Term]",
    "id: MS:1000133",
    "name: collision-induced dissociation",
    'synonym: "CID" EXACT []',
    sep = "\n"
  )
  vh <- vocabularies(obo)
  doc <- paste(
    "MTD\tmzTab-version\t2.1.0-M",
    "MTD\tmzTab-profile\tM+S",
    "MTD\tmzTab-ID\tR1",
    "MTD\tcv[1]-label\tMS",
    "MTD\tcv[1]-full_name\tPSI-MS",
    "MTD\tcv[1]-version\tunknown",
    "MTD\tcv[1]-uri\thttps://purl.obolibrary.org/obo/ms.obo",
    "MTD\tms_run[1]-fragmentation_method[1]\t[MS, MS:1000133, CID, ]",
    sep = "\n"
  )
  f <- validate(doc, vocabularies = vh)
  expect_false("MZT-X005" %in% f$code)
})

test_that("write_mztab, read_mztab, file helpers, and base merge work", {
  meta <- data.frame(
    key = c("mzTab-version", "mzTab-profile", "mzTab-ID"),
    value = c("2.1.0-M", "M+S+F", "R-1"),
    stringsAsFactors = FALSE
  )
  sml <- data.frame(
    SML_ID = c("1", "2"),
    chemical_name = c("Glucose", NA_character_),
    theoretical_neutral_mass = c("180.0634", "200.5"),
    stringsAsFactors = FALSE
  )
  tsv <- write_mztab(meta, sml = sml, comments = "hdr", trailing_comments = "trl")
  expect_true(grepl("COM\thdr\n", tsv, fixed = TRUE))
  expect_true(grepl("COM\ttrl\n", tsv, fixed = TRUE))

  parsed <- read_mztab(tsv)
  expect_identical(parsed$comments, c("hdr", "trl"))
  expect_identical(parsed$sml$chemical_name, c("Glucose", NA_character_))

  tmp <- tempfile(fileext = ".mztab")
  on.exit(unlink(tmp), add = TRUE)
  expect_true(write_mztab_file(tmp, meta, sml = sml, comments = "file"))
  rt <- read_mztab_file(tmp)
  expect_identical(rt$comments, "file")
  expect_identical(rt$sml$SML_ID, c("1", "2"))

  merged <- write_mztab(c(title = "Updated"), base = tsv)
  expect_true(grepl("MTD\ttitle\tUpdated\n", merged, fixed = TRUE))
})

test_that("validate = FALSE and typed double/integer columns work", {
  meta <- data.frame(
    key = c("mzTab-version", "mzTab-profile", "mzTab-ID"),
    value = c("2.1.0-M", "M+S", "FAST-R"),
    stringsAsFactors = FALSE
  )
  sml <- data.frame(
    SML_ID = c(1L, 2L, NA_integer_),
    exp_mass_to_charge = c(100.5, NA_real_, 0.0),
    chemical_name = c("A", NA_character_, "C"),
    stringsAsFactors = FALSE
  )
  tsv <- write_mztab(meta, sml = sml, comments = "hdr")
  expect_true(grepl("SML\t1\t100.5\tA\n", tsv, fixed = TRUE))
  expect_true(grepl("SML\t2\tnull\tnull\n", tsv, fixed = TRUE))
  expect_true(grepl("SML\tnull\t0\tC\n", tsv, fixed = TRUE))

  fast <- read_mztab(tsv, validate = FALSE)
  expect_identical(nrow(fast$findings), 0L)
  expect_identical(fast$comments, "hdr")
  expect_identical(fast$sml$SML_ID, c("1", "2", NA_character_))
  expect_identical(fast$sml$exp_mass_to_charge, c("100.5", NA_character_, "0"))
})

test_that("NaN is written as NaN, NA as null, and infinity is an error", {
  meta <- data.frame(key = "mzTab-version", value = "2.1.0-M", stringsAsFactors = FALSE)
  smf <- data.frame(SMF_ID = 1:2, exp_mass_to_charge = c(NaN, NA_real_))
  expect_true(grepl("SMF\t1\tNaN\nSMF\t2\tnull\n", write_mztab(meta, smf = smf), fixed = TRUE))
  json <- write_mztab(meta, smf = smf, format = "json")
  expect_identical(read_mztab(json)$smf$exp_mass_to_charge, c("NaN", NA_character_))
  for (x in c(Inf, -Inf)) {
    smf <- data.frame(SMF_ID = 1L, exp_mass_to_charge = x)
    expect_error(write_mztab(meta, smf = smf), "infinite")
    expect_error(write_mztab(meta, smf = smf, format = "json"), "infinite")
  }
})

test_that("validate = FALSE returns the data of validate = TRUE", {
  tsv <- "MTD\tmzTab-version\t2.1.0-M\nSMH\tSML_ID\tchemical_name\tbest_id_confidence_value\nSML\t1\t\t 0.5 \n"
  checked <- read_mztab(tsv)
  unchecked <- read_mztab(tsv, validate = FALSE)
  expect_gt(nrow(checked$findings), 0L)
  expect_identical(nrow(unchecked$findings), 0L)
  expect_identical(unchecked$sml, checked$sml)
  expect_identical(unchecked$metadata, checked$metadata)
})

test_that("write_mztab_file surfaces mid-stream I/O errors", {
  skip_if_not(file.exists("/dev/full"))
  meta <- data.frame(key = c("mzTab-version", "mzTab-ID"), value = c("2.1.0-M", "IO"), stringsAsFactors = FALSE)
  sml <- data.frame(SML_ID = seq_len(50000L))
  err <- tryCatch(
    {
      write_mztab_file("/dev/full", meta, sml = sml, format = "tsv")
      NULL
    },
    error = conditionMessage
  )
  expect_false(is.null(err))
  expect_false(grepl("the output failed", err, fixed = TRUE))
})

test_that("write_mztab serializes factor and Date columns as text rather than raw codes", {
  meta <- data.frame(key = c("mzTab-version", "mzTab-ID"), value = c("2.1.0-M", "S3"), stringsAsFactors = FALSE)
  sml <- data.frame(
    SML_ID = 1:2,
    chemical_name = factor(c("Glucose", "Caffeine")),
    opt_global_date = as.Date(c("2026-01-01", NA)),
    stringsAsFactors = FALSE
  )
  tsv <- write_mztab(meta, sml = sml)
  expect_true(grepl("SML\t1\tGlucose\t2026-01-01\n", tsv, fixed = TRUE))
  expect_true(grepl("SML\t2\tCaffeine\tnull\n", tsv, fixed = TRUE))
})

test_that("write_mztab preserves literal string NA distinct from NA_character_", {
  meta <- data.frame(key = c("mzTab-version", "mzTab-ID"), value = c("2.1.0-M", "NA-STR"), stringsAsFactors = FALSE)
  sml <- data.frame(
    SML_ID = 1:2,
    chemical_name = c("NA", NA_character_),
    stringsAsFactors = FALSE
  )
  tsv <- write_mztab(meta, sml = sml)
  expect_true(grepl("SML\t1\tNA\n", tsv, fixed = TRUE))
  expect_true(grepl("SML\t2\tnull\n", tsv, fixed = TRUE))
  js <- write_mztab(meta, sml = sml, format = "json")
  expect_identical(read_mztab(js, format = "json")$sml$chemical_name, c("NA", NA_character_))
})
