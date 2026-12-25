//! Notes (legacy comments) saved back into a `.xlsb`, and moved by row and column edits
//! (BIN19).
//!
//! A note lives in two parts of its sheet: the comments part (the authors, then one
//! BrtBeginComment / BrtCommentText / BrtEndComment block per note) and the legacy VML
//! drawing (the note box, anchored to cells). A save compares the twin's notes with those
//! of the original twin: the block of a note that did not change keeps its bytes, a changed
//! note gets a new block in its place (with its id), a deleted one goes and a new one is
//! appended; authors are only appended. The VML loses the shape of a deleted note and gets
//! a fresh shape for an added one. A sheet without notes gets both parts, their
//! relationships and content types, and a BrtLegacyDrawing naming the drawing; a sheet
//! with notes but no drawing gets one with a box for each note.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::verifier::xml::{self, El, Node};

use super::convert::{Package, MAX_PART_BYTES};
use super::notes::{BEGIN_COMMENT, COMMENT_AUTHOR, COMMENT_TEXT};
use super::ranges;
use super::records::{self, put_record};
use crate::xls::shift::Edit;
use crate::xls::SaveError;
use crate::xlsx::notes::{new_vml, shape_xml, CellComment};

const BEGIN_COMMENTS: u16 = 0x0274;
const END_COMMENTS: u16 = 0x0275;
const BEGIN_AUTHORS: u16 = 0x0276;
const END_AUTHORS: u16 = 0x0277;
const BEGIN_LIST: u16 = 0x0279;
const END_LIST: u16 = 0x027A;
const END_COMMENT: u16 = 0x027C;
pub(super) const LEGACY_DRAWING: u16 = super::order::LEGACY_DRAWING;

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
pub(super) const COMMENTS_TYPE: &str = "application/vnd.ms-excel.comments";
pub(super) const VML_TYPE: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";

/// A note as the twin shows it: (row, col, author, text).
pub(super) type Key = (u32, u32, String, String);

/// A `<v:shape>` of a VML drawing: (start, end, the note's cell when it is a note).
pub(super) type Shape = (usize, usize, Option<(u32, u32)>);

/// The cells whose note changed, and the twin's notes.
pub(super) type Change = (Vec<(u32, u32)>, Vec<Key>);

/// The keys of twin notes, sorted.
pub(super) fn keys(notes: &[CellComment]) -> Vec<Key> {
    let mut out: Vec<Key> = notes
        .iter()
        .map(|n| (n.row, n.col, n.author.clone(), n.text.clone()))
        .collect();
    out.sort();
    out
}

/// The cells whose note differs between `a` and `b`.
pub(super) fn changed_cells(a: &[Key], b: &[Key]) -> Vec<(u32, u32)> {
    let (had, has): (HashSet<&Key>, HashSet<&Key>) = (a.iter().collect(), b.iter().collect());
    let mut out: Vec<(u32, u32)> = had.symmetric_difference(&has).map(|k| (k.0, k.1)).collect();
    out.sort();
    out.dedup();
    out
}

fn fail(reason: impl Into<String>) -> SaveError {
    SaveError {
        code: "xlsb_edit_unsupported",
        reason: reason.into(),
    }
}

fn wide(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend((units.len() as u32).to_le_bytes());
    units.iter().for_each(|u| out.extend(u.to_le_bytes()));
}

/// The records of one note: its anchor (author index, cell, id) and plain text.
fn block(author: u32, row: u32, col: u32, guid: &[u8], text: &str) -> Vec<u8> {
    let mut begin = author.to_le_bytes().to_vec();
    [row, row, col, col]
        .iter()
        .for_each(|v| begin.extend(v.to_le_bytes()));
    let mut id = [0u8; 16];
    id[..guid.len().min(16)].copy_from_slice(&guid[..guid.len().min(16)]);
    begin.extend(id);
    let mut body = vec![0u8];
    wide(&mut body, text);
    let mut out = Vec::new();
    put_record(&mut out, BEGIN_COMMENT, &begin);
    put_record(&mut out, COMMENT_TEXT, &body);
    put_record(&mut out, END_COMMENT, &[]);
    out
}

