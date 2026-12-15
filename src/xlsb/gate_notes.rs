//! The `.xlsb` save gate on hyperlinks and notes ([`super::verify_save`], points 3 and 4):
//! the parts they may change and the links and notes the output shows.

use super::*;

/// The links of each sheet of an xlsx package, by sheet name.
pub(super) fn links_by_sheet(xlsx: &[u8]) -> Option<BTreeMap<String, Vec<links_out::Key>>> {
    let names = Workbook::from_bytes(xlsx.to_vec()).ok()?.sheet_names();
    let mut wb = crate::xlsx::Workbook::open(xlsx.to_vec()).ok()?;
    let mut out = BTreeMap::new();
    for name in names {
        let part = wb.sheet_part(&name).ok()?;
        let links = wb.read_notes(&part).ok()?.links;
        out.insert(name, links_out::keys(&links));
    }
    Some(out)
}

/// The worksheet parts whose hyperlinks the edit changed (a save without structural steps).
pub(super) fn linked_parts(original: &[u8], edited_xlsx: &[u8], scope: &EditScope) -> Vec<String> {
    if super::super::save::is_structural(scope) {
        return Vec::new();
    }
    let (Ok(parts), Ok(base)) = (
        super::super::convert::parts(original),
        super::super::convert(original),
    ) else {
        return Vec::new();
    };
    let (Some(a), Some(b)) = (links_by_sheet(&base.xlsx), links_by_sheet(edited_xlsx)) else {
        return Vec::new();
    };
    parts
        .sheets
        .into_iter()
        .filter(|(name, _)| a.get(name) != b.get(name))
        .filter_map(|s| s.1)
        .collect()
}

/// The saved file, converted again, shows the twin's hyperlinks on every sheet.
pub(super) fn links_shown(out: &[u8], edited_xlsx: &[u8], r: &mut BinReport) {
    let back = super::super::convert(out)
        .ok()
        .and_then(|c| links_by_sheet(&c.xlsx));
    match (back, links_by_sheet(edited_xlsx)) {
        (Some(a), Some(b)) if a == b => {}
        (Some(a), Some(b)) => {
            let sheets: Vec<&String> = b.keys().filter(|k| a.get(*k) != b.get(*k)).collect();
            r.fail(format!(
                "links: the saved hyperlinks of {sheets:?} differ from the edit"
            ));
        }
        _ => r.fail("links: cannot read the hyperlinks"),
    }
}

/// Whether `after` (a sheet's relationships) differs from `before` only by external
/// hyperlink relationships.
pub(super) fn only_link_rels(before: Option<&[u8]>, after: &[u8]) -> bool {
    only_rels_of(before, after, false)
}

/// [`only_link_rels`], also allowing comments and VML drawing relationships when `notes`.
pub(super) fn only_rels_of(before: Option<&[u8]>, after: &[u8], notes: bool) -> bool {
    let rest = |raw: &[u8]| -> Option<Vec<Vec<(String, String)>>> {
        let doc = crate::verifier::xml::parse(raw).ok()?;
        let mut out = Vec::new();
        for e in doc.root.els() {
            let kind = e.get("Type").unwrap_or_default();
            let noted = kind.ends_with("/comments")
                || kind.ends_with("/vmlDrawing")
                || super::super::threads::is_thread_kind(kind);
            if notes && noted {
                if e.get("TargetMode").is_some() {
                    return None;
                }
                continue;
            }
            if kind.ends_with("/hyperlink") {
                if e.get("TargetMode") != Some("External") {
                    return None;
                }
                continue;
            }
            out.push(e.attrs.clone());
        }
        Some(out)
    };
    let a = match before {
        Some(raw) => rest(raw),
        None => Some(Vec::new()),
    };
    a.is_some() && a == rest(after)
}

/// The relationships part of a worksheet part in `linked`.
pub(super) fn is_linked_rels(name: &str, linked: &[String]) -> bool {
    linked
        .iter()
        .any(|p| crate::verifier::package::rels_path(p) == name)
}

/// The worksheet parts whose notes the edit may change: those it declares notes on, and
/// those with row or column edits.
pub(super) fn noted_sheets(original: &[u8], scope: &EditScope) -> Vec<String> {
    let Ok(p) = super::super::convert::parts(original) else {
        return Vec::new();
    };
    let declared = p.sheets.iter().filter(|(name, _)| {
        scope
            .objects
            .contains(&(name.clone(), crate::xlsx::scope::Obj::Comments))
    });
    let mut out: Vec<String> = declared.filter_map(|s| s.1.clone()).collect();
    out.extend(part_edits(original, scope).into_keys());
    out
}

/// The entries a note save may change or add: the comments part, VML drawing, threaded
/// comments and relationships of each noted sheet, in `original` or `out`, the persons part
/// with the workbook's relationships, and the content types.
pub(super) fn noted_entries(original: &[u8], out: &[u8], scope: &EditScope) -> Vec<String> {
    let sheets = noted_sheets(original, scope);
    if sheets.is_empty() {
        return Vec::new();
    }
    let mut list = vec!["[Content_Types].xml".to_string()];
    for bytes in [original, out] {
        let Ok(mut pkg) = super::super::convert::Package::open(bytes) else {
            continue;
        };
        for part in &sheets {
            list.push(crate::verifier::package::rels_path(part));
            let rels = pkg.rels(part).unwrap_or_default();
            let (c, v) = notes_out::parts_of(&rels);
            list.extend(c.into_iter().chain(v));
            list.extend(super::super::threads::thread_of(&rels));
        }
        if let Ok((book, persons)) = super::super::threads::book_persons(&mut pkg) {
            list.push(crate::verifier::package::rels_path(&book));
            list.extend(persons);
        }
    }
    list.sort();
    list.dedup();
    list
}

