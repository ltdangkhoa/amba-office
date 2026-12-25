//! The owner's light text edit inside one body paragraph: the Word
//! page view sends a paragraph's text before and after the edit; only the part that differs
//! (common prefix and suffix removed, snapped to grapheme boundaries) is replaced in the runs,
//! so the untouched text keeps its runs and their formatting exactly. Inserted text takes the
//! properties of the run before the insertion point (the run after it at the paragraph's
//! start); replaced text takes those of the first replaced character's run.
//!
//! Paragraphs are addressed by the page layout's index ([`crate::docx_layout`]: body
//! paragraphs in document order, table cells counted, headers, footers, notes and text boxes
//! not). Supported: plain runs (`w:t`, `w:tab`) in body paragraphs and table cells, with
//! bookmarks, comment ranges and comment references around them, and hyperlinks the edit does
//! not touch. Page and column breaks (`w:br w:type="page|column"`, as in a multi-column
//! section) stay where they are: the layout reads them as no text, so the edit works on the
//! text around them (`LayoutText`) and refuses only a change that would remove one.
//! Footnote and endnote references are one character typed around, never removed
//! (`para_notes`: the page shows their labels). An inline picture is one character too
//! (`para_pictures`): typed around, and removed with its character (WP1).
//! Tracked changes are kept: the edit goes around them and refuses a range inside one
//! (`para_tracked`, WT1). Refused, with nothing written: fields, content controls, an edit
//! touching a hyperlink, floating drawings, charts and other objects, line breaks and symbols, any other inline content, and a paragraph whose text as the layout reads it
//! differs from its runs' text (hidden text, for example).
//!
//! [`check_paragraph`] runs the same paragraph rules read-only (no write, no revision) so the
//! viewer can refuse before the owner types: everything but the hyperlink rule, which depends
//! on where the edit lands, is decided there; it returns the hyperlinks' character ranges so
//! the viewer can tell the owner which text is linked.

use crate::verifier::xml::El;
use crate::xml_chars::{lines, lines_at};
use unicode_segmentation::UnicodeSegmentation;

use super::para_content::Mode;
use super::para_notes::NoteFit;
pub(super) use super::para_text::LayoutText;
use super::para_tracked::View;
use super::replace::{insert_text, replace_range};
use super::target::{textbox_routes, ParaScope};
use super::text::{base_rpr, segments, set_text, text_run};
use super::{nth_el, nth_el_mut, Document};
use crate::edit_docx::DocEdited;

/// Longest paragraph text an edit may write (characters).
pub const MAX_PARA_CHARS: usize = 50_000;
/// Deepest nesting the walk follows (the layout reader's limit).
const MAX_DEPTH: usize = 24;

