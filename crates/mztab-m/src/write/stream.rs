//! Zero-DOM streaming TSV writer ([`TsvWriter`] and [`TableWriter`]).

use alloc::vec::Vec;
use core::fmt;
use core::marker::PhantomData;

use super::error::WriteError;
use super::line::{header_line, metadata_line, row_line, unknown_line};
use super::sink::Out;
use crate::meta::key::MtdKey;
use crate::model::layout::LineEnding;
use crate::model::meta_value::ValueRef;
use crate::model::metadata::Metadata;
use crate::model::rows::{SmeRow, SmfRow, SmlRow};
use crate::model::table::{Header, SmeColumn, SmfColumn, SmlColumn};
use crate::tsv::table::{Slot, slots};
use crate::value::text::Raw;
use crate::vocab::section::TableSection;

/// Streams canonical mzTab-M TSV lines directly to a [`core::fmt::Write`] sink
/// without allocating a full [`MzTab`](crate::MzTab) DOM.
#[derive(Debug)]
pub struct TsvWriter<W> {
    out: W,
    line: u32,
}

/// Gives an unwritable-value error the number of the line being written.
const fn at_line(error: WriteError, line: u32) -> WriteError {
    match error {
        WriteError::Unwritable { reason, .. } => WriteError::Unwritable { line, reason },
        WriteError::Fmt => WriteError::Fmt,
    }
}

impl<W: fmt::Write> TsvWriter<W> {
    /// Creates a new streaming TSV writer wrapping `out`.
    #[must_use]
    pub const fn new(out: W) -> Self {
        Self { out, line: 1 }
    }

    /// Consumes the writer and returns the underlying sink.
    #[must_use]
    pub fn into_inner(self) -> W {
        self.out
    }

    fn with_out(
        &mut self,
        f: impl FnOnce(&mut Out<'_>) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let mut out = Out::new(&mut self.out);
        let res = f(&mut out);
        let line = self.line;
        self.line = self.line.saturating_add(1);
        res.map_err(|e| at_line(e, line))
    }

    /// Writes all populated entries of `metadata` in canonical field-reference order.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] if any value cannot round-trip or the sink fails.
    pub fn write_metadata(&mut self, metadata: &Metadata<'_>) -> Result<(), WriteError> {
        for (key, value) in metadata.entries() {
            self.write_metadata_line(key, value)?;
        }
        for (key, value) in &metadata.unknown {
            self.write_unknown_metadata(key, value)?;
        }
        Ok(())
    }

    /// Writes one typed `MTD` metadata line (`MTD\tkey\tvalue\n`).
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] if the value cannot round-trip or the sink fails.
    pub fn write_metadata_line(
        &mut self,
        key: MtdKey,
        value: ValueRef<'_, '_>,
    ) -> Result<(), WriteError> {
        self.with_out(|out| {
            metadata_line(out, key, value)?;
            out.ending(LineEnding::Lf)
        })
    }

