//! Typing TSV data rows against parsed table header slots.

use alloc::vec::Vec;

use super::super::typing::{self, Cx, RawCell};
use super::{RowSlots, Slot};
use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::model::rows::{SmeRow, SmfRow, SmlRow};
use crate::model::table::{SmeColumn, SmeId, SmfColumn, SmfId, SmlColumn, SmlId};
use crate::value::cell::Cell;
use crate::value::decimal::Decimal;
use crate::value::text::{Raw, Text};

/// A table row the reader can fill column by column.
pub(crate) trait TableRow<'a>: Sized {
    /// The table's stable-column enum.
    type Column: Copy;

    /// A row with every stable field `null` and preallocated slot vectors.
    fn with_capacity(numbers: usize, opt: usize, unknown: usize) -> Self;

    /// Types `raw` into the stable field `column`.
    fn set(&mut self, column: Self::Column, cx: &mut Cx<'_>, raw: RawCell<'a>);

    /// The numeric non-stable cells: abundances, or SME confidence measures.
    fn numbers(&mut self) -> &mut Vec<Cell<'a, Decimal<'a>>>;

    /// The `opt_` cells.
    fn opt(&mut self) -> &mut Vec<Cell<'a, Text<'a>>>;

    /// The unknown-column cells.
    fn unknown(&mut self) -> &mut Vec<Raw<'a>>;

    /// The cells beyond the header.
    fn extra(&mut self) -> &mut Vec<Raw<'a>>;
}

/// Types a row against its header's slots. `cells` excludes the prefix.
pub(crate) fn row<'a, R: TableRow<'a>>(
    cx: &mut Cx<'_>,
    row_slots: &RowSlots<R::Column>,
    cells: impl Iterator<Item = RawCell<'a>>,
) -> R {
    let mut row = R::with_capacity(row_slots.numbers, row_slots.opt, row_slots.unknown);
    let slots = row_slots.as_slice();
    let mut found = 0_usize;
    let mut first_extra = None;
    for (i, cell) in cells.enumerate() {
        found = i + 1;
        match slots.get(i) {
            Some(Slot::Stable(column)) => row.set(*column, cx, cell),
            Some(Slot::Number) => {
                let value = typing::decimal(cx, cell);
                row.numbers().push(value);
            }
            Some(Slot::Opt) => {
                let value = typing::text(cx, cell);
                row.opt().push(value);
            }
            Some(Slot::Unknown) => row.unknown().push(Raw::new(cell.text)),
            None => {
                first_extra.get_or_insert((cell.offset, cell.number));
                row.extra().push(Raw::new(cell.text));
            }
        }
    }
    if found != slots.len() {
        // A short row is located at its end, a long one at its first extra cell.
        let (offset, number) = first_extra.unwrap_or_else(|| (cx.line.len(), u32_of(found + 2)));
        let detail = Detail::CellCount {
            expected: u32_of(slots.len() + 1),
            found: u32_of(found + 1),
        };
        cx.report(Code::CellCount, offset, number, detail);
    }
    row
}

pub(crate) fn u32_of(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

macro_rules! table_row {
    ($row:ident, $col:ident, $numbers:ident, {
        $($variant:ident => $field:ident : $p:ident $(::$sub:ident)? $(($arg:path))?),+ $(,)?
    }) => {
        impl<'a> TableRow<'a> for $row<'a> {
            type Column = $col;

            fn with_capacity(numbers: usize, opt: usize, unknown: usize) -> Self {
                Self {
                    $($field: Cell::Null,)+
                    $numbers: Vec::with_capacity(numbers),
                    opt: Vec::with_capacity(opt),
                    unknown: Vec::with_capacity(unknown),
                    extra: Vec::new(),
                }
            }

            fn set(&mut self, column: $col, cx: &mut Cx<'_>, raw: RawCell<'a>) {
                match column {
                    $($col::$variant => {
                        self.$field = table_row!(@parse cx, raw, $p $(::$sub)? $(($arg))?);
                    })+
                }
            }

            fn numbers(&mut self) -> &mut Vec<Cell<'a, Decimal<'a>>> {
                &mut self.$numbers
            }

            fn opt(&mut self) -> &mut Vec<Cell<'a, Text<'a>>> {
                &mut self.opt
            }

            fn unknown(&mut self) -> &mut Vec<Raw<'a>> {
                &mut self.unknown
            }

            fn extra(&mut self) -> &mut Vec<Raw<'a>> {
                &mut self.extra
            }
        }
    };
    (@parse $cx:ident, $raw:ident, id($wrap:path)) => {
        typing::integer($cx, $raw).map($wrap)
    };
    (@parse $cx:ident, $raw:ident, list_id($wrap:path)) => {
        typing::list($cx, $raw, false, |cx, raw| typing::integer(cx, raw).map($wrap))
    };
    (@parse $cx:ident, $raw:ident, list($parser:path)) => {
        typing::list($cx, $raw, false, $parser)
    };
    (@parse $cx:ident, $raw:ident, $parser:path) => {
        $parser($cx, $raw)
    };
}

table_row!(SmlRow, SmlColumn, abundance, {
    SmlId => sml_id: id(SmlId),
    SmfIdRefs => smf_id_refs: list_id(SmfId),
    DatabaseIdentifier => database_identifier: list(typing::text),
    ChemicalFormula => chemical_formula: list(typing::text),
    Smiles => smiles: list(typing::text),
    Inchi => inchi: list(typing::text),
    ChemicalName => chemical_name: list(typing::text),
    Uri => uri: list(typing::text),
    TheoreticalNeutralMass => theoretical_neutral_mass: list(typing::decimal),
    AdductIons => adduct_ions: list(typing::text),
    Reliability => reliability: typing::text,
    BestIdConfidenceMeasure => best_id_confidence_measure: typing::param,
    BestIdConfidenceValue => best_id_confidence_value: typing::decimal,
});

table_row!(SmfRow, SmfColumn, abundance, {
    SmfId => smf_id: id(SmfId),
    SmeIdRefs => sme_id_refs: list_id(SmeId),
    SmeIdRefAmbiguityCode => sme_id_ref_ambiguity_code: typing::ambiguity,
    AdductIon => adduct_ion: typing::text,
    Isotopomer => isotopomer: typing::param,
    ExpMassToCharge => exp_mass_to_charge: typing::decimal,
    Charge => charge: typing::integer,
    RetentionTimeInSeconds => retention_time_in_seconds: typing::decimal,
    RetentionTimeInSecondsStart => retention_time_in_seconds_start: typing::decimal,
    RetentionTimeInSecondsEnd => retention_time_in_seconds_end: typing::decimal,
});

table_row!(SmeRow, SmeColumn, id_confidence, {
    SmeId => sme_id: id(SmeId),
    EvidenceInputId => evidence_input_id: typing::text,
    DatabaseIdentifier => database_identifier: typing::text,
    ChemicalFormula => chemical_formula: typing::text,
    Smiles => smiles: typing::text,
    Inchi => inchi: typing::text,
    ChemicalName => chemical_name: typing::text,
    Uri => uri: typing::text,
    DerivatizedForm => derivatized_form: typing::param,
    AdductIon => adduct_ion: typing::text,
    ExpMassToCharge => exp_mass_to_charge: typing::decimal,
    Charge => charge: typing::integer,
    TheoreticalMassToCharge => theoretical_mass_to_charge: typing::decimal,
    SpectraRef => spectra_ref: list(typing::spectra_ref),
    IdentificationMethod => identification_method: typing::param,
    MsLevel => ms_level: typing::param,
    Rank => rank: typing::integer,
});
