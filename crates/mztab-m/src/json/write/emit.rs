//! Streaming JSON encoder and zero-allocation TSV-writability checks.

use core::fmt::{self, Write as _};

use super::unwritable;
use crate::json::lexer::is_number;
use crate::json::value::{JsonEscaper, write_escaped, write_string};
use crate::model::List;
use crate::model::colunit::{ColUnit, SpectraRef};
use crate::model::table::OptColumn;
use crate::param::{ExtendedParam, Param};
use crate::tsv::splitter::Splitter;
use crate::value::NULL;
use crate::value::cell::Cell;
use crate::value::decimal::{Decimal, DecimalKind};
use crate::value::text::{Raw, Text};
use crate::vocab::field::PublicationItem;
use crate::write::error::WriteError;
use crate::write::render::{bad_invalid_reason, bad_raw_reason};

/// Checks raw text for characters a TSV cell cannot carry.
pub(super) fn check_raw(line: u32, text: &str, ends_line: bool) -> Result<(), WriteError> {
    bad_raw_reason(text, ends_line).map_or(Ok(()), |reason| Err(unwritable(line, reason)))
}

/// Checks an invalid cell (`Cell::Invalid`) for TSV writability.
pub(super) fn check_invalid(line: u32, raw: &Raw<'_>, ends_line: bool) -> Result<(), WriteError> {
    bad_invalid_reason(raw.as_str(), ends_line)
        .map_or(Ok(()), |reason| Err(unwritable(line, reason)))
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
        if self.err {
            return Err(fmt::Error);
        }
        if self.out.write_str(s).is_err() {
            self.err = true;
            return Err(fmt::Error);
        }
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
        let _ = self.write_str(s).ok();
    }

    pub(super) fn char(&mut self, c: char) {
        self.raw(c.encode_utf8(&mut [0u8; 4]));
    }

    pub(super) fn str(&mut self, s: &str) {
        if !self.err {
            let _ = write_string(self, s).ok();
        }
    }

    fn fmt(&mut self, args: fmt::Arguments<'_>) {
        if !self.err {
            let _ = self.write_fmt(args).ok();
        }
    }

    pub(super) fn u32(&mut self, n: u32) {
        self.fmt(format_args!("{n}"));
    }

    pub(super) fn opt_ident(&mut self, opt: &OptColumn<'_>) {
        self.char('"');
        self.fmt(format_args!("{}_", opt.target));
        if !self.err {
            let _ = write_escaped(self, opt.name.as_str()).ok();
        }
        self.char('"');
    }

    pub(super) fn write_param(&mut self, param: &Param<'_>, id: Option<u32>) {
        self.write_param_with(param, id, None);
    }

    fn write_param_with(&mut self, param: &Param<'_>, id: Option<u32>, nested: Option<&Param<'_>>) {
        if self.err {
            return;
        }
        self.raw("{");
        if let Some(id) = id {
            self.fmt(format_args!("\"id\":{id},"));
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
        match (nested, param.value()) {
            (Some(nested), _) => self.write_param(nested, None),
            (None, Some(v)) => self.str(v.as_str()),
            (None, None) => self.raw("null"),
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
            Some(Ok(v)) => self.fmt(format_args!("\"{v}\"")),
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
        self.meta_list(field, |w, p| w.write_param(p, None));
    }

    pub(super) fn meta_extended_params(
        &mut self,
        field: Option<&Cell<'_, List<'_, ExtendedParam<'_>>>>,
    ) {
        self.meta_list(field, |w, p| {
            w.write_param_with(p.param(), None, p.nested());
        });
    }

    fn meta_list<T: fmt::Display>(
        &mut self,
        field: Option<&Cell<'_, List<'_, T>>>,
        mut write: impl FnMut(&mut Self, &T),
    ) {
        match field {
            None => self.raw("null"),
            Some(Cell::Null) => self.raw("\"null\""),
            Some(Cell::Invalid(r)) => self.str(r.as_str()),
            Some(Cell::Value(list)) => {
                if list.iter().all(|c| c.value().is_some()) {
                    self.write_array_iter(list.iter().filter_map(Cell::value), |w, p| {
                        write(w, p);
                    });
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
                if list.iter().all(|c| c.value().is_some()) {
                    self.write_array_iter(list.iter().filter_map(Cell::value), |w, pub_item| {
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
            (Some(v), _) => self.fmt(format_args!("{v}")),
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

    pub(super) fn cell_list_id_refs<T>(&mut self, cell: &Cell<'_, List<'_, T>>, id: fn(&T) -> u32) {
        match cell {
            Cell::Null => self.raw("null"),
            Cell::Invalid(r) => self.str(r.as_str()),
            Cell::Value(list) => self.write_array(list, |w, item| match item {
                Cell::Null => w.raw("null"),
                Cell::Value(v) => w.u32(id(v)),
                Cell::Invalid(r) => w.int_invalid(r.as_str()),
            }),
        }
    }

    pub(super) fn cell_spectra_refs(&mut self, cell: &Cell<'_, List<'_, SpectraRef<'_>>>) {
        match cell {
            Cell::Null => self.raw("null"),
            Cell::Invalid(r) => self.str(r.as_str()),
            Cell::Value(list) => {
                if list.iter().all(|c| c.value().is_some()) {
                    self.write_array_iter(list.iter().filter_map(Cell::value), |w, sr| {
                        w.fmt(format_args!(
                            "{{\"ms_run\":{},\"reference\":",
                            sr.ms_run.get()
                        ));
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
        if self.err {
            return;
        }
        self.char('"');
        let mut esc = JsonEscaper(self);
        for (i, item) in list.iter().enumerate() {
            if i > 0 && esc.write_str("|").is_err() {
                break;
            }
            let res = match item {
                Cell::Value(v) => write!(esc, "{v}"),
                Cell::Null => esc.write_str(NULL),
                Cell::Invalid(r) => esc.write_str(r.as_str()),
            };
            if res.is_err() {
                break;
            }
        }
        self.char('"');
    }

    pub(super) fn write_array<T>(
        &mut self,
        items: &[T],
        mut write_item: impl FnMut(&mut Self, &T),
    ) {
        self.write_array_iter(items, |w, item| write_item(w, item));
    }

    pub(super) fn write_array_iter<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        mut write_item: impl FnMut(&mut Self, T),
    ) {
        if self.err {
            return;
        }
        self.char('[');
        for (i, item) in items.into_iter().enumerate() {
            if self.err {
                return;
            }
            if i > 0 {
                self.char(',');
            }
            write_item(self, item);
        }
        self.char(']');
    }
}
