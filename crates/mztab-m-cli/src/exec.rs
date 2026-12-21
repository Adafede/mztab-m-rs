//! Subcommand execution via [`mztab_m_api`].

use core::fmt::Write as _;

use mztab_m_api::{Format, Parsed, Severity, Stripped};

use super::args::{Action, Command, ConvertOpts, FmtOpts, ValidateOpts};
use super::{FINDINGS, Failure, Io, OK};

struct Loaded<'a> {
    file: &'a str,
    bytes: &'a [u8],
    format: Format,
    parsed: Parsed<'a>,
}

pub(crate) fn execute(cmd: &Command, io: &mut dyn Io) -> Result<u8, Failure> {
    let bytes = io
        .read(&cmd.source.file)
        .map_err(|e| Failure::Failed(format!("cannot read `{}`: {e}", cmd.source.file)))?;
    let format = cmd
        .source
        .input
        .unwrap_or_else(|| Format::sniff(&cmd.source.file, &bytes));
    let parsed = mztab_m_api::read_borrowed(&bytes, format);
    let mut loaded = Loaded {
        file: &cmd.source.file,
        bytes: &bytes,
        format,
        parsed,
    };
    match &cmd.action {
        Action::Validate(opts) => run_validate(&loaded.parsed, opts, io),
        Action::Fmt(opts) => run_fmt(&loaded, opts, io),
        Action::Convert(opts) => run_convert(&mut loaded.parsed, opts, io),
        Action::Inspect { output_json } => run_inspect(&loaded.parsed, *output_json, io),
    }
}

fn write_output(path: &str, text: &str, io: &mut dyn Io) -> Result<(), Failure> {
    io.write(path, text)
        .map_err(|e| Failure::Failed(format!("cannot write `{path}`: {e}")))
}

fn run_validate(parsed: &Parsed<'_>, opts: &ValidateOpts, io: &mut dyn Io) -> Result<u8, Failure> {
    let mut texts = Vec::new();
    if opts.settings.layer >= mztab_m_api::Layer::Semantic {
        for path in &opts.cv {
            let bytes = io
                .read(path)
                .map_err(|e| Failure::Failed(format!("cannot read `{path}`: {e}")))?;
            let text = String::from_utf8(bytes)
                .map_err(|_| Failure::Failed(format!("cannot read `{path}`: not valid UTF-8")))?;
            texts.push(text);
        }
    }
    let obo: Vec<&str> = texts.iter().map(String::as_str).collect();
    let findings = mztab_m_api::validate(parsed, &opts.settings, &obo);
    let failing = if opts.output_json {
        let mut out = mztab_m_api::findings_json(&findings);
        out.push('\n');
        io.out(&out).map_err(Failure::Failed)?;
        opts.fail_on
            .is_some_and(|level| findings.iter().any(|f| f.severity >= level))
    } else {
        let mut out = String::new();
        let (mut errors, mut warnings, mut infos) = (0_usize, 0_usize, 0_usize);
        for f in &findings {
            let _ = writeln!(out, "{f}").ok();
            match f.severity {
                Severity::Error => errors += 1,
                Severity::Warning => warnings += 1,
                Severity::Info => infos += 1,
            }
        }
        io.out(&out).map_err(Failure::Failed)?;
        io.err(&format!(
            "{errors} errors, {warnings} warnings, {infos} infos\n"
        ));
        opts.fail_on.is_some_and(|level| match level {
            Severity::Error => errors > 0,
            Severity::Warning => errors > 0 || warnings > 0,
            Severity::Info => errors > 0 || warnings > 0 || infos > 0,
        })
    };
    Ok(if failing { FINDINGS } else { OK })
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
