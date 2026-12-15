//! Output sinks: FNV-1a fingerprinting, verbatim source comparison, and checked TSV emission.

use core::fmt;

use super::error::WriteError;
use crate::model::layout::LineEnding;
use crate::tsv::splitter::Splitter;

/// FNV-1a over everything written: the fingerprint of a line's canonical
/// form, recorded by the reader and checked by the writer.
#[derive(Debug)]
pub(crate) struct Fingerprint(u64);

impl Fingerprint {
    pub(crate) const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub(crate) const fn finish(&self) -> u64 {
        self.0
    }
}

impl fmt::Write for Fingerprint {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for byte in s.bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        Ok(())
    }
}

/// Compares what is written with a source line and fingerprints it.
///
/// The fingerprint is only needed for a line that does not match (it is
/// stored with the verbatim text), so hashing is deferred: while the output
/// still matches, only the matched length is tracked. At the first
/// mismatch the matched prefix, which equals what was written, is hashed
/// and every later write is hashed as it comes.
#[derive(Debug)]
pub(crate) struct Compare<'s> {
    source: &'s str,
    /// How much of `source` the output has matched so far.
    matched: usize,
    /// Set at the first mismatch: the fingerprint of everything written.
    diverged: Option<Fingerprint>,
}

impl<'s> Compare<'s> {
    pub(crate) const fn new(source: &'s str) -> Self {
        Self {
            source,
            matched: 0,
            diverged: None,
        }
    }

    /// Whether everything written so far equals the whole source line.
    pub(crate) const fn matched(&self) -> bool {
        self.diverged.is_none() && self.matched == self.source.len()
    }

    /// The fingerprint of everything written.
    pub(crate) fn fingerprint(&self) -> u64 {
        self.diverged.as_ref().map_or_else(
            || hash(self.source.get(..self.matched).unwrap_or_default()),
            Fingerprint::finish,
        )
    }
}

/// The fingerprint of `text` alone.
fn hash(text: &str) -> u64 {
    let mut fingerprint = Fingerprint::new();
    // Hashing into a `Fingerprint` cannot fail.
    let _ = fmt::Write::write_str(&mut fingerprint, text).ok();
    fingerprint.finish()
}

impl fmt::Write for Compare<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if let Some(fingerprint) = &mut self.diverged {
            return fingerprint.write_str(s);
        }
        let rest = self.source.get(self.matched..).unwrap_or_default();
        if rest.starts_with(s) {
            self.matched += s.len();
            return Ok(());
        }
        let mut fingerprint = Fingerprint::new();
        fingerprint.write_str(self.source.get(..self.matched).unwrap_or_default())?;
        fingerprint.write_str(s)?;
        self.diverged = Some(fingerprint);
        Ok(())
    }
}

/// The output, with the line being written (for error locations) and,
/// inside a list, the reader's list splitter.
pub(crate) struct Out<'o> {
    sink: &'o mut dyn fmt::Write,
    line: u32,
    /// Whether the text written on this line so far ends with `\r`.
    after_cr: bool,
    /// Inside a list: how the reader will split what is written.
    list: Option<Splitter>,
    /// An error raised while formatting through `fmt::Write`.
    failed: Option<WriteError>,
}

impl<'o> Out<'o> {
    pub(crate) fn new(out: &'o mut dyn fmt::Write) -> Self {
        Self {
            sink: out,
            line: 1,
            after_cr: false,
            list: None,
            failed: None,
        }
    }

    /// Writes text. Inside a list, a `|` that the reader would take as a
    /// separator is refused.
    pub(crate) fn str(&mut self, text: &str) -> Result<(), WriteError> {
        if let Some(splitter) = &mut self.list
            && text.bytes().any(|b| splitter.step(b))
        {
            return Err(self.fail("a list item containing `|`"));
        }
        if let Some(last) = text.as_bytes().last() {
            self.after_cr = *last == b'\r';
        }
        Ok(self.sink.write_str(text)?)
    }

    /// Writes a value's `Display` form, through [`Out::str`].
    pub(super) fn display(&mut self, value: &dyn fmt::Display) -> Result<(), WriteError> {
        if fmt::write(self, format_args!("{value}")).is_ok() {
            return Ok(());
        }
        Err(self.failed.take().unwrap_or(WriteError::Fmt))
    }

    /// Writes the `|` between two list items.
    pub(super) fn separator(&mut self) -> Result<(), WriteError> {
        if self.list.is_some_and(|splitter| !splitter.at_rest()) {
            return Err(self.fail("a list item that leaves `[` or `\"` open"));
        }
        self.after_cr = false;
        Ok(self.sink.write_str("|")?)
    }

    pub(super) const fn fail(&self, reason: &'static str) -> WriteError {
        WriteError::Unwritable {
            line: self.line,
            reason,
        }
    }

    /// Raw text that must stay in one cell. A `\r` is allowed inside a
    /// line, not at its end (see [`Out::ending`]).
    pub(super) fn checked(&mut self, text: &str) -> Result<(), WriteError> {
        if let Some(reason) = super::render::bad_raw_reason(text, false) {
            return Err(self.fail(reason));
        }
        self.str(text)
    }

    pub(super) fn ending(&mut self, ending: LineEnding) -> Result<(), WriteError> {
        if self.after_cr && ending == LineEnding::Lf {
            return Err(self.fail("a line ending in `\\r`, which reads back as a CRLF ending"));
        }
        let text = match ending {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
            LineEnding::None => "",
        };
        if ending != LineEnding::None {
            self.line = self.line.saturating_add(1);
        }
        self.str(text)
    }

    pub(super) fn with_list(
        &mut self,
        brackets: bool,
        write: impl FnOnce(&mut Self) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let outer = self.list.replace(Splitter::new(brackets));
        let res = write(self);
        self.list = outer;
        res
    }
}

impl fmt::Write for Out<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.str(s).map_err(|error| {
            self.failed = Some(error);
            fmt::Error
        })
    }
}
