//! Cell notes and hyperlinks of the owner's cell menu (Comment, Link).
//!
//! - **Notes** are legacy comments: `xl/comments{n}.xml` (`<comment ref authorId><text>`) with
//!   the VML note shape (`x:Row`, `x:Column`, anchor) in `xl/drawings/vmlDrawing{n}.vml` and
//!   the sheet's `<legacyDrawing r:id>`, the way Excel writes them, so the red corner and the
//!   hover note show in Excel too. Deleting the last note removes the parts again.
//! - **Hyperlinks** are `<hyperlink ref r:id tooltip>` with an external relationship for a URL,
//!   or `<hyperlink ref location>` for a place in the workbook (`Sheet2!A1`).
//!
//! [`Workbook::read_notes`] lists both for the viewer without parsing the sheet's cell data.

use std::collections::HashMap;

use crate::verifier::xml::{self, El, Node};
use serde::Serialize;

use super::objects::AFTER_CF;
use super::{cell_name, insert_ordered, parse_range, EResult, Workbook, NS_MAIN};
use crate::opc::{relative_target, rid_attr};

const CT_COMMENTS: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
const CT_VML: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";
/// The longest note text kept (Excel's own limit is 32 767).
pub const MAX_NOTE_CHARS: usize = 32_000;

/// Where a hyperlink goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// An external address (`https://…`, `mailto:…`).
    Url(String),
    /// A place in this workbook (`Sheet2!A1`).
    Location(String),
}

/// A note of the sheet, 0-based.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CellComment {
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// Who wrote it.
    pub author: String,
    /// The note text.
    pub text: String,
}

/// A hyperlink of the sheet, 0-based; a range link covers `row..=last_row`, `col..=last_col`.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CellLink {
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// Last row of a range link.
    pub last_row: u32,
    /// Last column of a range link.
    pub last_col: u32,
    /// External address, if any.
    pub url: Option<String>,
    /// Place in the workbook, if any.
    pub location: Option<String>,
    /// Hover text.
    pub tooltip: Option<String>,
}

/// The notes and links of one sheet.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SheetNotes {
    /// The sheet's notes.
    pub comments: Vec<CellComment>,
    /// The sheet's hyperlinks.
    pub links: Vec<CellLink>,
}

pub(crate) fn shape_xml(id: u32, row: u32, col: u32) -> String {
    format!(
        concat!(
            "<v:shape id=\"_x0000_s{id}\" type=\"#_x0000_t202\" style=\"position:absolute;margin-left:80pt;margin-top:2pt;width:108pt;height:60pt;z-index:{z};visibility:hidden\" fillcolor=\"#ffffe1\" o:insetmode=\"auto\">",
            "<v:fill color2=\"#ffffe1\"/><v:shadow on=\"t\" color=\"black\" obscured=\"t\"/><v:path o:connecttype=\"none\"/>",
            "<v:textbox style=\"mso-direction-alt:auto\"><div style=\"text-align:left\"></div></v:textbox>",
            "<x:ClientData ObjectType=\"Note\"><x:MoveWithCells/><x:SizeWithCells/>",
            "<x:Anchor>{c1}, 15, {r0}, 2, {c3}, 15, {r3}, 16</x:Anchor><x:AutoFill>False</x:AutoFill>",
            "<x:Row>{row}</x:Row><x:Column>{col}</x:Column></x:ClientData></v:shape>"
        ),
        id = id,
        z = id % 1024,
        c1 = col + 1,
        c3 = col + 3,
        r0 = row.saturating_sub(1),
        r3 = row + 3,
        row = row,
        col = col
    )
}

pub(crate) fn new_vml(first: &str) -> String {
    format!(
        concat!(
            "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\">",
            "<o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"1\"/></o:shapelayout>",
            "<v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype>",
            "{first}</xml>"
        ),
        first = first
    )
}

pub(super) fn shape_cell(shape: &El) -> Option<(u32, u32)> {
    let mut row = None;
    let mut col = None;
    shape.walk(&mut |e| match e.local() {
        "Row" => row = e.text().trim().parse::<u32>().ok(),
        "Column" => col = e.text().trim().parse::<u32>().ok(),
        _ => {}
    });
    Some((row?, col?))
}

