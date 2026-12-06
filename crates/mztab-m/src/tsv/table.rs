//! Typing table headers and rows against header slots.

mod row;

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

#[cfg(feature = "json")]
pub(crate) use row::u32_of;
pub(crate) use row::{TableRow, row};

use super::typing::{self, Cx, RawCell};
use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::id::{AssayId, ElementId, IdConfidenceMeasureId, MsRunId, StudyVariableId, parse_index};
use crate::model::table::{AbundanceColumn, Column, Header, OptColumn, OptName, OptTarget};
use crate::value::text::Raw;
use crate::vocab::section::Section;

/// What a header column holds, without borrowing the header text. The
/// reader keeps one per column to type rows, including across stream chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot<S> {
    Stable(S),
    /// An abundance or SME confidence-measure column.
    Number,
    Opt,
    Unknown,
}

impl<S: Copy> Slot<S> {
    pub(crate) const fn of(column: &Column<'_, S>) -> Self {
        match column {
            Column::Stable(s) => Self::Stable(*s),
            Column::Abundance(_) | Column::IdConfidence(_) => Self::Number,
            Column::Opt(_) => Self::Opt,
            Column::Unknown(_) => Self::Unknown,
        }
    }
}

/// Header column slots plus counts of variable-width slot kinds for
/// preallocating each parsed row's vectors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RowSlots<S> {
    slots: Vec<Slot<S>>,
    numbers: usize,
    opt: usize,
    unknown: usize,
}

impl<S> RowSlots<S> {
    pub(crate) fn as_slice(&self) -> &[Slot<S>] {
        &self.slots
    }
}

/// The slots for a header: what each column holds.
pub(crate) fn slots<S: Copy>(header: &Header<'_, S>) -> Vec<Slot<S>> {
    header.columns.iter().map(Slot::of).collect()
}

/// Parses `element[n]_` at the start of `text`, returning the id and the rest.
fn target_prefix<I: ElementId>(text: &str) -> Option<(I, &str)> {
    let (head, rest) = text.split_once("]_")?;
    let index = head.strip_prefix(I::ELEMENT)?.strip_prefix('[')?;
    Some((I::from_index(parse_index(index)?), rest))
}

/// Parses `opt_{identifier}_{name}`.
fn opt_column(label: &str) -> Option<OptColumn<'_>> {
    parse_opt_rest(label.strip_prefix("opt_")?)
}

/// Parses the `{identifier}_{name}` tail of an `opt_` column label.
pub(crate) fn parse_opt_rest(rest: &str) -> Option<OptColumn<'_>> {
    let (target, name) = if let Some(name) = rest.strip_prefix("global_") {
        (OptTarget::Global, name)
    } else if let Some((id, name)) = target_prefix::<AssayId>(rest) {
        (OptTarget::Assay(id), name)
    } else if let Some((id, name)) = target_prefix::<StudyVariableId>(rest) {
        (OptTarget::StudyVariable(id), name)
    } else {
        let (id, name) = target_prefix::<MsRunId>(rest)?;
        (OptTarget::MsRun(id), name)
    };
    Some(OptColumn {
        target,
        name: OptName::new(name).ok()?,
    })
}

/// A column that is neither stable nor unknown.
enum Special<'a> {
    Abundance(AbundanceColumn),
    IdConfidence(IdConfidenceMeasureId),
    Opt(OptColumn<'a>),
}

impl<'a> Special<'a> {
    /// The column, for a table of any stable-column type.
    fn column<S>(self) -> Column<'a, S> {
        match self {
            Self::Abundance(a) => Column::Abundance(a),
            Self::IdConfidence(i) => Column::IdConfidence(i),
            Self::Opt(o) => Column::Opt(o),
        }
    }
}

/// The non-stable columns a table allows. Not generic over the table, so
/// each branch is one function (and one coverage region), not three.
fn special_column(label: &str, section: Section) -> Option<Special<'_>> {
    if let Some(opt) = opt_column(label) {
        return Some(Special::Opt(opt));
    }
    if section == Section::Sme {
        let id = typing::indexed::<IdConfidenceMeasureId>(label, "id_confidence_measure")?;
        return Some(Special::IdConfidence(id));
    }
    let abundance = if let Some(id) = typing::indexed(label, "abundance_assay") {
        AbundanceColumn::Assay(id)
    } else if section == Section::Smf {
        return None;
    } else if let Some(id) = typing::indexed(label, "abundance_study_variable") {
        AbundanceColumn::StudyVariable(id)
    } else {
        AbundanceColumn::VariationStudyVariable(typing::indexed(
            label,
            "abundance_variation_study_variable",
        )?)
    };
    Some(Special::Abundance(abundance))
}

