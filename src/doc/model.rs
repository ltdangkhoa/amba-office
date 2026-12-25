//! The document model read from a `.doc`: paragraphs with runs and properties, sections and
//! the CP range of every story. CPs are kept on each paragraph so the later writer (B5) can
//! map edits back to the binary.

use std::collections::HashSet;
use std::ops::Range;

use super::draw::Art;
use super::fib::{pair, Fib};
use super::fkp;
use super::lists::{self, Lfo, List};
use super::piece::{self, Clx};
use super::plc::{u32_at, Plc};
use super::sprm::{Chp, Pap, Sep};
use super::story::Ctx;
use super::stsh::{self, Stsh};
use super::subdoc::{self, CommentInfo, Ref};
use super::DocError;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Item {
    Text(String),
    /// Field instruction text.
    Instr(String),
    Tab,
    Break,
    Page,
    Column,
    NbHyphen,
    SoftHyphen,
    FieldBegin,
    FieldSep,
    FieldEnd,
    /// A footnote, endnote or comment reference in the main text.
    NoteRef(Ref),
    /// The automatic number at the start of a note, or the mark of a comment.
    NoteMark,
    BookmarkStart(usize),
    BookmarkEnd(usize),
    CommentStart(usize),
    CommentEnd(usize),
    /// A `HYPERLINK` field whose result lies inside one paragraph.
    LinkStart(Link),
    LinkEnd,
    /// A picture (0x01, `pic` from `sprmCPicLocation`) or a floating shape (0x08) at `cp`,
    /// kept as an anchor until OfficeArt is read.
    Object {
        cp: u32,
        inline: bool,
        pic: Option<u32>,
    },
}

/// A hyperlink target: an address, a bookmark, or both.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Link {
    pub address: Option<String>,
    pub anchor: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct Run {
    pub chp: Chp,
    pub items: Vec<Item>,
}

/// How a paragraph ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum End {
    Para,
    /// A table cell mark.
    Cell,
    /// A table row mark (its paragraph carries the row properties).
    Row,
    /// A section mark: the section ends with this paragraph.
    Section,
}

#[derive(Debug, Clone)]
pub(super) struct Para {
    pub istd: u16,
    pub pap: Pap,
    pub runs: Vec<Run>,
    pub end: End,
    /// CPs of the paragraph including its mark (for the writer of a later stage).
    #[allow(dead_code)]
    pub cp: Range<u32>,
    /// The paragraph mark itself was inserted or deleted (author, date).
    pub mark_ins: Option<(u16, u32)>,
    pub mark_del: Option<(u16, u32)>,
    /// Direct character properties of the paragraph mark (its size sets an empty line's
    /// height).
    pub mark: Chp,
}

/// One story of the document and its CP range (main text, footnotes, headers, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Story {
    /// `main`, `footnotes`, `headers`, `comments`, `endnotes`, `textboxes` or `header_textboxes`.
    pub kind: &'static str,
    /// Its character positions.
    pub cp: Range<u32>,
}

pub(super) struct Model {
    pub paras: Vec<Para>,
    pub sections: Vec<Sep>,
    pub stories: Vec<Story>,
    pub stsh: Stsh,
    pub fonts: Vec<String>,
    /// The kind of each font in `fonts` (same index).
    pub font_kinds: Vec<stsh::FontKind>,
    pub lists: Vec<List>,
    pub lfos: Vec<Lfo>,
    /// Header stories in `PlcfHdd` order (see [`Sub::hdd`]).
    pub headers: Vec<Vec<Para>>,
    pub footnotes: Vec<Vec<Para>>,
    pub endnotes: Vec<Vec<Para>>,
    pub comments: Vec<(CommentInfo, Vec<Para>)>,
    pub bookmarks: Vec<String>,
    /// Revision authors (`SttbfRMark`).
    pub authors: Vec<String>,
    pub facing_pages: bool,
    /// The first bytes of the `Dop`, for the settings part.
    pub dop: Vec<u8>,
    /// Pictures, shapes and text boxes.
    pub art: Art,
}