pub(super) fn is_note_shape(shape: &El) -> bool {
    let mut note = false;
    shape.walk(&mut |e| {
        if e.local() == "ClientData" && e.get("ObjectType") == Some("Note") {
            note = true;
        }
    });
    note
}

/// The visible text of a `<text>` / `<si>` element (rich runs joined, phonetic runs skipped).
pub(crate) fn rich_text(e: &El) -> String {
    let mut out = String::new();
    for n in &e.children {
        if let Node::El(c) = n {
            match c.local() {
                "t" => out.push_str(&c.text()),
                "r" => out.push_str(&rich_text(c)),
                _ => {}
            }
        }
    }
    out
}

/// The `<text>` of a note; an error when it is empty or too long.
pub(super) fn note_text(text: &str) -> EResult<El> {
    let text = &*crate::xml_chars::lines(text);
    if text.trim().is_empty() {
        return Err("the note is empty: delete it instead".into());
    }
    if text.chars().count() > MAX_NOTE_CHARS {
        return Err(format!(
            "the note is longer than {MAX_NOTE_CHARS} characters"
        ));
    }
    let mut body = El::new("text");
    let mut t = El::new("t").with_text(text);
    t.set("xml:space", "preserve");
    body.children.push(Node::El(t));
    Ok(body)
}

/// An error when a link goes nowhere.
pub(super) fn checked_target(target: &LinkTarget) -> EResult<()> {
    match target {
        LinkTarget::Url(u) if crate::xml_chars::address(u).trim().is_empty() => {
            Err("the link address is empty".into())
        }
        LinkTarget::Location(l) if l.trim().is_empty() => Err("the link location is empty".into()),
        _ => Ok(()),
    }
}

/// The `<hyperlink>` on a cell; `rel` is the attribute and id of an address's relationship.
pub(super) fn link_element(
    row: u32,
    col: u32,
    target: &LinkTarget,
    rel: Option<(String, String)>,
    tooltip: Option<&str>,
) -> El {
    let mut link = El::new("hyperlink").with_attr("ref", &cell_name(row, col));
    if let Some((name, id)) = rel {
        link.set(&name, &id);
    }
    if let LinkTarget::Location(l) = target {
        link.set("location", l.trim());
    }
    if let Some(t) = tooltip.filter(|t| !t.trim().is_empty()) {
        link.set("tooltip", t);
    }
    link
}

fn cell_of(reff: &str) -> Option<(u32, u32)> {
    parse_range(reff).ok().map(|(a, _)| (a.row, a.col))
}

impl Workbook {
    pub(super) fn comments_part(&mut self, part: &str) -> EResult<Option<String>> {
        Ok(self
            .rels_of(part)?
            .into_iter()
            .find(|r| r.kind == "comments" && !r.external)
            .map(|r| r.target))
    }

    /// The VML part the sheet's `<legacyDrawing>` points at.
    pub(super) fn legacy_vml(&mut self, part: &str) -> EResult<Option<String>> {
        let Some(rid) = self
            .doc(part)?
            .root
            .child("legacyDrawing")
            .and_then(rid_attr)
        else {
            return Ok(None);
        };
        Ok(self
            .rels_of(part)?
            .into_iter()
            .find(|r| r.id == rid)
            .map(|r| r.target))
    }

    /// Writes or replaces the note on cell (`row`, `col`); on a cell with a thread it replaces
    /// the thread's first comment and keeps the replies.
    pub fn set_comment(
        &mut self,
        part: &str,
        row: u32,
        col: u32,
        text: &str,
        author: &str,
    ) -> EResult<()> {
        let text = &*crate::xml_chars::lines(text);
        if self.has_thread(part, row, col)? && !text.trim().is_empty() {
            return self.set_thread_top(part, row, col, text, author);
        }
        self.put_legacy_note(part, row, col, text, author)
    }

