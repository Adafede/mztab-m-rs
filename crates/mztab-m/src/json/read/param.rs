//! Decoding JSON `Parameter` objects into [`Param`].

use alloc::vec::Vec;

use super::{LazyPath, push_shape, unknown_keys};
use crate::diag::finding::Finding;
use crate::json::value::Value;
use crate::owned::IntoOwned as _;
use crate::param::Param;
use crate::param::text::{Accession, ParamText};

fn str_field<'a>(val: Option<&'a Value<'_>>) -> Result<Option<&'a str>, ()> {
    match val {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(()),
    }
}

/// Decodes a `Parameter` JSON object directly into an owned [`Param`].
pub(super) fn read_param(
    node: &Value<'_>,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Option<Param<'static>> {
    let mut label = None;
    let mut accession = None;
    let mut name = None;
    let mut value = None;
    if let Value::Object(members) = node {
        unknown_keys(
            members,
            &["id", "cv_label", "cv_accession", "name", "value"],
            at,
            findings,
        );
        for (k, v) in members {
            match k.as_ref() {
                "cv_label" if label.is_none() => label = Some(v),
                "cv_accession" if accession.is_none() => accession = Some(v),
                "name" if name.is_none() => name = Some(v),
                "value" if value.is_none() => value = Some(v),
                _ => {}
            }
        }
    }
    let val_field = match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_ref())),
        Some(Value::Number(n)) => Ok(Some(*n)),
        Some(_) => Err(()),
    };
    let (Ok(label), Ok(accession), Ok(Some(name)), Ok(value)) = (
        str_field(label),
        str_field(accession),
        str_field(name),
        val_field,
    ) else {
        push_shape(findings, at, "a parameter");
        return None;
    };
    let built = (|| {
        let value = value.map(ParamText::new).transpose().ok()?;
        let name = ParamText::new(name).ok()?;
        Some(match (label, accession) {
            (None, None) => Param::User { name, value },
            (Some(label), Some(accession)) => Param::Cv {
                label: ParamText::new(label).ok()?,
                accession: Accession::new(ParamText::new(accession).ok()?),
                name,
                value,
            },
            _ => return None,
        })
    })();
    built.map_or_else(
        || {
            push_shape(findings, at, "a parameter");
            None
        },
        |param| Some(param.into_owned()),
    )
}