/// The id of the thread a note stands for (its author is `tc={GUID}`), as the 16 bytes of
/// a GUID ([MS-DTYP] 2.3.4.2: Data1, Data2 and Data3 little-endian, then Data4): Excel ties
/// the note to its thread by it.
pub(super) fn thread_guid(author: &str) -> Option<[u8; 16]> {
    let hex: String = author
        .strip_prefix(crate::xlsx::threads::THREAD_AUTHOR_PREFIX)?
        .trim_matches(|c| c == '{' || c == '}')
        .split('-')
        .collect();
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let b: Vec<u8> = (0..16)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect();
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&[b[3], b[2], b[1], b[0]]);
    out[4..6].copy_from_slice(&[b[5], b[4]]);
    out[6..8].copy_from_slice(&[b[7], b[6]]);
    out[8..].copy_from_slice(&b[8..]);
    Some(out)
}

/// A comments part without authors or notes.
pub(super) fn empty_comments() -> Vec<u8> {
    let mut out = Vec::new();
    for t in [
        BEGIN_COMMENTS,
        BEGIN_AUTHORS,
        END_AUTHORS,
        BEGIN_LIST,
        END_LIST,
        END_COMMENTS,
    ] {
        put_record(&mut out, t, &[]);
    }
    out
}

/// `data` with each (start, end, bytes) cut replaced by its bytes.
fn splice(data: &[u8], mut cuts: Vec<(usize, usize, Vec<u8>)>) -> Vec<u8> {
    cuts.sort_by_key(|c| (c.0, c.1));
    let mut out = Vec::with_capacity(data.len());
    let mut pos = 0;
    for (start, end, bytes) in cuts {
        out.extend_from_slice(&data[pos..start]);
        out.extend_from_slice(&bytes);
        pos = end;
    }
    out.extend_from_slice(&data[pos..]);
    out
}

/// The note blocks of a comments part: (start, end, first row, first col, body of the
/// BrtBeginComment).
fn blocks(data: &[u8]) -> Result<Vec<(usize, usize, Vec<u8>)>, SaveError> {
    let recs = records::all(data).map_err(|e| fail(format!("comments: {e}")))?;
    let mut out = Vec::new();
    let mut open: Option<(usize, Vec<u8>)> = None;
    for r in &recs {
        match r.rt {
            BEGIN_COMMENT => open = Some((r.header.start, data[r.body.clone()].to_vec())),
            END_COMMENT => {
                let (start, body) = open
                    .take()
                    .ok_or_else(|| fail("comments: a note ends without its start"))?;
                out.push((start, r.body.end, body));
            }
            _ => {}
        }
    }
    if open.is_some() {
        return Err(fail("comments: a note has no end"));
    }
    Ok(out)
}

fn cell_of(begin: &[u8]) -> Option<(u32, u32)> {
    let v = ranges::of(ranges::COMMENT, begin)?;
    Some((v[0][0], v[0][2]))
}