/// Why a paragraph edit was refused; nothing was changed.
///
/// [`ParaRefusal::Unsupported`] carries a short technical sub-reason (which rule refused),
/// for logs and QA only: refusals compare equal by kind, whatever the sub-reason.
#[derive(Debug, Clone, Copy, Eq)]
pub enum ParaRefusal {
    /// No body paragraph with this index.
    NotFound,
    /// The paragraph holds a field (complex or simple).
    Field,
    /// The edit would remove or cut a footnote or endnote reference (typing around one is
    /// fine, `para_notes`).
    Note,
    /// The paragraph holds tracked changes (or its properties do) the edit cannot keep.
    Tracked,
    /// The edit touches text inside a tracked insertion, deletion or move (WT1).
    TrackedInside,
    /// The paragraph is in, or holds, a content control.
    Control,
    /// The edit touches a hyperlink.
    Link,
    /// The paragraph holds a picture, shape or embedded object.
    Object,
    /// Other content the light editor does not handle (line breaks, symbols, math, …), or the
    /// layout reads the paragraph's text differently from its runs. The `&str` names the rule.
    Unsupported(&'static str),
    /// The new text has a line break or a control character, or is too long.
    BadText,
    /// The new text is the old text (or a format change changed nothing).
    NoChange,
    /// The document has no list definition of the kind asked for.
    NoList,
    /// The target table holds a nested table (table edits).
    NestedTable,
    /// The target table has tracked-change rows or cells.
    TrackedRow,
    /// The cell range cuts through a merged cell.
    CutsMerge,
    /// The table's grid is not one the table edits handle (no `w:tblGrid`, `gridBefore`/
    /// `gridAfter`, legacy `hMerge`, rows that do not add up to the grid).
    TableShape,
    /// Enter or a join at a paragraph that ends a section (`w:sectPr` in its properties).
    Section,
    /// The footnote or endnote is referenced more than once: the page draws it at every
    /// reference, so an edit of one copy would change the others (F-w-edit WE3).
    SharedNote,
}

impl PartialEq for ParaRefusal {
    fn eq(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

impl ParaRefusal {
    /// The sub-reason of an `Unsupported` refusal (which rule refused), for logs and QA.
    pub fn detail(self) -> Option<&'static str> {
        match self {
            Self::Unsupported(d) => Some(d),
            _ => None,
        }
    }

    /// Stable code for the client (`refused.reason`).
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "notFound",
            Self::Field => "field",
            Self::Note => "note",
            Self::Tracked => "tracked",
            Self::TrackedInside => "trackedInside",
            Self::Control => "control",
            Self::Link => "link",
            Self::Object => "object",
            Self::Unsupported(_) => "unsupported",
            Self::BadText => "text",
            Self::NoChange => "noChange",
            Self::NoList => "noList",
            Self::NestedTable => "nestedTable",
            Self::TrackedRow => "trackedRow",
            Self::CutsMerge => "cutsMerge",
            Self::TableShape => "tableShape",
            Self::Section => "section",
            Self::SharedNote => "sharedNote",
        }
    }

    /// One technical English line.
    pub fn message(self) -> &'static str {
        match self {
            Self::NotFound => "no body paragraph with this index",
            Self::Field => "the paragraph contains a field",
            Self::Note => "the edit would remove or cut a footnote or endnote reference",
            Self::Tracked => "the paragraph contains tracked changes",
            Self::TrackedInside => "the edit touches text inside a tracked change",
            Self::Control => "the paragraph is part of a content control",
            Self::Link => "the edit touches a hyperlink",
            Self::Object => "the paragraph contains a picture or object",
            Self::Unsupported(_) => {
                "the paragraph contains content the text editor does not handle"
            }
            Self::BadText => "the text has a line break or control character, or is too long",
            Self::NoChange => "the text did not change",
            Self::NoList => "the document has no list definition of this kind",
            Self::NestedTable => "the table contains a nested table",
            Self::TrackedRow => "the table has tracked changes in its rows or cells",
            Self::CutsMerge => "the cell range cuts through a merged cell",
            Self::TableShape => "the table's grid is not one the table editor handles",
            Self::Section => "the paragraph ends a section",
            Self::SharedNote => "the footnote or endnote is referenced more than once",
        }
    }
}

/// A paragraph the light editor may change (from [`check_paragraph`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParaInfo {
    /// The paragraph's text (the layout's).
    pub text: String,
    /// Hyperlinks as character ranges `[start, end)` of `text`; an edit touching or next to
    /// one is refused ([`ParaRefusal::Link`]).
    pub links: Vec<(usize, usize)>,
    /// Where the page and column breaks sit, as character boundaries of `text` (a
    /// Backspace or Delete there removes the break).
    pub breaks: Vec<usize>,
    /// Fields' results as character ranges `[start, end)` of `text`: text is typed around a
    /// field, never into it ([`ParaRefusal::Field`]).
    pub fields: Vec<(usize, usize)>,
}

/// A done paragraph edit: the package ready for the gate, the text before it, and the text the
/// paragraph has now (the one asked for, without the characters a file cannot hold).
#[non_exhaustive]
pub struct ParaEdited {
    pub edited: DocEdited,
    pub previous: String,
    pub text: String,
}

/// Element-index path from `w:body` to body paragraph `target` in the layout's order, and
/// why a container on the way keeps it from the light editor (None: body, table, row, cell,
/// custom XML and content controls whose text may be typed in).
struct Walk {
    target: u32,
    next: u32,
    path: Vec<usize>,
    found: Option<(Vec<usize>, Option<ParaRefusal>)>,
}

