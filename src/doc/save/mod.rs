//! Saving edits back into the original `.doc` (BIN11, BIN14 and BIN16, phases B5a to B5c of
//! the binary track).
//!
//! The edit runs on the converted docx twin with the usual ops and gate. This module compares
//! the top-level blocks of the converted original with the edited twin, in the main text and
//! in each header and footer story, finds the run of blocks (paragraphs and whole tables) that
//! changed in each (`blocks`), and writes a **full (non-complex) save**:
//!
//! - a fresh `WordDocument` stream: the FIB, every story's text as one UTF-16 piece in CP
//!   order, the section properties, and CHPX/PAPX formatted disk pages rebuilt for the whole
//!   text. Untouched runs and paragraphs keep their exact `grpprl` bytes (the property
//!   modifiers of fast-saved pieces folded in); edited runs start from the original bytes and
//!   only the sprms of the changed properties are removed and appended (`encode`);
//! - the table stream copied, with a one-piece `Clx` and the new page tables appended, every
//!   main-text and header PLC moved through the old → new CP map in place, new lists
//!   appended to the list tables (`lists`), and the layout and proofing caches Word rebuilds
//!   dropped (`remap`);
//! - the OfficeArt pictures kept in `WordDocument` after the text (the delay stream) copied
//!   byte for byte to the new stream, their `foDelay` moved (`delay`);
//! - every other stream (`Data`, embedded objects, summary information) copied unchanged.
//!
//! Edits written: typing, deleting, splitting and joining paragraphs, the format bar's
//! character and paragraph formatting, and styles from the style sheet; text in table cells,
//! rows and columns added or deleted, and new simple tables (`table`); bullets, numbering and
//! list levels; the text of existing headers and footers; footnotes and endnotes inserted,
//! edited and deleted (`notes`); comments inserted, edited and deleted, with their authors
//! and ranges (`comments`); tracked insertions and deletions accepted, rejected and
//! typed (sprmCFRMark / sprmCFRMarkDel with their author, appended to `SttbfRMark`, and
//! date); inline pictures deleted or resized (the `PICF` goal size and scale in `Data`, the
//! picture data byte for byte); text in tables with cells merged the old way (the merged
//! cells and row properties kept byte for byte); text typed around fields, field results and
//! paragraphs holding whole fields deleted (`fields`); text in paragraphs with bookmarks (their
//! `PlcfBkf` / `PlcfBkl` CPs follow the twin's marks, a deleted one collapses) and in a
//! paragraph that ends a section (the break and its SEPX kept). Everything else is refused
//! with a stable `doc_*_unsupported` code and nothing is written: new merged cells and nested
//! tables, changed list definitions, new headers and footers, the first note or comment of a file,
//! the deletion of its last comment, comment replies and resolved comments,
//! tracked paragraph marks, new and floating pictures, new fields and edited field codes,
//! links in the edited paragraphs, new or removed section breaks, new fonts and
//! styles, and files with structures this writer does not classify. The owner can always save
//! a `.docx` copy.

mod blocks;
mod comments;
mod delay;
mod encode;
mod fields;
mod lists;
mod notes;
mod pictures;
mod remap;
mod table;
mod twin;

pub(crate) mod gate;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_comments;
#[cfg(test)]
mod tests_fields;
#[cfg(test)]
mod tests_floats;
#[cfg(test)]
mod tests_flow;
#[cfg(test)]
mod tests_layouts;
#[cfg(test)]
mod tests_notes;
#[cfg(test)]
mod tests_pictures;
#[cfg(test)]
mod tests_real;
#[cfg(test)]
mod tests_revisions;
#[cfg(test)]
mod tests_tables;
#[cfg(test)]
mod tests_truth;

use std::collections::HashMap;

use super::fib::Fib;
use super::model::{self, Parts};
use super::plc::{i16_at, u16_at, u32_at};
use super::subdoc::Ref;
use super::DocError;
use crate::cfb::{Compound, Limits, Writer};
use encode::{Names, PAGE};
use remap::{CpMap, Kind};

/// Why an edit cannot be saved as `.doc`. `code` is a stable key for localized messages.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveError {
    /// `doc_table_unsupported`, `doc_structure_unsupported`, `gate_bin_rejected`, ...
    pub code: &'static str,
    /// What was refused, in English, for logs and the agent.
    pub reason: String,
}

impl SaveError {
    pub(crate) fn new(code: &'static str, reason: impl Into<String>) -> Self {
        Self {
            code,
            reason: reason.into(),
        }
    }
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.reason)
    }
}

impl std::error::Error for SaveError {}

impl From<DocError> for SaveError {
    fn from(e: DocError) -> Self {
        SaveError::new(e.code(), e.to_string())
    }
}

/// What a save rewrote.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveReport {
    /// The edit changed nothing the file holds; the original bytes are returned.
    pub unchanged: bool,
    /// Paragraphs of the original replaced.
    pub paragraphs_replaced: usize,
    /// Paragraphs written in their place.
    pub paragraphs_written: usize,
    /// Main text length before, in characters.
    pub main_before: u32,
    /// Main text length after.
    pub main_after: u32,
    /// Main-text PLCs moved through the CP map.
    pub plcs_moved: usize,
    /// Layout and proofing caches dropped.
    pub caches_dropped: usize,
}

/// The saved `.doc` file.
#[derive(Debug)]
pub struct Saved {
    /// The compound file bytes.
    pub bytes: Vec<u8>,
    /// What was rewritten.
    pub report: SaveReport,
}

fn structure(why: impl Into<String>) -> SaveError {
    SaveError::new("doc_structure_unsupported", why)
}

/// Saves `edited_docx`, an edit of the converted `original`, back into the `.doc`.
pub fn save(original: &[u8], edited_docx: &[u8]) -> Result<Saved, SaveError> {
    let base = super::convert(original)?;
    save_with_base(original, &base.docx, edited_docx)
}

