//! Reads a Word package into the layout model: blocks (paragraphs with resolved formatting,
//! list labels and inline content; tables), sections, header and footer stories, footnotes
//! and endnotes, floating objects and the images they show. Nothing here measures text.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::verifier::xml::{El, Node};

use super::doc_fonts::DocTheme;
use super::drawing::Float;
use super::images::Images;
use super::notes::{
    assign_labels, fill_labels, label_story_texts, label_texts, note_story, Note, NoteKind,
};
use super::numbering::{bullet_char, Numbering, Suffix};
use super::props::{attr, child_val, num, CellFmt, ParaFmt, RowFmt, RunFmt, TblFmt};
use super::revisions::{self, Authors, Open, Revision, RevisionKind, Spot};
use super::section::{EndnotePos, NotePatch, NotePr};
pub(crate) use super::section::{Section, SectionStart, HF_DEFAULT, HF_EVEN, HF_FIRST};
use super::styles::{flag, StyleSheet};
use super::{StoryKind, StoryPara};
use crate::opc::{EResult, Parts, Rel};

/// Deepest nesting of tables and content controls that is read (deeper content is skipped).
pub(crate) const MAX_DEPTH: usize = 24;
/// Most notes read; later references show their mark without a note.
const MAX_NOTES: usize = 10_000;

/// A page-number field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldKind {
    Page,
    NumPages,
    SectionPages,
}

/// The character an inline picture stands for in a paragraph's text (U+FFFC, the object
/// replacement character): the editor places the caret and edits around it by this offset.
pub const OBJECT_CH: char = '\u{FFFC}';

/// Inline content of a paragraph.
#[derive(Clone, Debug)]
pub(crate) enum Inline {
    Text(String, RunFmt),
    /// A page-number field and the result Word cached for it.
    Field(FieldKind, RunFmt, String),
    /// An inline picture: package part and size in points. One character of the paragraph
    /// text ([`OBJECT_CH`]), as Word counts it.
    Image {
        part: String,
        w: f32,
        h: f32,
    },
    /// `w:br w:type="page"`.
    PageBreak,
    /// `w:br w:type="column"`: the text continues in the next column (or page).
    ColumnBreak,
    /// A footnote or endnote reference mark (also the mark at the start of the note's own
    /// text): index into [`DocModel::notes`] and the number it shows.
    NoteRef {
        note: usize,
        label: String,
        fmt: RunFmt,
    },
    /// A floating object anchored in this paragraph.
    Float(Arc<Float>),
}

/// A paragraph with everything resolved except measurement.
#[derive(Clone, Debug)]
pub(crate) struct Para {
    /// Paragraph index in the body, in document order (table cells included); `None` in
    /// headers, footers, notes and text boxes.
    pub id: Option<u32>,
    /// Index into the layout's story paragraphs: a header, footer or text-box paragraph the
    /// editor can address (`PagedDocument::stories`).
    pub sid: Option<u32>,
    pub fmt: ParaFmt,
    /// Run formatting of the paragraph mark (height of an empty paragraph).
    pub mark: RunFmt,
    pub style: Option<String>,
    pub label: Option<(String, RunFmt, Suffix)>,
    pub inlines: Vec<Inline>,
    /// Heading level, 1-based.
    pub heading: Option<u32>,
    /// This paragraph ends section `n` (its `w:sectPr`).
    pub section_end: Option<usize>,
    /// Markup view: character ranges of changed text (their lines get a change bar).
    pub bars: Vec<(u32, u32)>,
    /// Markup view: every line gets a change bar (changed paragraph or row formatting).
    pub bar_all: bool,
    /// For the text lines, when they are asked for ([`super::lines::map_texts`]).
    pub text_map: super::lines::TextMap,
}

impl Para {
    /// The paragraph shows a page-number field.
    pub(crate) fn has_fields(&self) -> bool {
        self.inlines.iter().any(|i| matches!(i, Inline::Field(..)))
    }
}

/// Drops HTML auto spacing where Word does: before the first paragraph of `blocks` and, in a
/// table cell (`cell`), after the last one.
pub(super) fn trim_auto_spacing(blocks: &mut [Block], cell: bool) {
    if let Some(Block::Para(p)) = blocks.first_mut() {
        if p.fmt.before_auto {
            p.fmt.before = 0.0;
        }
    }
    if let Some(Block::Para(p)) = blocks.last_mut().filter(|_| cell) {
        if p.fmt.after_auto {
            p.fmt.after = 0.0;
        }
    }
}

/// A table cell.
#[derive(Clone, Debug)]
pub(crate) struct Cell {
    pub fmt: CellFmt,
    pub blocks: Vec<Block>,
}

/// A table row.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub fmt: RowFmt,
    pub cells: Vec<Cell>,
}

/// A table.
#[derive(Clone, Debug)]
pub(crate) struct Table {
    pub fmt: TblFmt,
    /// Grid column widths in points.
    pub grid: Vec<f32>,
    pub rows: Vec<Row>,
}

/// A block of a story.
#[derive(Clone, Debug)]
pub(crate) enum Block {
    Para(Box<Para>),
    Table(Box<Table>),
}

