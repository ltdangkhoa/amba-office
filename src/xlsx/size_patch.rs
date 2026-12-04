//! Column widths and row heights patched into a worksheet part as a byte splice (TASK-872).
//!
//! A resize changes no value, so the owner's fast resize path never parses the sheet into a
//! DOM: it rewrites only the `<cols>` element (same span rules as [`Workbook::set_col_width`])
//! and the start tags of the resized `<row>` elements (same attributes as
//! [`Workbook::set_row_height`]); every other byte of the part is copied. A 49 MB sheet of 2M
//! styled cells is patched in a few milliseconds.
//!
//! Shapes the splice does not handle return `Ok(None)` and the caller falls back to the full
//! engine edit: a prefixed worksheet namespace, a resized row that has no `<row>` element, a
//! `<row>` without `r`, or a row the engine would drop (left with only its number).
//!
//! [`Workbook::set_col_width`]: super::Workbook::set_col_width
//! [`Workbook::set_row_height`]: super::Workbook::set_row_height

use crate::verifier::xml::{self, El, Node};
use quick_xml::events::BytesStart;

use super::cells::{read_cols, set_col, write_spans};
use super::{fmt_num, EResult};

/// The patched part and what changed in it.
#[derive(Debug, Clone)]
pub struct PatchedSheet {
    /// The whole worksheet part after the patch.
    pub xml: Vec<u8>,
    /// The new `<cols>` element, when columns were resized.
    pub cols_xml: Option<Vec<u8>>,
    /// New start tags of the resized rows (1-based `r` order), as written.
    pub row_tags: Vec<(u32, Vec<u8>)>,
}

/// Byte offset of `needle` in `hay` at or after `from`.
pub(crate) fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let first = *needle.first()?;
    let mut i = from;
    while i + needle.len() <= hay.len() {
        let j = i + hay[i..].iter().position(|&b| b == first)?;
        if j + needle.len() > hay.len() {
            return None;
        }
        if &hay[j..j + needle.len()] == needle {
            return Some(j);
        }
        i = j + 1;
    }
    None
}

/// Offset of the start tag `<name` (followed by a space, `>` or `/`) at or after `from`.
pub(crate) fn find_tag(hay: &[u8], name: &[u8], from: usize) -> Option<usize> {
    let mut pat = Vec::with_capacity(name.len() + 1);
    pat.push(b'<');
    pat.extend_from_slice(name);
    let mut i = from;
    loop {
        let j = find(hay, &pat, i)?;
        match hay.get(j + pat.len()) {
            Some(b' ' | b'>' | b'/' | b'\t' | b'\r' | b'\n') => return Some(j),
            _ => i = j + 1,
        }
    }
}

/// End (exclusive) of the tag starting at `start`: the byte after its `>`, quotes respected.
pub(crate) fn tag_end(hay: &[u8], start: usize) -> Option<usize> {
    let mut quote = 0u8;
    for (k, &b) in hay[start..].iter().enumerate() {
        match (quote, b) {
            (0, b'"' | b'\'') => quote = b,
            (0, b'>') => return Some(start + k + 1),
            (q, c) if q != 0 && c == q => quote = 0,
            _ => {}
        }
    }
    None
}

/// Where the parts of a worksheet are: `<sheetData` and the `<cols>` element before it.
pub(crate) struct SheetHead {
    /// Offset of `<sheetData`.
    pub sheet_data: usize,
    /// `<cols>…</cols>` (or `<cols/>`) as a byte range; empty at `sheet_data` when absent.
    pub cols: std::ops::Range<usize>,
}

/// The head of an unprefixed worksheet part, or `None` when the splice does not apply.
pub(crate) fn sheet_head(xml: &[u8]) -> Option<SheetHead> {
    let root = find_tag(xml, b"worksheet", 0)?;
    // Only a declaration may come before the root (a prefixed root has `<x:worksheet`).
    if xml[..root].contains(&b'<') && find(&xml[..root], b"<?xml", 0).is_none() {
        return None;
    }
    let sheet_data = find_tag(xml, b"sheetData", root)?;
    let head = &xml[..sheet_data];
    let cols = match find_tag(head, b"cols", root) {
        Some(cs) => {
            let open_end = tag_end(head, cs)?;
            if head[open_end - 2] == b'/' {
                cs..open_end
            } else {
                let ce = find(head, b"</cols>", open_end)?;
                cs..ce + b"</cols>".len()
            }
        }
        None => sheet_data..sheet_data,
    };
    Some(SheetHead { sheet_data, cols })
}

/// `<cols>` after setting 0-based `cols` to their widths (0 hides), as the engine writes it.
fn patched_cols(fragment: &[u8], cols: &[(u32, f64)]) -> EResult<Vec<u8>> {
    let mut root = El::new("worksheet");
    if !fragment.is_empty() {
        let doc = xml::parse(fragment).map_err(|e| format!("<cols>: {e}"))?;
        root.children.push(Node::El(doc.root));
    }
    let mut spans = read_cols(&root);
    for &(col, width) in cols {
        if !(0.0..=255.0).contains(&width) {
            return Err(format!("column width {width} out of range 0–255"));
        }
        set_col(&mut spans, col + 1, |e| {
            e.set("width", &fmt_num(width));
            e.set("customWidth", "1");
            if width == 0.0 {
                e.set("hidden", "1");
            } else {
                e.remove("hidden");
            }
        });
    }
    write_spans(&mut root, spans);
    let el = root.child("cols").ok_or("no <cols> written")?;
    let mut out = String::new();
    xml::write_el(el, &mut out);
    Ok(out.into_bytes())
}