/// The stories in CP order; only those with characters are listed.
fn stories(fib: &Fib) -> Vec<Story> {
    let c = fib.ccp;
    let mut at = 0u32;
    let mut out = Vec::new();
    for (kind, len) in [
        ("main", c.text),
        ("footnotes", c.footnotes),
        ("headers", c.headers),
        ("comments", c.comments),
        ("endnotes", c.endnotes),
        ("textboxes", c.textboxes),
        ("header_textboxes", c.header_textboxes),
    ] {
        let end = at.saturating_add(len);
        if len > 0 {
            out.push(Story { kind, cp: at..end });
        }
        at = end;
    }
    out
}

/// Section ends (exclusive CPs) and properties from the PlcfSed and the SEPXs.
fn sections(fib: &Fib, wd: &[u8], table: &[u8]) -> Result<(Vec<u32>, Vec<Sep>), DocError> {
    let (fc, lcb) = fib.pair(pair::PLCF_SED);
    let plc = Plc::read(table, fc, lcb, 12, "the PlcfSed")?;
    let mut ends = Vec::new();
    let mut seps = Vec::new();
    for i in 0..plc.len() {
        let mut sep = Sep::default();
        let fc_sepx = u32_at(plc.data(i), 2).unwrap_or(u32::MAX);
        if fc_sepx != u32::MAX {
            if let Some(cb) = super::plc::i16_at(wd, fc_sepx as usize) {
                let start = fc_sepx as usize + 2;
                sep.apply(wd.get(start..start + cb.max(0) as usize).unwrap_or(&[]));
            }
        }
        ends.push(plc.cps[i + 1]);
        seps.push(sep);
    }
    if seps.is_empty() {
        seps.push(Sep::default());
        ends.push(fib.ccp.text);
    }
    Ok((ends, seps))
}

/// Every story's characters: the main text and, when a later story has text, all stories
/// plus the closing paragraph mark Word writes after them.
pub(super) fn text_len(fib: &Fib) -> u32 {
    let c = fib.ccp;
    let rest = [
        c.footnotes,
        c.headers,
        c.comments,
        c.endnotes,
        c.textboxes,
        c.header_textboxes,
    ]
    .iter()
    .fold(0u32, |a, b| a.saturating_add(*b));
    if rest == 0 {
        c.text
    } else {
        c.text.saturating_add(rest).saturating_add(1)
    }
}

/// The structures a story is read from: pieces, text, formatted disk pages, styles, the
/// subdocument tables and the section ends. The writer (`save`) reads them again.
pub(super) struct Parts {
    pub clx: Clx,
    pub text: piece::Text,
    pub chpx: fkp::Runs,
    pub papx: fkp::Runs,
    pub stsh: Stsh,
    pub sub: subdoc::Sub,
    pub sect_ends: HashSet<u32>,
    pub sections: Vec<Sep>,
    pub stories: Vec<Story>,
}

impl Parts {
    pub fn read(fib: &Fib, wd: &[u8], table: &[u8]) -> Result<Parts, DocError> {
        let (fc, lcb) = fib.pair(pair::CLX);
        let clx = Clx::parse(table, fc, lcb)?;
        let text = piece::read_text(wd, &clx.pieces, fib.ccp.text, text_len(fib))?;
        let chpx = fkp::chpx_runs(wd, table, fib.pair(pair::PLCF_BTE_CHPX))?;
        let papx = fkp::papx_runs(wd, table, fib.pair(pair::PLCF_BTE_PAPX))?;
        let (fc, lcb) = fib.pair(pair::STSHF);
        let stsh = Stsh::parse(table, fc, lcb);
        let (sect_ends, sections) = sections(fib, wd, table)?;
        // Stories the pieces do not reach are dropped.
        let len = text.units.len() as u32;
        let stories: Vec<Story> = stories(fib)
            .into_iter()
            .filter(|s| s.cp.end <= len)
            .collect();
        let sub = subdoc::read(fib, table, &stories)?;
        Ok(Parts {
            clx,
            text,
            chpx,
            papx,
            stsh,
            sub,
            sect_ends: sect_ends.into_iter().collect(),
            sections,
            stories,
        })
    }

