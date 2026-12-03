//! Streaming JSON encoder and zero-allocation TSV-writability checks.

use alloc::string::String;
use core::fmt::{self, Write as _};

use super::unwritable;
use crate::json::lexer::is_number;
use crate::json::value::{write_escaped, write_string};
use crate::model::List;
use crate::model::colunit::{ColUnit, SpectraRef};
use crate::model::table::OptColumn;
use crate::param::Param;
use crate::tsv::splitter::Splitter;
use crate::value::NULL;
use crate::value::cell::Cell;
use crate::value::decimal::{Decimal, DecimalKind};
use crate::value::text::{Raw, Text};
use crate::vocab::field::PublicationItem;
use crate::write::error::WriteError;

/// Checks raw text for characters a TSV cell cannot carry.
pub(super) fn check_raw(line: u32, text: &str, ends_line: bool) -> Result<(), WriteError> {
    if text.contains(['\t', '\n']) {
        return Err(unwritable(line, "raw text with a tab or line break"));
    }
    if ends_line && text.ends_with('\r') {
        return Err(unwritable(
            line,
            "a line ending in `\\r`, which reads back as a CRLF ending",
        ));
    }
    Ok(())
}

/// Checks an invalid cell (`Cell::Invalid`) for TSV writability.
pub(super) fn check_invalid(line: u32, raw: &Raw<'_>, ends_line: bool) -> Result<(), WriteError> {
    let s = raw.as_str();
    if s.trim_matches(' ') == NULL {
        return Err(unwritable(
            line,
            "invalid text `null`, which reads back as null",
        ));
    }
    check_raw(line, s, ends_line)
}

/// Checks an optional `Cell::Invalid` raw value.
pub(super) fn check_opt_invalid(
    line: u32,
    raw: Option<&Raw<'_>>,
    ends_line: bool,
) -> Result<(), WriteError> {
    if let Some(raw) = raw {
        check_invalid(line, raw, ends_line)?;
    }
    Ok(())
}

/// Checks a list shape (`list_shape` parity with `write/render.rs`).
pub(super) const fn check_list_header(
    line: u32,
    len: usize,
    first_null: bool,
    first_empty_invalid: bool,
) -> Result<(), WriteError> {
    match (len, first_null, first_empty_invalid) {
        (0, _, _) => Err(unwritable(line, "an empty list")),
        (1, true, _) => Err(unwritable(
            line,
            "a list of one `null`, which reads back as a null cell",
        )),
        (1, _, true) => Err(unwritable(
            line,
            "a list of one empty item, which reads back as an invalid cell",
        )),
        _ => Ok(()),
    }
}

/// How an item in a typed list is checked against the TSV list splitter.
pub(super) enum ListItemCheck<'a> {
    Clean,
    Text(&'a str),
}

/// Stateful TSV list-splitter validator mirroring `write/sink.rs::Out`.
pub(super) struct ListChecker {
    line: u32,
    ends_line: bool,
    splitter: Splitter,
}

impl ListChecker {
    pub(super) const fn new(line: u32, brackets: bool, ends_line: bool) -> Self {
        Self {
            line,
            ends_line,
            splitter: Splitter::new(brackets),
        }
    }

    pub(super) fn step_str(&mut self, s: &str, is_last: bool) -> Result<(), WriteError> {
        if s.bytes().any(|b| self.splitter.step(b)) {
            return Err(unwritable(self.line, "a list item containing `|`"));
        }
        if !is_last && !self.splitter.at_rest() {
            return Err(unwritable(
                self.line,
                "a list item that leaves `[` or `\"` open",
            ));
        }
        Ok(())
    }

    pub(super) fn step_invalid(&mut self, raw: &Raw<'_>, is_last: bool) -> Result<(), WriteError> {
        check_invalid(self.line, raw, is_last && self.ends_line)?;
        self.step_str(raw.as_str(), is_last)
    }
}

/// Writes JSON directly to `out` without allocating an intermediate DOM.
///
/// Underlying `fmt::Error` is latched in `err` so callers never propagate
/// per-token errors (which avoids unhit `?` branches on in-memory `&mut String`).
pub(super) struct JsonWriter<'a> {
    out: &'a mut dyn fmt::Write,
    err: bool,
}

impl fmt::Write for JsonWriter<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.raw(s);
        Ok(())
    }
}

impl<'a> JsonWriter<'a> {
    pub(super) fn new(out: &'a mut dyn fmt::Write) -> Self {
        Self { out, err: false }
    }

    pub(super) const fn finish(self) -> Result<(), WriteError> {
        if self.err {
            Err(WriteError::Fmt)
        } else {
            Ok(())
        }
    }