    /// Writes or replaces the legacy note on cell (`row`, `col`).
    pub(crate) fn put_legacy_note(
        &mut self,
        part: &str,
        row: u32,
        col: u32,
        text: &str,
        author: &str,
    ) -> EResult<()> {
        let body = note_text(text)?;
        let reff = cell_name(row, col);
        let cpart = match self.comments_part(part)? {
            Some(c) => c,
            None => {
                let (_, cp) = self.next_part("xl/comments", ".xml");
                let root = El::new("comments")
                    .with_attr("xmlns", NS_MAIN)
                    .with_child(El::new("authors"))
                    .with_child(El::new("commentList"));
                self.put_new(&cp, root);
                self.add_content_type(&cp, CT_COMMENTS)?;
                self.add_rel(part, "comments", &relative_target(part, &cp))?;
                cp
            }
        };
        {
            let d = self.doc(&cpart)?;
            if d.root.child("authors").is_none() {
                d.root.children.insert(0, Node::El(El::new("authors")));
            }
            let authors = d.root.child_mut("authors").expect("authors");
            let found = authors.els().position(|a| a.text() == author);
            let idx = match found {
                Some(i) => i,
                None => {
                    authors
                        .children
                        .push(Node::El(El::new("author").with_text(author)));
                    authors.els().count() - 1
                }
            };
            if d.root.child("commentList").is_none() {
                d.root.children.push(Node::El(El::new("commentList")));
            }
            let list = d.root.child_mut("commentList").expect("commentList");
            let existing = list.els_mut().find(|c| {
                c.local() == "comment" && c.get("ref").and_then(cell_of) == Some((row, col))
            });
            match existing {
                Some(c) => {
                    c.children
                        .retain(|n| !matches!(n, Node::El(e) if e.local() == "text"));
                    c.children.insert(0, Node::El(body));
                    c.set("authorId", &idx.to_string());
                }
                None => {
                    let mut c = El::new("comment")
                        .with_attr("ref", &reff)
                        .with_attr("authorId", &idx.to_string());
                    c.children.push(Node::El(body));
                    list.children.push(Node::El(c));
                }
            }
        }
        self.touch(&cpart);
        self.ensure_note_shape(part, row, col)
    }

    fn ensure_note_shape(&mut self, part: &str, row: u32, col: u32) -> EResult<()> {
        match self.legacy_vml(part)? {
            Some(vp) => {
                let d = self.doc(&vp)?;
                let mut max_id = 1024;
                let mut found = false;
                for s in d.root.els() {
                    if s.local() != "shape" {
                        continue;
                    }
                    if let Some(n) = s
                        .get("id")
                        .and_then(|i| i.rsplit('s').next())
                        .and_then(|n| n.parse::<u32>().ok())
                    {
                        max_id = max_id.max(n);
                    }
                    if is_note_shape(s) && shape_cell(s) == Some((row, col)) {
                        found = true;
                    }
                }
                if !found {
                    let shape = xml::parse(shape_xml(max_id + 1, row, col).as_bytes())?.root;
                    d.root.children.push(Node::El(shape));
                    self.touch(&vp);
                }
            }
            None => {
                let (n, vp) = self.next_part("xl/drawings/vmlDrawing", ".vml");
                let _ = n;
                let root = xml::parse(new_vml(&shape_xml(1025, row, col)).as_bytes())?.root;
                self.put_new(&vp, root);
                self.ensure_default_content_type("vml", CT_VML)?;
                let rid = self.add_rel(part, "vmlDrawing", &relative_target(part, &vp))?;
                let rp = self.r_prefix(part)?;
                let d = self.doc(part)?;
                insert_ordered(
                    &mut d.root,
                    El::new("legacyDrawing").with_attr(&format!("{rp}:id"), &rid),
                    &AFTER_CF[14..],
                );
                self.touch(part);
            }
        }
        Ok(())
    }