/// The whole document, ready for layout.
#[derive(Debug)]
pub(crate) struct DocModel {
    pub body: Vec<Block>,
    pub sections: Vec<Section>,
    /// Header and footer contents by part name.
    pub stories: BTreeMap<String, Vec<Block>>,
    /// Image bytes by part name: (media type, bytes).
    pub images: Images,
    pub even_odd: bool,
    /// `w:compat/w:splitPgBreakAndParaMark` (Word 2010 and earlier): a paragraph mark right
    /// after a page break goes to the next page as an empty line.
    pub split_break_mark: bool,
    pub default_tab: f32,
    /// Text of every body paragraph, by paragraph id.
    pub texts: Vec<String>,
    /// Page and column breaks of body paragraphs: (paragraph id, characters of its text
    /// before the break).
    pub breaks: Vec<(u32, u32)>,
    /// Body paragraphs that end a section (`w:sectPr` in their properties), by id.
    pub section_ends: Vec<u32>,
    /// The body's tables (not nested ones) with their cells' paragraphs.
    pub tables: Vec<super::TableMap>,
    /// Footnotes and endnotes in reference order.
    pub notes: Vec<Note>,
    /// Where endnotes go.
    pub endnote_pos: EndnotePos,
    /// The body has `NUMPAGES` or `SECTIONPAGES` fields (their value needs a second pass).
    pub total_fields: bool,
    /// An empty paragraph as tall as the footnote separator line.
    pub note_sep: Para,
    /// Tracked changes of the body, in reading order.
    pub revisions: Vec<Revision>,
    /// Bookmarks of body paragraphs: (name, paragraph id), in reading order.
    pub bookmarks: Vec<(String, u32)>,
    /// Comments with their ranges in the body (WCM1).
    pub comments: Vec<super::comments::LayoutComment>,
    /// Where the revisions and comments start and end, for [`super::text_places`].
    pub revision_spots: Vec<(Spot, Spot)>,
    pub comment_spots: Vec<(Spot, Spot)>,
    /// Header, footer and text-box paragraphs the editor can address, by story id.
    pub story_paras: Vec<StoryPara>,
    /// Tables of headers and footers.
    pub story_tables: Vec<super::StoryTableMap>,
}

/// The document's `compatibilityMode` (`w:compat/w:compatSetting`): 15 for Word 2013 and
/// later, 14 for Word 2010, 12 for Word 2007; `None` when the settings do not say.
fn compat_mode(settings: &El) -> Option<u32> {
    settings
        .child("compat")?
        .els()
        .filter(|e| e.local() == "compatSetting")
        .find(|e| attr(e, "name") == Some("compatibilityMode"))
        .and_then(|e| attr(e, "val"))
        .and_then(|v| v.trim().parse().ok())
}

/// Open field (`w:fldChar` begin ... end).
#[derive(Clone, Debug)]
struct FieldState {
    instr: String,
    in_result: bool,
    kind: Option<FieldKind>,
    emitted: bool,
}

fn field_kind(instr: &str) -> Option<FieldKind> {
    match instr
        .split_whitespace()
        .next()?
        .to_ascii_uppercase()
        .as_str()
    {
        "PAGE" => Some(FieldKind::Page),
        "NUMPAGES" => Some(FieldKind::NumPages),
        "SECTIONPAGES" => Some(FieldKind::SectionPages),
        _ => None,
    }
}

/// Reads one story (the body, a header or footer, a note).
pub(crate) struct Reader<'a> {
    pub(super) styles: &'a mut StyleSheet,
    numbering: Numbering,
    pub(super) rels: Vec<Rel>,
    /// Next body paragraph id; `None` while reading a header, footer, note or text box.
    pub(super) next_id: Option<u32>,
    pub(super) texts: Vec<String>,
    breaks: Vec<(u32, u32)>,
    section_ends: Vec<u32>,
    pub(super) tables: Vec<super::TableMap>,
    /// Tables being read, outermost first.
    pub(super) table_nest: usize,
    fields: Vec<FieldState>,
    /// Pictures used, with the largest size each is shown at (points).
    pub(super) images: BTreeMap<String, (f32, f32)>,
    sections: Vec<Section>,
    /// Table style and conditional `w:tblStylePr` of the cell being read.
    pub(super) table_ctx: Vec<(Option<String>, Vec<El>)>,
    /// Note references in reading order (body only).
    notes: Vec<Note>,
    /// The note being read (its `w:footnoteRef` shows its number).
    cur_note: Option<usize>,
    /// A `NUMPAGES` or `SECTIONPAGES` field was read in the body.
    total_fields: bool,
    /// The markup view: deletions laid out and marked, insertions marked.
    pub(super) markup: bool,
    /// Tracked changes around the content being read.
    pub(super) open: Vec<Open>,
    pub(super) authors: Authors,
    /// Body revisions met so far.
    pub(super) revisions: Vec<Revision>,
    /// Where each of them starts and ends.
    pub(super) revision_spots: Vec<(Spot, Spot)>,
    /// Changed character ranges of the paragraph being read.
    pub(super) bars: Vec<(u32, u32)>,
    /// Body bookmarks: (name, paragraph id).
    bookmarks: Vec<(String, u32)>,
    /// Comment range markers of the body.
    pub(super) comment_marks: super::comments::Marks,
    /// Addressable header, footer and text-box paragraphs read so far.
    pub(super) story_paras: Vec<StoryPara>,
    /// Tables of header and footer parts read so far.
    pub(super) story_tables: Vec<super::StoryTableMap>,
    /// `story_paras[i]` is story paragraph `story_base + i` of the document.
    pub(super) story_base: u32,
    /// The header, footer or text box being read, when the editor can address it.
    pub(super) story: Option<StoryCtx>,
    /// A text box about to be read: (host body paragraph, ordinal there).
    pub(super) pending_box: Option<(u32, u32)>,
    /// Addresses of the text boxes' `w:txbxContent` of the body paragraph being read, in the
    /// order `docx::target::textbox_routes` counts them.
    pub(super) boxes: Vec<usize>,
    /// The paragraph [`read_at`] asks about, until it is met.
    watch: Option<u32>,
    /// What was known in front of it.
    met: Option<Before>,
}

