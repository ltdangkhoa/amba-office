//! The owner's text edit inside one slide paragraph: the slide view sends the
//! whole new text of one paragraph; only the parts that differ from the paragraph's current
//! text (on grapheme boundaries, see `text_changes`) are replaced in the runs, so untouched
//! text keeps its runs and their formatting exactly, also between two changes.
//!
//! # Addressing
//! A paragraph is `(slide, shape_id, para)`: `slide` is the 1-based slide number, `shape_id`
//! the shape's `p:cNvPr/@id` (shapes inside groups are found too) and `para` the 0-based index
//! among the `a:p` paragraphs of the shape's text body. A shape without a text body yet (an
//! empty placeholder, or a body with no `a:p`) is edited at `para` 0 and gets the body. A layout
//! placeholder the slide has no shape for is created by [`super::new_text`]. A table cell's
//! paragraph is a [`Target`] with `cell` (F-p-fix): `shape_id` is then the graphic frame's id.
//!
//! # Text model
//! The paragraph's text is its runs' text in order, with a line break (`a:br`) read as
//! U+000B ([`LINE_BREAK`], PowerPoint's own soft break character) and a field (`a:fld`) read as
//! the text the slide shows (an atom kept whole, see [`super::para_atoms`]). New text may carry:
//! * U+000B: a line break inside the paragraph,
//! * `\n` (also `\r\n`, `\r`): a paragraph break. The paragraph splits there; every resulting
//!   paragraph gets a copy of the original `a:pPr` and `a:endParaRPr`. [`ParaEdited::paragraphs`]
//!   tells how many paragraphs the edit produced, so later paragraph indexes can be shifted,
//! * tabs and any other text; other control characters are refused.
//!
//! Each change takes its own format: inserted text takes the run properties of the character before the caret (the first
//! character's run at the paragraph start); replaced text takes those of the first replaced
//! character's run; into an empty paragraph it takes `a:endParaRPr`. A deletion across runs
//! trims the runs it touches and drops those it empties.
//!
//! # Refusals ([`ParaRefusal`], nothing is changed)
//! No such slide, shape, cell or paragraph; a graphic frame addressed without a cell (table,
//! chart, SmartArt); a shape without text (picture, connector, group); an edit that would cut
//! a field ([`ParaRefusal::Field`]); math, or any other content the editor does not model; bad
//! text (control characters, longer than [`MAX_PARA_CHARS`]); and text equal to the old.
//!
//! [`paragraph_text`] reads a paragraph back under the same rules, so the viewer can compare
//! it with what the owner saw before editing.
//! [`edit_paragraph_text`] returns the package and the [`DeckScope`] the verification gate
//! ([`crate::gate_pptx::verify_pptx_edit`]) needs.

use crate::verifier::xml::{El, Node};

use super::ops::DeckScope;
use super::shapes::{at, at_mut, find, sp_tree, sp_tree_mut, ShapeSel};
use super::timing::record_split;
use super::Deck;

/// Longest paragraph text an edit may write (characters).
pub const MAX_PARA_CHARS: usize = 50_000;

/// The line break character inside a paragraph (`a:br`).
pub const LINE_BREAK: char = '\u{b}';

/// Why a paragraph edit was refused; nothing was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParaRefusal {
    /// No such slide, shape or paragraph.
    NotFound,
    /// The shape is a table or other graphic frame (chart, SmartArt).
    Frame,
    /// The shape has no text (picture, connector, group, ...).
    NoText,
    /// The paragraph holds a field (`a:fld`).
    Field,
    /// The paragraph holds math.
    Math,
    /// Other content the editor does not model.
    Unsupported,
    /// The new text has a control character or is too long.
    BadText,
    /// The new text is the old text.
    NoChange,
    /// A format value the editor does not write (size, colour, font, alignment, level).
    BadFormat,
}

impl ParaRefusal {
    const ALL: [Self; 9] = [
        Self::NotFound,
        Self::Frame,
        Self::NoText,
        Self::Field,
        Self::Math,
        Self::Unsupported,
        Self::BadText,
        Self::NoChange,
        Self::BadFormat,
    ];