/// Why a notes entry changed beyond its notes, if it did: a VML drawing outside its note
/// shapes, relationships beyond comments, drawings and links, content types beyond the
/// notes parts, a comments part with broken records.
pub(super) fn note_part(name: &str, before: Option<&[u8]>, after: &[u8]) -> Option<String> {
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    if name.ends_with(".rels") {
        return (!only_rels_of(before, after, true))
            .then(|| "changed beyond notes and links".into());
    }
    if name.ends_with(".vml") {
        let rest = |v: &str| {
            let mut out = String::new();
            let mut pos = 0;
            for (s, e, cell) in notes_out::shapes(v) {
                if cell.is_some() {
                    out.push_str(&v[pos..s]);
                    pos = e;
                }
            }
            out.push_str(&v[pos..]);
            out
        };
        let old = before.map_or_else(|| crate::xlsx::notes::new_vml(""), text);
        return (rest(&old) != rest(&text(after))).then(|| "changed outside its notes".into());
    }
    if super::super::threads::is_thread_entry(name) {
        return super::super::threads::bad_part(after);
    }
    if name == "[Content_Types].xml" {
        let rest = |t: String| {
            let mut t = t;
            for kind in [
                notes_out::COMMENTS_TYPE,
                notes_out::VML_TYPE,
                crate::xlsx::threads::CT_THREADED,
                crate::xlsx::threads::CT_PERSON,
            ] {
                let attr = format!(" ContentType=\"{kind}\"/>");
                while let Some(at) = t.find(&attr) {
                    let start = t[..at].rfind('<').unwrap_or(at);
                    t.replace_range(start..at + attr.len(), "");
                }
            }
            t
        };
        let old = before.map(text).unwrap_or_default();
        return (rest(old) != rest(text(after))).then(|| "changed beyond notes".into());
    }
    match records::all(after) {
        Err(e) => Some(e.to_string()),
        Ok(_) => notes_out::check_comments(after).err(),
    }
}

/// The notes of each sheet of an xlsx package, by sheet name.
pub(super) fn notes_by_sheet(xlsx: &[u8]) -> Option<BTreeMap<String, Vec<notes_out::Key>>> {
    let names = Workbook::from_bytes(xlsx.to_vec()).ok()?.sheet_names();
    let mut wb = crate::xlsx::Workbook::open(xlsx.to_vec()).ok()?;
    let mut out = BTreeMap::new();
    for name in names {
        let part = wb.sheet_part(&name).ok()?;
        out.insert(
            name,
            notes_out::keys(&wb.read_legacy_notes(&part).ok()?.comments),
        );
    }
    Some(out)
}

/// The saved file, converted again, shows the twin's notes (cell, author, text) on every
/// sheet.
pub(super) fn notes_shown(out: &[u8], edited_xlsx: &[u8], r: &mut BinReport) {
    let back = super::super::convert(out)
        .ok()
        .and_then(|c| notes_by_sheet(&c.xlsx));
    match (back, notes_by_sheet(edited_xlsx)) {
        (Some(a), Some(b)) if a == b => {}
        (Some(a), Some(b)) => {
            let sheets: Vec<&String> = b.keys().filter(|k| a.get(*k) != b.get(*k)).collect();
            r.fail(format!(
                "notes: the saved notes of {sheets:?} differ from the edit"
            ));
        }
        _ => r.fail("notes: cannot read the notes"),
    }
}

/// Under row or column edits, the notes of a sheet whose notes the batch does not edit
/// follow their cells: the comment anchors ([`ranges_follow`]) and the VML note boxes; a
/// note whose cell is deleted goes.
pub(super) fn notes_follow(original: &[u8], out: &[u8], scope: &EditScope, r: &mut BinReport) {
    use super::super::convert::{Package, MAX_PART_BYTES};
    let edits = part_edits(original, scope);
    if edits.is_empty() {
        return;
    }
    let declared = noted_sheets(
        original,
        &EditScope {
            steps: Vec::new(),
            ..scope.clone()
        },
    );
    let (Ok(mut a), Ok(mut b)) = (Package::open(original), Package::open(out)) else {
        return r.fail("notes: cannot open the packages");
    };
    let get = |p: &mut Package, n: &str| p.part(n, MAX_PART_BYTES).ok().flatten();
    for (part, e) in edits.iter().filter(|(p, _)| !declared.contains(p)) {
        let (comments, vml) = notes_out::parts_of(&a.rels(part).unwrap_or_default());
        if let Some(c) = comments {
            match (get(&mut a, &c), get(&mut b, &c)) {
                (Some(x), Some(y)) => ranges_follow(&c, &x, &y, e, r),
                _ => r.fail(format!("notes: {c} went missing")),
            }
        }
        if let Some(v) = vml {
            let cells = |bytes: Option<Vec<u8>>, moved: bool| {
                let text = String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned();
                let mut out: Vec<(u32, u32)> = notes_out::shapes(&text)
                    .into_iter()
                    .filter_map(|s| s.2)
                    .filter_map(|(row, col)| {
                        let mut cell = Some([row, row, col, col]);
                        if moved {
                            for edit in e {
                                cell = cell.and_then(|c| ranges::moved_one(c, edit));
                            }
                        }
                        cell.map(|c| (c[0], c[2]))
                    })
                    .collect();
                out.sort();
                out
            };
            if cells(get(&mut a, &v), true) != cells(get(&mut b, &v), false) {
                r.fail(format!(
                    "notes: the note boxes of {v} did not follow the rows and columns"
                ));
            }
        }
    }
}