/// What the text in front of a paragraph says about it: with this the paragraph is read
/// alone as in its document.
#[derive(Clone, Debug)]
pub(crate) struct Before {
    /// The lists as they are counted so far.
    numbering: Numbering,
    /// The table style and its conditional parts for the cell the paragraph is in.
    table: Option<(Option<String>, Vec<El>)>,
    /// The authors of tracked changes met so far: their order gives the colours.
    authors: Authors,
    /// The note the paragraph is in.
    pub note: Option<usize>,
    /// The fields that are open: what follows may be their instruction or their result.
    fields: Vec<FieldState>,
    /// The relationships of its part.
    rels: Vec<Rel>,
}

/// What [`read_at`] finds for a paragraph, beside the document.
#[derive(Debug)]
pub(crate) struct Place {
    pub before: Before,
    pub styles: StyleSheet,
}

impl Before {
    /// Reads `body`, which holds paragraphs and nothing else: those of the body from number `first`
    /// on, or with `None` some of a header, a footer, a text box or a note. `labels` are the numbers
    /// of the notes referenced there, in order, or the one of the note they are in. `None` when it
    /// does not read as paragraphs alone.
    pub(crate) fn read(
        &self,
        body: &El,
        first: Option<u32>,
        styles: &mut StyleSheet,
        labels: &[String],
        markup: bool,
    ) -> Option<Vec<Para>> {
        let numbering = self.numbering.clone();
        let mut r = Reader::new(styles, numbering, self.rels.clone(), first, markup);
        r.table_ctx.extend(self.table.clone());
        r.authors = self.authors.clone();
        r.fields.clone_from(&self.fields);
        r.cur_note = self.note.map(|_| 0);
        let mut blocks = Vec::new();
        r.blocks(body, &mut blocks, 0);
        if r.notes.len() > labels.len() {
            return None;
        }
        fill_labels(&mut blocks, labels, 0);
        let paras = blocks.into_iter().map(|b| match b {
            Block::Para(p) => Some(*p),
            Block::Table(_) => None,
        });
        paras.collect()
    }
}

/// A header, footer or text box being read: what its paragraphs are addressed by.
#[derive(Clone, Debug)]
pub(super) struct StoryCtx {
    pub kind: StoryKind,
    pub part: Option<String>,
    /// A footnote or endnote: its `w:id`.
    pub note: Option<String>,
    pub host: u32,
    pub ordinal: u32,
    /// Index of the next paragraph inside the story.
    pub next: u32,
    /// Top-level tables of the part read so far (header and footer parts).
    pub tables: u32,
}

impl<'a> Reader<'a> {
    fn new(
        styles: &'a mut StyleSheet,
        numbering: Numbering,
        rels: Vec<Rel>,
        next_id: Option<u32>,
        markup: bool,
    ) -> Reader<'a> {
        Reader {
            styles,
            numbering,
            rels,
            next_id,
            texts: Vec::new(),
            breaks: Vec::new(),
            section_ends: Vec::new(),
            tables: Vec::new(),
            table_nest: 0,
            fields: Vec::new(),
            images: BTreeMap::new(),
            sections: Vec::new(),
            table_ctx: Vec::new(),
            notes: Vec::new(),
            cur_note: None,
            total_fields: false,
            markup,
            open: Vec::new(),
            authors: Authors::default(),
            revisions: Vec::new(),
            revision_spots: Vec::new(),
            bars: Vec::new(),
            bookmarks: Vec::new(),
            comment_marks: Default::default(),
            story_paras: Vec::new(),
            story_tables: Vec::new(),
            story_base: 0,
            story: None,
            pending_box: None,
            boxes: Vec::new(),
            watch: None,
            met: None,
        }
    }
}

/// `w:footnote` / `w:endnote` elements of a notes part by `w:id`.
fn note_elements(root: &El) -> BTreeMap<String, El> {
    root.els()
        .filter(|e| matches!(e.local(), "footnote" | "endnote"))
        .filter(|e| !matches!(attr(e, "type"), Some(t) if t != "normal"))
        .filter_map(|e| Some((attr(e, "id")?.to_string(), e.clone())))
        .collect()
}

/// Reads the package.
pub(crate) fn read(
    parts: &mut Parts,
    main: &str,
    markup: bool,
    fonts: &crate::text::FontLibrary,
) -> EResult<DocModel> {
    // The main part's tree is lent to the reader and put back, not copied (a long document's
    // tree is several times its XML).
    let mut root = std::mem::take(&mut parts.doc(main)?.root);
    let out = read_main(parts, main, &mut root, true, markup, fonts, None);
    if let Ok(doc) = parts.doc(main) {
        doc.root = root;
    }
    Ok(out?.0)
}

/// [`read`] for a caller that needs the main part's tree no more: each block of the body is
/// dropped once it is read, so the tree and the model are never both whole in memory.
pub(crate) fn read_once(
    parts: &mut Parts,
    main: &str,
    markup: bool,
    fonts: &crate::text::FontLibrary,
) -> EResult<DocModel> {
    let mut root = std::mem::take(&mut parts.doc(main)?.root);
    Ok(read_main(parts, main, &mut root, false, markup, fonts, None)?.0)
}