    /// The refusal with this [`code`](Self::code); `None` for any other text.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.code() == code)
    }

    /// Stable code for the client.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "notFound",
            Self::Frame => "frame",
            Self::NoText => "noText",
            Self::Field => "field",
            Self::Math => "math",
            Self::Unsupported => "unsupported",
            Self::BadText => "text",
            Self::NoChange => "noChange",
            Self::BadFormat => "format",
        }
    }

    /// One technical English line.
    pub fn message(self) -> &'static str {
        match self {
            Self::NotFound => "no such slide, shape or paragraph",
            Self::Frame => "the shape is a table or other graphic frame",
            Self::NoText => "the shape has no text",
            Self::Field => "the paragraph contains a field",
            Self::Math => "the paragraph contains math",
            Self::Unsupported => "the paragraph contains content the text editor does not handle",
            Self::BadText => "the text has a control character or is too long",
            Self::NoChange => "the text did not change",
            Self::BadFormat => "the format value is not one the editor writes",
        }
    }
}

/// A refused edit, or a package error.
#[derive(Debug, Clone, PartialEq)]
pub enum ParaError {
    /// The edit was refused; nothing changed.
    Refused(ParaRefusal),
    /// The package could not be read or written.
    Failed(String),
}

impl From<ParaRefusal> for ParaError {
    fn from(r: ParaRefusal) -> Self {
        Self::Refused(r)
    }
}

impl From<String> for ParaError {
    fn from(m: String) -> Self {
        Self::Failed(m)
    }
}

/// A done edit: the package ready for the gate and what the viewer needs to follow it.
#[non_exhaustive]
pub struct ParaEdited {
    /// The edited package.
    pub bytes: Vec<u8>,
    /// What the edit declares it changes (input to the verification gate).
    pub scope: DeckScope,
    /// The paragraph's text before the edit (written back, it undoes the edit).
    pub previous: String,
    /// The text as written, newlines normalised to `\n`.
    pub text: String,
    /// Paragraphs the edit produced in place of the one paragraph (1, or more after `\n`).
    pub paragraphs: usize,
}

/// One content item of a paragraph: a run, a line break (one character, U+000B) or a field
/// (`a:fld`, an atom: its shown text, kept whole).
pub(super) struct Item {
    pub(super) rpr: Option<El>,
    pub(super) text: Option<String>,
    /// The field element, for a field item.
    pub(super) field: Option<El>,
}

impl Item {
    pub(super) fn chars(&self) -> usize {
        self.text.as_ref().map_or(1, |t| t.chars().count())
    }
}

/// The paragraph's items for a text edit on slide `slide` (1-based): a field is an atom whose
/// text is what the slide shows (the slide number for `slidenum`, else its cached text).
pub(super) fn text_items(p: &El, slide: usize) -> Result<Vec<Item>, ParaRefusal> {
    items_in(p, Some(slide))
}

fn items_in(p: &El, fields: Option<usize>) -> Result<Vec<Item>, ParaRefusal> {
    let mut out = vec![];
    for c in p.els() {
        match c.local() {
            "pPr" | "endParaRPr" => {}
            "r" => {
                if c.els().any(|e| !matches!(e.local(), "rPr" | "t")) {
                    return Err(ParaRefusal::Unsupported);
                }
                out.push(Item {
                    rpr: c.child("rPr").cloned(),
                    text: Some(c.child("t").map(|t| t.text()).unwrap_or_default()),
                    field: None,
                });
            }
            "br" => out.push(Item {
                rpr: c.child("rPr").cloned(),
                text: None,
                field: None,
            }),
            "fld" => {
                let slide = fields.ok_or(ParaRefusal::Field)?;
                let text = if c.get("type") == Some("slidenum") {
                    slide.to_string()
                } else {
                    c.child("t").map(|t| t.text()).unwrap_or_default()
                };
                out.push(Item {
                    rpr: c.child("rPr").cloned(),
                    text: Some(text),
                    field: Some(c.clone()),
                });
            }
            "m" | "oMath" | "oMathPara" | "AlternateContent" => return Err(ParaRefusal::Math),
            _ => return Err(ParaRefusal::Unsupported),
        }
    }
    Ok(out)
}

