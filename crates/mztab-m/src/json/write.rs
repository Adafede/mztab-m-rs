//! Model → JSCH JSON, validated and streamed directly from typed model values.

mod emit;
mod meta;
mod table;

use core::fmt;

use crate::model::document::MzTab;
use crate::model::layout::{ExtraLine, LineContent};
use crate::write::error::WriteError;
use emit::JsonWriter;

/// Writes `mztab` as JSCH JSON (compact, members in schema order).
///
/// # Errors
///
/// [`WriteError::Fmt`] if `out` fails; [`WriteError::Unwritable`] if the
/// model cannot be written as TSV, or holds what JSCH cannot encode:
/// metadata indices too far apart to pad, unknown metadata keys, unknown or
/// repeated columns, non-standard empty tables, row length mismatches, or
/// abundance columns not matching metadata elements one to one.
pub(super) fn write(mztab: &MzTab<'_>, out: &mut dyn fmt::Write) -> Result<(), WriteError> {
    let meta_lines = meta::validate_metadata(&mztab.metadata)?;
    let plans = table::plan_tables(mztab, meta_lines)?;
    let mut w = JsonWriter::new(out);
    stream_root(mztab, &plans, &mut w);
    w.finish()
}

fn stream_root(mztab: &MzTab<'_>, plans: &table::TablesPlan<'_>, w: &mut JsonWriter<'_>) {
    w.raw("{\"metadata\":");
    meta::write_metadata(&mztab.metadata, w);
    write_table_field(w, "smallMoleculeSummary", plans.sml.as_ref());
    write_table_field(w, "smallMoleculeFeature", plans.smf.as_ref());
    write_table_field(w, "smallMoleculeEvidence", plans.sme.as_ref());
    w.raw(",\"comment\":");
    write_comments(mztab, w);
    w.char('}');
}

fn write_table_field<'a, R: table::JsonRow<'a>>(
    w: &mut JsonWriter<'_>,
    key: &str,
    plan: Option<&table::TablePlan<'a, R>>,
) {
    w.char(',');
    w.str(key);
    w.char(':');
    match plan {
        Some(plan) => table::write_table(w, plan),
        None => w.raw("null"),
    }
}

/// The source's `COM` lines as `Comment` objects, with their line numbers (D-075).
fn write_comments(mztab: &MzTab<'_>, w: &mut JsonWriter<'_>) {
    let mut any = false;
    for (n, line) in mztab.layout.lines.iter().enumerate() {
        let LineContent::Extra(ExtraLine::Comment(raw)) = &line.content else {
            continue;
        };
        let msg = raw.as_str().split_once('\t').map_or("", |(_, msg)| msg);
        w.char(if any { ',' } else { '[' });
        any = true;
        w.raw("{\"prefix\":\"COM\",\"msg\":");
        w.str(msg);
        w.raw(",\"line_number\":");
        w.u32(u32::try_from(n + 1).unwrap_or(u32::MAX));
        w.char('}');
    }
    if any {
        w.char(']');
    } else {
        w.raw("null");
    }
}

pub(super) const fn unwritable(line: u32, reason: &'static str) -> WriteError {
    WriteError::Unwritable { line, reason }
}
