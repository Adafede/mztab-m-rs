//! Direct decoding of the JSON `metadata` object into [`Metadata`].

use alloc::collections::BTreeSet;
use alloc::vec::Vec;
use core::num::NonZeroU32;

use super::meta_values::{read_colunit_item, read_meta_field};
use super::number::parse_positive_int;
use super::{ReadCx, items, shape_error, unknown_keys};
use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::diag::location::Path;
use crate::id::Ix;
use crate::json::schema::{Element, ElementProp, Item, METADATA, Shape};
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
    if let Some(prefix) = node.get("prefix").filter(|n| !n.is_null())
        && !matches!(&prefix.value, Value::String(s) if s == "MTD")
    {
        cx.report(
            Code::JsonShape,
            &at.clone().key("prefix"),
            Detail::Expected("`MTD`"),
        );
    }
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
    unknown_keys(members, &known, at, &mut cx.findings);
}

fn nz(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).unwrap_or(NonZeroU32::MIN)
}

fn explicit_ids(items: &[(u32, &Node<'_>, Path)]) -> BTreeSet<u32> {
    items
        .iter()
        .filter_map(|(_, item, _)| match item.get("id").map(|n| &n.value) {
            Some(Value::Number(n)) => parse_positive_int(n).map(NonZeroU32::get),
            _ => None,
        })
        .collect()
}

fn next_free_id(position: u32, used: &mut BTreeSet<u32>) -> NonZeroU32 {
    let mut candidate = position.saturating_add(1).max(1);
    while !used.insert(candidate) {
        candidate = candidate.saturating_add(1);
    }
    nz(candidate)
}

/// The 1-based index of an array item: its explicit `id`, or a free positive id
/// that does not collide with explicit `id`s in the same array.
fn item_id(
    item: &Node<'_>,
    position: u32,
    at: &Path,
    used: &mut BTreeSet<u32>,
    cx: &mut ReadCx,
) -> NonZeroU32 {
    if let Some(value) = item
        .get("id")
        .map(|n| &n.value)
        .filter(|v| !matches!(v, Value::Null))
    {
        if let Value::Number(n) = value
            && let Some(id) = parse_positive_int(n)
        {
            return id;
        }
        let at = at.clone().key("id");
        cx.report(Code::JsonShape, &at, Detail::Expected("a positive integer"));
    }
    next_free_id(position, used)
}

fn element_known_keys(element: &Element) -> Vec<&'static str> {
    let mut known = Vec::with_capacity(2 + element.props.len());
    known.push("id");
    if let Some((json, _, _)) = element.value {
        known.push(json);
    }
    known.extend(element.props.iter().map(|&(json, _)| json));
    // `name` of an ms_run is JSCH's, with no TSV key (DECISIONS D-071).
    if element.json == "ms_run" {
        known.push("name");
    }
    known
}

fn read_element(
    element: &Element,
    node: &Node<'_>,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    let raw = items(node, at, cx);
    let mut used = explicit_ids(&raw);
    let mut ids = Vec::with_capacity(raw.len());
    let known = element_known_keys(element);
    for (position, object, here) in raw {
        let Value::Object(members) = &object.value else {
            cx.report(Code::JsonShape, &here, Detail::Expected("an object"));
            continue;
        };
        let id = item_id(object, position, &here, &mut used, cx);
        ids.push(id.get());
        if let Some((json, elem_key, shape)) = element.value
            && let Some(value) = object.get(json).filter(|n| !n.is_null())
        {
            let there = here.clone().key(json);
            read_meta_field(value, shape, elem_key.resolve(id), &there, meta, cx);
        }
        read_element_props(element, id, object, &here, meta, cx);
        unknown_keys(members, &known, &here, &mut cx.findings);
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
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    for &(json, prop) in element.props {
        let Some(value) = object.get(json).filter(|n| !n.is_null()) else {
            continue;
        };
        let there = here.clone().key(json);
        match prop {
            ElementProp::IndexedParams(key) => {
                read_indexed_array(value, &there, meta, cx, |pos| {
                    key.resolve(elem_id, Ix::from(pos))
                });
            }
            ElementProp::IndexedStrings(key) => {
                for (n, item, place) in items(value, &there, cx) {
                    let pos = nz(n.saturating_add(1));
                    read_meta_field(
                        item,
                        Shape::Text,
                        key.resolve(elem_id, Ix::from(pos)),
                        &place,
                        meta,
                        cx,
                    );
                }
            }
            ElementProp::Scalar(key, shape) => {
                read_meta_field(value, shape, key.resolve(elem_id), &there, meta, cx);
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
    let raw = items(node, at, cx);
    let mut used = explicit_ids(&raw);
    let mut ids = Vec::with_capacity(raw.len());
    for (position, item, here) in raw {
        let id = match &item.value {
            Value::Object(_) => item_id(item, position, &here, &mut used, cx),
            _ => next_free_id(position, &mut used),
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