    /// Writes one unrecognized `MTD` metadata line (`MTD\tkey\tvalue\n`).
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] if `key` or `value` contains a tab/newline,
    /// ends with `\r`, or the sink fails.
    pub fn write_unknown_metadata(
        &mut self,
        key: &Raw<'_>,
        value: &Raw<'_>,
    ) -> Result<(), WriteError> {
        self.with_out(|out| {
            unknown_line(out, key, value)?;
            out.ending(LineEnding::Lf)
        })
    }

    /// Writes a `COM` comment line (`COM\tbody\n`, or `COM\n` when `body` is empty).
    ///
    /// Internal `\t` characters are allowed in mzTab-M comments; `\n` and
    /// trailing `\r` are rejected with [`WriteError::Unwritable`].
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] if `body` contains `\n`, ends with `\r`, or the
    /// sink fails.
    pub fn write_comment(&mut self, body: &str) -> Result<(), WriteError> {
        self.with_out(|out| {
            if body.contains('\n') {
                return Err(out.fail("a comment containing a line break"));
            }
            out.str("COM")?;
            if !body.is_empty() {
                out.str("\t")?;
                out.str(body)?;
            }
            out.ending(LineEnding::Lf)
        })
    }

    /// Writes a blank separator line (`\n`).
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::Fmt`] if the sink fails.
    pub fn write_blank(&mut self) -> Result<(), WriteError> {
        self.with_out(|out| out.ending(LineEnding::Lf))
    }

    fn start_table<S: Copy + fmt::Display, R>(
        &mut self,
        section: TableSection,
        header: &Header<'_, S>,
    ) -> Result<TableWriter<'_, W, S, R>, WriteError> {
        let row_slots = slots(header);
        self.with_out(|out| {
            header_line(out, section, header)?;
            out.ending(LineEnding::Lf)
        })?;
        Ok(TableWriter {
            writer: self,
            section,
            slots: row_slots,
            _row: PhantomData,
        })
    }

    /// Writes an `SMH` header and returns a [`TableWriter`] for streaming `SML` rows.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] if the header cannot be written or the sink fails.
    pub fn start_sml(
        &mut self,
        header: &Header<'_, SmlColumn>,
    ) -> Result<TableWriter<'_, W, SmlColumn, SmlRow<'static>>, WriteError> {
        self.start_table(TableSection::Sml, header)
    }

    /// Writes an `SFH` header and returns a [`TableWriter`] for streaming `SMF` rows.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] if the header cannot be written or the sink fails.
    pub fn start_smf(
        &mut self,
        header: &Header<'_, SmfColumn>,
    ) -> Result<TableWriter<'_, W, SmfColumn, SmfRow<'static>>, WriteError> {
        self.start_table(TableSection::Smf, header)
    }

    /// Writes an `SEH` header and returns a [`TableWriter`] for streaming `SME` rows.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] if the header cannot be written or the sink fails.
    pub fn start_sme(
        &mut self,
        header: &Header<'_, SmeColumn>,
    ) -> Result<TableWriter<'_, W, SmeColumn, SmeRow<'static>>, WriteError> {
        self.start_table(TableSection::Sme, header)
    }
}

/// Streams rows for a single table section (`SML`, `SMF`, or `SME`) with
/// precomputed header column slots.
#[derive(Debug)]
pub struct TableWriter<'w, W, S, R> {
    writer: &'w mut TsvWriter<W>,
    section: TableSection,
    slots: Vec<Slot<S>>,
    _row: PhantomData<fn(&R)>,
}

macro_rules! impl_write_row {
    ($row:ident, $col:ty) => {
        impl<W: fmt::Write> TableWriter<'_, W, $col, $row<'static>> {
            /// Writes one table row using the header slots captured when this table started.
            ///
            /// # Errors
            ///
            /// Returns [`WriteError`] if any cell cannot round-trip or the sink fails.
            pub fn write_row(&mut self, row: &$row<'_>) -> Result<(), WriteError> {
                let section = self.section;
                let row_slots = &self.slots;
                self.writer.with_out(|out| {
                    row_line(out, section, row_slots, row)?;
                    out.ending(LineEnding::Lf)
                })
            }
        }
    };
}

impl_write_row!(SmlRow, SmlColumn);
impl_write_row!(SmfRow, SmfColumn);
impl_write_row!(SmeRow, SmeColumn);

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use alloc::string::String;
    use alloc::vec;
    use core::fmt;

    use super::TsvWriter;
    use crate::model::metadata::Metadata;
    use crate::model::rows::{SmeRow, SmfRow, SmlRow};
    use crate::model::table::{
        Column, Header, SmeColumn, SmeId, SmfColumn, SmfId, SmlColumn, SmlId,
    };
    use crate::value::cell::Cell;
    use crate::value::text::{Raw, Text};
    use crate::vocab::version::Version;
    use crate::write::error::WriteError;

    #[derive(Debug)]
    struct FailWriter;
    impl fmt::Write for FailWriter {
        fn write_str(&mut self, _s: &str) -> fmt::Result {
            Err(fmt::Error)
        }
    }

    struct CapSink(usize);
    impl fmt::Write for CapSink {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            if s.len() > self.0 {
                return Err(fmt::Error);
            }
            self.0 -= s.len();
            Ok(())
        }
    }

    #[test]
    fn streams_metadata_comments_and_all_tables() {
        let mut w = TsvWriter::new(String::new());
        let mut meta = Metadata {
            version: Some(Cell::Value(Version::V2_1_0)),
            id: Some(Cell::Value(Text::new("S-1").expect("valid id"))),
            ..Metadata::default()
        };
        meta.unknown.push((Raw::new("custom-k"), Raw::new("v")));
        w.write_metadata(&meta).expect("metadata");
        w.write_comment("note\twith\ttab").expect("comment");
        w.write_comment("").expect("empty comment");
        w.write_blank().expect("blank");

        let smh = Header {
            columns: vec![Column::Stable(SmlColumn::SmlId)],
        };
        let mut sml = w.start_sml(&smh).expect("sml");
        sml.write_row(&SmlRow {
            sml_id: Cell::Value(SmlId(1)),
            ..SmlRow::default()
        })
        .expect("sml row");

        let sfh = Header {
            columns: vec![Column::Stable(SmfColumn::SmfId)],
        };
        let mut smf = w.start_smf(&sfh).expect("smf");
        smf.write_row(&SmfRow {
            smf_id: Cell::Value(SmfId(1)),
            ..SmfRow::default()
        })
        .expect("smf row");

        let seh = Header {
            columns: vec![Column::Stable(SmeColumn::SmeId)],
        };
        let mut sme = w.start_sme(&seh).expect("sme");
        sme.write_row(&SmeRow {
            sme_id: Cell::Value(SmeId(1)),
            ..SmeRow::default()
        })
        .expect("sme row");

        let out = w.into_inner();
        assert_eq!(
            out,
            "MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tS-1\nMTD\tcustom-k\tv\nCOM\tnote\twith\ttab\nCOM\n\nSMH\tSML_ID\nSML\t1\nSFH\tSMF_ID\nSMF\t1\nSEH\tSME_ID\nSME\t1\n"
        );
    }

    #[test]
    fn rejects_unwritable_comments_and_propagates_fmt_error() {
        let mut w = TsvWriter::new(String::new());
        assert_eq!(
            w.write_comment("a\nb"),
            Err(WriteError::Unwritable {
                line: 1,
                reason: "a comment containing a line break"
            })
        );
        assert_eq!(
            w.write_comment("bad\r"),
            Err(WriteError::Unwritable {
                line: 2,
                reason: "a line ending in `\\r`, which reads back as a CRLF ending"
            })
        );
        let mut fail = TsvWriter::new(FailWriter);
        assert_eq!(fail.write_blank(), Err(WriteError::Fmt));
        let mut meta = Metadata {
            version: Some(Cell::Value(Version::V2_1_0)),
            ..Metadata::default()
        };
        meta.unknown.push((Raw::new("custom-k"), Raw::new("v")));
        assert_eq!(fail.write_metadata(&meta), Err(WriteError::Fmt));
        assert_eq!(fail.write_comment("hello"), Err(WriteError::Fmt));
        assert_eq!(
            TsvWriter::new(CapSink(3)).write_comment("hello"),
            Err(WriteError::Fmt)
        );
        assert_eq!(
            TsvWriter::new(CapSink(4)).write_comment("hello"),
            Err(WriteError::Fmt)
        );
        let mut unk_only = Metadata::default();
        unk_only.unknown.push((Raw::new("custom-k"), Raw::new("v")));
        assert_eq!(
            TsvWriter::new(FailWriter).write_metadata(&unk_only),
            Err(WriteError::Fmt)
        );
        let smh = Header {
            columns: vec![Column::Stable(SmlColumn::SmlId)],
        };
        assert_eq!(
            TsvWriter::new(FailWriter).start_sml(&smh).expect_err("fmt"),
            WriteError::Fmt
        );
        let mut w1 = TsvWriter::new(CapSink(11));
        let mut summary_tw = w1.start_sml(&smh).expect("hdr");
        assert_eq!(
            summary_tw.write_row(&SmlRow::default()),
            Err(WriteError::Fmt)
        );
        let sfh = Header {
            columns: vec![Column::Stable(SmfColumn::SmfId)],
        };
        let mut w2 = TsvWriter::new(CapSink(11));
        let mut feature_tw = w2.start_smf(&sfh).expect("hdr");
        assert_eq!(
            feature_tw.write_row(&SmfRow::default()),
            Err(WriteError::Fmt)
        );
        let seh = Header {
            columns: vec![Column::Stable(SmeColumn::SmeId)],
        };
        let mut w3 = TsvWriter::new(CapSink(11));
        let mut evidence_tw = w3.start_sme(&seh).expect("hdr");
        assert_eq!(
            evidence_tw.write_row(&SmeRow::default()),
            Err(WriteError::Fmt)
        );
    }
}
