//! "Dọn file" (TASK-872): removing what makes a workbook heavy without changing what it shows.
//!
//! Files that went through many versions of Excel often carry millions of empty `<c>`
//! elements with a style that draws nothing, out to column XFD, and tens of thousands of
//! named cell styles no cell uses. Excel reads them on every open and save.
//!
//! - [`tidy_sheet_xml`] drops empty self-closing cells the caller's rule says may go (the
//!   host keeps every cell inside the content range and every cell whose removal would
//!   change the look), and sets `<dimension>` to the cells left.
//! - [`tidy_styles_xml`] drops `cellStyleXfs` entries and `cellStyles` that no `cellXfs`
//!   entry uses (built-in styles stay) and renumbers the `xfId` references. `cellXfs`
//!   indexes are unchanged, so no cell's `s` changes.
//!
//! Both work on the part's bytes: everything not removed is copied as it was.

use std::collections::{BTreeMap, BTreeSet};

use crate::verifier::xml;

use super::size_patch::{find, find_tag, sheet_head, tag_end};
use super::EResult;

/// A worksheet part after [`tidy_sheet_xml`].
#[derive(Debug, Clone)]
pub struct TidySheet {
    /// The part's new bytes.
    pub xml: Vec<u8>,
    /// Removed cells, 0-based `(row, col)`, in file order.
    pub removed: Vec<(u32, u32)>,
    /// The new `<dimension ref>` (`None` when the sheet has no `<dimension>` or no cell left).
    pub dimension: Option<String>,
}

/// Value of attribute `key` in a start tag (raw, unescaped quotes only).
fn attr_of<'a>(tag: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let mut i = 0;
    while let Some(p) = find(tag, key, i) {
        let before = tag.get(p.wrapping_sub(1)).copied();
        let rest = &tag[p + key.len()..];
        if matches!(before, Some(b' ' | b'\t' | b'\r' | b'\n')) && rest.starts_with(b"=\"") {
            let v = &rest[2..];
            let end = v.iter().position(|&b| b == b'"')?;
            return Some(&v[..end]);
        }
        i = p + 1;
    }
    None
}

/// 0-based (row, col) of an A1 reference.
fn parse_ref(r: &[u8]) -> Option<(u32, u32)> {
    let letters = r.iter().take_while(|b| b.is_ascii_alphabetic()).count();
    if letters == 0 || letters > 3 {
        return None;
    }
    let mut col = 0u32;
    for &b in &r[..letters] {
        col = col * 26 + (b.to_ascii_uppercase() - b'A') as u32 + 1;
    }
    let row: u32 = std::str::from_utf8(&r[letters..]).ok()?.parse().ok()?;
    (row >= 1 && col >= 1).then(|| (row - 1, col - 1))
}