/// The streams of a `.doc` the writer and the gate read.
pub(crate) struct Streams {
    pub wd: Vec<u8>,
    pub table: Vec<u8>,
    pub table_name: &'static str,
    pub data: Vec<u8>,
}

pub(crate) fn streams(file: &Compound<'_>) -> Result<Streams, SaveError> {
    let wd = file
        .stream("WordDocument")
        .map_err(|_| SaveError::new("doc_not_word97", "no WordDocument stream"))?;
    let fib = Fib::parse(&wd)?;
    let table_name = if fib.table_1 { "1Table" } else { "0Table" };
    let table = file
        .stream(table_name)
        .map_err(|_| SaveError::new("doc_corrupt", "the table stream is missing"))?;
    let data = file.stream("Data").unwrap_or_default();
    Ok(Streams {
        wd,
        table,
        table_name,
        data,
    })
}

/// `AtrdExtra` (`FibRgFcLcb2002`): an `ATRDPost10` per comment.
const ATRD_EXTRA: usize = 112;

/// The twin's numbering part.
const NUMBERING: &str = "word/numbering.xml";

/// The bytes of part `name`.
fn part<'a>(ps: &'a [(String, Vec<u8>)], name: &str) -> Option<&'a [u8]> {
    ps.iter().find(|p| p.0 == name).map(|p| p.1.as_slice())
}

/// Whether `name` is a header or footer part.
fn is_story_part(name: &str) -> bool {
    name.strip_prefix("word/").is_some_and(|n| {
        (n.starts_with("header") || n.starts_with("footer")) && n.ends_with(".xml")
    })
}

/// The comments part of the twin and the part an added comment brings.
const COMMENTS: &str = "word/comments.xml";
const COMMENTS_EX: &str = "word/commentsExtended.xml";

/// Whether part `name` changed from `was` to `now` only by the link of a new numbering or
/// comments-extended part (its relationship or its content type).
fn numbering_link(name: &str, was: Option<&[u8]>, now: &[u8]) -> bool {
    if name != "[Content_Types].xml" && name != "word/_rels/document.xml.rels" {
        return false;
    }
    let Some(was) = was else { return false };
    let (Ok(a), Ok(mut b)) = (crate::ods::dom::parse(was), crate::ods::dom::parse(now)) else {
        return false;
    };
    // Only links the original lacks may go.
    let had: Vec<String> = a.children.iter().map(|c| format!("{c:?}")).collect();
    b.children.retain(|c| match c {
        crate::ods::dom::Node::Element(e) if !had.contains(&format!("{c:?}")) => {
            !e.attr("Type").or(e.attr("PartName")).is_some_and(|v| {
                v.ends_with("/numbering")
                    || v == "/word/numbering.xml"
                    || v.ends_with("/commentsExtended")
                    || v == "/word/commentsExtended.xml"
            })
        }
        _ => true,
    });
    format!("{a:?}") == format!("{b:?}")
}

fn first_comment() -> SaveError {
    SaveError::new(
        "doc_comment_unsupported",
        "the first comment of a file cannot be saved into a .doc yet; save a .docx copy",
    )
}

/// Checks a `commentsExtended.xml` the edit added: the `.doc` keeps neither replies nor the
/// resolved state.
fn comments_ex(xml: &[u8]) -> Result<(), SaveError> {
    let root = crate::ods::dom::parse(xml).map_err(|e| structure(e.to_string()))?;
    for e in root.elements() {
        if e.attr("w15:paraIdParent").is_some() {
            return Err(SaveError::new(
                "doc_comment_unsupported",
                "comment replies cannot be saved into a .doc yet; save a .docx copy",
            ));
        }
        if e.attr("w15:done").is_some_and(|d| d != "0") {
            return Err(SaveError::new(
                "doc_comment_unsupported",
                "resolved comments cannot be saved into a .doc yet; save a .docx copy",
            ));
        }
    }
    Ok(())
}

/// The docx header and footer part of each non-empty header story, as the converter names
/// them, with the story's index in `PlcfHdd`.
fn header_parts(m: &model::Model) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let (mut nh, mut nf) = (0, 0);
    for k in 0..m.sections.len() {
        for t in 0..6 {
            let j = 6 + 6 * k + t;
            if m.headers.get(j).is_none_or(|p| p.is_empty()) {
                continue;
            }
            // PlcfHdd order per section: even/odd header, even/odd footer, first header/footer.
            if matches!(t, 0 | 1 | 4) {
                nh += 1;
                out.push((format!("word/header{nh}.xml"), j));
            } else {
                nf += 1;
                out.push((format!("word/footer{nf}.xml"), j));
            }
        }
    }
    out
}

/// Which docx part changes refuse the save, by part name.
fn part_refusal(name: &str) -> SaveError {
    let (code, what) = if name.contains("header") || name.contains("footer") {
        ("doc_header_unsupported", "headers and footers")
    } else if name.contains("footnotes") || name.contains("endnotes") {
        ("doc_note_unsupported", "footnotes and endnotes")
    } else if name.contains("comments") {
        ("doc_comment_unsupported", "comments")
    } else if name.contains("numbering") {
        ("doc_list_unsupported", "lists")
    } else if name.contains("styles") {
        ("doc_style_unsupported", "new or changed styles")
    } else if name.contains("media") || name.ends_with(".rels") {
        ("doc_picture_unsupported", "pictures and links")
    } else {
        ("doc_edit_unsupported", "this change")
    };
    SaveError::new(
        code,
        format!("{what} cannot be saved into a .doc yet ({name}); save a .docx copy"),
    )
}