pub(super) fn text_of(items: &[Item]) -> String {
    items
        .iter()
        .map(|i| i.text.clone().unwrap_or_else(|| LINE_BREAK.to_string()))
        .collect()
}

/// Where the paragraph is: the slide part, the shape's path in the shape tree.
pub(super) struct Located {
    pub(super) part: String,
    pub(super) slide_id: u32,
    pub(super) top_id: u32,
    pub(super) path: Vec<usize>,
}

/// The paragraph a text edit addresses: `slide` 1-based, `shape_id` the `p:cNvPr/@id` of the
/// shape (inside a group too) or of a table's graphic frame, `cell` the table cell `(row,
/// column)` (0-based `a:tr` and `a:tc` index; `None` for a shape's own text), `para` 0-based
/// among the body's `a:p`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Target {
    /// 1-based slide number.
    pub slide: usize,
    /// The shape's or the table frame's `p:cNvPr/@id`.
    pub shape_id: u32,
    /// The table cell `(row, column)`, 0-based; `None` for a shape's own text.
    pub cell: Option<(usize, usize)>,
    /// 0-based paragraph in the text body.
    pub para: usize,
}

impl Target {
    /// A paragraph of a shape's own text body.
    pub fn shape(slide: usize, shape_id: u32, para: usize) -> Self {
        Self {
            slide,
            shape_id,
            cell: None,
            para,
        }
    }
}

/// Table cell `(row, col)` of a graphic frame, unless a merge covers it.
fn cell_of(frame: &El, (row, col): (usize, usize)) -> Option<&El> {
    let tc = frame
        .child("graphic")?
        .child("graphicData")?
        .child("tbl")?
        .els()
        .filter(|e| e.local() == "tr")
        .nth(row)?
        .els()
        .filter(|e| e.local() == "tc")
        .nth(col)?;
    let merged = |k: &str| tc.get(k).is_some_and(|v| v == "1" || v == "true");
    (!merged("hMerge") && !merged("vMerge")).then_some(tc)
}

fn cell_of_mut(frame: &mut El, (row, col): (usize, usize)) -> Option<&mut El> {
    frame
        .child_mut("graphic")?
        .child_mut("graphicData")?
        .child_mut("tbl")?
        .els_mut()
        .filter(|e| e.local() == "tr")
        .nth(row)?
        .els_mut()
        .filter(|e| e.local() == "tc")
        .nth(col)
}

/// The text body the edit addresses in `el` (the located shape or frame).
pub(super) fn text_body(el: &El, cell: Option<(usize, usize)>) -> Option<&El> {
    match cell {
        None => el.child("txBody"),
        Some(c) => cell_of(el, c)?.child("txBody"),
    }
}

/// The text body, made when the shape or cell has none yet (with one empty paragraph).
pub(super) fn text_body_mut(el: &mut El, cell: Option<(usize, usize)>) -> Option<&mut El> {
    let (owner, name) = match cell {
        None => (el, "p:txBody"),
        Some(c) => (cell_of_mut(el, c)?, "a:txBody"),
    };
    if owner.child("txBody").is_none() {
        let body = El::new(name)
            .with_child(El::new("a:bodyPr"))
            .with_child(El::new("a:lstStyle"))
            .with_child(El::new("a:p"));
        // A cell's text body comes before its `a:tcPr`.
        let at = owner
            .children
            .iter()
            .position(|c| matches!(c, Node::El(e) if e.local() == "tcPr"))
            .unwrap_or(owner.children.len());
        owner.children.insert(at, Node::El(body));
    }
    owner.child_mut("txBody")
}