    pub fn ctx(&self) -> Ctx<'_> {
        self.ctx_with(&[])
    }

    /// The reading context with the `Data` stream (pictures, huge paragraph properties).
    pub fn ctx_with<'a>(&'a self, data: &'a [u8]) -> Ctx<'a> {
        Ctx {
            data,
            text: &self.text,
            clx: &self.clx,
            chpx: &self.chpx,
            papx: &self.papx,
            stsh: &self.stsh,
            sub: &self.sub,
            sect_ends: &self.sect_ends,
            huge: Default::default(),
        }
    }
}

pub(super) fn read(fib: &Fib, wd: &[u8], table: &[u8], data: &[u8]) -> Result<Model, DocError> {
    let parts = Parts::read(fib, wd, table)?;
    let (fc, lcb) = fib.pair(pair::STTBF_FFN);
    let (fonts, font_kinds) = stsh::fonts(table, fc, lcb).into_iter().unzip();
    let (lists, lfos) = lists::parse(table, fib.pair(pair::PLF_LST), fib.pair(pair::PLF_LFO));
    let sub = &parts.sub;
    let stories = parts.stories.clone();
    let ctx = parts.ctx_with(data);
    let paras = ctx.story("main", 0..fib.ccp.text)?;
    let read_all =
        |kind: &'static str, ranges: &[Range<u32>]| -> Result<Vec<Vec<Para>>, DocError> {
            ranges.iter().map(|r| ctx.story(kind, r.clone())).collect()
        };
    let mut headers = read_all("headers", &sub.hdd)?;
    // Word ends every header story with an extra paragraph mark that it never shows; kept, it
    // would add an empty line under each header and lift each footer by one line.
    for story in &mut headers {
        let empty = |p: &Para| p.runs.iter().all(|r| r.items.is_empty());
        if story.len() > 1 && story.last().is_some_and(empty) {
            story.pop();
        }
    }
    let footnotes = read_all("footnotes", &sub.footnotes)?;
    let endnotes = read_all("endnotes", &sub.endnotes)?;
    let comments = sub
        .comments
        .iter()
        .map(|c| Ok((c.clone(), ctx.story("comments", c.text.clone())?)))
        .collect::<Result<Vec<_>, DocError>>()?;
    let art = Art::read(fib, wd, table, data, &stories, &ctx);
    let (bookmarks, authors, facing_pages) = (
        sub.bookmarks.clone(),
        sub.rmark_authors.clone(),
        sub.facing_pages,
    );
    let Parts { stsh, sections, .. } = parts;
    Ok(Model {
        paras,
        sections,
        stories,
        stsh,
        fonts,
        font_kinds,
        lists,
        lfos,
        headers,
        footnotes,
        endnotes,
        comments,
        bookmarks,
        authors,
        facing_pages,
        dop: sub.dop.clone(),
        art,
    })
}

impl Model {
    /// Paragraph text without marks (for tests and the report).
    #[cfg(test)]
    pub fn text(&self, i: usize) -> String {
        super::story::text_of(&self.paras[i])
    }

    /// Whether a reference character opens a note or comment the model has.
    #[allow(dead_code)]
    pub fn has_ref(&self, r: Ref) -> bool {
        match r {
            Ref::Footnote(i) => i < self.footnotes.len(),
            Ref::Endnote(i) => i < self.endnotes.len(),
            Ref::Comment(i) => i < self.comments.len(),
        }
    }
}