    pub(super) fn raw(&mut self, s: &str) {
        if !self.err && self.out.write_str(s).is_err() {
            self.err = true;
        }
    }

    pub(super) fn char(&mut self, c: char) {
        self.raw(c.encode_utf8(&mut [0u8; 4]));
    }

    pub(super) fn str(&mut self, s: &str) {
        write_string(self, s).unwrap_or_default();
    }

    pub(super) fn u32(&mut self, n: u32) {
        write!(self, "{n}").unwrap_or_default();
    }

    pub(super) fn opt_ident(&mut self, opt: &OptColumn<'_>) {
        self.char('"');
        write!(self, "{}_", opt.target).unwrap_or_default();
        write_escaped(self, opt.name.as_str()).unwrap_or_default();
        self.char('"');
    }

    pub(super) fn write_param(&mut self, param: &Param<'_>, id: Option<u32>) {
        self.raw("{");
        if let Some(id) = id {
            write!(self, "\"id\":{id},").unwrap_or_default();
        }
        self.raw("\"cv_label\":");
        match param {
            Param::Cv {
                label, accession, ..
            } => {
                self.str(label.as_str());
                self.raw(",\"cv_accession\":");
                self.str(accession.as_str());
            }
            Param::User { .. } => self.raw("null,\"cv_accession\":null"),
        }
        self.raw(",\"name\":");
        self.str(param.name().as_str());
        self.raw(",\"value\":");
        match param.value() {
            Some(v) => self.str(v.as_str()),
            None => self.raw("null"),
        }
        self.char('}');
    }

    pub(super) fn meta_text(&mut self, field: Option<&Cell<'_, Text<'_>>>) {
        match field {
            None => self.raw("null"),
            Some(Cell::Null) => self.raw("\"null\""),
            Some(Cell::Value(t)) => self.str(t.as_str()),
            Some(Cell::Invalid(r)) => self.str(r.as_str()),
        }
    }

    pub(super) fn meta_display(&mut self, value: Option<Result<&dyn fmt::Display, &str>>) {
        match value {
            None => self.raw("null"),
            Some(Ok(v)) => {
                write!(self, "\"{v}\"").unwrap_or_default();
            }
            Some(Err(r)) => self.str(r),
        }
    }

    pub(super) fn meta_param(&mut self, field: Option<&Cell<'_, Param<'_>>>) {
        match field {
            None => self.raw("null"),
            Some(Cell::Null) => self.raw("\"null\""),
            Some(Cell::Value(p)) => self.write_param(p, None),
            Some(Cell::Invalid(r)) => self.str(r.as_str()),
        }
    }

    pub(super) fn meta_ref(&mut self, value: Option<Result<u32, &str>>) {
        match value {
            None => self.raw("null"),
            Some(Ok(n)) => self.u32(n),
            Some(Err(s)) => self.str(s),
        }
    }

    pub(super) fn meta_params(&mut self, field: Option<&Cell<'_, List<'_, Param<'_>>>>) {
        match field {
            None => self.raw("null"),
            Some(Cell::Null) => self.raw("\"null\""),
            Some(Cell::Invalid(r)) => self.str(r.as_str()),
            Some(Cell::Value(list)) => {
                if let Some(params) = list
                    .iter()
                    .map(Cell::value)
                    .collect::<Option<alloc::vec::Vec<_>>>()
                {
                    self.write_array(&params, |w, p| w.write_param(p, None));
                } else {
                    self.write_joined_tsv(list);
                }
            }
        }
    }

    pub(super) fn meta_publications(&mut self, cell: &Cell<'_, List<'_, PublicationItem<'_>>>) {
        match cell {
            Cell::Null => self.raw("\"null\""),
            Cell::Invalid(r) => self.str(r.as_str()),
            Cell::Value(list) => {
                if let Some(items) = list
                    .iter()
                    .map(Cell::value)
                    .collect::<Option<alloc::vec::Vec<_>>>()
                {
                    self.write_array(&items, |w, pub_item| {
                        w.raw("{\"type\":");
                        w.str(pub_item.kind.as_str());
                        w.raw(",\"accession\":");
                        w.str(pub_item.accession.as_str());
                        w.char('}');
                    });
                } else {
                    self.write_joined_tsv(list);
                }
            }
        }
    }

    pub(super) fn colunit(&mut self, cell: &Cell<'_, ColUnit<'_>>) {
        match cell {
            Cell::Null => self.raw("\"null\""),
            Cell::Invalid(r) => self.str(r.as_str()),
            Cell::Value(unit) => {
                self.raw("{\"column_name\":");
                self.str(unit.column.as_str());
                self.raw(",\"param\":");
                self.write_param(&unit.param, None);
                self.char('}');
            }
        }
    }