/// Reads the package without its pictures, and what stands in front of paragraph `paragraph`, a
/// number as in [`ParagraphFragment`](super::ParagraphFragment); `None` when there is no such
/// paragraph.
pub(crate) fn read_at(
    parts: &mut Parts,
    main: &str,
    markup: bool,
    fonts: &crate::text::FontLibrary,
    paragraph: u32,
) -> EResult<(DocModel, Option<Place>)> {
    let mut root = std::mem::take(&mut parts.doc(main)?.root);
    let out = read_main(parts, main, &mut root, true, markup, fonts, Some(paragraph));
    if let Ok(doc) = parts.doc(main) {
        doc.root = root;
    }
    out
}

fn read_main(
    parts: &mut Parts,
    main: &str,
    doc: &mut El,
    keep: bool,
    markup: bool,
    fonts: &crate::text::FontLibrary,
    watch: Option<u32>,
) -> EResult<(DocModel, Option<Place>)> {
    let rels = parts.rels_of(main)?;
    let target = |kind: &str| {
        rels.iter()
            .find(|r| r.kind == kind && !r.external)
            .map(|r| r.target.clone())
    };
    let root_of = |parts: &mut Parts, p: Option<String>| -> EResult<Option<El>> {
        match p.filter(|p| parts.has_part(p)) {
            Some(p) => Ok(Some(parts.doc(&p)?.root.clone())),
            None => Ok(None),
        }
    };
    let theme = match target("theme").filter(|p| parts.has_part(p)) {
        Some(p) => crate::xlsx::style_table::Theme::parse(&parts.read_raw(&p)?)
            .unwrap_or_else(|_| crate::xlsx::style_table::Theme::office()),
        None => crate::xlsx::style_table::Theme::office(),
    };
    let styles_el = root_of(parts, target("styles"))?;
    let numbering_el = root_of(parts, target("numbering"))?;
    let settings = root_of(parts, target("settings"))?;
    let font_table = root_of(parts, target("fontTable"))?;
    let subs = super::doc_fonts::substitutes(font_table.as_ref(), fonts);
    let mut styles = StyleSheet::new(styles_el.as_ref(), DocTheme::new(theme, subs));
    styles.word2013 = settings
        .as_ref()
        .and_then(compat_mode)
        .is_some_and(|m| m >= 15);
    let split_break_mark = settings
        .as_ref()
        .and_then(|s| s.child("compat"))
        .is_some_and(|c| c.child("splitPgBreakAndParaMark").is_some());
    let numbering = Numbering::new(numbering_el.as_ref());
    let even_odd = settings
        .as_ref()
        .is_some_and(|s| flag(s, "evenAndOddHeaders"));
    let default_tab = settings
        .as_ref()
        .and_then(|s| s.child("defaultTabStop"))
        .and_then(|e| attr(e, "val"))
        .and_then(num)
        .map(|v| v / 20.0)
        .filter(|v| *v >= 1.0)
        .unwrap_or(36.0);
    // The footnote separator is an empty single-spaced line of the default paragraph style.
    let note_sep = {
        let (mut fmt, mark) = styles.para(None, None);
        fmt.before = 0.0;
        fmt.after = 0.0;
        fmt.line = super::props::LineRule::Auto(1.0);
        Para {
            id: None,
            sid: None,
            fmt,
            mark,
            style: None,
            label: None,
            inlines: Vec::new(),
            heading: None,
            section_end: None,
            bars: Vec::new(),
            bar_all: false,
            text_map: Default::default(),
        }
    };
    let mut foot_pr = NotePr::new(false);
    let mut end_pr = NotePr::new(true);
    if let Some(s) = &settings {
        if let Some(e) = s.child("footnotePr") {
            foot_pr.apply(&NotePatch::of(e));
        }
        if let Some(e) = s.child("endnotePr") {
            end_pr.apply(&NotePatch::of(e));
        }
    }

    let body_el = doc
        .child_mut("body")
        .ok_or_else(|| format!("{main} has no w:body"))?;
    let final_sect = body_el.els().filter(|e| e.local() == "sectPr").last();
    let last = final_sect
        .map(|s| Section::of(s, &rels))
        .unwrap_or_default();
    let mut r = Reader::new(
        &mut styles,
        numbering.fresh(),
        rels.clone(),
        Some(0),
        markup,
    );
    r.watch = watch;
    let mut body = Vec::new();
    if keep {
        r.blocks(body_el, &mut body, 0);
    } else {
        for node in std::mem::take(&mut body_el.children) {
            if crate::preview::guard::expired() {
                break;
            }
            if let Node::El(e) = &node {
                r.block(e, &mut body, 0);
            }
        }
        super::frames::anchor(&mut body, 0);
    }
    let mut met = r.met.take();
    trim_auto_spacing(&mut body, false);
    r.sections.push(last);
    let sections = std::mem::take(&mut r.sections);
    super::frames::unfloat_tall(&mut body, &sections, fonts, default_tab);
    let mut texts = std::mem::take(&mut r.texts);
    let mut breaks = std::mem::take(&mut r.breaks);
    let section_ends = std::mem::take(&mut r.section_ends);
    let tables = std::mem::take(&mut r.tables);
    let mut notes = std::mem::take(&mut r.notes);
    let total_fields = r.total_fields;
    let mut images = std::mem::take(&mut r.images);
    let revisions = std::mem::take(&mut r.revisions);
    let revision_spots = std::mem::take(&mut r.revision_spots);
    let bookmarks = std::mem::take(&mut r.bookmarks);
    let comment_marks = std::mem::take(&mut r.comment_marks);
    let mut authors = std::mem::take(&mut r.authors);
    let mut story_paras = std::mem::take(&mut r.story_paras);
    let mut story_tables = Vec::new();

    // Note contents, in reference order.
    for (kind, rel) in [(NoteKind::Foot, "footnotes"), (NoteKind::End, "endnotes")] {
        if !notes.iter().any(|n| n.kind == kind) {
            continue;
        }
        let Some(part) = target(rel).filter(|p| parts.has_part(p)) else {
            continue;
        };
        let els = note_elements(&parts.doc(&part)?.root);
        let note_rels = parts.rels_of(&part)?;
        let mut nr = Reader::new(&mut styles, numbering.fresh(), note_rels, None, markup);
        nr.authors = std::mem::take(&mut authors);
        nr.story_base = story_paras.len() as u32;
        nr.watch = watch;
        for (i, n) in notes.iter_mut().enumerate().filter(|(_, n)| n.kind == kind) {
            if let Some(e) = els.get(&n.xml_id) {
                nr.cur_note = Some(i);
                nr.story = Some(note_story(kind, &part, &n.xml_id));
                nr.blocks(e, &mut n.blocks, 1);
            }
        }
        story_paras.append(&mut nr.story_paras);
        met = met.or(nr.met.take());
        for (p, (w, h)) in std::mem::take(&mut nr.images) {
            let e = images.entry(p).or_insert((0.0, 0.0));
            *e = (e.0.max(w), e.1.max(h));
        }
        authors = std::mem::take(&mut nr.authors);
    }
    assign_labels(&mut notes, &sections, &foot_pr, &end_pr);
    let labels: Vec<String> = notes.iter().map(|n| n.label.clone()).collect();
    fill_labels(&mut body, &labels, 0);
    label_texts(&body, &mut texts, &mut breaks, 0);
    breaks.sort_by_key(|b| b.0);
    for n in &mut notes {
        fill_labels(&mut n.blocks, &labels, 0);
        label_story_texts(&n.blocks, &mut story_paras);
    }

    let mut stories = BTreeMap::new();
    let parts_used: BTreeSet<String> = sections
        .iter()
        .flat_map(|s| s.headers.iter().chain(s.footers.iter()))
        .flatten()
        .cloned()
        .collect();
    for part in parts_used {
        if !parts.has_part(&part) {
            continue;
        }
        let root = parts.doc(&part)?.root.clone();
        let story_rels = parts.rels_of(&part)?;
        let mut sr = Reader::new(&mut styles, numbering.fresh(), story_rels, None, markup);
        sr.authors = std::mem::take(&mut authors);
        sr.story_base = story_paras.len() as u32;
        sr.watch = watch;
        sr.story = Some(StoryCtx {
            kind: if root.local() == "ftr" {
                StoryKind::Footer
            } else {
                StoryKind::Header
            },
            part: Some(part.clone()),
            note: None,
            host: 0,
            ordinal: 0,
            next: 0,
            tables: 0,
        });
        let mut blocks = Vec::new();
        sr.blocks(&root, &mut blocks, 0);
        super::frames::anchor_trailing(&mut blocks);
        story_paras.append(&mut sr.story_paras);
        met = met.or(sr.met.take());
        story_tables.append(&mut sr.story_tables);
        authors = std::mem::take(&mut sr.authors);
        for (p, (w, h)) in std::mem::take(&mut sr.images) {
            let e = images.entry(p).or_insert((0.0, 0.0));
            *e = (e.0.max(w), e.1.max(h));
        }
        stories.insert(part, blocks);
    }
    let infos = crate::docx::comments::read_comments(parts, main).unwrap_or_default();
    let (comments, comment_spots) = super::comments::place(infos, &comment_marks);

    if watch.is_some() {
        images.clear();
    }
    let model = DocModel {
        body,
        sections,
        stories,
        images: super::images::load(parts, &images),
        even_odd,
        split_break_mark,
        default_tab,
        texts,
        breaks,
        section_ends,
        tables,
        notes,
        endnote_pos: end_pr.endnote_pos,
        total_fields,
        note_sep,
        revisions,
        bookmarks,
        comments,
        revision_spots,
        comment_spots,
        story_paras,
        story_tables,
    };
    let place = met.map(|before| Place { before, styles });
    Ok((model, place))
}

