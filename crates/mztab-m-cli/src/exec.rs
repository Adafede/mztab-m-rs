//! Subcommand execution via [`mztab_m_api`].

use core::fmt::Write as _;

use mztab_m_api::{Findings, Format, Layer, Parsed, Severity, Stripped, Vocabularies};

use super::args::{Action, Command, ConvertOpts, FmtOpts, Source, ValidateOpts};
use super::{FINDINGS, Failure, Io, OK};

struct Loaded<'a> {
    file: &'a str,
    bytes: &'a [u8],
    format: Format,
    parsed: Parsed<'a>,
}

fn read_bytes(path: &str, io: &mut dyn Io) -> Result<Vec<u8>, Failure> {
    io.read(path)
        .map_err(|e| Failure::Failed(format!("cannot read `{path}`: {e}")))
}

fn load_single<T>(
    source: &Source,
    io: &mut dyn Io,
    f: impl FnOnce(&mut Loaded<'_>, &mut dyn Io) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let file = source.files.first().map_or("", String::as_str);
    let bytes = read_bytes(file, io)?;
    let format = source.input.unwrap_or_else(|| Format::sniff(file, &bytes));
    let parsed = mztab_m_api::read_borrowed(&bytes, format);
    let mut loaded = Loaded {
        file,
        bytes: &bytes,
        format,
        parsed,
    };
    f(&mut loaded, io)
}

pub(crate) fn execute(cmd: &Command, io: &mut dyn Io) -> Result<u8, Failure> {
    match &cmd.action {
        Action::Validate(opts) => run_validate_batch(&cmd.source, opts, io),
        Action::Fmt(opts) => load_single(&cmd.source, io, |loaded, io| run_fmt(loaded, opts, io)),
        Action::Convert(opts) => load_single(&cmd.source, io, |loaded, io| {
            run_convert(&mut loaded.parsed, opts, io)
        }),
        Action::Inspect { output_json } => load_single(&cmd.source, io, |loaded, io| {
            run_inspect(&loaded.parsed, *output_json, io)
        }),
    }
}

fn write_output(path: &str, text: &str, io: &mut dyn Io) -> Result<(), Failure> {
    io.write(path, text)
        .map_err(|e| Failure::Failed(format!("cannot write `{path}`: {e}")))
}

fn load_vocabularies(opts: &ValidateOpts, io: &mut dyn Io) -> Result<Vocabularies, Failure> {
    if opts.settings.layer < Layer::Semantic || opts.cv.is_empty() {
        return Ok(Vocabularies::empty());
    }
    let mut texts = Vec::with_capacity(opts.cv.len());
    for path in &opts.cv {
        let bytes = read_bytes(path, io)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| Failure::Failed(format!("cannot read `{path}`: not valid UTF-8")))?;
        texts.push(text);
    }
    let obo: Vec<&str> = texts.iter().map(String::as_str).collect();
    Ok(Vocabularies::parse(&obo))
}

fn fails_on(fail_on: Option<Severity>, errors: usize, warnings: usize, infos: usize) -> bool {
    fail_on.is_some_and(|level| match level {
        Severity::Error => errors > 0,
        Severity::Warning => errors > 0 || warnings > 0,
        Severity::Info => errors > 0 || warnings > 0 || infos > 0,
    })
}

fn format_human_findings(
    prefix: Option<&str>,
    findings: &Findings,
    out: &mut String,
) -> (usize, usize, usize) {
    let (mut errors, mut warnings, mut infos) = (0_usize, 0_usize, 0_usize);
    for f in findings {
        if let Some(file) = prefix {
            let _ = writeln!(out, "{file}: {f}").ok();
        } else {
            let _ = writeln!(out, "{f}").ok();
        }
        match f.severity {
            Severity::Error => errors += 1,
            Severity::Warning => warnings += 1,
            Severity::Info => infos += 1,
        }
    }
    (errors, warnings, infos)
}