/// The refusal of a container on the way and the one of the container inside it: a tracked
/// wrapper's [`ParaRefusal::Tracked`] gives way to any other, so `Tracked` alone means the
/// paragraph sits only in tracked insertions (which text edits allow, WT1).
fn within(outer: Option<ParaRefusal>, inner: Option<ParaRefusal>) -> Option<ParaRefusal> {
    match (outer, inner) {
        (Some(ParaRefusal::Tracked), Some(x)) => Some(x),
        (o, i) => o.or(i),
    }
}

/// Why a block or row wrapper keeps its paragraphs from the light editor.
fn wrapper_refusal(e: &El) -> Option<ParaRefusal> {
    match e.local() {
        "sdt" => super::para_atoms::sdt_refusal(e),
        "ins" | "moveTo" => Some(ParaRefusal::Tracked),
        _ => None,
    }
}

impl Walk {
    fn blocks(&mut self, parent: &El, depth: usize, why: Option<ParaRefusal>) {
        if depth > MAX_DEPTH {
            return;
        }
        for (i, e) in parent.els().enumerate() {
            if self.found.is_some() {
                return;
            }
            self.path.push(i);
            match e.local() {
                "p" => {
                    if self.next == self.target {
                        self.found = Some((self.path.clone(), why));
                    }
                    self.next += 1;
                }
                "tbl" => self.table(e, depth + 1, why),
                "sdt" => {
                    if let Some((ci, c)) =
                        e.els().enumerate().find(|(_, c)| c.local() == "sdtContent")
                    {
                        self.path.push(ci);
                        self.blocks(c, depth + 1, within(why, wrapper_refusal(e)));
                        self.path.pop();
                    }
                }
                "customXml" | "ins" | "moveTo" => {
                    self.blocks(e, depth + 1, within(why, wrapper_refusal(e)))
                }
                _ => {}
            }
            self.path.pop();
        }
    }

    /// Rows through `sdt`/`sdtContent`/`customXml`/`ins`, cells through
    /// `sdt`/`sdtContent`/`customXml`, as the layout reader reads them.
    fn table(&mut self, t: &El, depth: usize, why: Option<ParaRefusal>) {
        if depth > MAX_DEPTH {
            return;
        }
        self.through(
            t,
            0,
            why,
            &["sdt", "sdtContent", "customXml", "ins"],
            &mut |w, tr, why| {
                w.through(
                    tr,
                    0,
                    why,
                    &["sdt", "sdtContent", "customXml"],
                    &mut |w, tc, why| w.blocks(tc, depth, why),
                    "tc",
                )
            },
            "tr",
        );
    }

    fn through(
        &mut self,
        e: &El,
        level: usize,
        why: Option<ParaRefusal>,
        wrappers: &[&str],
        each: &mut dyn FnMut(&mut Self, &El, Option<ParaRefusal>),
        want: &str,
    ) {
        for (i, c) in e.els().enumerate() {
            if self.found.is_some() {
                return;
            }
            self.path.push(i);
            if c.local() == want {
                each(self, c, why);
            } else if wrappers.contains(&c.local()) && level < 8 {
                self.through(
                    c,
                    level + 1,
                    within(why, wrapper_refusal(c)),
                    wrappers,
                    each,
                    want,
                );
            }
            self.path.pop();
        }
    }
}

/// Path (element indexes from `w:body`) of body paragraph `index` and why a container keeps
/// it from the light editor (None when nothing does).
fn locate_why(body: &El, index: u32) -> Option<(Vec<usize>, Option<ParaRefusal>)> {
    let mut w = Walk {
        target: index,
        next: 0,
        path: Vec::new(),
        found: None,
    };
    w.blocks(body, 0, None);
    w.found
}

/// Path (element indexes from `w:body`) of body paragraph `index` and whether it sits only in
/// containers the light editor types in.
pub fn locate_paragraph(body: &El, index: u32) -> Option<(Vec<usize>, bool)> {
    locate_why(body, index).map(|(p, why)| (p, why.is_none()))
}