    /// Removes the note on (`row`, `col`) with its thread; false when the cell had none.
    pub fn delete_comment(&mut self, part: &str, row: u32, col: u32) -> EResult<bool> {
        let thread = self.delete_thread(part, row, col)?;
        let Some(cpart) = self.comments_part(part)? else {
            return Ok(thread);
        };
        let (removed, left) = {
            let d = self.doc(&cpart)?;
            let Some(list) = d.root.child_mut("commentList") else {
                return Ok(thread);
            };
            let before = list.children.len();
            list.children.retain(|n| !matches!(n, Node::El(e) if e.local() == "comment" && e.get("ref").and_then(cell_of) == Some((row, col))));
            (list.children.len() != before, list.els().count())
        };
        if !removed {
            return Ok(thread);
        }
        self.touch(&cpart);
        let vml = self.legacy_vml(part)?;
        if let Some(vp) = &vml {
            let d = self.doc(vp)?;
            d.root.children.retain(|n| !matches!(n, Node::El(s) if s.local() == "shape" && is_note_shape(s) && shape_cell(s) == Some((row, col))));
            self.touch(vp);
        }
        if left == 0 {
            // The last note is gone: drop the comments part, and the VML when no shape remains.
            let rels = self.rels_of(part)?;
            for r in rels.iter().filter(|r| r.target == cpart) {
                self.remove_rel(part, &r.id)?;
            }
            self.remove_part(&cpart)?;
            if let Some(vp) = vml {
                let empty = !self.doc(&vp)?.root.els().any(|s| s.local() == "shape");
                if empty {
                    for r in rels.iter().filter(|r| r.target == vp) {
                        self.remove_rel(part, &r.id)?;
                    }
                    self.doc(part)?
                        .root
                        .children
                        .retain(|n| !matches!(n, Node::El(e) if e.local() == "legacyDrawing"));
                    self.touch(part);
                    self.remove_part(&vp)?;
                }
            }
        }
        Ok(true)
    }

    /// Sets the hyperlink of cell (`row`, `col`), replacing one that was there.
    pub fn set_hyperlink(
        &mut self,
        part: &str,
        row: u32,
        col: u32,
        target: &LinkTarget,
        tooltip: Option<&str>,
    ) -> EResult<()> {
        checked_target(target)?;
        self.delete_hyperlink(part, row, col)?;
        let rel = match target {
            LinkTarget::Url(u) => {
                let u = crate::xml_chars::address(u);
                let rid = self.add_external_rel(part, "hyperlink", u.trim())?;
                Some((format!("{}:id", self.r_prefix(part)?), rid))
            }
            LinkTarget::Location(_) => None,
        };
        let link = link_element(row, col, target, rel, tooltip);
        let d = self.doc(part)?;
        if d.root.child("hyperlinks").is_none() {
            insert_ordered(&mut d.root, El::new("hyperlinks"), &AFTER_CF[2..]);
        }
        d.root
            .child_mut("hyperlinks")
            .expect("hyperlinks")
            .children
            .push(Node::El(link));
        self.touch(part);
        Ok(())
    }

    /// Removes the hyperlink anchored on (`row`, `col`); false when it had none.
    pub fn delete_hyperlink(&mut self, part: &str, row: u32, col: u32) -> EResult<bool> {
        let mut gone: Vec<String> = vec![];
        let mut kept: Vec<String> = vec![];
        let mut removed = false;
        {
            let d = self.doc(part)?;
            let Some(h) = d.root.child_mut("hyperlinks") else {
                return Ok(false);
            };
            h.children.retain(|n| {
                let Node::El(e) = n else { return true };
                if e.local() != "hyperlink" {
                    return true;
                }
                let hit = e.get("ref").and_then(cell_of) == Some((row, col));
                removed |= hit;
                match (hit, rid_attr(e)) {
                    (true, Some(r)) => gone.push(r),
                    (false, Some(r)) => kept.push(r),
                    _ => {}
                }
                !hit
            });
            if h.els().count() == 0 {
                d.root
                    .children
                    .retain(|n| !matches!(n, Node::El(e) if e.local() == "hyperlinks"));
            } else {
                let n = h.els().count().to_string();
                if h.get("count").is_some() {
                    h.set("count", &n);
                }
            }
        }
        if !removed {
            return Ok(false);
        }
        self.touch(part);
        for id in gone.iter().filter(|g| !kept.contains(g)) {
            self.remove_rel(part, id)?;
        }
        Ok(true)
    }

