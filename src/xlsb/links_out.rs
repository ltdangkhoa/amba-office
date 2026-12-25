//! Hyperlink edits saved back into a `.xlsb` worksheet (BIN17c).
//!
//! The twin shows each BrtHLink as a link on the first cell of its range. A save compares
//! the twin's links with the part's records: a record whose link is still there is kept
//! byte for byte (with its own range), the others are removed, and each new link gets a
//! BrtHLink at the place [MS-XLSB] gives the family ([`super::order`]). An external target
//! gets a new relationship of the sheet; a relationship no remaining record names is
//! dropped. A place in the workbook goes in the record's location field.

use std::collections::{BTreeMap, HashSet};

use crate::verifier::xml::{self, El, Node};

use super::notes::{link_of, targets, Targets};
use super::records::{self, put_record, rt, Rd};
use crate::xls::SaveError;
use crate::xlsx::notes::{CellLink, LinkTarget};

const HYPERLINK_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// A link as the twin shows it: (row, col, url, location, tooltip).
pub(super) type Key = (u32, u32, Option<String>, Option<String>, Option<String>);

/// A rewritten worksheet part and, when they changed, its relationships.
pub(super) type Rewritten = (Vec<u8>, Option<Vec<u8>>);

/// The keys of twin links, sorted.
pub(super) fn keys(links: &[CellLink]) -> Vec<Key> {
    let mut out: Vec<Key> = links
        .iter()
        .map(|l| {
            (
                l.row,
                l.col,
                l.url.clone(),
                l.location.clone(),
                l.tooltip.clone(),
            )
        })
        .collect();
    out.sort();
    out
}

fn key_of(body: &[u8], rels: &Targets<'_>) -> Option<Key> {
    let (row, col, target, tooltip) = link_of(body, rels)?;
    Some(match target {
        LinkTarget::Url(u) => (row, col, Some(u), None, tooltip),
        LinkTarget::Location(l) => (row, col, None, Some(l), tooltip),
    })
}

/// The relationship id a BrtHLink names, if any.
fn rel_id(body: &[u8]) -> Option<String> {
    let mut c = Rd::new(body);
    c.skip(16);
    c.nullable_wide().filter(|id| !id.is_empty() && !c.short)
}

fn wide(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend((units.len() as u32).to_le_bytes());
    units.iter().for_each(|u| out.extend(u.to_le_bytes()));
}

/// A BrtHLink on one cell: an external target through `rel`, or a place in `location`.
fn hlink(key: &Key, rel: Option<&str>) -> Vec<u8> {
    let (row, col, _, location, tooltip) = key;
    let mut body = Vec::new();
    [*row, *row, *col, *col]
        .iter()
        .for_each(|v| body.extend(v.to_le_bytes()));
    match rel {
        Some(id) => wide(&mut body, id),
        None => body.extend(u32::MAX.to_le_bytes()),
    }
    wide(&mut body, location.as_deref().unwrap_or(""));
    wide(&mut body, tooltip.as_deref().unwrap_or(""));
    wide(&mut body, "");
    let mut out = Vec::new();
    put_record(&mut out, rt::HLINK, &body);
    out
}

fn fail(reason: impl Into<String>) -> SaveError {
    SaveError {
        code: "xlsb_edit_unsupported",
        reason: reason.into(),
    }
}

/// The worksheet part and its relationships rewritten so the part's hyperlinks are `want`.
/// `rels` are the part's relationships (id, type, resolved target), `rels_xml` the raw
/// relationships part. `None` when the records already show `want`; the relationships
/// come back only when they change.
pub(super) fn rewrite(
    data: &[u8],
    rels: &[(String, String, String)],
    rels_xml: Option<&[u8]>,
    want: &[CellLink],
) -> Result<Option<Rewritten>, SaveError> {
    let recs = records::all(data).map_err(|e| fail(e.to_string()))?;
    let rels = targets(rels);
    // Each wanted link with how often it is still to be found.
    let mut missing: BTreeMap<Key, usize> = BTreeMap::new();
    for key in keys(want) {
        *missing.entry(key).or_default() += 1;
    }
    let mut dropped = Vec::new();
    let mut kept_rels = HashSet::new();
    let mut gone_rels = HashSet::new();
    let mut last_kept = None;
    for (i, r) in recs.iter().enumerate() {
        if r.rt != rt::HLINK || r.depth != 1 {
            continue;
        }
        let body = &data[r.body.clone()];
        // A link the converter cannot show (no target) stays as it is.
        let stays = key_of(body, &rels).is_none_or(|k| {
            missing.get_mut(&k).is_some_and(|left| {
                let found = *left > 0;
                *left = left.saturating_sub(1);
                found
            })
        });
        if stays {
            kept_rels.extend(rel_id(body));
            last_kept = Some(i);
        } else {
            gone_rels.extend(rel_id(body));
            dropped.push(i);
        }
    }
    missing.retain(|_, left| *left > 0);
    if dropped.is_empty() && missing.is_empty() {
        return Ok(None);
    }
    let mut doc = match rels_xml {
        Some(raw) => xml::parse(raw).map_err(|e| fail(format!("sheet relationships: {e}")))?,
        None => xml::Doc {
            decl: Some(r#"xml version="1.0" encoding="UTF-8" standalone="yes""#.into()),
            root: El::new("Relationships").with_attr("xmlns", RELS_NS),
        },
    };
    // Relationships of removed links that no kept link names.
    let before = doc.root.children.len();
    doc.root.children.retain(|n| {
        let Node::El(e) = n else { return true };
        let id = e.get("Id").unwrap_or_default();
        !(e.get("Type") == Some(HYPERLINK_REL) && gone_rels.contains(id) && !kept_rels.contains(id))
    });
    let mut rels_changed = doc.root.children.len() != before;
    let used: HashSet<String> = doc
        .root
        .els()
        .filter_map(|e| e.get("Id").map(String::from))
        .collect();
    let mut added = Vec::new();
    let mut free = (1..)
        .map(|n| format!("rId{n}"))
        .filter(|id| !used.contains(id));
    let new = missing
        .iter()
        .flat_map(|(key, &left)| std::iter::repeat_n(key, left));
    for key in new {
        let rel = match &key.2 {
            Some(url) => {
                let id = free.next().expect("a free id");
                rels_changed = true;
                doc.root.children.push(Node::El(
                    El::new("Relationship")
                        .with_attr("Id", &id)
                        .with_attr("Type", HYPERLINK_REL)
                        .with_attr("Target", url)
                        .with_attr("TargetMode", "External"),
                ));
                Some(id)
            }
            None => None,
        };
        added.extend(hlink(key, rel.as_deref()));
    }
    // New links go after the kept ones, or where the family starts.
    let at = match last_kept {
        Some(i) => recs[i].body.end,
        None => {
            let i = super::order::insert_at(&recs, rt::HLINK);
            recs.get(i).map_or(data.len(), |r| r.header.start)
        }
    };
    let mut out = Vec::with_capacity(data.len() + added.len());
    let mut pos = 0;
    let mut cuts: Vec<(usize, usize)> = dropped
        .iter()
        .map(|&i| (recs[i].header.start, recs[i].body.end))
        .collect();
    cuts.push((at, at));
    cuts.sort();
    for (start, end) in cuts {
        out.extend_from_slice(&data[pos..start]);
        if (start, end) == (at, at) {
            out.extend_from_slice(&added);
        }
        pos = end;
    }
    out.extend_from_slice(&data[pos..]);
    Ok(Some((out, rels_changed.then(|| xml::to_bytes(&doc)))))
}