/// The character and paragraph sprms of a piece's property modifier.
fn split_prm(prm: &[u8]) -> Result<(Vec<u8>, Vec<u8>), SaveError> {
    let (mut chp, mut pap) = (Vec::new(), Vec::new());
    for (op, r) in encode::spans(prm) {
        match encode::sgc(op) {
            2 => chp.extend_from_slice(&prm[r]),
            1 | 5 => pap.extend_from_slice(&prm[r]),
            _ => {
                return Err(structure(
                    "a fast-saved piece carries picture or section properties",
                ))
            }
        }
    }
    Ok((chp, pap))
}

/// Interned property blocks.
#[derive(Default)]
struct Intern {
    ids: HashMap<Vec<u8>, usize>,
    all: Vec<Vec<u8>>,
}

impl Intern {
    fn id(&mut self, g: Vec<u8>) -> usize {
        if let Some(i) = self.ids.get(&g) {
            return *i;
        }
        self.all.push(g.clone());
        self.ids.insert(g, self.all.len() - 1);
        self.all.len() - 1
    }
}

/// The new text with its character runs `(cp, id)` and paragraph ends `(cp_end, id)`.
#[derive(Default)]
struct Layout {
    units: Vec<u16>,
    chars: Vec<(u32, usize)>,
    paras: Vec<(u32, usize)>,
    chpx: Intern,
    papx: Intern,
    /// Note references in the new text, with the CP of their mark.
    anchors: Vec<(u32, notes::Anchor)>,
    /// Comment references and range marks (start or end) in the new text.
    comment_refs: Vec<(u32, comments::Key)>,
    comment_marks: Vec<(u32, bool, comments::Key)>,
    /// Bookmark starts and ends written in edited paragraphs: (CP, start, twin id).
    bookmarks: Vec<(u32, bool, String)>,
    /// The CP after each section mark (0x0C) written in edited paragraphs.
    section_ends: Vec<u32>,
    /// Inline pictures resized: their `PICF` offset and new extent in EMU.
    pic_sizes: Vec<(u32, i64, i64)>,
    /// Field characters written in edited paragraphs, with their `FLD` bytes.
    fields: Vec<(u32, [u8; 2])>,
    /// Floating picture anchors (0x08) written in edited paragraphs: new CP, old CP.
    floats: Vec<(u32, u32)>,
}

impl Layout {
    fn push_char(&mut self, u: u16, g: Vec<u8>) {
        let id = self.chpx.id(g);
        if self.chars.last().map(|c| c.1) != Some(id) {
            self.chars.push((self.units.len() as u32, id));
        }
        self.units.push(u);
    }

    fn end_para(&mut self, istd: u16, g: &[u8]) {
        let mut block = istd.to_le_bytes().to_vec();
        block.extend_from_slice(g);
        let id = self.papx.id(block);
        self.paras.push((self.units.len() as u32, id));
    }
}

/// The original text with its properties, as the reader sees it.
struct Old<'a> {
    parts: &'a Parts,
    /// CHPX `grpprl` (with the piece's character modifiers) of each formatting key.
    cache: HashMap<(Option<usize>, u32), Vec<u8>>,
    /// The `FLD` of each field character of the main text and the header story, by CP.
    fields: HashMap<u32, [u8; 2]>,
}

impl Old<'_> {
    fn char_grpprl(&mut self, cp: u32) -> Result<Vec<u8>, SaveError> {
        let ctx = self.parts.ctx();
        let key = (
            self.parts.chpx.find(self.parts.text.fcs[cp as usize]),
            self.parts.text.piece[cp as usize],
        );
        if let Some(g) = self.cache.get(&key) {
            return Ok(g.clone());
        }
        let mut g = key
            .0
            .map(|i| self.parts.chpx.get(i).grpprl.clone())
            .unwrap_or_default();
        g.extend(split_prm(&ctx.prm(cp))?.0);
        self.cache.insert(key, g.clone());
        Ok(g)
    }

    /// (istd, grpprl) of the paragraph whose mark is at `cp`.
    fn para(&self, cp: u32) -> Result<(u16, Vec<u8>), SaveError> {
        let ctx = self.parts.ctx();
        let (istd, mut g) = match self.parts.papx.find(self.parts.text.fcs[cp as usize]) {
            Some(i) => {
                let r = self.parts.papx.get(i);
                (r.istd, r.grpprl.clone())
            }
            None => (0, Vec::new()),
        };
        g.extend(split_prm(&ctx.prm(cp))?.1);
        Ok((istd, g))
    }

    /// Whether the character at `cp` ends a paragraph.
    fn ends_para(&self, cp: u32) -> bool {
        let t = &self.parts.text;
        match t.units[cp as usize] {
            0x0D | 0x07 => true,
            0x0C => {
                let size = self.parts.clx.pieces[t.piece[cp as usize] as usize].char_size();
                let fc = t.fcs[cp as usize];
                self.parts
                    .papx
                    .find(fc)
                    .is_some_and(|i| self.parts.papx.get(i).fc_end == fc + size)
            }
            _ => false,
        }
    }

    /// Copies the old CPs `range` into `out`.
    fn copy(&mut self, range: std::ops::Range<u32>, out: &mut Layout) -> Result<(), SaveError> {
        for cp in range {
            let at = out.units.len() as u32;
            for m in self.parts.sub.marks.get(&cp).into_iter().flatten() {
                match m {
                    model::Item::CommentStart(i) => {
                        out.comment_marks.push((at, true, comments::Key::Old(*i)))
                    }
                    model::Item::CommentEnd(i) => {
                        out.comment_marks.push((at, false, comments::Key::Old(*i)))
                    }
                    _ => {}
                }
            }
            match self.parts.sub.refs.get(&cp) {
                Some(Ref::Comment(i)) => out.comment_refs.push((at, comments::Key::Old(*i))),
                Some(r) => out.anchors.push((at, notes::Anchor::Old(*r))),
                None => {}
            }
            let g = self.char_grpprl(cp)?;
            out.push_char(self.parts.text.units[cp as usize], g);
            if self.ends_para(cp) {
                let (istd, g) = self.para(cp)?;
                out.end_para(istd, &g);
            }
        }
        Ok(())
    }
}