fn run_validate_batch(
    source: &Source,
    opts: &ValidateOpts,
    io: &mut dyn Io,
) -> Result<u8, Failure> {
    let vocab = load_vocabularies(opts, io)?;
    let multi = source.files.len() > 1;
    let mut any_failing = false;
    let mut json_results: Vec<(&str, Findings)> = if multi && opts.output_json {
        Vec::with_capacity(source.files.len())
    } else {
        Vec::new()
    };

    for file in &source.files {
        let bytes = read_bytes(file, io)?;
        let format = source.input.unwrap_or_else(|| Format::sniff(file, &bytes));
        let parsed = mztab_m_api::read_borrowed(&bytes, format);
        let findings = mztab_m_api::validate_with(&parsed, &opts.settings, &vocab);
        if opts.output_json {
            let failing = opts
                .fail_on
                .is_some_and(|level| findings.iter().any(|f| f.severity >= level));
            any_failing |= failing;
            if multi {
                json_results.push((file.as_str(), findings));
            } else {
                let mut out = mztab_m_api::findings_json(&findings);
                out.push('\n');
                io.out(&out).map_err(Failure::Failed)?;
            }
        } else {
            let mut out = String::new();
            let prefix = multi.then_some(file.as_str());
            let (errors, warnings, infos) = format_human_findings(prefix, &findings, &mut out);
            io.out(&out).map_err(Failure::Failed)?;
            if multi {
                io.err(&format!(
                    "{file}: {errors} errors, {warnings} warnings, {infos} infos\n"
                ));
            } else {
                io.err(&format!(
                    "{errors} errors, {warnings} warnings, {infos} infos\n"
                ));
            }
            any_failing |= fails_on(opts.fail_on, errors, warnings, infos);
        }
    }

    if multi && opts.output_json {
        let entries: Vec<(&str, &Findings)> = json_results
            .iter()
            .map(|(file, findings)| (*file, findings))
            .collect();
        let mut out = mztab_m_api::batch_findings_json(&entries);
        out.push('\n');
        io.out(&out).map_err(Failure::Failed)?;
    }
    Ok(if any_failing { FINDINGS } else { OK })
}

fn append_json_newline(text: &mut String, format: Format) {
    if format == Format::Json {
        text.push('\n');
    }
}

fn run_fmt(loaded: &Loaded<'_>, opts: &FmtOpts, io: &mut dyn Io) -> Result<u8, Failure> {
    let (mut text, _) = mztab_m_api::write(&loaded.parsed.mztab, loaded.format, false)
        .map_err(|e| Failure::Failed(e.to_string()))?;
    append_json_newline(&mut text, loaded.format);
    if opts.check {
        if text.as_bytes() == loaded.bytes {
            return Ok(OK);
        }
        io.err(&format!("{}: not in canonical form\n", loaded.file));
        return Ok(FINDINGS);
    }
    write_output(&opts.output, &text, io)?;
    Ok(OK)
}

fn run_convert(
    parsed: &mut Parsed<'_>,
    opts: &ConvertOpts,
    io: &mut dyn Io,
) -> Result<u8, Failure> {
    let dropped = if opts.lossy {
        parsed.mztab.strip_unknown()
    } else {
        Stripped::default()
    };
    let (mut text, _) = mztab_m_api::write(&parsed.mztab, opts.to, false)
        .map_err(|e| Failure::Failed(e.to_string()))?;
    append_json_newline(&mut text, opts.to);
    if dropped != Stripped::default() {
        io.err(&format!(
            "dropped {} unknown metadata lines, {} unknown columns, {} cells\n",
            dropped.metadata, dropped.columns, dropped.cells
        ));
    }
    write_output(&opts.output, &text, io)?;
    Ok(OK)
}

fn run_inspect(parsed: &Parsed<'_>, output_json: bool, io: &mut dyn Io) -> Result<u8, Failure> {
    let out = if output_json {
        let mut s = mztab_m_api::facts_json(parsed);
        s.push('\n');
        s
    } else {
        let mut out = String::new();
        for (key, value) in mztab_m_api::facts(parsed) {
            let _ = writeln!(out, "{key}: {value}").ok();
        }
        out
    };
    io.out(&out).map(|()| OK).map_err(Failure::Failed)
}