pub(super) const MARKERS: [&str; 7] = [
    "proofErr",
    "bookmarkStart",
    "bookmarkEnd",
    "commentRangeStart",
    "commentRangeEnd",
    "permStart",
    "permEnd",
];

/// Checks the paragraph's content; returns the character ranges of its hyperlinks (the
/// layout's characters).
pub(super) fn check_content(p: &El) -> Result<Vec<(usize, usize)>, ParaRefusal> {
    check_content_in(p, Mode::Strict)
}

/// [`check_content`] with tracked changes refused or kept (`mode`).
pub(super) fn check_content_in(p: &El, mode: Mode) -> Result<Vec<(usize, usize)>, ParaRefusal> {
    super::para_content::check_inline(p, 0, mode)?;
    let atoms = super::para_atoms::atoms(p);
    if atoms.unbalanced {
        return Err(ParaRefusal::Field);
    }
    let lt = LayoutText::of(p);
    Ok(atoms
        .links
        .iter()
        .map(|s| (lt.layout_of(s.start), lt.layout_of(s.end)))
        .collect())
}

/// Char indexes of `s` where a grapheme cluster starts, and its length.
pub(super) fn boundaries(s: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = 0usize;
    for g in s.graphemes(true) {
        out.push(at);
        at += g.chars().count();
    }
    out.push(at);
    out
}

