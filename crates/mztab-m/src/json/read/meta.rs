//! Direct decoding of the JSON `metadata` object into [`Metadata`].

use alloc::vec::Vec;
use core::num::NonZeroU32;

use super::emit::{parse_positive_int, read_colunit_item, read_meta_field};
use super::{ReadCx, items, shape_error, unknown_keys};
use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::diag::location::Path;
use crate::json::schema::{Element, Item, METADATA, Shape};
use crate::json::value::{Node, Value};
use crate::model::metadata::Metadata;

pub(super) fn read_metadata(
    node: &Node<'_>,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    let Value::Object(members) = &node.value else {
        cx.report(Code::JsonShape, at, Detail::Expected("an object"));
        return;
    };
    let mut known = Vec::from(["prefix"]);
    for item in METADATA {
        let name = item.json_name();
        known.push(name);
        let Some(value) = node.get(name).filter(|n| !n.is_null()) else {
            continue;
        };
        let here = at.clone().key(name);
        match item {
            Item::Field(_, key, shape) => {
                read_meta_field(value, *shape, *key, &here, meta, cx);
            }
            Item::Element(element) => read_element(element, value, &here, meta, cx),
            Item::Indexed(_, tsv_name, kind) => {
                let mut ids = read_indexed_array(value, &here, meta, cx, |id| kind.resolve(id));
                ids.sort_unstable();
                ids.dedup();
                cx.ids.insert(tsv_name, ids);
            }
            Item::Colunit(_, key) => {
                for (_, unit, there) in items(value, &here, cx) {
                    read_colunit_item(*key, unit, &there, meta, cx);
                }
            }
        }
    }
    unknown_keys(members, &known, at, cx);
}

fn nz(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).unwrap_or(NonZeroU32::MIN)
}

/// The 1-based index of an array item: its `id`, or its position + 1.
fn item_id(item: &Node<'_>, position: u32, at: &Path, cx: &mut ReadCx) -> NonZeroU32 {
    if let Some(value) = item
        .get("id")
        .map(|n| &n.value)
        .filter(|v| !matches!(v, Value::Null))
    {
        if let Value::Number(n) = value
            && let Some(id) = parse_positive_int(n)
        {
            return nz(id);
        }
        let at = at.clone().key("id");
        cx.report(Code::JsonShape, &at, Detail::Expected("a positive integer"));
    }
    nz(position.saturating_add(1))
}

fn read_element(
    element: &Element,
    node: &Node<'_>,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    let mut ids = Vec::new();
    for (position, object, here) in items(node, at, cx) {
        let Value::Object(members) = &object.value else {
            cx.report(Code::JsonShape, &here, Detail::Expected("an object"));
            continue;
        };
        let id = item_id(object, position, &here, cx);
        ids.push(id.get());
        let mut known = Vec::from(["id"]);
        if let Some((json, elem_key, shape)) = element.value {
            known.push(json);
            if let Some(value) = object.get(json).filter(|n| !n.is_null()) {
                let there = here.clone().key(json);
                read_meta_field(value, shape, elem_key.resolve(id, None), &there, meta, cx);
            }
        }
        read_element_props(element, id, object, &here, &mut known, meta, cx);
        // `name` of an ms_run is JSCH's, with no TSV key (DECISIONS D-071).
        if element.json == "ms_run" {
            known.push("name");
        }
        unknown_keys(members, &known, &here, cx);
    }
    ids.sort_unstable();
    ids.dedup();
    cx.ids.insert(element.tsv, ids);
}

fn read_element_props(
    element: &Element,
    elem_id: NonZeroU32,
    object: &Node<'_>,
    here: &Path,
    known: &mut Vec<&'static str>,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    for &(json, elem_key, shape) in element.props {
        known.push(json);
        let Some(value) = object.get(json).filter(|n| !n.is_null()) else {
            continue;
        };
        let there = here.clone().key(json);
        match shape {
            Shape::Indexed => {
                read_indexed_array(value, &there, meta, cx, |pos| {
                    elem_key.resolve(elem_id, Some(pos))
                });
            }
            Shape::Strings => {
                for (n, item, place) in items(value, &there, cx) {
                    let pos = nz(n.saturating_add(1));
                    let key = elem_key.resolve(elem_id, Some(pos));
                    read_meta_field(item, Shape::Text, key, &place, meta, cx);
                }
            }
            _ => {
                let key = elem_key.resolve(elem_id, None);
                read_meta_field(value, shape, key, &there, meta, cx);
            }
        }
    }
}

/// Reads `name[n]` or `elem[id]-sub[n]` parameter arrays, returning the seen indices.
fn read_indexed_array(
    node: &Node<'_>,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
    make_key: impl Fn(NonZeroU32) -> crate::meta::key::MtdKey,
) -> Vec<u32> {
    let mut ids = Vec::new();
    for (position, item, here) in items(node, at, cx) {
        let id = match &item.value {
            Value::Object(_) => item_id(item, position, &here, cx),
            _ => nz(position.saturating_add(1)),
        };
        if item.is_null() {
            continue;
        }
        if matches!(&item.value, Value::Object(_) | Value::String(_)) {
            ids.push(id.get());
            read_meta_field(item, Shape::Indexed, make_key(id), &here, meta, cx);
        } else {
            shape_error::<()>(cx, &here, "a parameter");
        }
    }
    ids
}
