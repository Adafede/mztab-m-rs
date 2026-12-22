//! Document root [`MzTab`] and [`Stripped`] counts.

use super::layout::{ExtraLine, LineContent, SourceLayout};
use super::metadata::Metadata;
use super::rows::{SmeRow, SmfRow, SmlRow};
use super::table::{Column, SmeColumn, SmfColumn, SmlColumn, Table};
use crate::vocab::profile::{Profile, ProhibitedProfile};

/// What [`MzTab::strip_unknown`] dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stripped {
    /// Unknown metadata lines.
    pub metadata: usize,
    /// Unknown or repeated header columns.
    pub columns: usize,
    /// Row cells: those of the dropped columns, and those beyond a header.
    pub cells: usize,
}

/// A whole mzTab-M document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MzTab<'a> {
    /// The metadata section (`MTD`), always present.
    pub metadata: Metadata<'a>,
    /// The small molecule summary (`SMH` / `SML`), if present.
    pub sml: Option<Table<'a, SmlColumn, SmlRow<'a>>>,
    /// The small molecule features (`SFH` / `SMF`), if present.
    pub smf: Option<Table<'a, SmfColumn, SmfRow<'a>>>,
    /// The small molecule evidence (`SEH` / `SME`), if present.
    pub sme: Option<Table<'a, SmeColumn, SmeRow<'a>>>,
    /// What the typed model does not capture about the source text.
    pub layout: SourceLayout<'a>,
}

impl MzTab<'_> {
    /// The profile implied by the tables present (SPEC §5.18), or the
    /// prohibited combination they form.
    ///
    /// A header-only table counts as present.
    ///
    /// # Errors
    ///
    /// Returns the prohibited combination for evidence without features.
    ///
    /// # Examples
    ///
    /// ```
    /// use mztab_m::{MzTab, Profile};
    ///
    /// assert_eq!(MzTab::default().inferred_profile(), Ok(Profile::M));
    /// ```
    pub const fn inferred_profile(&self) -> Result<Profile, ProhibitedProfile> {
        Profile::from_tables(self.sml.is_some(), self.smf.is_some(), self.sme.is_some())
    }

    /// The `COM` comment lines stored in [`Self::layout`], in order.
    ///
    /// Each yielded slice is the full line as stored (starting with `COM`).
    pub fn comments(&self) -> impl Iterator<Item = &str> {
        self.layout
            .lines
            .iter()
            .filter_map(|line| match &line.content {
                LineContent::Extra(ExtraLine::Comment(raw)) => Some(raw.as_str()),
                _ => None,
            })
    }

    /// Drops what the reader kept but could not place: unknown metadata
    /// lines, unknown (or repeated) columns with their cells, cells beyond a
    /// row's header, and unrecognized layout lines.
    ///
    /// JSON serialization still requires abundance columns and empty table
    /// headers to match the declared metadata IDs (`WriteError::Unwritable`).
    ///
    /// # Examples
    ///
    /// ```
    /// let mut model = mztab_m::parse("MTD\tnot-a-key\tx\nSFH\tSMF_ID\tbogus\nSMF\t1\ty\tz\n").mztab;
    /// let dropped = model.strip_unknown();
    /// assert_eq!((dropped.metadata, dropped.columns, dropped.cells), (1, 1, 2));
    /// ```
    pub fn strip_unknown(&mut self) -> Stripped {
        let mut dropped = Stripped {
            metadata: self.metadata.unknown.len(),
            ..Stripped::default()
        };
        self.metadata.unknown.clear();
        self.layout.lines.retain(|line| {
            !matches!(
                line.content,
                LineContent::UnknownMetadata | LineContent::Extra(ExtraLine::Unrecognized(_))
            )
        });
        macro_rules! strip {
            ($table:expr) => {
                if let Some(t) = $table {
                    let before = t.header.columns.len();
                    t.header
                        .columns
                        .retain(|c| !matches!(c, Column::Unknown(_)));
                    dropped.columns += before - t.header.columns.len();
                    for row in &mut t.rows {
                        dropped.cells += row.unknown.len() + row.extra.len();
                        row.unknown.clear();
                        row.extra.clear();
                    }
                }
            };
        }
        strip!(&mut self.sml);
        strip!(&mut self.smf);
        strip!(&mut self.sme);
        dropped
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::MzTab;
    use crate::model::table::{Header, Table};
    use crate::vocab::profile::{Profile, ProhibitedProfile};
    use alloc::vec::Vec;

    #[test]
    fn inferred_profile_counts_header_only_tables() {
        fn empty<S, R>() -> Table<'static, S, R> {
            Table {
                header: Header {
                    columns: Vec::new(),
                },
                rows: Vec::new(),
            }
        }
        let mut m = MzTab {
            sme: Some(empty()),
            ..MzTab::default()
        };
        assert_eq!(m.inferred_profile(), Err(ProhibitedProfile::ME), "M+E");
        m.smf = Some(empty());
        assert_eq!(m.inferred_profile(), Ok(Profile::MFE), "M+F+E");
    }

    #[test]
    fn strip_unknown_drops_unrecognized_and_unknown_metadata_layout_lines() {
        use super::LineContent;
        let mut parsed =
            crate::parse("BAD\tline\nMTD\tnot-a-key\tx\nMTD\tmzTab-version\t2.1.0-M\n");
        let _ = parsed.mztab.strip_unknown();
        assert!(
            !parsed
                .mztab
                .layout
                .lines
                .iter()
                .any(|l| matches!(l.content, LineContent::UnknownMetadata)),
            "unknown metadata layout line removed"
        );
        assert_eq!(
            crate::to_string(&parsed.mztab).as_deref(),
            Ok("MTD\tmzTab-version\t2.1.0-M\n")
        );
    }

    #[test]
    fn comments_and_push_comment() {
        let mut parsed = crate::parse("COM\tfirst\nMTD\tmzTab-version\t2.1.0-M\nCOM\n");
        parsed.mztab.layout.push_comment("added");
        parsed.mztab.layout.push_comment("");
        parsed.mztab.layout.push_comment("COM\tverbatim");
        let list: Vec<&str> = parsed.mztab.comments().collect();
        assert_eq!(
            list,
            alloc::vec!["COM\tfirst", "COM", "COM\tadded", "COM", "COM\tverbatim"]
        );
    }
}