/// The changed range of `old` (`[a, b)` in characters) and the text that replaces it: common
/// prefix and suffix removed, both ends on grapheme boundaries of both texts (a Vietnamese
/// letter with its combining marks is never split).
pub fn text_diff(old: &str, new: &str) -> (usize, usize, String) {
    let o: Vec<char> = old.chars().collect();
    let n: Vec<char> = new.chars().collect();
    let (bo, bn) = (boundaries(old), boundaries(new));
    let mut p = o.iter().zip(&n).take_while(|(x, y)| x == y).count();
    while p > 0 && !(bo.binary_search(&p).is_ok() && bn.binary_search(&p).is_ok()) {
        p -= 1;
    }
    let mut s = o[p..]
        .iter()
        .rev()
        .zip(n[p..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    while s > 0
        && !(bo.binary_search(&(o.len() - s)).is_ok() && bn.binary_search(&(n.len() - s)).is_ok())
    {
        s -= 1;
    }
    (p, o.len() - s, n[p..n.len() - s].iter().collect())
}

/// [`text_diff`] of an insertion that ends at the caret `caret` (in `new`, characters) when it
/// may stand there: " và" typed right after "bold" in "bold rest" is inserted after "bold",
/// not as "và " after the space.
pub fn text_diff_at(old: &str, new: &str, caret: usize) -> (usize, usize, String) {
    let diff = text_diff(old, new);
    let (a, b, ref ins) = diff;
    let len = ins.chars().count();
    let Some(q) = caret.checked_sub(len).filter(|&q| a == b && q != a) else {
        return diff;
    };
    let o: Vec<char> = old.chars().collect();
    let n: Vec<char> = new.chars().collect();
    let (bo, bn) = (boundaries(old), boundaries(new));
    let fits = q <= o.len()
        && q + len <= n.len()
        && o[..q] == n[..q]
        && o[q..] == n[q + len..]
        && bo.binary_search(&q).is_ok()
        && bn.binary_search(&q).is_ok()
        && bn.binary_search(&(q + len)).is_ok();
    if fits {
        (q, q, n[q..q + len].iter().collect())
    } else {
        diff
    }
}

/// `new` as `old` with characters `[s, e)` replaced: the change `(s, e, text)`, or None when
/// `new` is not that (its prefix or suffix differs).
fn span_change(old: &str, new: &str, (s, e): (usize, usize)) -> Option<(usize, usize, String)> {
    let o: Vec<char> = old.chars().collect();
    let n: Vec<char> = new.chars().collect();
    let tail = o.len().checked_sub(e)?;
    if s > e || n.len() < s + tail || o[..s] != n[..s] || o[e..] != n[n.len() - tail..] {
        return None;
    }
    Some((s, e, n[s..n.len() - tail].iter().collect()))
}

/// Too long, or a character a paragraph cannot hold. A tab is fine, and a line break too: the
/// layout reads a paragraph's line breaks as `\n` (the edit never adds one, see
/// [`edit_text_in`]). What XML cannot hold is gone before ([`lines`]).
fn check_text(new: &str) -> Result<(), ParaRefusal> {
    if new.chars().count() > MAX_PARA_CHARS
        || new
            .chars()
            .any(|c| c == '\r' || c == super::para_notes::NOTE_CH || !crate::xml_chars::allowed(c))
    {
        return Err(ParaRefusal::BadText);
    }
    Ok(())
}

/// Path from `w:body` to body paragraph `index`, refused when it is missing or inside a
/// content control (or another non-plain container), or in a note drawn at several
/// references, whose copies' labels and ids an edit and its undo cannot tell apart (WE3).
pub(super) fn paragraph_path(doc: &mut Document, index: u32) -> Result<Vec<usize>, ParaError> {
    match paragraph_path_tracked(doc, index)? {
        (_, true) => Err(ParaRefusal::Tracked.into()),
        (path, false) => Ok(path),
    }
}

/// [`paragraph_path`] that lets a paragraph inside tracked insertion wrappers through: the
/// path and whether such a wrapper holds it (text edits only, WT1).
pub(super) fn paragraph_path_tracked(
    doc: &mut Document,
    index: u32,
) -> Result<(Vec<usize>, bool), ParaError> {
    if doc.note_shared()? {
        return Err(ParaRefusal::SharedNote.into());
    }
    let (path, why) = match doc.scope.clone() {
        ParaScope::TextBox { host, ordinal } => textbox_paragraph(doc, host, ordinal, index)?,
        _ => locate_why(doc.body()?, index).ok_or(ParaRefusal::NotFound)?,
    };
    match why {
        Some(ParaRefusal::Tracked) => Ok((path, true)),
        Some(r) => Err(r.into()),
        None => Ok((path, false)),
    }
}

/// Path of paragraph `index` of the `ordinal`th text box of body paragraph `host`, and why a
/// container keeps it from the editor.
fn textbox_paragraph(
    doc: &mut Document,
    host: u32,
    ordinal: u32,
    index: u32,
) -> Result<(Vec<usize>, Option<ParaRefusal>), ParaError> {
    let (hp, why) = locate_why(doc.body()?, host).ok_or(ParaRefusal::NotFound)?;
    if let Some(r) = why {
        return Err(r.into());
    }
    let block = doc.block(hp[0])?;
    let host_el = hp[1..]
        .iter()
        .try_fold(block, |e, &i| nth_el(e, i))
        .ok_or("paragraph path")?;
    let route = textbox_routes(host_el)
        .into_iter()
        .nth(ordinal as usize)
        .ok_or(ParaRefusal::NotFound)?;
    let content = route
        .iter()
        .try_fold(host_el, |e, &i| nth_el(e, i))
        .ok_or("paragraph path")?;
    let mut prefix = hp;
    prefix.extend(route);
    let mut w = Walk {
        target: index,
        next: 0,
        path: prefix,
        found: None,
    };
    w.blocks(content, 0, None);
    Ok(w.found.ok_or(ParaRefusal::NotFound)?)
}

/// The rules both the check and the edit apply to the paragraph as it is: its content, and
/// its runs' text equal to `expected` (the layout's).
pub(super) fn inspect(p: &El, expected: &str) -> Result<ParaInfo, ParaRefusal> {
    inspect_in(p, expected, Mode::Strict)
}

/// [`inspect`] with tracked changes refused or kept (`mode`); `expected` is the final view.
pub(super) fn inspect_in(p: &El, expected: &str, mode: Mode) -> Result<ParaInfo, ParaRefusal> {
    let links = check_content_in(p, mode)?;
    let lt = LayoutText::of(p);
    let breaks = lt.break_offsets();
    let fields: Vec<(usize, usize)> = super::para_atoms::atoms(p)
        .fields
        .iter()
        .map(|f| (lt.layout_of(f.start), lt.layout_of(f.end)))
        .collect();
    // Note references read as their labels on the page (`para_notes`).
    let Some(fit) = NoteFit::of(&lt.text, expected) else {
        if !fields.is_empty() {
            // A page-number field shows another number than its saved result, so the page's
            // text and the file's differ around it: refused as the field it is.
            return Err(ParaRefusal::Field);
        }
        // The file version matched: the layout reads this paragraph differently (hidden text
        // from a style, a line feed inside `w:t`); a stale caller is caught by its version
        // check.
        return Err(ParaRefusal::Unsupported("text-mismatch"));
    };
    let out = |v: Vec<(usize, usize)>| -> Vec<(usize, usize)> {
        v.into_iter()
            .map(|(s, e)| (fit.outer(s), fit.outer(e)))
            .collect()
    };
    Ok(ParaInfo {
        text: expected.to_string(),
        links: out(links),
        breaks: breaks.into_iter().map(|b| fit.outer(b)).collect(),
        fields: out(fields),
    })
}

/// Whether the changed range `[a, b)` crosses a hyperlink's start or end (an insertion, or a
/// range inside one link or beside it, does not: text typed at a link's edge goes outside it).
pub fn touches_link(links: &[(usize, usize)], a: usize, b: usize) -> bool {
    a < b
        && links
            .iter()
            .any(|&(hs, he)| (a < hs && b > hs) || (a < he && b > he))
}

/// Read-only: whether body paragraph `index`, read as `expected`, may be edited by
/// [`edit_paragraph_text`] (every rule but where the edit lands next to a hyperlink). Nothing
/// is written.
pub fn check_paragraph(input: &[u8], index: u32, expected: &str) -> Result<ParaInfo, ParaError> {
    check_in(&mut Document::open(input.to_vec())?, index, expected)
}

/// [`check_paragraph`] on an open document.
pub(super) fn check_in(
    doc: &mut Document,
    index: u32,
    expected: &str,
) -> Result<ParaInfo, ParaError> {
    let (path, _) = paragraph_path_tracked(doc, index)?;
    let p = doc.block(path[0])?;
    let p = path[1..]
        .iter()
        .try_fold(p, |e, &i| nth_el(e, i))
        .ok_or("paragraph path")?;
    let p = p.clone();
    let view = View::of(&p, expected)?;
    let info = inspect_in(&p, &view.text, Mode::Tracked)?;
    Ok(view.shown(info, expected))
}

/// Replaces body paragraph `index`'s text `expected` with `new` in `input` (see the module
/// docs). Errors: a refusal, or a package that cannot be read or written.
pub fn edit_paragraph_text(
    input: &[u8],
    index: u32,
    expected: &str,
    new: &str,
) -> Result<ParaEdited, ParaError> {
    edit_paragraph_text_at(input, index, expected, new, None)
}

/// [`edit_paragraph_text`] with the owner's caret in `new` (characters) once typed: text whose
/// place the diff cannot tell (a space typed after a word that a space follows) goes where the
/// caret typed it, so it takes the formatting of the character before the caret, as in Word.
///
/// Characters a file cannot hold are left out of `new`, and the caret counts without them;
/// U+000B and U+000C become a line break. [`ParaEdited::text`] is the text written.
pub fn edit_paragraph_text_at(
    input: &[u8],
    index: u32,
    expected: &str,
    new: &str,
    caret: Option<usize>,
) -> Result<ParaEdited, ParaError> {
    let caret = caret.map(|c| lines_at(new, c));
    // `expected` may be what the caller typed before, as it typed it.
    let (expected, new) = (&*lines(expected), &*lines(new));
    check_text(new)?;
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let previous = edit_text_in(&mut doc, index, expected, new, caret)?;
    let scope = doc.declared_scope();
    let blocks_after = doc.report_blocks()?;
    Ok(ParaEdited {
        edited: DocEdited {
            bytes: doc.save()?,
            untracked: None,
            scope,
            applied: vec![format!("edited the text of paragraph {}", index + 1)],
            blocks_before,
            blocks_after,
        },
        previous,
        text: new.to_string(),
    })
}

/// [`edit_paragraph_text`] on an open document; the paragraph's text before the edit.
pub(super) fn edit_text_in(
    doc: &mut Document,
    index: u32,
    expected: &str,
    new: &str,
    caret: Option<usize>,
) -> Result<String, ParaError> {
    edit_span_in(doc, index, expected, new, caret, None)
}

/// [`edit_text_in`] that replaces exactly the characters `span` of `expected` (a find match,
/// WR1) instead of the part the diff finds: the whole match takes its first character's
/// format, even where the new text shares its last letters. Ignored in the markup view or
/// when `new` is not `expected` with that span replaced.
pub(super) fn edit_span_in(
    doc: &mut Document,
    index: u32,
    expected: &str,
    new: &str,
    caret: Option<usize>,
    span: Option<(usize, usize)>,
) -> Result<String, ParaError> {
    check_text(new)?;
    let (path, _) = paragraph_path_tracked(doc, index)?;
    let p = doc.block_mut(path[0])?;
    let p = path[1..]
        .iter()
        .try_fold(p, |e, &i| nth_el_mut(e, i))
        .ok_or("paragraph path")?;
    // In the markup view the texts hold deleted text: the edit works on the final view.
    let view = View::of(p, expected)?;
    let shown_before = expected;
    let (new, hint) = view.edit(expected, new)?;
    let new = new.as_str();
    let expected = view.text.as_str();
    let ParaInfo {
        text: previous,
        links,
        ..
    } = inspect_in(p, expected, Mode::Tracked)?;
    if previous == new {
        return Err(ParaRefusal::NoChange.into());
    }
    // A `\n` in the new text is a line break (`w:br`, written by `text_run`): undoing the
    // removal of a soft break writes it back (F-w-edit WE3).
    // The caret is in the shown text: it places the change when that is the text edited.
    let exact = span
        .filter(|_| shown_before == expected)
        .and_then(|sp| span_change(&previous, new, sp));
    let (a, b, text) = match (exact, caret.filter(|_| shown_before == expected)) {
        (Some(x), _) => x,
        (None, Some(c)) => text_diff_at(&previous, new, c),
        (None, None) => text_diff(&previous, new),
    };
    if touches_link(&links, a, b) {
        return Err(ParaRefusal::Link.into());
    }
    // A picture is never typed: it comes back with its revision (undo), not as text.
    if text.contains(super::para_pictures::PIC_CH) {
        return Err(ParaRefusal::BadText.into());
    }
    // Typed at the edge of deleted text the markup view shows: on the side it was typed.
    let side = hint.filter(|&(f, _)| a == b && f == a).map(|(_, s)| s);
    // From here on the runs' text: one character per note reference.
    let fit = super::para_notes::fit_para(p, expected)?;
    let (a, b) = if a == b {
        let i = super::para_notes::insertion_at(&fit, &previous, new, a, &text)?;
        (i, i)
    } else {
        (
            super::para_notes::inner_at(&fit, a)?,
            super::para_notes::inner_at(&fit, b)?,
        )
    };
    // Backspace or Delete over a whole field (a page number) removes it, as over a picture.
    let b = if text.is_empty() {
        b - super::para_atoms::remove_page_fields(p, a, b)
    } else {
        b
    };
    let (chars, segs) = segments(p);
    let lt = LayoutText::of(p);
    let new = {
        let old: Vec<char> = lt.text.chars().collect();
        if old[a..b].contains(&super::para_notes::NOTE_CH) {
            // Deleting a note is not an edit of its paragraph's text.
            return Err(ParaRefusal::Note.into());
        }
        let mut t: String = old[..a].iter().collect();
        t.push_str(&text);
        t.extend(&old[b..]);
        t
    };
    let new = new.as_str();
    let atoms = super::para_atoms::atoms(p);
    let fields = atoms.field_texts(&chars);
    let ok = if a == b && text.is_empty() {
        // Nothing left to change (the removed field was the whole edit).
        true
    } else if lt.run_len == 0 {
        let run = text_run(base_rpr(p).as_ref(), new);
        // A paragraph whose text is all deleted: on the side of it the markup view typed at.
        match side.and_then(|s| super::para_tracked::deletion_edge(&atoms, 0, s)) {
            Some((at, after)) => {
                let container = super::text::at_path_mut(p, &at.path);
                let i = (at.index + usize::from(after)).min(container.children.len());
                container
                    .children
                    .insert(i, crate::verifier::xml::Node::El(run));
            }
            None => set_text(p, vec![run], None),
        }
        true
    } else if a == b {
        let r = lt.at(a);
        if atoms.touches_field(r, r) {
            return Err(ParaRefusal::Field.into());
        }
        super::para_tracked::check_range(&atoms, r, r)?;
        let at_deletion = side.and_then(|s| super::para_tracked::deletion_edge(&atoms, r, s));
        match at_deletion.or_else(|| atoms.edge(r)) {
            Some((at, after)) => {
                super::para_atoms::insert_beside(p, &segs, &at, after, r, &text);
                true
            }
            None => match super::para_notes::insert_at_note(p, r, &text) {
                Some(ok) => ok,
                None => match lt.char_at(0).filter(|_| a == 0 && lt.hides(0, 1)) {
                    // Typed at the shown start after hidden text (F-w-edit WE3): it goes
                    // before the first shown character, with that run's properties, not
                    // into the hidden run.
                    Some(first) => {
                        let shown: Vec<_> = segs
                            .iter()
                            .filter(|s| !lt.hides(s.start, s.start + s.len))
                            .cloned()
                            .collect();
                        insert_text(p, &shown, first, &text, false, None)
                    }
                    None => insert_text(p, &segs, r, &text, false, None),
                },
            },
        }
    } else {
        let (s, e) = lt
            .range(a, b)
            .ok_or(ParaRefusal::Unsupported("range-holds-break"))?;
        if atoms.touches_field(s, e) {
            return Err(ParaRefusal::Field.into());
        }
        super::para_tracked::check_range(&atoms, s, e)?;
        // Find and Replace leaves matches in a tracked insertion alone (WR1).
        if span.is_some() && atoms.revisions.iter().any(|r| s < r.end && e > r.start) {
            return Err(ParaRefusal::TrackedInside.into());
        }
        let emptied = if text.is_empty() {
            super::para_tracked::whole_revisions(&atoms, s, e)
        } else {
            Vec::new()
        };
        if lt.hides(s, e) {
            return Err(ParaRefusal::Unsupported("range-holds-hidden-text").into());
        }
        let ok = if chars[s..e].contains(&super::para_pictures::PIC_CH) {
            // Pictures in the range go first; the text around them is then replaced.
            let e = e - super::para_pictures::remove_in(p, s, e);
            let (_, segs) = segments(p);
            if s < e {
                replace_range(p, &segs, s, e, &text, false, None)
            } else if text.is_empty() {
                true
            } else if segs.is_empty() {
                let run = text_run(base_rpr(p).as_ref(), &text);
                set_text(p, vec![run], None);
                true
            } else {
                super::para_notes::insert_at_note(p, s, &text)
                    .unwrap_or_else(|| insert_text(p, &segs, s, &text, false, None))
            }
        } else {
            replace_range(p, &segs, s, e, &text, false, None)
        };
        for at in &emptied {
            super::para_tracked::drop_emptied(p, at);
        }
        ok
    };
    let after = super::para_atoms::atoms(p);
    if after.unbalanced || after.field_texts(&segments(p).0) != fields {
        return Err(ParaRefusal::Unsupported("edit-changed-a-field").into());
    }
    if !ok || LayoutText::of(p).text != new {
        return Err(ParaRefusal::Unsupported("edit-result-mismatch").into());
    }
    Ok(shown_before.to_string())
}

/// A refused edit, or a package error.
#[derive(Debug, Clone, PartialEq)]
pub enum ParaError {
    Refused(ParaRefusal),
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

impl From<&str> for ParaError {
    fn from(m: &str) -> Self {
        Self::Failed(m.to_string())
    }
}

#[cfg(test)]
#[path = "para_lines_tests.rs"]
mod lines_tests;
#[cfg(test)]
#[path = "para_edit_tests.rs"]
mod tests;