/// Types a header line's column cells. Unknown and repeated columns become
/// [`Column::Unknown`], with a finding.
pub(crate) fn header<'a, S: Copy>(
    cx: &mut Cx<'_>,
    section: Section,
    cells: impl Iterator<Item = RawCell<'a>>,
    stable: fn(&str) -> Option<S>,
) -> (Header<'a, S>, RowSlots<S>) {
    let mut seen = BTreeSet::new();
    let mut columns = Vec::new();
    let mut column_slots = Vec::new();
    let (mut numbers, mut opt, mut unknown) = (0_usize, 0_usize, 0_usize);
    for cell in cells {
        let label = cell.text;
        let column = stable(label)
            .map(Column::Stable)
            .or_else(|| special_column(label, section).map(Special::column));
        let column = if seen.insert(label) {
            column.unwrap_or_else(|| {
                cx.report(Code::UnknownColumn, cell.offset, cell.number, Detail::None);
                Column::Unknown(Raw::new(label))
            })
        } else {
            cx.report(
                Code::DuplicateColumn,
                cell.offset,
                cell.number,
                Detail::None,
            );
            Column::Unknown(Raw::new(label))
        };
        let slot = Slot::of(&column);
        match slot {
            Slot::Number => numbers += 1,
            Slot::Opt => opt += 1,
            Slot::Unknown => unknown += 1,
            Slot::Stable(_) => {}
        }
        column_slots.push(slot);
        columns.push(column);
    }
    (
        Header { columns },
        RowSlots {
            slots: column_slots,
            numbers,
            opt,
            unknown,
        },
    )
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::Special;
    use crate::id::{AssayId, IdConfidenceMeasureId};
    use crate::model::table::{AbundanceColumn, Column, OptColumn, OptName, OptTarget, SmlColumn};

    /// The reader only builds the combinations a table allows; any table type
    /// can hold every kind of special column.
    #[test]
    fn special_columns_fit_any_table() {
        let assay = AssayId::new(1).expect("non-zero");
        let measure = IdConfidenceMeasureId::new(1).expect("non-zero");
        let opt = OptColumn {
            target: OptTarget::Global,
            name: OptName::new("x").expect("valid opt name"),
        };
        let columns: [Column<'_, SmlColumn>; 3] = [
            Special::Abundance(AbundanceColumn::Assay(assay)).column(),
            Special::IdConfidence(measure).column(),
            Special::Opt(opt.clone()).column(),
        ];
        assert_eq!(
            columns,
            [
                Column::Abundance(AbundanceColumn::Assay(assay)),
                Column::IdConfidence(measure),
                Column::Opt(opt),
            ],
            "each kind keeps its value"
        );
    }

    #[test]
    fn row_slots_count_and_preallocate_row_vectors() {
        use super::{header, row};
        use crate::model::rows::SmlRow;
        use crate::tsv::typing::{Cx, RawCell};
        use crate::vocab::section::Section;

        let mut findings = alloc::vec::Vec::new();
        let line = "SMH\tSML_ID\tabundance_assay[1]\tabundance_assay[2]\topt_global_a\topt_global_b\tu1\tu2";
        let mut cx = Cx {
            line,
            number: 1,
            findings: &mut findings,
        };
        let cells = [
            "SML_ID",
            "abundance_assay[1]",
            "abundance_assay[2]",
            "opt_global_a",
            "opt_global_b",
            "u1",
            "u2",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, text)| RawCell {
            text,
            number: u32::try_from(i + 2).unwrap_or(u32::MAX),
            offset: 0,
        });
        let (_, slots) = header(&mut cx, Section::Sml, cells, SmlColumn::from_label);
        assert_eq!((slots.numbers, slots.opt, slots.unknown), (2, 2, 2));
        let empty_row: SmlRow<'_> = row(&mut cx, &slots, core::iter::empty());
        assert!(empty_row.abundance.capacity() >= 2);
        assert!(empty_row.opt.capacity() >= 2);
        assert!(empty_row.unknown.capacity() >= 2);
    }
}
