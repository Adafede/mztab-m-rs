//! Parsing (`FromStr`) and formatting (`Display`) for [`MtdKey`].

use core::fmt;
use core::num::NonZeroU32;
use core::str::FromStr;

use super::MtdKey;
use crate::meta::subkey::{
    AssayKey, ContactKey, CvKey, DatabaseKey, InstrumentKey, MsRunKey, ProtocolKey, SampleKey,
    Segment, SoftwareKey, StudyVariableGroupKey, StudyVariableKey, fmt_elem, segment,
};
use crate::vocab::VocabError;

fn from_segments(first: Segment<'_>, rest: Option<Segment<'_>>) -> Option<MtdKey> {
    if let Some(simple) = simple_key(first, rest) {
        return Some(simple);
    }
    let (name, Some(n)) = first else {
        return None;
    };
    let n = NonZeroU32::new(n)?;
    if rest.is_none()
        && let Some(scalar) = bare_indexed_key(name, n)
    {
        return Some(scalar);
    }
    element_key(name, n, rest)
}

fn simple_key(first: Segment<'_>, rest: Option<Segment<'_>>) -> Option<MtdKey> {
    match (first, rest) {
        (("mzTab", None), Some(("version", None))) => Some(MtdKey::Version),
        (("mzTab", None), Some(("ID", None))) => Some(MtdKey::Id),
        (("mzTab", None), Some(("profile", None))) => Some(MtdKey::Profile),
        (("title", None), None) => Some(MtdKey::Title),
        (("description", None), None) => Some(MtdKey::Description),
        (("quantification_method", None), None) => Some(MtdKey::QuantificationMethod),
        (("small_molecule", None), Some(("quantification_unit", None))) => {
            Some(MtdKey::SmallMoleculeQuantificationUnit)
        }
        (("small_molecule_feature", None), Some(("quantification_unit", None))) => {
            Some(MtdKey::SmallMoleculeFeatureQuantificationUnit)
        }
        (("small_molecule", None), Some(("identification_reliability", None))) => {
            Some(MtdKey::SmallMoleculeIdentificationReliability)
        }
        (("colunit", None), Some(("small_molecule", None))) => Some(MtdKey::ColunitSmallMolecule),
        (("colunit", None), Some(("small_molecule_feature", None))) => {
            Some(MtdKey::ColunitSmallMoleculeFeature)
        }
        (("colunit", None), Some(("small_molecule_evidence", None))) => {
            Some(MtdKey::ColunitSmallMoleculeEvidence)
        }
        _ => None,
    }
}

fn bare_indexed_key(name: &str, n: NonZeroU32) -> Option<MtdKey> {
    Some(match name {
        "sample_processing" => MtdKey::SampleProcessing(n.into()),
        "publication" => MtdKey::Publication(n.into()),
        "uri" => MtdKey::Uri(n.into()),
        "external_study_uri" => MtdKey::ExternalStudyUri(n.into()),
        "custom" => MtdKey::Custom(n.into()),
        "derivatization_agent" => MtdKey::DerivatizationAgent(n.into()),
        "id_confidence_measure" => MtdKey::IdConfidenceMeasure(n.into()),
        _ => return None,
    })
}

fn element_key(name: &str, n: NonZeroU32, rest: Option<Segment<'_>>) -> Option<MtdKey> {
    match name {
        "instrument" => InstrumentKey::parse(rest).map(|k| MtdKey::Instrument(n.into(), k)),
        "software" => SoftwareKey::parse(rest).map(|k| MtdKey::Software(n.into(), k)),
        "contact" => ContactKey::parse(rest).map(|k| MtdKey::Contact(n.into(), k)),
        "sample" => SampleKey::parse(rest).map(|k| MtdKey::Sample(n.into(), k)),
        "ms_run" => MsRunKey::parse(rest).map(|k| MtdKey::MsRun(n.into(), k)),
        "assay" => AssayKey::parse(rest).map(|k| MtdKey::Assay(n.into(), k)),
        "study_variable" => {
            StudyVariableKey::parse(rest).map(|k| MtdKey::StudyVariable(n.into(), k))
        }
        "study_variable_group" => {
            StudyVariableGroupKey::parse(rest).map(|k| MtdKey::StudyVariableGroup(n.into(), k))
        }
        "protocol" => ProtocolKey::parse(rest).map(|k| MtdKey::Protocol(n.into(), k)),
        "cv" => CvKey::parse(rest).map(|k| MtdKey::Cv(n.into(), k)),
        "database" => DatabaseKey::parse(rest).map(|k| MtdKey::Database(n.into(), k)),
        _ => None,
    }
}

impl FromStr for MtdKey {
    type Err = VocabError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || VocabError::new("a metadata key");
        let mut parts = s.split('-');
        let first = segment(parts.next().ok_or_else(err)?).ok_or_else(err)?;
        let second = parts.next().map(segment);
        if parts.next().is_some() {
            return Err(err());
        }
        let second = match second {
            None => None,
            Some(seg) => Some(seg.ok_or_else(err)?),
        };
        from_segments(first, second).ok_or_else(err)
    }
}

impl fmt::Display for MtdKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Version => f.write_str("mzTab-version"),
            Self::Id => f.write_str("mzTab-ID"),
            Self::Profile => f.write_str("mzTab-profile"),
            Self::Title => f.write_str("title"),
            Self::Description => f.write_str("description"),
            Self::QuantificationMethod => f.write_str("quantification_method"),
            Self::SmallMoleculeQuantificationUnit => {
                f.write_str("small_molecule-quantification_unit")
            }
            Self::SmallMoleculeFeatureQuantificationUnit => {
                f.write_str("small_molecule_feature-quantification_unit")
            }
            Self::SmallMoleculeIdentificationReliability => {
                f.write_str("small_molecule-identification_reliability")
            }
            Self::ColunitSmallMolecule => f.write_str("colunit-small_molecule"),
            Self::ColunitSmallMoleculeFeature => f.write_str("colunit-small_molecule_feature"),
            Self::ColunitSmallMoleculeEvidence => f.write_str("colunit-small_molecule_evidence"),
            Self::SampleProcessing(n) => write!(f, "sample_processing[{}]", n.get()),
            Self::Publication(n) => n.fmt(f),
            Self::Uri(n) => write!(f, "uri[{}]", n.get()),
            Self::ExternalStudyUri(n) => write!(f, "external_study_uri[{}]", n.get()),
            Self::Custom(n) => write!(f, "custom[{}]", n.get()),
            Self::DerivatizationAgent(n) => write!(f, "derivatization_agent[{}]", n.get()),
            Self::IdConfidenceMeasure(n) => n.fmt(f),
            Self::Instrument(n, k) => fmt_elem(f, n, k),
            Self::Software(n, k) => fmt_elem(f, n, k),
            Self::Contact(n, k) => fmt_elem(f, n, k),
            Self::Sample(n, k) => fmt_elem(f, n, k),
            Self::MsRun(n, k) => fmt_elem(f, n, k),
            Self::Assay(n, k) => fmt_elem(f, n, k),
            Self::StudyVariable(n, k) => fmt_elem(f, n, k),
            Self::StudyVariableGroup(n, k) => fmt_elem(f, n, k),
            Self::Protocol(n, k) => fmt_elem(f, n, k),
            Self::Cv(n, k) => fmt_elem(f, n, k),
            Self::Database(n, k) => fmt_elem(f, n, k),
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::MtdKey;

    #[test]
    fn from_str_round_trips() {
        assert_eq!("title".parse::<MtdKey>(), Ok(MtdKey::Title));
        assert!("bogus".parse::<MtdKey>().is_err());
    }
}