    pub(super) fn cell_text(&mut self, cell: &Cell<'_, Text<'_>>) {
        match cell {
            Cell::Null => self.raw("null"),
            Cell::Value(t) => self.str(t.as_str()),
            Cell::Invalid(r) => self.str(r.as_str()),
        }
    }

    pub(super) fn cell_decimal(&mut self, cell: &Cell<'_, Decimal<'_>>) {
        match cell {
            Cell::Null => self.raw("null"),
            Cell::Value(d) => {
                let s = d.as_str();
                if d.kind() == DecimalKind::Decimal && is_number(s) {
                    self.raw(s);
                } else {
                    self.str(s);
                }
            }
            Cell::Invalid(r) => self.str(r.as_str()),
        }
    }

    pub(super) fn cell_param(&mut self, cell: &Cell<'_, Param<'_>>) {
        match cell {
            Cell::Null => self.raw("null"),
            Cell::Value(p) => self.write_param(p, None),
            Cell::Invalid(r) => self.str(r.as_str()),
        }
    }

    pub(super) fn cell_int(&mut self, value: Option<&dyn fmt::Display>, invalid: Option<&Raw<'_>>) {
        match (value, invalid) {
            (Some(v), _) => {
                write!(self, "{v}").unwrap_or_default();
            }
            (None, Some(r)) => self.int_invalid(r.as_str()),
            (None, None) => self.raw("null"),
        }
    }

    fn int_invalid(&mut self, s: &str) {
        if is_number(s) && !s.contains(['.', 'e', 'E']) && s != "-0" {
            self.raw(s);
        } else {
            self.str(s);
        }
    }

    pub(super) fn cell_list_text(&mut self, cell: &Cell<'_, List<'_, Text<'_>>>) {
        match cell {
            Cell::Null => self.raw("null"),
            Cell::Invalid(r) => self.str(r.as_str()),
            Cell::Value(list) => self.write_array(list, JsonWriter::cell_text),
        }
    }

    pub(super) fn cell_list_decimal(&mut self, cell: &Cell<'_, List<'_, Decimal<'_>>>) {
        match cell {
            Cell::Null => self.raw("null"),
            Cell::Invalid(r) => self.str(r.as_str()),
            Cell::Value(list) => self.write_array(list, JsonWriter::cell_decimal),
        }
    }

    pub(super) fn cell_list_int(
        &mut self,
        invalid: Option<&Raw<'_>>,
        items: Option<&[Option<Result<u32, &Raw<'_>>>]>,
    ) {
        if let Some(r) = invalid {
            self.str(r.as_str());
            return;
        }
        let Some(items) = items else {
            self.raw("null");
            return;
        };
        self.write_array(items, |w, item| match item {
            None => w.raw("null"),
            Some(Ok(n)) => w.u32(*n),
            Some(Err(r)) => w.int_invalid(r.as_str()),
        });
    }

    pub(super) fn cell_spectra_refs(&mut self, cell: &Cell<'_, List<'_, SpectraRef<'_>>>) {
        match cell {
            Cell::Null => self.raw("null"),
            Cell::Invalid(r) => self.str(r.as_str()),
            Cell::Value(list) => {
                if let Some(refs) = list
                    .iter()
                    .map(Cell::value)
                    .collect::<Option<alloc::vec::Vec<_>>>()
                {
                    self.write_array(&refs, |w, sr| {
                        write!(w, "{{\"ms_run\":{},\"reference\":", sr.ms_run.get())
                            .unwrap_or_default();
                        match &sr.reference {
                            Some(reference) => w.str(reference.as_str()),
                            None => w.raw("null"),
                        }
                        w.char('}');
                    });
                } else {
                    self.write_joined_tsv(list);
                }
            }
        }
    }

    pub(super) fn write_joined_tsv<T: fmt::Display>(&mut self, list: &[Cell<'_, T>]) {
        self.str(&join_tsv_cells(list));
    }

    fn write_array<T>(&mut self, items: &[T], mut write_item: impl FnMut(&mut Self, &T)) {
        self.char('[');
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.char(',');
            }
            write_item(self, item);
        }
        self.char(']');
    }
}

/// Formats a list of typed cells into their `|`-joined TSV string.
pub(super) fn join_tsv_cells<T: fmt::Display>(list: &[Cell<'_, T>]) -> String {
    let mut out = String::new();
    for (i, item) in list.iter().enumerate() {
        if i > 0 {
            out.push('|');
        }
        match item {
            Cell::Value(v) => {
                write!(out, "{v}").unwrap_or_default();
            }
            Cell::Null => out.push_str(NULL),
            Cell::Invalid(r) => out.push_str(r.as_str()),
        }
    }
    out
}