/// `(key, raw value)` pairs of a start tag, in order.
pub(crate) type RawAttrs = Vec<(Vec<u8>, Vec<u8>)>;

/// Attributes of a start tag and whether it is self-closing.
pub(crate) fn tag_attrs(tag: &[u8]) -> EResult<(RawAttrs, bool)> {
    let empty = tag.ends_with(b"/>");
    let inner = &tag[1..tag.len() - if empty { 2 } else { 1 }];
    let name_len = inner
        .iter()
        .position(|b| b.is_ascii_whitespace())
        .unwrap_or(inner.len());
    let start = BytesStart::from_content(
        std::str::from_utf8(inner).map_err(|e| e.to_string())?,
        name_len,
    );
    let mut out = Vec::new();
    for a in start.attributes() {
        let a = a.map_err(|e| format!("row tag: {e}"))?;
        out.push((
            a.key.as_ref().as_bytes().to_vec(),
            a.value.as_bytes().to_vec(),
        ));
    }
    Ok((out, empty))
}

fn set_attr(attrs: &mut RawAttrs, k: &[u8], v: &[u8]) {
    match attrs.iter_mut().find(|(key, _)| key == k) {
        Some(a) => a.1 = v.to_vec(),
        None => attrs.push((k.to_vec(), v.to_vec())),
    }
}

/// The row tag after setting its height (`None`: automatic), or `None` when the engine would
/// drop the row instead.
fn patched_row(tag: &[u8], height: Option<f64>, childless: bool) -> EResult<Option<Vec<u8>>> {
    let (mut attrs, empty) = tag_attrs(tag)?;
    match height {
        Some(h) if !(0.0..=super::row_height::MAX_ROW_HEIGHT).contains(&h) => {
            return Err(format!("row height {h} out of range"));
        }
        Some(0.0) => {
            set_attr(&mut attrs, b"hidden", b"1");
            set_attr(&mut attrs, b"customHeight", b"1");
        }
        Some(h) => {
            set_attr(&mut attrs, b"ht", fmt_num(h).as_bytes());
            set_attr(&mut attrs, b"customHeight", b"1");
            attrs.retain(|(k, _)| k != b"hidden");
        }
        None => attrs.retain(|(k, _)| !matches!(k.as_slice(), b"ht" | b"customHeight" | b"hidden")),
    }
    let bare = attrs.iter().all(|(k, _)| k == b"r" || k == b"spans");
    if bare && (empty || childless) {
        return Ok(None);
    }
    let mut out = b"<row".to_vec();
    for (k, v) in &attrs {
        out.push(b' ');
        out.extend_from_slice(k);
        out.extend_from_slice(b"=\"");
        out.extend_from_slice(v);
        out.push(b'"');
    }
    out.extend_from_slice(if empty { b"/>" } else { b">" });
    Ok(Some(out))
}

/// 1-based `r` of a row start tag.
pub(crate) fn row_number(tag: &[u8]) -> Option<u32> {
    let (attrs, _) = tag_attrs(tag).ok()?;
    let (_, v) = attrs.into_iter().find(|(k, _)| k == b"r")?;
    std::str::from_utf8(&v).ok()?.trim().parse().ok()
}

/// Patches 0-based `cols` widths and `rows` heights into the worksheet part `xml` (see the
/// module docs). `Ok(None)`: the splice does not apply; use the engine.
pub fn patch_sheet_sizes(
    xml: &[u8],
    cols: &[(u32, f64)],
    rows: &[(u32, Option<f64>)],
) -> EResult<Option<PatchedSheet>> {
    let Some(head) = sheet_head(xml) else {
        return Ok(None);
    };
    let mut out = Vec::with_capacity(xml.len() + 256);
    let cols_xml = if cols.is_empty() {
        out.extend_from_slice(&xml[..head.sheet_data]);
        None
    } else {
        let new = patched_cols(&xml[head.cols.clone()], cols)?;
        out.extend_from_slice(&xml[..head.cols.start]);
        out.extend_from_slice(&new);
        out.extend_from_slice(&xml[head.cols.end..head.sheet_data]);
        Some(new)
    };

    // Resized rows, ascending by 1-based number (the last size given for a row wins).
    let mut want: Vec<(u32, Option<f64>)> = Vec::new();
    for &(r, h) in rows {
        match want.iter_mut().find(|w| w.0 == r + 1) {
            Some(w) => w.1 = h,
            None => want.push((r + 1, h)),
        }
    }
    want.sort_by_key(|w| w.0);
    let mut row_tags = Vec::new();
    let mut copied = head.sheet_data;
    let mut at = head.sheet_data;
    for (r, h) in want {
        let (start, end) = loop {
            let Some(start) = find_tag(xml, b"row", at) else {
                return Ok(None); // no such row: the engine inserts it
            };
            let end = tag_end(xml, start).ok_or("unterminated <row> tag")?;
            match row_number(&xml[start..end]) {
                None => return Ok(None),
                Some(n) if n == r => break (start, end),
                Some(n) if n > r => return Ok(None),
                Some(_) => at = end,
            }
        };
        let childless = xml[end..].starts_with(b"</row>");
        let Some(tag) = patched_row(&xml[start..end], h, childless)? else {
            return Ok(None);
        };
        out.extend_from_slice(&xml[copied..start]);
        out.extend_from_slice(&tag);
        row_tags.push((r, tag));
        copied = end;
        at = end;
    }
    out.extend_from_slice(&xml[copied..]);
    Ok(Some(PatchedSheet {
        xml: out,
        cols_xml,
        row_tags,
    }))
}

#[cfg(test)]
#[path = "size_patch_tests.rs"]
mod tests;