pub(super) fn locate_at(deck: &mut Deck, t: &Target) -> Result<Located, ParaError> {
    let (slide, shape_id, para) = (t.slide, t.shape_id, t.para);
    let slides = deck.slides()?;
    let s = slides
        .get(slide.wrapping_sub(1))
        .ok_or(ParaRefusal::NotFound)?
        .clone();
    let root = &deck.doc(&s.part)?.root;
    let sel = ShapeSel {
        shape_id: Some(shape_id),
        ..Default::default()
    };
    let found = find(root, &sel).map_err(|_| ParaRefusal::NotFound)?;
    let el = at(sp_tree(root)?, &found.path).ok_or(ParaRefusal::NotFound)?;
    match (el.local(), t.cell) {
        ("sp", None) => {}
        ("graphicFrame", Some(c)) => {
            cell_of(el, c).ok_or(ParaRefusal::NotFound)?;
        }
        ("graphicFrame", None) => return Err(ParaRefusal::Frame.into()),
        (_, Some(_)) => return Err(ParaRefusal::NotFound.into()),
        _ => return Err(ParaRefusal::NoText.into()),
    }
    let count = text_body(el, t.cell).map_or(0, |t| t.els().filter(|e| e.local() == "p").count());
    if para >= count.max(1) {
        return Err(ParaRefusal::NotFound.into());
    }
    Ok(Located {
        part: s.part,
        slide_id: s.id,
        top_id: found.top_id,
        path: found.path,
    })
}

pub(super) fn cell_para(el: &El, cell: Option<(usize, usize)>, para: usize) -> Option<&El> {
    text_body(el, cell)?
        .els()
        .filter(|e| e.local() == "p")
        .nth(para)
}

/// The text of paragraph `para` of shape `shape_id` on slide `slide`, read under the editor's
/// rules (a line break reads as [`LINE_BREAK`]); the refusal an edit of it would give for the
/// shape or its content, if any (not [`ParaRefusal::NoChange`] or [`ParaRefusal::BadText`],
/// which depend on the new text).
pub fn paragraph_text(
    input: &[u8],
    slide: usize,
    shape_id: u32,
    para: usize,
) -> Result<String, ParaError> {
    paragraph_text_at(input, &Target::shape(slide, shape_id, para))
}

/// [`paragraph_text`] of any [`Target`] (a table cell's paragraph too).
pub fn paragraph_text_at(input: &[u8], t: &Target) -> Result<String, ParaError> {
    let mut deck = Deck::open(input.to_vec())?;
    let loc = locate_at(&mut deck, t)?;
    let root = &deck.doc(&loc.part)?.root;
    let el = at(sp_tree(root)?, &loc.path).ok_or(ParaRefusal::NotFound)?;
    match cell_para(el, t.cell, t.para) {
        Some(p) => Ok(text_of(&text_items(p, t.slide)?)),
        None => Ok(String::new()),
    }
}

/// `new` with `\n` for every end of a paragraph, [`LINE_BREAK`] for a page break too, and without
/// the characters a file cannot hold.
pub(super) fn typed_text(new: &str) -> String {
    let held = |c| match c {
        LINE_BREAK | '\u{c}' => Some(LINE_BREAK),
        c => crate::xml_chars::held(c),
    };
    let t = new.replace("\r\n", "\n").replace('\r', "\n");
    t.chars().filter_map(held).collect()
}

/// The text to write ([`typed_text`]). Refused when it is too long.
pub(crate) fn check_text(new: &str) -> Result<String, ParaRefusal> {
    let t = typed_text(new);
    if t.chars().count() > MAX_PARA_CHARS {
        return Err(ParaRefusal::BadText);
    }
    Ok(t)
}

/// A piece of the new paragraph content before it is cut at paragraph breaks.
pub(super) enum Piece {
    Text {
        src: Option<usize>,
        rpr: Option<El>,
        text: String,
    },
    Br {
        rpr: Option<El>,
    },
    Field(El),
    Split,
}

fn clean(mut rpr: El) -> El {
    rpr.remove("dirty");
    rpr.remove("err");
    rpr.remove("smtClean");
    rpr
}

/// Appends text; adjacent text of the same source item joins into one run.
fn push_text(out: &mut Vec<Piece>, src: Option<usize>, rpr: &Option<El>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(Piece::Text {
        src: last, text, ..
    }) = out.last_mut()
    {
        if src.is_some() && *last == src {
            text.push_str(s);
            return;
        }
    }
    out.push(Piece::Text {
        src,
        rpr: rpr.clone(),
        text: s.to_string(),
    });
}

/// Items that stand together: all of a paragraph, or those of one paragraph among many.
#[derive(Clone, Copy)]
pub(super) struct Part<'a> {
    pub(super) its: &'a [Item],
    /// The index of the first one and the offset of its first character, among all.
    pub(super) first: usize,
    pub(super) start: usize,
}