fn rpr_props(m: &model::Model, chp: &super::sprm::Chp) -> twin::RunProps {
    let xml = format!(
        "<w:rPr xmlns:w=\"{}\">{}</w:rPr>",
        super::xml::W,
        super::xml::rpr(m, chp)
    );
    let el = crate::ods::dom::parse(xml.as_bytes()).unwrap_or_default();
    let mut p = twin::run_props(Some(&el));
    // The converter writes a revision as a wrapper around the run, deletion first.
    let by = if chp.del {
        Some((true, chp.del_by))
    } else if chp.ins {
        Some((false, chp.ins_by))
    } else {
        None
    };
    p.rev = by.map(|(del, by)| {
        let (author, date) = by.unwrap_or((0, 0));
        let name = m
            .authors
            .get(author as usize)
            .filter(|a| !a.is_empty())
            .map(String::as_str)
            .unwrap_or("Unknown");
        twin::Rev::new(del, name, super::xml_body::dttm(date).as_deref())
    });
    p
}

/// `SttbfRMark` (`fc`, `lcb` in `table`) with the revision authors `new` appended; a fresh
/// extended table when the file has none.
fn rmark_authors(
    table: &[u8],
    (fc, lcb): (u32, u32),
    new: &[String],
) -> Result<Vec<u8>, SaveError> {
    let mut out = match table.get(fc as usize..fc as usize + lcb as usize) {
        Some(b) if lcb > 0 => b.to_vec(),
        _ => vec![0xFF, 0xFF, 0, 0, 0, 0],
    };
    if out.len() < 6 || u16_at(&out, 0) != Some(0xFFFF) {
        return Err(SaveError::new(
            "doc_revision_unsupported",
            "this file's revision author table cannot be extended; save a .docx copy",
        ));
    }
    let count = u16_at(&out, 2).unwrap_or(0) as usize + new.len();
    let extra = u16_at(&out, 4).unwrap_or(0) as usize;
    let count = u16::try_from(count).map_err(|_| structure("too many revision authors"))?;
    out[2..4].copy_from_slice(&count.to_le_bytes());
    for a in new {
        let units: Vec<u16> = a.encode_utf16().take(255).collect();
        out.extend_from_slice(&(units.len() as u16).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.resize(out.len() + extra, 0);
    }
    Ok(out)
}

/// [`save`] with the original already converted (`base_docx`).
pub fn save_with_base(
    original: &[u8],
    base_docx: &[u8],
    edited_docx: &[u8],
) -> Result<Saved, SaveError> {
    let corrupt = |e: crate::cfb::CfbError| SaveError::new("doc_corrupt", e.to_string());
    let file = Compound::open(original, &Limits::default()).map_err(corrupt)?;
    let st = streams(&file)?;
    let fib = Fib::parse(&st.wd)?;
    if fib.encrypted {
        return Err(SaveError::new(
            "doc_encrypted",
            "the document is password-protected",
        ));
    }
    // The body, the existing headers and footers, and the lists may change.
    let edit_err = |e: String| SaveError::new("doc_edit_failed", e);
    let (bp, ep) = (
        twin::parts(base_docx).map_err(edit_err)?,
        twin::parts(edited_docx).map_err(edit_err)?,
    );
    let names =
        |ps: &[(String, Vec<u8>)]| -> Vec<String> { ps.iter().map(|p| p.0.clone()).collect() };
    if part(&bp, COMMENTS).is_none() && part(&ep, COMMENTS).is_some() {
        return Err(first_comment());
    }
    for (name, bytes) in &ep {
        let was = part(&bp, name);
        let story = (is_story_part(name)
            || name == COMMENTS
            || notes::KINDS.iter().any(|k| k.part == name))
            && was.is_some();
        if name == COMMENTS_EX && was.is_none() {
            comments_ex(bytes)?;
            continue;
        }
        if name == "word/document.xml"
            || name == NUMBERING
            || story
            || name.starts_with("docProps/")
        {
            continue;
        }
        if was != Some(bytes.as_slice()) && !numbering_link(name, was, bytes) {
            return Err(part_refusal(name));
        }
    }
    if let Some(gone) = names(&bp)
        .into_iter()
        .find(|n| !n.starts_with("docProps/") && !ep.iter().any(|p| &p.0 == n))
    {
        return Err(part_refusal(&gone));
    }
    let doc_xml = |ps: &[(String, Vec<u8>)]| {
        ps.iter()
            .find(|p| p.0 == "word/document.xml")
            .map(|p| p.1.clone())
            .ok_or_else(|| edit_err("no word/document.xml".into()))
    };
    let (bb, bsect) = twin::body(&doc_xml(&bp)?).map_err(edit_err)?;
    let (eb, esect) = twin::body(&doc_xml(&ep)?).map_err(edit_err)?;
    if bsect != esect {
        return Err(SaveError::new(
            "doc_section_unsupported",
            "page setup cannot be saved into a .doc yet; save a .docx copy",
        ));
    }
    let m = model::read(&fib, &st.wd, &st.table, &st.data)?;
    let parts = Parts::read(&fib, &st.wd, &st.table)?;
    let total = model::text_len(&fib);
    if parts.text.units.len() as u32 != total {
        return Err(structure("the pieces of this file do not cover its text"));
    }

    // The changed blocks of the main text and of each edited header or footer.
    let mut edits = Vec::new();
    edits.extend(blocks::diff(&bb, &eb, m.paras.clone())?);
    for (name, j) in header_parts(&m) {
        let (Some(bx), Some(ex)) = (part(&bp, &name), part(&ep, &name)) else {
            continue;
        };
        if bx == ex {
            continue;
        }
        let (hb, he) = (
            twin::story(bx).map_err(edit_err)?,
            twin::story(ex).map_err(edit_err)?,
        );
        edits.extend(blocks::diff(&hb, &he, m.headers[j].clone())?);
    }
    let lists = lists::append(
        part(&bp, NUMBERING),
        part(&ep, NUMBERING),
        &st.table,
        fib.pair(super::fib::pair::PLF_LST),
        fib.pair(super::fib::pair::PLF_LFO),
        &m.fonts,
    )?;
    // The note stories, rewritten when their notes change.
    let story_start = |endnote: bool| {
        let c = &fib.ccp;
        if endnote {
            c.text + c.footnotes + c.headers + c.comments
        } else {
            c.text
        }
    };
    let mut note_kinds = Vec::new();
    let mut notes_changed = false;
    for k in &notes::KINDS {
        let len = if k.endnote {
            fib.ccp.endnotes
        } else {
            fib.ccp.footnotes
        };
        let (base_x, edit_x) = (part(&bp, k.part), part(&ep, k.part));
        if len == 0 || fib.pair(k.refs).1 == 0 {
            if base_x != edit_x {
                return Err(part_refusal(k.part));
            }
            continue;
        }
        let (Some(bx), Some(ex)) = (base_x, edit_x) else {
            return Err(part_refusal(k.part));
        };
        notes_changed |= bx != ex;
        let (ranges, paras) = if k.endnote {
            (&parts.sub.endnotes, &m.endnotes)
        } else {
            (&parts.sub.footnotes, &m.footnotes)
        };
        let start = story_start(k.endnote);
        note_kinds.push(notes::Notes {
            kind: k,
            story: start..start + len,
            old: ranges
                .iter()
                .cloned()
                .zip(paras.iter().map(|p| p.as_slice()))
                .collect(),
            base: twin::notes(bx).map_err(edit_err)?,
            edited: twin::notes(ex).map_err(edit_err)?,
            frd: notes::frds(&st.table, fib.pair(k.refs)),
            has_fields: fib.pair(k.fields).1 > 0,
        });
    }
    // The comments story, rewritten when the comments change.
    use super::fib::pair as fp;
    let (base_c, edit_c) = (part(&bp, COMMENTS), part(&ep, COMMENTS));
    let comments_changed = base_c != edit_c;
    let comments = if fib.ccp.comments > 0 && fib.pair(fp::PLCFAND_REF).1 > 0 {
        let (Some(bx), Some(ex)) = (base_c, edit_c) else {
            return Err(part_refusal(COMMENTS));
        };
        let start = fib.ccp.text + fib.ccp.footnotes + fib.ccp.headers;
        Some(comments::Comments {
            story: start..start + fib.ccp.comments,
            old: parts
                .sub
                .comments
                .iter()
                .map(|c| c.text.clone())
                .zip(m.comments.iter().map(|c| c.1.as_slice()))
                .collect(),
            atrd: comments::atrds(&st.table, fib.pair(fp::PLCFAND_REF)),
            base: twin::comments(bx).map_err(edit_err)?,
            edited: twin::comments(ex).map_err(edit_err)?,
            has_fields: fib.pair(fp::PLCF_FLD_ATN).1 > 0,
        })
    } else if comments_changed {
        return Err(part_refusal(COMMENTS));
    } else if [fp::PLCF_ATN_BKF, fp::PLCF_ATN_BKL]
        .iter()
        .any(|i| fib.pair(*i).1 > 0)
    {
        return Err(structure("this file has comment ranges without comments"));
    } else {
        None
    };
    if edits.is_empty() && lists.is_none() && !notes_changed && !comments_changed {
        return Ok(Saved {
            bytes: original.to_vec(),
            report: SaveReport {
                unchanged: true,
                main_before: fib.ccp.text,
                main_after: fib.ccp.text,
                ..SaveReport::default()
            },
        });
    }
    edits.sort_by_key(|e| e.cps.start);
    let names = Names {
        fonts: &m.fonts,
        styles: (0..m.stsh.styles.len() as u16)
            .filter(|i| m.stsh.get(*i).is_some())
            .map(|i| (m.stsh.id(i), i))
            .collect(),
        authors: std::cell::RefCell::new(m.authors.clone()),
    };
    let headers_start = fib.ccp.text + fib.ccp.footnotes;
    let mut old = Old {
        parts: &parts,
        cache: HashMap::new(),
        fields: fields::read(&st.table, fib.pair(fp::PLCF_FLD_MOM), 0)
            .into_iter()
            .chain(fields::read(
                &st.table,
                fib.pair(fp::PLCF_FLD_HDR),
                headers_start,
            ))
            .collect(),
    };

    // The new text: the old CPs between the edits, and each edit's blocks.
    let mut out = Layout::default();
    let mut map = CpMap::default();
    let mut at = 0u32;
    let mut report = SaveReport {
        main_before: fib.ccp.text,
        ..SaveReport::default()
    };
    let (mut main_len, mut headers_len) = (fib.ccp.text as i64, fib.ccp.headers as i64);
    let mut note_lens = [fib.ccp.footnotes as i64, fib.ccp.endnotes as i64];
    let mut written: Vec<Option<notes::Written>> = Vec::new();
    let mut comment_len = fib.ccp.comments;
    let mut comment_starts: Option<Vec<u32>> = None;
    // A job is an edit, a notes story (`Some(k)`), or the comments story (`None`).
    let mut jobs: Vec<(std::ops::Range<u32>, Option<&blocks::Edit>, Option<usize>)> = edits
        .iter()
        .map(|e| (e.cps.clone(), Some(e), None))
        .collect();
    jobs.extend((0..note_kinds.len()).map(|k| (note_kinds[k].story.clone(), None, Some(k))));
    if let Some(c) = &comments {
        jobs.push((c.story.clone(), None, None));
    }
    jobs.sort_by_key(|j| j.0.start);
    for (cps, edit, note) in jobs {
        if cps.start < at || cps.end > total || cps.start >= cps.end {
            return Err(structure("the edited paragraphs overlap or leave the text"));
        }
        old.copy(at..cps.start, &mut out)?;
        let before = out.units.len() as u32;
        if let (None, None, Some(c)) = (edit, note, &comments) {
            let refs = out.comment_refs.clone();
            let w = c.write(&refs, main_len as u32, &mut old, &m, &names, &mut out)?;
            let len = out.units.len() as u32 - before;
            comment_len = len;
            if w.is_some() {
                map.edits.push((cps.start, cps.end, len));
            }
            comment_starts = w;
            at = cps.end;
            continue;
        }
        if let Some(n) = note {
            let nk = &note_kinds[n];
            let w = nk.write(
                &out.anchors.clone(),
                main_len as u32,
                &mut old,
                &m,
                &names,
                &mut out,
            )?;
            let len = out.units.len() as u32 - before;
            note_lens[nk.kind.endnote as usize] += len as i64 - cps.len() as i64;
            if w.is_some() {
                map.edits.push((cps.start, cps.end, len));
            }
            written.push(w);
            at = cps.end;
            continue;
        }
        let e = edit.expect("a job is an edit or a notes story");
        blocks::write(e, &mut old, &m, &names, &mut out)?;
        let len = out.units.len() as u32 - before;
        let delta = len as i64 - e.cps.len() as i64;
        if e.cps.end <= fib.ccp.text {
            main_len += delta;
        } else if e.cps.start >= headers_start && e.cps.end <= headers_start + fib.ccp.headers {
            headers_len += delta;
        } else {
            return Err(structure("an edit crosses stories"));
        }
        map.edits.push((e.cps.start, e.cps.end, len));
        report.paragraphs_replaced += e.base.len();
        report.paragraphs_written += e.edited.len();
        at = e.cps.end;
    }
    old.copy(at..total, &mut out)?;
    let new_total = out.units.len() as u32;
    if out.paras.last().map(|p| p.0) != Some(new_total) {
        return Err(structure(
            "the text of this file does not end with a paragraph mark",
        ));
    }
    report.main_after = main_len as u32;
    let new_headers_start = map
        .map(headers_start)
        .ok_or_else(|| structure("the header story could not be placed"))?;

    // WordDocument: FIB, text, section properties, formatted disk pages.
    let lay = fib.layout;
    let mut wd = st.wd[..lay.end].to_vec();
    wd.resize(lay.end.next_multiple_of(PAGE), 0);
    let text_fc = wd.len() as u32;
    for u in &out.units {
        wd.extend_from_slice(&u.to_le_bytes());
    }
    let text_end = wd.len() as u32;
    let mut table = st.table.clone();
    let mut pairs = fib.pairs().to_vec();
    for (i, pair) in pairs.iter_mut().enumerate() {
        if pair.1 == 0 {
            continue;
        }
        match remap::kind(i) {
            // Field PLCs are rebuilt below (edited paragraphs may hold fields).
            _ if i == fp::PLCF_FLD_MOM || i == fp::PLCF_FLD_HDR => {}
            // Bookmarks move together: a mark inside the edit goes where the twin has it.
            _ if i == fp::PLCF_BKL && fib.pair(fp::PLCF_BKF).1 > 0 => {}
            // A section mark inside the edit goes where the edit wrote it, in order.
            _ if i == remap::PLCF_SED => {
                let old_ends = super::plc::Plc::read(&st.table, pair.0, pair.1, 12, "PlcfSed")
                    .map(|p| p.cps)
                    .unwrap_or_default();
                let inside = |cp: u32| {
                    let &(a, _, len) = map.edits.iter().find(|e| e.0 < cp && cp < e.1)?;
                    let new_a = map.map(a)?;
                    let k = old_ends.iter().filter(|c| a < **c && **c < cp).count();
                    out.section_ends
                        .iter()
                        .filter(|c| new_a < **c && **c < new_a + len)
                        .nth(k)
                        .copied()
                };
                let limit = (total, total + remap::TAIL_SLACK);
                remap::remap_plc_with(
                    &mut table,
                    *pair,
                    12,
                    &map,
                    (0, 0),
                    limit,
                    "PlcfSed",
                    inside,
                )?;
                report.plcs_moved += 1;
            }
            // A floating picture's anchor inside the edit goes where the edit wrote it.
            _ if i == fp::PLC_SPA_MOM || i == fp::PLC_SPA_HDR => {
                let (start, limit, name) = if i == fp::PLC_SPA_MOM {
                    ((0, 0), (total, total + remap::TAIL_SLACK), "PlcSpaMom")
                } else {
                    let h = fib.ccp.headers;
                    let start = (headers_start, new_headers_start);
                    (start, (h, h + remap::TAIL_SLACK), "PlcSpaHdr")
                };
                pictures::remap_anchors(&mut table, *pair, &map, start, limit, &out.floats, name)?;
                report.plcs_moved += 1;
            }
            (Kind::Main(cb), name) if remap::FACTOIDS.contains(&i) => {
                let limit = (total, total + remap::TAIL_SLACK);
                let inside = |cp: u32| map.start_of(cp);
                remap::remap_plc_with(&mut table, *pair, cb, &map, (0, 0), limit, name, inside)?;
                report.plcs_moved += 1;
            }
            _ if i == fp::PLCF_BKF => {
                let limit = (total, total + remap::TAIL_SLACK);
                let bkl = fib.pair(fp::PLCF_BKL);
                remap::remap_bookmarks(&mut table, *pair, bkl, &map, &out.bookmarks, limit)?;
                report.plcs_moved += 2;
            }
            (Kind::Main(cb), name) => {
                let limit = (total, total + remap::TAIL_SLACK);
                remap::remap_plc(&mut table, *pair, cb, &map, (0, 0), limit, name)?;
                report.plcs_moved += 1;
            }
            (Kind::Header(cb), name) => {
                let start = (headers_start, new_headers_start);
                let limit = (fib.ccp.headers, fib.ccp.headers + remap::TAIL_SLACK);
                remap::remap_plc(&mut table, *pair, cb, &map, start, limit, name)?;
                report.plcs_moved += 1;
            }
            (Kind::Drop, _) => {
                pair.1 = 0;
                report.caches_dropped += 1;
            }
            (Kind::Unknown, name) => {
                return Err(structure(format!(
                    "this file has {name} (FIB pair {i}), which the .doc writer cannot move yet"
                )))
            }
            (Kind::Owned | Kind::Copy | Kind::Lists, _) => {}
        }
    }
    // Section properties move with the text; PlcfSed points at them.
    let (fc, lcb) = fib.pair(remap::PLCF_SED);
    if lcb >= 16 {
        let n = (lcb as usize - 4) / 16;
        for k in 0..n {
            let at = fc as usize + (n + 1) * 4 + k * 12 + 2;
            let old_fc = u32_at(&table, at).unwrap_or(u32::MAX);
            if old_fc == u32::MAX {
                continue;
            }
            let cb = i16_at(&st.wd, old_fc as usize)
                .filter(|c| *c >= 0)
                .ok_or_else(|| structure("a section's properties are outside the stream"))?;
            let sepx = st
                .wd
                .get(old_fc as usize..old_fc as usize + 2 + cb as usize)
                .ok_or_else(|| structure("a section's properties are outside the stream"))?;
            wd.resize(wd.len().next_multiple_of(2), 0);
            let new_fc = wd.len() as u32;
            wd.extend_from_slice(sepx);
            table[at..at + 4].copy_from_slice(&new_fc.to_le_bytes());
        }
    }
    // Pictures kept in WordDocument after the text move with it.
    let blips = delay::refs(&st.table, fib.pair(super::fib::pair::DGG_INFO), st.wd.len());
    delay::carry(&st.wd, &mut wd, &mut table, &blips);
    let fc_of = |cp: u32| text_fc + 2 * cp;
    let char_runs: Vec<(u32, u32, &[u8])> = out
        .chars
        .iter()
        .enumerate()
        .map(|(k, (cp, id))| {
            let end = out.chars.get(k + 1).map(|c| c.0).unwrap_or(new_total);
            (fc_of(*cp), fc_of(end), out.chpx.all[*id].as_slice())
        })
        .collect();
    let para_runs: Vec<(u32, u32, &[u8])> = out
        .paras
        .iter()
        .enumerate()
        .map(|(k, (end, id))| {
            let start = if k == 0 { 0 } else { out.paras[k - 1].0 };
            (fc_of(start), fc_of(*end), out.papx.all[*id].as_slice())
        })
        .collect();
    let chpx_pages = encode::chpx_pages(&char_runs)?;
    let papx_pages = encode::papx_pages(&para_runs)?;
    wd.resize(wd.len().next_multiple_of(PAGE), 0);
    let chpx_pn = (wd.len() / PAGE) as u32;
    for pg in &chpx_pages {
        wd.extend_from_slice(pg);
    }
    let papx_pn = (wd.len() / PAGE) as u32;
    for pg in &papx_pages {
        wd.extend_from_slice(pg);
    }

    // Table stream: the new piece table and page tables, appended.
    let append = |bytes: Vec<u8>, table: &mut Vec<u8>| {
        table.resize(table.len().next_multiple_of(4), 0);
        let at = table.len() as u32;
        let n = bytes.len() as u32;
        table.extend_from_slice(&bytes);
        (at, n)
    };
    pairs[33] = append(encode::clx(new_total, text_fc), &mut table);
    pairs[12] = append(encode::bte(&chpx_pages, chpx_pn), &mut table);
    pairs[13] = append(encode::bte(&papx_pages, papx_pn), &mut table);
    let new_headers = new_headers_start..new_headers_start + headers_len as u32;
    for (i, start, story, name) in [
        (fp::PLCF_FLD_MOM, (0, 0), 0..report.main_after, "PlcfFldMom"),
        (
            fp::PLCF_FLD_HDR,
            (headers_start, new_headers_start),
            new_headers,
            "PlcfFldHdr",
        ),
    ] {
        if fib.pair(i).1 > 0 {
            let plc = fields::rebuild(
                &st.table,
                fib.pair(i),
                &map,
                start,
                story,
                &out.fields,
                name,
            )?;
            pairs[i] = append(plc, &mut table);
            report.plcs_moved += 1;
        } else if out.fields.iter().any(|f| story.contains(&f.0)) {
            return Err(structure("a field has no field table"));
        }
    }
    if let Some(e) = out.anchors.iter().find_map(|(_, a)| match a {
        notes::Anchor::Twin(e, _) if !note_kinds.iter().any(|n| n.kind.endnote == *e) => Some(*e),
        _ => None,
    }) {
        let what = if e { "endnote" } else { "footnote" };
        return Err(SaveError::new(
            "doc_note_unsupported",
            format!(
                "the first {what} of a file cannot be saved into a .doc yet; save a .docx copy"
            ),
        ));
    }
    if out
        .comment_refs
        .iter()
        .any(|r| matches!(r.1, comments::Key::Twin(_)))
        && comments.is_none()
    {
        return Err(first_comment());
    }
    if let Some(c) = &comments {
        let get = |(fc, lcb): (u32, u32)| st.table.get(fc as usize..(fc + lcb) as usize);
        let bkf = fib.pair(fp::PLCF_ATN_BKF);
        let last = (bkf.1 >= 4)
            .then(|| u32_at(&st.table, (bkf.0 + (bkf.1 - 4) / 8 * 4) as usize))
            .flatten()
            .and_then(|cp| map.map(cp))
            .unwrap_or(new_total);
        let tags: Vec<Vec<u8>> = super::subdoc::sttb(&st.table, fib.pair(fp::STTBF_ATN_BKMK))
            .into_iter()
            .map(|e| e.1)
            .collect();
        let has_extra = pairs.len() > ATRD_EXTRA && pairs[ATRD_EXTRA].1 > 0;
        let t = c.tables(
            &out.comment_refs,
            &out.comment_marks,
            report.main_after,
            get(fib.pair(fp::GRP_XST_ATN_OWNERS)).unwrap_or_default(),
            &tags,
            if has_extra {
                get(pairs[ATRD_EXTRA])
            } else {
                None
            },
            last,
        )?;
        pairs[fp::PLCFAND_REF] = append(t.refs, &mut table);
        if let Some(o) = t.owners {
            pairs[fp::GRP_XST_ATN_OWNERS] = append(o, &mut table);
        }
        for (i, b) in [fp::STTBF_ATN_BKMK, fp::PLCF_ATN_BKF, fp::PLCF_ATN_BKL]
            .into_iter()
            .zip(
                t.ranges
                    .into_iter()
                    .flatten()
                    .map(Some)
                    .chain([None, None, None]),
            )
        {
            pairs[i] = match b {
                Some(b) => append(b, &mut table),
                None => (0, 0),
            };
        }
        if has_extra {
            pairs[ATRD_EXTRA] = match t.extra {
                Some(x) => append(x, &mut table),
                None => (0, 0),
            };
        }
        if let Some(starts) = &comment_starts {
            let start = map
                .map(c.story.start)
                .ok_or_else(|| structure("the comments story could not be placed"))?;
            let w = notes::Written {
                starts: starts.clone(),
            };
            pairs[fp::PLCFAND_TXT] =
                append(notes::txt_plc(&w, start, start + comment_len), &mut table);
        }
    }
    for (nk, w) in note_kinds.iter().zip(&written) {
        let plc = notes::ref_plc(nk, &out.anchors, report.main_after)?;
        pairs[nk.kind.refs] = append(plc, &mut table);
        if let Some(w) = w {
            let start = map
                .map(nk.story.start)
                .ok_or_else(|| structure("a notes story could not be placed"))?;
            let len = note_lens[nk.kind.endnote as usize] as u32;
            pairs[nk.kind.txt] = append(notes::txt_plc(w, start, start + len), &mut table);
        }
    }
    let authors = names.authors.borrow();
    if authors.len() > m.authors.len() {
        let rmark = fib.pair(super::fib::pair::STTBF_RMARK);
        pairs[super::fib::pair::STTBF_RMARK] = append(
            rmark_authors(&st.table, rmark, &authors[m.authors.len()..])?,
            &mut table,
        );
    }
    if let Some(l) = lists {
        let lst_head = l.lst_head;
        pairs[73] = (append(l.lst, &mut table).0, lst_head);
        pairs[74] = append(l.lfo, &mut table);
    }

    // The FIB.
    let put16 =
        |wd: &mut Vec<u8>, at: usize, v: u16| wd[at..at + 2].copy_from_slice(&v.to_le_bytes());
    let put32 =
        |wd: &mut Vec<u8>, at: usize, v: u32| wd[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let flags = u16_at(&wd, 10).unwrap_or(0) & !(0x0004 | 0x00F0);
    put16(&mut wd, 10, flags);
    put32(&mut wd, 24, text_fc);
    put32(&mut wd, 28, text_end);
    for (i, (fc, lcb)) in pairs.iter().enumerate() {
        put32(&mut wd, lay.pairs + i * 8, *fc);
        put32(&mut wd, lay.pairs + i * 8 + 4, *lcb);
    }
    let lw = |i: usize| lay.lw + i * 4;
    put32(&mut wd, lw(3), report.main_after);
    put32(&mut wd, lw(5), headers_len as u32);
    put32(&mut wd, lw(7), comment_len);
    for k in &notes::KINDS {
        put32(&mut wd, lw(k.lw), note_lens[k.endnote as usize] as u32);
    }
    if lay.cslw > 19 {
        for (i, v) in [
            (11, chpx_pn),
            (12, chpx_pn),
            (13, chpx_pages.len() as u32),
            (14, papx_pn),
            (15, papx_pn),
            (16, papx_pages.len() as u32),
            (19, 0),
        ] {
            put32(&mut wd, lw(i), v);
        }
    }
    if u16_at(&wd, lay.csw_new).unwrap_or(0) >= 2 && lay.csw_new + 6 <= lay.end {
        put16(&mut wd, lay.csw_new + 4, 0);
    }
    let cb_mac = wd.len() as u32;
    put32(&mut wd, lw(0), cb_mac);

    let mut writer = Writer::copy_of(&file).map_err(corrupt)?;
    if !out.pic_sizes.is_empty() {
        writer.replace("Data", delay::resize(&st.data, &out.pic_sizes)?);
    }
    writer.replace("WordDocument", wd);
    writer.replace(st.table_name, table);
    let bytes = writer.finish().map_err(corrupt)?;
    Ok(Saved { bytes, report })
}