/// The comments part with the notes on `cells` set to those of `want`, or removed.
pub(super) fn rewrite_comments(
    data: &[u8],
    cells: &[(u32, u32)],
    want: &[Key],
) -> Result<Vec<u8>, SaveError> {
    let recs = records::all(data).map_err(|e| fail(format!("comments: {e}")))?;
    let mut authors = Vec::new();
    let (mut authors_end, mut list_end) = (None, None);
    for r in &recs {
        match r.rt {
            COMMENT_AUTHOR => {
                let mut c = records::Rd::new(&data[r.body.clone()]);
                authors.push(c.wide());
            }
            END_AUTHORS => authors_end = Some(r.header.start),
            END_LIST => list_end = Some(r.header.start),
            _ => {}
        }
    }
    let (Some(authors_end), Some(list_end)) = (authors_end, list_end) else {
        return Err(fail("comments: the part has no author or note list"));
    };
    let known = authors.len();
    let mut numbers: HashMap<String, usize> = HashMap::new();
    for (i, a) in authors.iter().enumerate() {
        numbers.entry(a.clone()).or_insert(i);
    }
    let mut author = |name: &str| -> u32 {
        let at = *numbers.entry(name.to_string()).or_insert_with(|| {
            authors.push(name.to_string());
            authors.len() - 1
        });
        at as u32
    };
    let mut notes: HashMap<(u32, u32), &Key> = HashMap::new();
    for k in want {
        notes.entry((k.0, k.1)).or_insert(k);
    }
    let note_at = |c: (u32, u32)| notes.get(&c).copied();
    let named: HashSet<(u32, u32)> = cells.iter().copied().collect();
    let mut cuts = Vec::new();
    let mut done = HashSet::new();
    for (start, end, begin) in blocks(data)? {
        let Some(cell) = cell_of(&begin).filter(|c| named.contains(c)) else {
            continue;
        };
        let bytes = match note_at(cell).filter(|_| !done.contains(&cell)) {
            Some(k) => {
                done.insert(cell);
                let id = thread_guid(&k.2);
                let kept = begin.get(20..36).unwrap_or(&[]);
                block(
                    author(&k.2),
                    k.0,
                    k.1,
                    id.as_ref().map_or(kept, |g| g.as_slice()),
                    &k.3,
                )
            }
            None => Vec::new(),
        };
        cuts.push((start, end, bytes));
    }
    let mut added = Vec::new();
    for &cell in cells.iter().filter(|c| !done.contains(c)) {
        if let Some(k) = note_at(cell) {
            let id = thread_guid(&k.2).unwrap_or_default();
            added.extend(block(author(&k.2), k.0, k.1, &id, &k.3));
        }
    }
    cuts.push((list_end, list_end, added));
    let mut new_authors = Vec::new();
    for a in &authors[known..] {
        let mut body = Vec::new();
        wide(&mut body, a);
        put_record(&mut new_authors, COMMENT_AUTHOR, &body);
    }
    cuts.push((authors_end, authors_end, new_authors));
    Ok(splice(data, cuts))
}

/// The comments part with its notes moved by `edit`; a note whose cell is deleted goes.
/// `None` when nothing moved.
pub(super) fn moved_comments(data: &[u8], edit: &Edit) -> Result<Option<Vec<u8>>, SaveError> {
    let mut cuts = Vec::new();
    for (start, end, begin) in blocks(data)? {
        let Some(old) = ranges::of(ranges::COMMENT, &begin) else {
            return Err(fail("comments: a note anchor is truncated"));
        };
        match ranges::moved_one(old[0], edit) {
            None => cuts.push((start, end, Vec::new())),
            Some(new) if new != old[0] => {
                let mut rec = Vec::new();
                let body = ranges::with_ranges(ranges::COMMENT, &begin, &[new]);
                put_record(&mut rec, BEGIN_COMMENT, &body);
                let head = records::all(&data[start..end])
                    .ok()
                    .and_then(|r| r.first().map(|r| r.body.end))
                    .unwrap_or(0);
                cuts.push((start, start + head, rec));
            }
            Some(_) => {}
        }
    }
    Ok((!cuts.is_empty()).then(|| splice(data, cuts)))
}

/// The `<v:shape>` elements of a VML drawing: (start, end, the note's cell when it is a
/// note).
pub(super) fn shapes(vml: &str) -> Vec<Shape> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = vml[from..].find("<v:shape").map(|i| from + i) {
        let after = vml[at + 8..].chars().next();
        if !after.is_some_and(|c| c.is_whitespace() || c == '>') {
            from = at + 8;
            continue;
        }
        let Some(end) = vml[at..].find("</v:shape>").map(|i| at + i + 10) else {
            break;
        };
        let seg = &vml[at..end];
        let num = |tag: &str| -> Option<u32> {
            let open = format!("<x:{tag}>");
            let s = seg.find(&open)? + open.len();
            let e = s + seg[s..].find("</x:")?;
            seg[s..e].trim().parse().ok()
        };
        let note = seg.contains("ObjectType=\"Note\"");
        let cell = note.then(|| num("Row").zip(num("Column"))).flatten();
        out.push((at, end, cell));
        from = end;
    }
    out
}