impl Reader<'_> {
    /// Reads the block-level children of `parent` (a body, cell, header, or content control).
    pub(super) fn blocks(&mut self, parent: &El, out: &mut Vec<Block>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let from = out.len();
        for e in parent.els() {
            // A preview's deadline (`crate::preview`) stops reading; the preview discards
            // the result.
            if crate::preview::guard::expired() {
                break;
            }
            self.block(e, out, depth);
        }
        super::frames::anchor(out, from);
    }

    /// Reads the block `e`.
    fn block(&mut self, e: &El, out: &mut Vec<Block>, depth: usize) {
        match e.local() {
            "p" => {
                let p = self.para(e);
                // Final view: a paragraph deleted whole (content and mark) takes no room.
                let gone = !self.markup
                    && revisions::mark_revision(e)
                        .is_some_and(|(_, k)| k == RevisionKind::ParagraphDelete)
                    && p.inlines.is_empty()
                    && p.section_end.is_none();
                if !gone {
                    out.push(Block::Para(Box::new(p)));
                }
            }
            "tbl" => {
                if let Some(t) = self.table(e, depth + 1) {
                    out.push(Block::Table(Box::new(t)));
                }
            }
            "sdt" => {
                if let Some(c) = e.child("sdtContent") {
                    self.blocks(c, out, depth + 1);
                }
            }
            "customXml" | "ins" | "moveTo" => self.blocks(e, out, depth + 1),
            "commentRangeStart" | "commentRangeEnd" => self.comment_mark_between(e),
            _ => {}
        }
    }

    /// Reads a text box's content: its paragraphs are not body paragraphs.
    pub(super) fn story_blocks(&mut self, parent: &El, depth: usize) -> Vec<Block> {
        let id = self.next_id.take();
        let fields = std::mem::take(&mut self.fields);
        let ctx = std::mem::take(&mut self.table_ctx);
        let outer_story = self.story.take();
        let outer_boxes = std::mem::take(&mut self.boxes);
        // A text box of a body paragraph is addressable; any other nested story is not.
        self.story = self.pending_box.take().map(|(host, ordinal)| StoryCtx {
            kind: StoryKind::TextBox,
            part: None,
            note: None,
            host,
            ordinal,
            next: 0,
            tables: 0,
        });
        let mut out = Vec::new();
        self.blocks(parent, &mut out, depth.max(1) + 1);
        self.story = outer_story;
        self.boxes = outer_boxes;
        self.next_id = id;
        self.fields = fields;
        self.table_ctx = ctx;
        out
    }

    fn para(&mut self, p: &El) -> Para {
        let in_story = self.story.is_some().then(|| {
            // As `story_paras` will count it.
            super::STORY_BASE + self.story_base + self.story_paras.len() as u32
        });
        let number = self.next_id.or(in_story);
        if number.is_some() && number == self.watch {
            self.watch = None;
            self.met = Some(Before {
                numbering: self.numbering.clone(),
                table: self.table_ctx.last().cloned(),
                authors: self.authors.clone(),
                note: self.cur_note,
                fields: self.fields.clone(),
                rels: self.rels.clone(),
            });
        }
        // A text box inside this paragraph reads paragraphs of its own.
        let outer_bars = std::mem::take(&mut self.bars);
        let boxes = if self.next_id.is_some() {
            crate::docx::target::textbox_routes(p)
                .iter()
                .filter_map(|r| r.iter().try_fold(p, |e, &i| e.els().nth(i)))
                .map(|e| e as *const El as usize)
                .collect()
        } else {
            Vec::new()
        };
        let outer_boxes = std::mem::replace(&mut self.boxes, boxes);
        let ppr = p.child("pPr");
        let style = ppr.and_then(|x| child_val(x, "pStyle")).map(String::from);
        let (table_style, extra) = self.table_ctx.last().cloned().unwrap_or_default();
        let (mut fmt, mut base_run) = self.styles.para(style.as_deref(), table_style.as_deref());
        for e in &extra {
            if let Some(x) = e.child("pPr") {
                fmt.apply(x, &self.styles.theme);
            }
            if let Some(x) = e.child("rPr") {
                base_run.apply(x, &self.styles.theme);
            }
        }
        let style_fmt = fmt.clone();
        if let Some(x) = ppr {
            fmt.apply(x, &self.styles.theme);
        }
        let mut label = None;
        // An empty paragraph that only carries a section break shows no list number and does
        // not count in its list (as Word lays out).
        let bare_section_mark = ppr.is_some_and(|x| x.child("sectPr").is_some())
            && p.els().all(|e| {
                matches!(
                    e.local(),
                    "pPr" | "bookmarkStart" | "bookmarkEnd" | "proofErr" | "permStart" | "permEnd"
                )
            });
        if let Some((num_id, ilvl)) = fmt.num.clone().filter(|_| !bare_section_mark) {
            if let Some(l) = self.numbering.next(&num_id, ilvl) {
                // Order: style, list level, direct formatting.
                let mut f = style_fmt;
                if let Some(x) = &l.ppr {
                    f.apply(x, &self.styles.theme);
                }
                if let Some(x) = ppr {
                    f.apply(x, &self.styles.theme);
                }
                fmt = f;
                let mut lf = base_run.clone();
                if let Some(x) = ppr.and_then(|x| x.child("rPr")) {
                    lf.apply(x, &self.styles.theme);
                }
                let symbol_font = |f: &str| {
                    let f = f.to_ascii_lowercase();
                    f.contains("symbol") || f.contains("wingdings") || f.contains("webdings")
                };
                let keep_font = lf.font.clone();
                if let Some(x) = &l.rpr {
                    lf.apply(x, &self.styles.theme);
                }
                let mut text = l.text.clone();
                if l.bullet {
                    text = text.chars().map(bullet_char).collect();
                }
                if symbol_font(&lf.font) {
                    lf.font = keep_font;
                }
                lf.underline = false;
                if !text.is_empty() || l.suffix != Suffix::Nothing {
                    label = Some((text, lf, l.suffix));
                }
            }
        }
        let mut mark = base_run.clone();
        if let Some(x) = ppr.and_then(|x| x.child("rPr")) {
            mark.apply(x, &self.styles.theme);
        }
        let heading = fmt
            .outline
            .map(|l| l + 1)
            .or_else(|| self.styles.heading_by_name(style.as_deref()));
        // Inline content first: note references belong to the section this paragraph ends.
        let mut inlines = Vec::new();
        self.inlines(p, &base_run, &mut inlines, 0);
        let bar_all = self.paragraph_revisions(p, &inlines, &mut label);
        let section_end = ppr.and_then(|x| x.child("sectPr")).map(|s| {
            self.sections.push(Section::of(s, &self.rels));
            self.sections.len() - 1
        });
        let id = self.next_id;
        if let Some(n) = &mut self.next_id {
            let mut text = String::new();
            for i in &inlines {
                match i {
                    Inline::Text(t, _) | Inline::Field(_, _, t) => text.push_str(t),
                    Inline::Image { .. } => text.push(OBJECT_CH),
                    Inline::PageBreak | Inline::ColumnBreak => {
                        self.breaks.push((*n, text.chars().count() as u32))
                    }
                    _ => {}
                }
            }
            self.texts.push(text);
            if section_end.is_some() {
                self.section_ends.push(*n);
            }
            *n += 1;
        }
        let sid = match self.story.as_mut() {
            Some(c) => {
                let index = c.next;
                c.next += 1;
                let text = inlines
                    .iter()
                    .filter_map(|i| match i {
                        Inline::Text(t, _) | Inline::Field(_, _, t) => Some(t.as_str()),
                        Inline::Image { .. } => Some("\u{FFFC}"),
                        _ => None,
                    })
                    .collect();
                let para = StoryPara {
                    kind: c.kind,
                    part: c.part.clone(),
                    note: c.note.clone(),
                    host: c.host,
                    ordinal: c.ordinal,
                    index,
                    text,
                };
                self.story_paras.push(para);
                Some(self.story_base + self.story_paras.len() as u32 - 1)
            }
            None => None,
        };
        self.boxes = outer_boxes;
        Para {
            id,
            sid,
            fmt,
            mark,
            style,
            label,
            inlines,
            heading,
            section_end,
            bars: std::mem::replace(&mut self.bars, outer_bars),
            bar_all,
            text_map: Default::default(),
        }
    }

    /// Whether text read now is visible (not inside a field instruction or a replaced
    /// field result).
    fn visible(&self) -> bool {
        self.fields.iter().all(|f| f.in_result && !f.emitted)
    }

    pub(super) fn inlines(
        &mut self,
        parent: &El,
        base: &RunFmt,
        out: &mut Vec<Inline>,
        depth: usize,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        for e in parent.els() {
            match e.local() {
                "r" => self.run(e, base, out, depth),
                "hyperlink" => match super::links::hyperlink_target(e, &self.rels) {
                    Some(link) => {
                        let mut linked = base.clone();
                        linked.link = Some(link);
                        self.inlines(e, &linked, out, depth + 1)
                    }
                    None => self.inlines(e, base, out, depth + 1),
                },
                "bookmarkStart" => {
                    if let (Some(id), Some(name)) = (self.next_id, super::links::bookmark_name(e)) {
                        self.bookmarks.push((name, id));
                    }
                }
                "commentRangeStart" | "commentRangeEnd" => {
                    self.comment_mark(e, Spot::after(out));
                }
                "smartTag" | "customXml" | "bdo" | "dir" => self.inlines(e, base, out, depth + 1),
                "ins" | "moveTo" | "del" | "moveFrom" => self.revision_inline(e, base, out, depth),
                "sdt" => {
                    if let Some(c) = e.child("sdtContent") {
                        self.inlines(c, base, out, depth + 1);
                    }
                }
                "fldSimple" => {
                    let kind = attr(e, "instr").and_then(field_kind);
                    match kind {
                        Some(k) if self.visible() => {
                            let fmt = e
                                .els()
                                .find(|r| r.local() == "r")
                                .map(|r| self.run_fmt(r, base))
                                .unwrap_or_else(|| base.clone());
                            self.note_field(k);
                            out.push(Inline::Field(k, fmt, e.text()));
                        }
                        _ => self.inlines(e, base, out, depth + 1),
                    }
                }
                _ => {}
            }
        }
    }

    fn note_field(&mut self, k: FieldKind) {
        if k != FieldKind::Page && self.next_id.is_some() {
            self.total_fields = true;
        }
    }

    fn run_fmt(&self, r: &El, base: &RunFmt) -> RunFmt {
        let mut f = base.clone();
        if let Some(rpr) = r.child("rPr") {
            if let Some(cs) = child_val(rpr, "rStyle") {
                self.styles.apply_char_style(cs, &mut f);
            }
            f.apply(rpr, &self.styles.theme);
        }
        f
    }

    fn push_text(&self, out: &mut Vec<Inline>, s: &str, fmt: &RunFmt) {
        if fmt.hidden || s.is_empty() {
            return;
        }
        if let Some(Inline::Text(t, f)) = out.last_mut() {
            if f == fmt {
                t.push_str(s);
                return;
            }
        }
        out.push(Inline::Text(s.to_string(), fmt.clone()));
    }

    /// A footnote or endnote reference in the body.
    fn note_ref(&mut self, c: &El, kind: NoteKind, fmt: &RunFmt, out: &mut Vec<Inline>) {
        // Only body references create notes; a reference inside a note or header is shown
        // as its mark only.
        let Some(xml_id) = attr(c, "id") else { return };
        if self.next_id.is_none() || self.notes.len() >= MAX_NOTES || fmt.hidden {
            return;
        }
        let custom = matches!(attr(c, "customMarkFollows"), Some("1" | "true" | "on"));
        self.notes.push(Note {
            kind,
            xml_id: xml_id.to_string(),
            section: self.sections.len(),
            custom,
            label: String::new(),
            blocks: Vec::new(),
        });
        out.push(Inline::NoteRef {
            note: self.notes.len() - 1,
            label: String::new(),
            fmt: fmt.clone(),
        });
    }

    fn run(&mut self, r: &El, base: &RunFmt, out: &mut Vec<Inline>, depth: usize) {
        let mut fmt = self.run_fmt(r, base);
        if fmt.link.is_none() {
            // The result of a `HYPERLINK` field.
            fmt.link = self
                .fields
                .iter()
                .rev()
                .filter(|f| f.in_result)
                .find_map(|f| super::links::field_target(&f.instr));
        }
        let change = r.child("rPr").and_then(|x| x.child("rPrChange"));
        if self.markup {
            revisions::decorate(&mut fmt, &self.open);
        }
        let marked = self.markup && (change.is_some() || !self.open.is_empty());
        if !marked && change.is_none() {
            return self.run_content(r, &fmt, out, depth);
        }
        let start = Spot::after(out);
        self.run_content(r, &fmt, out, depth);
        let end = Spot::after(out);
        if marked && end.chars > start.chars {
            self.bars.push((start.chars, end.chars));
        }
        if let Some(e) = change {
            self.record(e, RevisionKind::Format, (start, end), revisions::text_of(r));
        }
    }

    fn run_content(&mut self, r: &El, fmt: &RunFmt, out: &mut Vec<Inline>, depth: usize) {
        let fmt = fmt.clone();
        for c in r.els() {
            match c.local() {
                "fldChar" => match attr(c, "fldCharType") {
                    Some("begin") => self.fields.push(FieldState {
                        instr: String::new(),
                        in_result: false,
                        kind: None,
                        emitted: false,
                    }),
                    Some("separate") => {
                        let visible_outside = self.fields.len() < 2 || {
                            let n = self.fields.len();
                            self.fields[..n - 1]
                                .iter()
                                .all(|f| f.in_result && !f.emitted)
                        };
                        let mut emitted = None;
                        if let Some(f) = self.fields.last_mut() {
                            f.in_result = true;
                            f.kind = field_kind(&f.instr);
                            if let (Some(k), true) = (f.kind, visible_outside) {
                                f.emitted = true;
                                emitted = Some(k);
                            }
                        }
                        if let Some(k) = emitted {
                            self.note_field(k);
                            out.push(Inline::Field(k, fmt.clone(), String::new()));
                        }
                    }
                    Some("end") => {
                        let visible_outside = self.fields.len() < 2 || {
                            let n = self.fields.len();
                            self.fields[..n - 1]
                                .iter()
                                .all(|f| f.in_result && !f.emitted)
                        };
                        if let Some(f) = self.fields.pop() {
                            if !f.in_result && visible_outside {
                                if let Some(k) = field_kind(&f.instr) {
                                    self.note_field(k);
                                    out.push(Inline::Field(k, fmt.clone(), String::new()));
                                }
                            }
                        }
                    }
                    _ => {}
                },
                "instrText" | "delInstrText" if c.local() == "instrText" || self.markup => {
                    if let Some(f) = self.fields.last_mut().filter(|f| !f.in_result) {
                        if f.instr.len() < 4096 {
                            f.instr.push_str(&c.text());
                        }
                    }
                }
                _ if !self.visible() => {
                    // Text of a page field's cached result: remember it for the body.
                    if c.local() == "t" && self.fields.last().is_some_and(|f| f.emitted) {
                        if let Some(Inline::Field(_, _, cached)) = out.last_mut() {
                            cached.push_str(&c.text());
                        }
                    }
                }
                // A line feed inside `w:t` is not a line break in Word: it shows as a space.
                "t" => self.push_text(out, &c.text().replace(['\r', '\n'], " "), &fmt),
                "delText" if self.markup => {
                    self.push_text(out, &c.text().replace(['\r', '\n'], " "), &fmt)
                }
                "tab" | "ptab" => self.push_text(out, "\t", &fmt),
                "br" => match attr(c, "type") {
                    Some("page") => out.push(Inline::PageBreak),
                    Some("column") => out.push(Inline::ColumnBreak),
                    _ => self.push_text(out, "\n", &fmt),
                },
                "cr" => self.push_text(out, "\n", &fmt),
                "noBreakHyphen" => self.push_text(out, "\u{2011}", &fmt),
                "sym" => {
                    if let Some(ch) = attr(c, "char")
                        .and_then(|h| u32::from_str_radix(h, 16).ok())
                        .and_then(char::from_u32)
                    {
                        self.push_text(out, &bullet_char(ch).to_string(), &fmt);
                    }
                }
                "footnoteReference" => self.note_ref(c, NoteKind::Foot, &fmt, out),
                "endnoteReference" => self.note_ref(c, NoteKind::End, &fmt, out),
                "footnoteRef" | "endnoteRef" => {
                    if let Some(note) = self.cur_note.filter(|_| !fmt.hidden) {
                        out.push(Inline::NoteRef {
                            note,
                            label: String::new(),
                            fmt: fmt.clone(),
                        });
                    }
                }
                "drawing" => {
                    if let Some(obj) = self.drawing(c, depth) {
                        out.push(obj);
                    }
                }
                "AlternateContent" => {
                    if let Some(obj) = self.alternate(c, depth) {
                        out.push(obj);
                    }
                }
                "pict" | "object" => {
                    if let Some(obj) = self.pict(c, depth) {
                        out.push(obj);
                    }
                }
                _ => {}
            }
        }
    }
}