#[cfg(test)]
thread_local! {
    /// How many items were looked at: a test counts the work with it.
    pub(super) static VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl<'a> Part<'a> {
    pub(super) fn whole(its: &'a [Item]) -> Self {
        Self {
            its,
            first: 0,
            start: 0,
        }
    }

    /// Each item with its index and the characters `[start, end)` it holds.
    fn items(self) -> impl Iterator<Item = (usize, usize, usize, &'a Item)> {
        let mut end = self.start;
        self.its.iter().enumerate().map(move |(k, it)| {
            #[cfg(test)]
            VISITS.with(|v| v.set(v.get() + 1));
            let start = end;
            end += it.chars();
            (self.first + k, start, end, it)
        })
    }

    /// The kept characters `[from, to)` as pieces. A field is kept whole (the edit never cuts
    /// one, see [`super::para_atoms::fit_fields`]); an empty field at `to` is kept only by the
    /// last range (`last`), so it is neither lost nor doubled.
    pub(super) fn push_kept(self, out: &mut Vec<Piece>, from: usize, to: usize, last: bool) {
        for (k, start, end, it) in self.items() {
            let (lo, hi) = (from.max(start), to.min(end));
            if let Some(f) = &it.field {
                let keep = if start == end {
                    from <= start && (start < to || (last && start == to))
                } else {
                    lo < hi
                };
                if keep {
                    out.push(Piece::Field(f.clone()));
                }
            } else if lo < hi {
                match &it.text {
                    Some(t) => {
                        let s: String = t.chars().skip(lo - start).take(hi - lo).collect();
                        push_text(out, Some(k), &it.rpr, &s);
                    }
                    None => out.push(Piece::Br {
                        rpr: it.rpr.clone(),
                    }),
                }
            }
        }
    }

    /// Index of the item holding character `i`.
    pub(super) fn owner(self, i: usize) -> Option<usize> {
        self.items().find(|x| i < x.2).map(|x| x.0)
    }
}

/// The item typed text joins, if any, and the run properties it takes.
pub(super) type Look = (Option<usize>, Option<El>);

/// The look of item `k`. Typed text never joins a field's own run.
pub(super) fn look_of(its: &[Item], k: usize) -> Look {
    let src = Some(k).filter(|k| its[*k].field.is_none());
    (src, its[k].rpr.clone().map(clean))
}

/// The run properties an `a:endParaRPr` gives the text typed there.
pub(super) fn run_look(end: &El) -> El {
    let mut r = clean(end.clone());
    r.name = "a:rPr".into();
    r
}

/// Appends typed text without paragraph breaks.
pub(super) fn push_typed(out: &mut Vec<Piece>, (src, rpr): &Look, line: &str) {
    for (i, part) in line.split(LINE_BREAK).enumerate() {
        if i > 0 {
            out.push(Piece::Br { rpr: rpr.clone() });
        }
        push_text(out, *src, rpr, part);
    }
}

pub(super) fn build_para(template: &El, pieces: &[Piece]) -> El {
    let mut p = El::new(&template.name);
    p.attrs = template.attrs.clone();
    if let Some(ppr) = template.child("pPr") {
        p.children.push(Node::El(ppr.clone()));
    }
    for piece in pieces {
        match piece {
            Piece::Text { rpr, text, .. } => {
                let mut r = El::new("a:r");
                if let Some(rp) = rpr {
                    r.children.push(Node::El(rp.clone()));
                }
                r.children.push(Node::El(El::new("a:t").with_text(text)));
                p.children.push(Node::El(r));
            }
            Piece::Br { rpr } => {
                let mut br = El::new("a:br");
                if let Some(rp) = rpr {
                    br.children.push(Node::El(rp.clone()));
                }
                p.children.push(Node::El(br));
            }
            Piece::Field(f) => p.children.push(Node::El(f.clone())),
            Piece::Split => {}
        }
    }
    if let Some(end) = template.child("endParaRPr") {
        p.children.push(Node::El(end.clone()));
    }
    p
}

/// Replaces the text of paragraph `para` of shape `shape_id` on slide `slide` with `text`
/// (see the module docs). Nothing is verified or written; run the gate on the result.
pub fn edit_paragraph_text(
    input: &[u8],
    slide: usize,
    shape_id: u32,
    para: usize,
    text: &str,
) -> Result<ParaEdited, ParaError> {
    edit_text_at(input, &Target::shape(slide, shape_id, para), text)
}

/// [`edit_paragraph_text`] of any [`Target`] (a table cell's paragraph too).
pub fn edit_text_at(input: &[u8], t: &Target, text: &str) -> Result<ParaEdited, ParaError> {
    let new = check_text(text)?;
    let mut deck = Deck::open(input.to_vec())?;
    let loc = locate_at(&mut deck, t)?;
    let root = &deck.doc(&loc.part)?.root;
    let shape = at(sp_tree(root)?, &loc.path).ok_or(ParaRefusal::NotFound)?;
    let template = cell_para(shape, t.cell, t.para)
        .cloned()
        .unwrap_or_else(|| El::new("a:p"));
    let its = text_items(&template, t.slide)?;
    let old = text_of(&its);
    if old == new {
        return Err(ParaRefusal::NoChange.into());
    }
    let changes = super::para_atoms::changes_of(&its, &old, &new)?;
    let total: usize = its.iter().map(Item::chars).sum();

    let all = Part::whole(&its);
    let mut pieces = vec![];
    let mut at = 0;
    for (a, b, ins) in &changes {
        // An empty field at the start of a replaced range stays.
        all.push_kept(&mut pieces, at, *a, b > a);
        at = *b;
        // The properties the typed text takes.
        let source = all
            .owner(*a)
            .filter(|_| b > a)
            .or_else(|| a.checked_sub(1).and_then(|i| all.owner(i)))
            .or_else(|| all.owner(0));
        let look = match source {
            Some(k) => look_of(&its, k),
            None => (None, template.child("endParaRPr").map(run_look)),
        };
        for (i, line) in ins.split('\n').enumerate() {
            if i > 0 {
                pieces.push(Piece::Split);
            }
            push_typed(&mut pieces, &look, line);
        }
    }
    all.push_kept(&mut pieces, at.min(total), total, true);

    let mut groups: Vec<Vec<Piece>> = vec![vec![]];
    for piece in pieces {
        if matches!(piece, Piece::Split) {
            groups.push(vec![]);
        } else {
            groups.last_mut().expect("group").push(piece);
        }
    }
    let new_paras: Vec<El> = groups.iter().map(|g| build_para(&template, g)).collect();
    let n = new_paras.len();

    let d = deck.doc(&loc.part)?;
    let el = at_mut(sp_tree_mut(&mut d.root)?, &loc.path).ok_or(ParaRefusal::NotFound)?;
    let tx = text_body_mut(el, t.cell).ok_or(ParaRefusal::NotFound)?;
    // A text body written without any paragraph (some generators do) gets the one it needs.
    if !tx
        .children
        .iter()
        .any(|c| matches!(c, Node::El(e) if e.local() == "p"))
    {
        tx.children.push(Node::El(El::new("a:p")));
    }
    let is_para = |(_, c): &(usize, &Node)| matches!(c, Node::El(e) if e.local() == "p");
    let count = tx.children.iter().enumerate().filter(is_para).count();
    let idx = tx
        .children
        .iter()
        .enumerate()
        .filter(is_para)
        .map(|(i, _)| i)
        .nth(t.para)
        .ok_or(ParaRefusal::NotFound)?;
    tx.children
        .splice(idx..=idx, new_paras.into_iter().map(Node::El));
    deck.touch(&loc.part);
    let mut scope = DeckScope::default();
    scope.shape(loc.slide_id, loc.top_id);
    if n != 1 && t.cell.is_none() {
        let at = (loc.slide_id, loc.part.as_str());
        record_split(&mut deck, &mut scope, at, t.shape_id, (count, t.para, n, 0))?;
    }
    Ok(ParaEdited {
        bytes: deck.save()?,
        scope,
        previous: old,
        text: new,
        paragraphs: n,
    })
}

#[cfg(test)]
#[path = "para_edit_tests.rs"]
mod tests;
