//! Decoding JSON `Parameter` objects into [`Param`].

use alloc::borrow::Cow;
use alloc::vec::Vec;

use super::{LazyPath, push_shape, unknown_keys};
use crate::diag::finding::Finding;
use crate::json::value::Value;
use crate::param::text::{Accession, ParamText};
use crate::param::{ExtendedParam, Param};

fn cow_field<'a>(val: Option<&Value<'a>>) -> Result<Option<Cow<'a, str>>, ()> {
    match val {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(match s {
            Cow::Borrowed(b) => Cow::Borrowed(*b),
            Cow::Owned(o) => Cow::Owned(o.clone()),
        })),
        Some(_) => Err(()),
    }
}

fn param_text(cow: Cow<'_, str>) -> Option<ParamText<'_>> {
    match cow {
        Cow::Borrowed(s) => ParamText::new(s).ok(),
        Cow::Owned(s) => ParamText::owned(s).ok(),
    }
}

/// Decodes a `Parameter` JSON object directly into a [`Param<'a>`], borrowing
/// unescaped strings and numeric lexemes from the input.
pub(super) fn read_param<'a>(
    node: &Value<'a>,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Option<Param<'a>> {
    read(node, at, findings, false).map(|p| p.into_parts().0)
}

/// Like [`read_param`], for an `ExtendedParameter`: its `value` may be a
/// `Parameter` object.
pub(super) fn read_extended_param<'a>(
    node: &Value<'a>,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Option<ExtendedParam<'a>> {
    read(node, at, findings, true)
}

fn read<'a>(
    node: &Value<'a>,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
    nesting: bool,
) -> Option<ExtendedParam<'a>> {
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
    let mut nested = None;
    let val_field = match value {
        None | Some(Value::Null) => Ok(None),
        Some(object @ Value::Object(_)) if nesting => {
            nested = Some(read_param(object, at, findings)?);
            Ok(None)
        }
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(match s {
            Cow::Borrowed(b) => Cow::Borrowed(*b),
            Cow::Owned(o) => Cow::Owned(o.clone()),
        })),
        Some(Value::Number(n)) => Ok(Some(Cow::Borrowed(*n))),
        Some(_) => Err(()),
    };
    let (Ok(label), Ok(accession), Ok(Some(name)), Ok(value)) = (
        cow_field(label),
        cow_field(accession),
        cow_field(name),
        val_field,
    ) else {
        push_shape(findings, at, "a parameter");
        return None;
    };
    let built = (|| {
        let value = match value {
            Some(v) => Some(param_text(v)?),
            None => None,
        };
        let name = param_text(name)?;
        Some(match (label, accession) {
            (None, None) => Param::User { name, value },
            (Some(label), Some(accession)) => Param::Cv {
                label: param_text(label)?,
                accession: Accession::new(param_text(accession)?),
                name,
                value,
            },
            _ => return None,
        })
    })();
    let Some(param) = built else {
        push_shape(findings, at, "a parameter");
        return None;
    };
    Some(ExtendedParam::from_parts(param, nested))
}