fn col_letters(mut c: u32) -> String {
    let mut s = Vec::new();
    c += 1;
    while c > 0 {
        s.push(b'A' + ((c - 1) % 26) as u8);
        c = (c - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// Drops the empty self-closing `<c>` elements for which `remove(row, col, style)` is true
/// (0-based, `style` the `s` index, 0 when absent) and rewrites `<dimension>` to the cells
/// left. `Ok(None)`: nothing to remove, or a shape this does not handle (a prefixed
/// namespace, a cell without `r`).
pub fn tidy_sheet_xml(
    xml: &[u8],
    remove: impl Fn(u32, u32, u32) -> bool,
) -> EResult<Option<TidySheet>> {
    let Some(head) = sheet_head(xml) else {
        return Ok(None);
    };
    let open_end = tag_end(xml, head.sheet_data).ok_or("unterminated <sheetData>")?;
    if xml[open_end - 2] == b'/' {
        return Ok(None);
    }
    let data_end = find(xml, b"</sheetData>", open_end).ok_or("no </sheetData>")?;
    let mut body = Vec::with_capacity(data_end - open_end);
    let mut removed = Vec::new();
    let mut kept: Option<(u32, u32, u32, u32)> = None;
    let mut copied = open_end;
    let mut at = open_end;
    while let Some(start) = find_tag(&xml[..data_end], b"c", at) {
        let end = tag_end(xml, start).ok_or("unterminated <c>")?;
        let tag = &xml[start..end];
        let Some(pos) = attr_of(tag, b"r").and_then(parse_ref) else {
            return Ok(None);
        };
        let empty = tag.ends_with(b"/>");
        let style = attr_of(tag, b"s")
            .and_then(|s| std::str::from_utf8(s).ok()?.parse().ok())
            .unwrap_or(0);
        if empty && remove(pos.0, pos.1, style) {
            body.extend_from_slice(&xml[copied..start]);
            copied = end;
            removed.push(pos);
        } else {
            let k = kept.get_or_insert((pos.0, pos.1, pos.0, pos.1));
            *k = (
                k.0.min(pos.0),
                k.1.min(pos.1),
                k.2.max(pos.0),
                k.3.max(pos.1),
            );
        }
        at = end;
    }
    if removed.is_empty() {
        return Ok(None);
    }
    body.extend_from_slice(&xml[copied..data_end]);

    let dimension = kept.map(|(r0, c0, r1, c1)| {
        let a = format!("{}{}", col_letters(c0), r0 + 1);
        let b = format!("{}{}", col_letters(c1), r1 + 1);
        if a == b {
            a
        } else {
            format!("{a}:{b}")
        }
    });
    let mut out = Vec::with_capacity(open_end + body.len() + (xml.len() - data_end));
    let dim = find_tag(&xml[..head.sheet_data], b"dimension", 0);
    match (dim, &dimension) {
        (Some(d), Some(new)) => {
            let d_end = tag_end(xml, d).ok_or("unterminated <dimension>")?;
            out.extend_from_slice(&xml[..d]);
            out.extend_from_slice(format!(r#"<dimension ref="{new}"/>"#).as_bytes());
            out.extend_from_slice(&xml[d_end..open_end]);
        }
        _ => out.extend_from_slice(&xml[..open_end]),
    }
    out.extend_from_slice(&body);
    out.extend_from_slice(&xml[data_end..]);
    Ok(Some(TidySheet {
        xml: out,
        removed,
        dimension: dim.and(dimension),
    }))
}

/// The styles part after [`tidy_styles_xml`].
#[derive(Debug, Clone)]
pub struct TidyStyles {
    /// The part's new bytes.
    pub xml: Vec<u8>,
    /// `cellStyleXfs` entries removed.
    pub removed_xfs: usize,
    /// `cellStyles` removed.
    pub removed_styles: usize,
}

/// Counts of the styles part: (`cellStyleXfs`, `cellStyles`, those of them no `cellXfs`
/// entry uses), read with [`tidy_styles_xml`]'s rules.
pub fn named_style_counts(styles: &[u8]) -> EResult<(usize, usize, usize)> {
    let doc = xml::parse(styles)?;
    let r = &doc.root;
    let used = used_style_xfs(r);
    let xfs = r.child("cellStyleXfs").map_or(0, |e| e.els().count());
    let (all, unused) = r.child("cellStyles").map_or((0, 0), |e| {
        let all = e.els().count();
        let unused = e.els().filter(|s| !keeps_named(s, &used)).count();
        (all, unused)
    });
    Ok((xfs, all, unused))
}

fn xf_id(e: &xml::El) -> u32 {
    e.get("xfId")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0)
}

/// `cellStyleXfs` indexes some `cellXfs` entry uses (0, Normal, always).
fn used_style_xfs(root: &xml::El) -> BTreeSet<u32> {
    let mut used: BTreeSet<u32> = [0].into_iter().collect();
    if let Some(x) = root.child("cellXfs") {
        used.extend(x.els().map(xf_id));
    }
    used
}

/// A named style stays when it is built in or a cell format uses its xf.
fn keeps_named(s: &xml::El, used: &BTreeSet<u32>) -> bool {
    s.get("builtinId").is_some() || used.contains(&xf_id(s))
}

/// Drops unused named styles (see the module docs); `Ok(None)` when none is unused.
pub fn tidy_styles_xml(styles: &[u8]) -> EResult<Option<TidyStyles>> {
    let mut doc = xml::parse(styles)?;
    let used = used_style_xfs(&doc.root);
    let Some(named) = doc.root.child("cellStyles") else {
        return Ok(None);
    };
    let kept_named: Vec<bool> = named.els().map(|s| keeps_named(s, &used)).collect();
    let mut keep_xf = used.clone();
    keep_xf.extend(
        named
            .els()
            .zip(&kept_named)
            .filter(|(_, k)| **k)
            .map(|(s, _)| xf_id(s)),
    );
    let Some(style_xfs) = doc.root.child("cellStyleXfs") else {
        return Ok(None);
    };
    let total = style_xfs.els().count();
    let mut map: BTreeMap<u32, u32> = BTreeMap::new();
    for i in 0..total as u32 {
        if keep_xf.contains(&i) {
            map.insert(i, map.len() as u32);
        }
    }
    let removed_xfs = total - map.len();
    let removed_styles = kept_named.iter().filter(|k| !**k).count();
    if removed_xfs == 0 && removed_styles == 0 {
        return Ok(None);
    }
    // An xfId past the list (a broken file) keeps its number; Excel resolves it to Normal.
    let renumber = |e: &mut xml::El, map: &BTreeMap<u32, u32>| {
        if let Some(v) = e.get("xfId").and_then(|v| v.trim().parse::<u32>().ok()) {
            if let Some(n) = map.get(&v) {
                e.set("xfId", &n.to_string());
            }
        }
    };
    let mut retain = |name: &str, keep: &dyn Fn(usize, &xml::El) -> bool| {
        if let Some(list) = doc.root.child_mut(name) {
            let mut i = 0;
            list.children.retain(|n| match n {
                xml::Node::El(e) => {
                    let k = keep(i, e);
                    i += 1;
                    k
                }
                _ => true,
            });
            let n = list.els().count();
            if list.get("count").is_some() {
                list.set("count", &n.to_string());
            }
        }
    };
    retain("cellStyleXfs", &|i, _| map.contains_key(&(i as u32)));
    retain("cellStyles", &|i, _| kept_named[i]);
    for name in ["cellXfs", "cellStyles"] {
        if let Some(list) = doc.root.child_mut(name) {
            for e in list.els_mut() {
                renumber(e, &map);
            }
        }
    }
    Ok(Some(TidyStyles {
        xml: xml::to_bytes(&doc),
        removed_xfs,
        removed_styles,
    }))
}

#[cfg(test)]
#[path = "tidy_tests.rs"]
mod tests;