    fn read_links(&mut self, part: &str) -> EResult<Vec<CellLink>> {
        let bytes = self.read_raw_or_doc(part)?;
        let text = String::from_utf8_lossy(&bytes);
        let Some(start) = text.find("<hyperlinks") else {
            return Ok(vec![]);
        };
        let Some(end) = text[start..].find("</hyperlinks>") else {
            return Ok(vec![]);
        };
        let ns = text.find("xmlns:r=\"").map(|i| {
            let rest = &text[i..];
            rest[..rest[9..].find('"').map_or(rest.len(), |q| q + 10)].to_string()
        });
        let mut slice = text[start..start + end + 13].to_string();
        if let Some(ns) = ns {
            slice = slice.replacen("<hyperlinks", &format!("<hyperlinks {ns}"), 1);
        }
        let h = xml::parse(slice.as_bytes())?.root;
        let rels = self.rels_of(part)?;
        let mut targets: HashMap<&str, &str> = HashMap::new();
        for r in &rels {
            targets.entry(&r.id).or_insert(&r.target);
        }
        let mut out = vec![];
        for e in h.els().filter(|e| e.local() == "hyperlink") {
            let Some((a, b)) = e.get("ref").and_then(|r| parse_range(r).ok()) else {
                continue;
            };
            let url = rid_attr(e).and_then(|id| targets.get(id.as_str()).map(|t| t.to_string()));
            out.push(CellLink {
                row: a.row,
                col: a.col,
                last_row: b.row,
                last_col: b.col,
                url,
                location: e.get("location").map(String::from),
                tooltip: e.get("tooltip").map(String::from),
            });
        }
        Ok(out)
    }

    fn read_raw_or_doc(&mut self, part: &str) -> EResult<Vec<u8>> {
        if self.is_dirty(part) {
            Ok(xml::to_bytes(self.doc(part)?))
        } else {
            self.read_raw(part)
        }
    }

    /// The notes and hyperlinks of worksheet `part`. A note that stands for a thread reads as
    /// the thread's first comment (its replies: [`Workbook::read_threads`]).
    pub fn read_notes(&mut self, part: &str) -> EResult<SheetNotes> {
        let mut notes = self.read_legacy_notes(part)?;
        if notes
            .comments
            .iter()
            .any(|c| c.author.starts_with(super::threads::THREAD_AUTHOR_PREFIX))
        {
            let threads = self.read_threads(part)?;
            let mut by_cell = HashMap::new();
            for t in &threads {
                by_cell.entry((t.row, t.col)).or_insert(t);
            }
            for c in notes.comments.iter_mut() {
                if let Some(first) = by_cell.get(&(c.row, c.col)).and_then(|t| t.entries.first()) {
                    c.author = first.author.clone();
                    c.text = first.text.clone();
                }
            }
        }
        Ok(notes)
    }

    pub(crate) fn read_legacy_notes(&mut self, part: &str) -> EResult<SheetNotes> {
        let mut notes = SheetNotes {
            links: self.read_links(part)?,
            ..Default::default()
        };
        if let Some(cp) = self.comments_part(part)? {
            let d = self.doc(&cp)?;
            let authors: Vec<String> = d
                .root
                .child("authors")
                .map(|a| a.els().map(|x| x.text()).collect())
                .unwrap_or_default();
            if let Some(list) = d.root.child("commentList") {
                for c in list.els().filter(|c| c.local() == "comment") {
                    let Some((row, col)) = c.get("ref").and_then(cell_of) else {
                        continue;
                    };
                    let author = c
                        .get("authorId")
                        .and_then(|i| i.parse::<usize>().ok())
                        .and_then(|i| authors.get(i).cloned())
                        .unwrap_or_default();
                    let text = c.child("text").map(rich_text).unwrap_or_default();
                    notes.comments.push(CellComment {
                        row,
                        col,
                        author,
                        text,
                    });
                }
            }
        }
        Ok(notes)
    }
}

#[cfg(test)]
#[path = "notes_tests.rs"]
mod tests;
