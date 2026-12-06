//! Decoding JSON `Parameter` objects into [`Param`].

use alloc::vec::Vec;

use super::{LazyPath, push_shape, unknown_keys};
use crate::diag::finding::Finding;
use crate::json::value::{Node, Value};
use crate::owned::IntoOwned as _;
use crate::param::Param;
use crate::param::text::{Accession, ParamText};

/// Decodes a `Parameter` JSON object directly into an owned [`Param`].
pub(super) fn read_param(
    node: &Node<'_>,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Option<Param<'static>> {
    if let Value::Object(members) = &node.value {
        let path = at.to_path();
        unknown_keys(
            members,
            &["id", "cv_label", "cv_accession", "name", "value"],
            &path,
            findings,
        );
    }
    let str_field = |key: &str| -> Result<Option<&str>, ()> {
        match node.get(key).map(|n| &n.value) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if s.is_empty() => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(()),
        }
    };
    let value = match node.get("value").map(|n| &n.value) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_ref())),
        Some(Value::Number(n)) => Ok(Some(*n)),
        Some(_) => Err(()),
    };
    let (Ok(label), Ok(accession), Ok(Some(name)), Ok(value)) = (
        str_field("cv_label"),
        str_field("cv_accession"),
        str_field("name"),
        value,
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