/// Whether the VML holds shapes other than notes (form controls, pictures).
pub(super) fn has_other_shapes(vml: &str) -> bool {
    shapes(vml).iter().any(|s| s.2.is_none())
}

/// The VML drawing with the shapes of notes removed from `cells` gone and a shape for each
/// note new on `cells`; a new drawing when there was none.
pub(super) fn rewrite_vml(vml: Option<&str>, cells: &[(u32, u32)], want: &[Key]) -> String {
    let noted: HashSet<(u32, u32)> = want.iter().map(|k| (k.0, k.1)).collect();
    let named: HashSet<(u32, u32)> = cells.iter().copied().collect();
    let wanted = |c: &(u32, u32)| noted.contains(c);
    let mut next = vml.map_or(0, |v| {
        v.match_indices("_x0000_s")
            .filter_map(|(i, m)| {
                let digits: String = v[i + m.len()..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                digits.parse::<u32>().ok()
            })
            .max()
            .unwrap_or(0)
    });
    next = next.max(1024);
    let (mut out, mut kept, tail) = match vml {
        Some(v) => {
            let mut out = String::with_capacity(v.len());
            let mut kept = HashSet::new();
            let mut pos = 0;
            for (s, e, cell) in shapes(v) {
                let Some(c) = cell.filter(|c| named.contains(c)) else {
                    continue;
                };
                if wanted(&c) && kept.insert(c) {
                    continue;
                }
                out.push_str(&v[pos..s]);
                pos = e;
            }
            out.push_str(&v[pos..]);
            (out, kept, true)
        }
        None => (String::new(), HashSet::new(), false),
    };
    let mut new = String::new();
    for c in cells.iter().filter(|c| wanted(c)) {
        if kept.insert(*c) {
            next += 1;
            new.push_str(&shape_xml(next, c.0, c.1));
        }
    }
    if !tail {
        return new_vml(&new);
    }
    match out.rfind("</xml>") {
        Some(at) => out.insert_str(at, &new),
        None => out.push_str(&new),
    }
    out
}

/// One note shape moved by (rows, cols) to `cell`: its row, column and box anchor.
fn moved_shape(seg: &str, cell: (u32, u32), d: (i64, i64)) -> String {
    let mut s = seg.to_string();
    let mut set = |tag: &str, value: String| {
        let open = format!("<x:{tag}>");
        if let Some(a) = s.find(&open).map(|i| i + open.len()) {
            if let Some(e) = s[a..].find("</x:").map(|i| a + i) {
                s.replace_range(a..e, &value);
            }
        }
    };
    set("Row", cell.0.to_string());
    set("Column", cell.1.to_string());
    let anchor = {
        let open = "<x:Anchor>";
        s.find(open).and_then(|a| {
            let a = a + open.len();
            let e = a + s[a..].find("</x:")?;
            let v: Vec<i64> = s[a..e]
                .split(',')
                .map(|p| p.trim().parse().ok())
                .collect::<Option<_>>()?;
            (v.len() == 8).then_some((a, e, v))
        })
    };
    if let Some((a, e, mut v)) = anchor {
        for (i, delta) in [(0, d.1), (2, d.0), (4, d.1), (6, d.0)] {
            v[i] = (v[i] + delta).max(0);
        }
        let text: Vec<String> = v.iter().map(|n| n.to_string()).collect();
        s.replace_range(a..e, &text.join(", "));
    }
    s
}

/// The VML drawing with its note shapes moved by `edit`; the shape of a note whose cell is
/// deleted goes. `None` when nothing moved.
pub(super) fn moved_vml(vml: &str, edit: &Edit) -> Option<String> {
    let mut out = String::with_capacity(vml.len());
    let mut pos = 0;
    let mut changed = false;
    for (s, e, cell) in shapes(vml) {
        let Some((row, col)) = cell else { continue };
        let moved = ranges::moved_one([row, row, col, col], edit).map(|r| (r[0], r[2]));
        if moved == Some((row, col)) {
            continue;
        }
        out.push_str(&vml[pos..s]);
        if let Some(to) = moved {
            let d = (to.0 as i64 - row as i64, to.1 as i64 - col as i64);
            out.push_str(&moved_shape(&vml[s..e], to, d));
        }
        pos = e;
        changed = true;
    }
    out.push_str(&vml[pos..]);
    changed.then_some(out)
}

/// The notes parts of worksheet `part`: (comments part, VML drawing part), by its
/// relationships (id, type, resolved target).
pub(super) fn parts_of(rels: &[(String, String, String)]) -> (Option<String>, Option<String>) {
    let find = |kind: &str| {
        rels.iter()
            .find(|r| r.1.ends_with(&format!("/{kind}")))
            .map(|r| r.2.clone())
    };
    (find("comments"), find("vmlDrawing"))
}

/// What a note save changed in the package.
#[derive(Default)]
pub(super) struct Changed {
    pub dirty: BTreeMap<String, Vec<u8>>,
    pub added: BTreeMap<String, Vec<u8>>,
    /// The sheet's relationships, when they changed.
    pub rels: Option<Vec<u8>>,
    /// Parts that need a content type: (part, type, as an extension default).
    pub types: Vec<(String, &'static str, bool)>,
}

pub(super) fn free(taken: &dyn Fn(&str) -> bool, make: &dyn Fn(u32) -> String) -> String {
    (1..)
        .map(make)
        .find(|n| !taken(n))
        .expect("a free part name")
}

/// Saves the notes on `cells` of worksheet `part` (records `data`) as `want`. `rels_xml` is
/// the sheet's relationships part as it stands; `taken` tells which part names exist.
pub(super) fn save_sheet(
    pkg: &mut Package,
    part: &str,
    data: &mut Vec<u8>,
    rels_xml: Option<&[u8]>,
    taken: &dyn Fn(&str) -> bool,
    cells: &[(u32, u32)],
    want: &[Key],
) -> Result<Changed, SaveError> {
    let rels = pkg.rels(part)?;
    let (comments, vml) = parts_of(&rels);
    let mut out = Changed::default();
    let read = |pkg: &mut Package, name: &str| -> Result<Vec<u8>, SaveError> {
        pkg.part(name, MAX_PART_BYTES)?
            .ok_or_else(|| fail(format!("{name} is missing")))
    };
    let mut new_rels: Vec<(&str, String)> = Vec::new();
    match &comments {
        Some(name) => {
            let bytes = read(pkg, name)?;
            out.dirty
                .insert(name.clone(), rewrite_comments(&bytes, cells, want)?);
        }
        None => {
            let name = free(taken, &|n| format!("xl/comments{n}.bin"));
            let bytes = rewrite_comments(&empty_comments(), cells, want)?;
            out.added.insert(name.clone(), bytes);
            out.types.push((name.clone(), COMMENTS_TYPE, false));
            new_rels.push(("comments", name));
        }
    }
    let vml_name = match &vml {
        Some(name) => {
            let text = String::from_utf8(read(pkg, name)?)
                .map_err(|_| fail(format!("{name} is not UTF-8")))?;
            out.dirty.insert(
                name.clone(),
                rewrite_vml(Some(&text), cells, want).into_bytes(),
            );
            None
        }
        // A sheet without a drawing gets one with a box for each of its notes.
        None => {
            let name = free(taken, &|n| format!("xl/drawings/vmlDrawing{n}.vml"));
            let all: Vec<(u32, u32)> = want.iter().map(|k| (k.0, k.1)).collect();
            out.added
                .insert(name.clone(), rewrite_vml(None, &all, want).into_bytes());
            out.types.push((name.clone(), VML_TYPE, true));
            new_rels.push(("vmlDrawing", name.clone()));
            Some(name)
        }
    };
    if new_rels.is_empty() {
        return Ok(out);
    }
    let mut doc = match rels_xml {
        Some(raw) => xml::parse(raw).map_err(|e| fail(format!("sheet relationships: {e}")))?,
        None => xml::Doc {
            decl: Some(r#"xml version="1.0" encoding="UTF-8" standalone="yes""#.into()),
            root: El::new("Relationships").with_attr("xmlns", RELS_NS),
        },
    };
    let mut used: HashSet<String> = doc
        .root
        .els()
        .filter_map(|e| e.get("Id").map(String::from))
        .collect();
    let mut vml_id = None;
    for (kind, target) in new_rels {
        let id = (1..)
            .map(|n| format!("rId{n}"))
            .find(|id| !used.contains(id))
            .expect("a free id");
        used.insert(id.clone());
        doc.root.children.push(Node::El(
            El::new("Relationship")
                .with_attr("Id", &id)
                .with_attr("Type", &format!("{REL}/{kind}"))
                .with_attr("Target", &crate::opc::relative_target(part, &target)),
        ));
        if Some(&target) == vml_name.as_ref() {
            vml_id = Some(id);
        }
    }
    out.rels = Some(xml::to_bytes(&doc));
    if let Some(id) = vml_id {
        let recs = records::all(data).map_err(|e| fail(e.to_string()))?;
        if recs.iter().any(|r| r.rt == LEGACY_DRAWING && r.depth == 1) {
            return Err(fail("the sheet names a drawing that is not there"));
        }
        let i = super::order::insert_at(&recs, LEGACY_DRAWING);
        let end = recs.iter().rev().find(|r| r.rt == records::rt::END_SHEET);
        let at = recs.get(i).or(end).map_or(data.len(), |r| r.header.start);
        let mut body = Vec::new();
        wide(&mut body, &id);
        let mut rec = Vec::new();
        put_record(&mut rec, LEGACY_DRAWING, &body);
        data.splice(at..at, rec);
    }
    Ok(out)
}

/// `[Content_Types].xml` with a type for each new notes part.
pub(super) fn with_types(
    types: &str,
    new: &[(String, &'static str, bool)],
) -> Result<String, SaveError> {
    let mut out = types.to_string();
    for (part, kind, by_ext) in new {
        let element = if *by_ext {
            let ext = part.rsplit('.').next().unwrap_or_default();
            if out.contains(&format!("Extension=\"{ext}\"")) {
                continue;
            }
            format!("<Default Extension=\"{ext}\" ContentType=\"{kind}\"/>")
        } else {
            format!("<Override PartName=\"/{part}\" ContentType=\"{kind}\"/>")
        };
        let at = out
            .rfind("</Types>")
            .ok_or_else(|| fail("the package has no content types"))?;
        out.insert_str(at, &element);
    }
    Ok(out)
}

/// Checks a comments part: each note names a known author, has its text and its end.
pub(super) fn check_comments(data: &[u8]) -> Result<(), String> {
    let recs = records::all(data).map_err(|e| e.to_string())?;
    let authors = recs.iter().filter(|r| r.rt == COMMENT_AUTHOR).count() as u32;
    let types: Vec<u16> = recs.iter().map(|r| r.rt).collect();
    for (i, r) in recs
        .iter()
        .enumerate()
        .filter(|(_, r)| r.rt == BEGIN_COMMENT)
    {
        let author = data
            .get(r.body.start..r.body.start + 4)
            .map_or(u32::MAX, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if author >= authors {
            return Err(format!("note {i} names author {author} of {authors}"));
        }
        if types.get(i + 1) != Some(&COMMENT_TEXT) || types.get(i + 2) != Some(&END_COMMENT) {
            return Err(format!("note {i} has no text or end"));
        }
    }
    Ok(())
}
