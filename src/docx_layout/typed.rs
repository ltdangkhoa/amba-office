//! The lines of a paragraph while someone types in it, before the file has the text.
//!
//! A page that shows a typed letter cannot wait for the document to be written and laid out again.
//! A [`TypedBase`] keeps what one paragraph (or a few in a row) needs to be laid out alone, and
//! [`TypedBase::type_lines`] answers new texts with their lines. The answer is what the layout of
//! the written file will show: the texts go through the functions that write them, the reader of
//! the document reads the result, and the measuring is the one of the pages.
//!
//! * One text for one paragraph is typing. More texts than paragraphs is Enter, fewer is a
//!   join or text typed over a selection. Each new paragraph has the properties the split gives it.
//! * Any paragraph a page shows can be asked about: of the body, a table cell or a frame, and
//!   [`within`](target::within) its scope of a header, a footer, a text box or a note.
//! * Lengths are points. The left edge of the paragraph's box is x 0, the top of its first line y
//!   0. The page adds where the box stands: neither changes while someone types.
//! * Some things only the layout of all pages can tell: the numbers a field shows, how far text
//!   goes beside an object that may move, the width of a frame that has none. The lines are laid out
//!   as the paragraph stands on the pages shown, and [`TypedLines::exact`] is `false`.
//! * What the edit refuses is refused with its reason ([`TypedRefusal`]).
//!
//! Some things follow with the full layout only: the numbers of later list items, footnotes and
//! their numbers, where a page breaks, floating objects, shading, borders and change bars.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use super::drawing::{Float, FloatContent};
use super::floats::{band, exclusion, float_rect, Beside, Excl};
use super::flow::placeholder;
use super::frames::{fitted, is_frame, widest};
use super::lines::{
    join_page, LineBytes, LineEnding, PageLines, PieceSource, RecordedLines, Standing, TextLine,
    TextMap, TurnedText,
};
use super::measure::{measure_wrapped, para_gap, segment_count, Bands, Brk, MPara};
use super::notes::NoteKind;
use super::read::{self, Before, Block, DocModel, FieldKind, Inline, Para, Place, Section};
use super::styles::StyleSheet;
use super::{PagedDocument, StoryPara, STORY_BASE};
use crate::compose::Composed;
use crate::display::{encode, DisplayListBuilder, Rect};
use crate::docx::owner_format::FormatChange;
use crate::docx::para_edit::{ParaError, ParaRefusal};
use crate::docx::para_typed::{Held, Typing};
use crate::docx::target::{self, ParaScope};
use crate::docx::Document;
use crate::opc::EResult;
use crate::text::{FontLibrary, TextError};

/// The most paragraphs a [`TypedBase`] keeps. Of a longer selection it keeps the two ends.
pub const MAX_TYPED_PARAGRAPHS: usize = 16;
/// The most texts of one question: a page can wait for that many Enters to be written.
pub const MAX_TYPED_TEXTS: usize = 64;
/// The most characters the paragraphs or the texts have together. Longer ones take too long for one
/// key.
pub const MAX_TYPED_CHARS: usize = 50_000;
/// How far the height of a paragraph alone may be from that on its pages, points: the places on a
/// page are sums of rounded numbers.
const SAME_HEIGHT: f32 = 0.05;

/// A place in the texts of a [`TypedAsk`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypedPlace {
    /// The text, by index.
    pub text: usize,
    /// Characters of that text (Unicode scalar values, composed) before the place.
    pub offset: u32,
    /// At the end of a line that goes on in the next one: on this line, not on the next.
    pub before: bool,
}

/// Characters of one text of a [`TypedAsk`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypedRange {
    /// The text, by index.
    pub text: usize,
    /// The offset of the first one.
    pub start: u32,
    /// The offset after the last one.
    pub end: u32,
}

/// A page or column break that goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypedBreak {
    /// Its paragraph, by index in the paragraphs that are replaced.
    pub paragraph: usize,
    /// Its offset in the text that paragraph has now.
    pub offset: u32,
    /// The paragraph, which holds nothing else, goes too, and has no text in the question.
    pub drop: bool,
}

/// New texts for paragraphs of a document.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct TypedAsk {
    /// The first paragraph they replace: its index in the body, or in what
    /// [`within`](target::within) names.
    pub first: u32,
    /// How many they replace, at least one. Between the first and the last one there may be tables,
    /// whose paragraphs count: then the texts are what is left when all that is removed.
    pub count: u32,
    /// The texts of the paragraphs in their place, at least one.
    pub texts: Vec<String>,
    /// The caret, after what was typed. It also tells which of two equal characters is new, and so
    /// which format it takes.
    pub caret: TypedPlace,
    /// The format chosen for text typed next, and the characters that have it. An `end` after the
    /// last character of its text counts on through the texts after it: text typed behind a new
    /// paragraph mark is like the text before the mark.
    pub format: Option<(TypedRange, FormatChange)>,
    /// The characters an input method still composes.
    pub composing: Option<TypedRange>,
    /// The breaks that go.
    pub breaks: Vec<TypedBreak>,
    /// The page someone types on, from 0. A header is on many, each with its own number.
    pub page: Option<u32>,
    /// What the paragraphs that are replaced read now, as the page has them: all of them, or the
    /// first and the last one. A session answers [`TypedRefusal::Differs`] when the document has
    /// other texts there, and draws nothing.
    pub expected: Option<Vec<String>>,
    /// Where in the first of those texts a selection over several paragraphs began that was typed
    /// over. The texts do not tell: a typed letter can be the first one of the text that went, which
    /// had another format.
    pub cut: Option<u32>,
}

impl TypedAsk {
    /// `texts` in place of `count` paragraphs from `first` on, with the caret at `caret`.
    pub fn new(first: u32, count: u32, texts: Vec<String>, caret: TypedPlace) -> TypedAsk {
        TypedAsk {
            first,
            count,
            texts,
            caret,
            ..TypedAsk::default()
        }
    }

    /// With `change`, a run format, for the characters `range`.
    pub fn with_format(mut self, range: TypedRange, change: FormatChange) -> TypedAsk {
        self.format = Some((range, change));
        self
    }

    /// With the characters `range` being composed. They are laid out as typed text;
    /// [`TypedLines::composing`] says where a page underlines them.
    pub fn with_composing(mut self, range: TypedRange) -> TypedAsk {
        self.composing = Some(range);
        self
    }

    /// Without the page or column break `at`.
    pub fn without_break(mut self, at: TypedBreak) -> TypedAsk {
        self.breaks.push(at);
        self
    }

    /// As page `page` shows them.
    pub fn on_page(mut self, page: u32) -> TypedAsk {
        self.page = Some(page);
        self
    }

    /// In place of paragraphs that read `texts` ([`TypedAsk::expected`]).
    pub fn expecting(mut self, texts: Vec<String>) -> TypedAsk {
        self.expected = Some(texts);
        self
    }

    /// Typed over a selection that began at `offset` of the first paragraph ([`TypedAsk::cut`]).
    pub fn over_selection_from(mut self, offset: u32) -> TypedAsk {
        self.cut = Some(offset);
        self
    }
}

/// Where the caret stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct TypedCaret {
    /// The paragraph, by index in the texts.
    pub text: usize,
    /// The piece of [`TypedLines::lines`] it is in.
    pub piece: usize,
    /// The line of that piece.
    pub line: usize,
    /// The x.
    pub x: f32,
    /// The top of the line.
    pub top: f32,
    /// Its bottom.
    pub bottom: f32,
    /// Its baseline.
    pub baseline: f32,
    /// The caret stands at this place. Otherwise it is inside something with no place of its own
    /// (text from right to left, a letter with its accent) and the x is an estimate.
    pub exact: bool,
}

/// A picture in the text. The drawing leaves it out: the page has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct TypedPicture {
    /// The paragraph, by index in the texts.
    pub text: usize,
    /// The offset of its character.
    pub offset: u32,
    /// Where it is drawn.
    pub rect: Rect,
}

/// A piece of [`TypedLines::lines`]: a paragraph, or the part of it between two breaks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct TypedPart {
    /// The paragraph, by index in the texts.
    pub text: usize,
    /// It stands after a page or column break, where the page shows that part now: its y is
    /// counted on from the part before it, but nothing above moves it.
    pub after_break: bool,
    /// Its top.
    pub top: f32,
    /// The height of its lines.
    pub height: f32,
    /// The width of its box.
    pub width: f32,
}

/// The lines of new texts.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TypedLines {
    /// The text lines: one piece for each paragraph, and one more for each break in it. The
    /// paragraphs have the numbers of the page's fragments.
    pub lines: LineBytes,
    /// What each piece is.
    pub parts: Vec<TypedPart>,
    /// The pages of the written file have these lines, as long as they stand on the same page.
    /// Otherwise they are laid out as the pages are now, and the layout can still change them.
    pub exact: bool,
    /// The glyph runs, as [`crate::display::decode`] reads them.
    pub drawing: Vec<u8>,
    /// The letters of text drawn from right to left, which has no caret places between them, as
    /// [`RecordedLines::turned`] has them for a page.
    pub turned: Vec<TurnedText>,
    /// The caret.
    pub caret: TypedCaret,
    /// The composed characters, a box on each line.
    pub composing: Vec<Rect>,
    /// The pictures between them, in order.
    pub pictures: Vec<TypedPicture>,
    /// From the top of the first line, or of the first one after the last break, to where the next
    /// paragraph's first line starts.
    pub height: f32,
    /// The same of the paragraphs that are replaced, as the version asked about has them.
    pub height_before: f32,
}

impl TypedLines {
    /// How far what follows moves down. In a footer or a footnote, which stand on the bottom of the
    /// page, it is how far what is above moves up.
    pub fn grows(&self) -> f32 {
        self.height - self.height_before
    }

    /// The lines and the drawing as one answer ([`join_page`]).
    pub fn page(&self) -> Vec<u8> {
        join_page(&self.lines, &self.drawing)
    }
}

/// Why there are no lines for a text. The page waits for the full layout.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum TypedRefusal {
    /// The text cannot be written so: the edit refuses it with this reason.
    Edit(ParaRefusal),
    /// The paragraphs do not stand in one place: one is in a table, a frame or a note, and the
    /// other is not.
    Apart,
    /// The pages do not show them: the document was cut, or the text is hidden.
    NotShown,
    /// They do not read as paragraphs alone, or not as the question says ([`TypedAsk::expected`]).
    Differs,
    /// They are too many, or too long.
    TooLong,
}

impl TypedRefusal {
    /// A stable code.
    pub fn code(self) -> &'static str {
        match self {
            TypedRefusal::Edit(r) => r.code(),
            TypedRefusal::Apart => "typed_apart",
            TypedRefusal::NotShown => "typed_not_shown",
            TypedRefusal::Differs => "typed_differs",
            TypedRefusal::TooLong => "typed_too_long",
        }
    }

    /// The reason as a sentence.
    pub fn message(self) -> &'static str {
        match self {
            TypedRefusal::Edit(r) => r.message(),
            TypedRefusal::Apart => "The paragraphs do not stand in one place.",
            TypedRefusal::NotShown => "The pages do not show this paragraph.",
            TypedRefusal::Differs => "The paragraph cannot be read alone.",
            TypedRefusal::TooLong => "The paragraph is too long.",
        }
    }
}

/// Why there are no lines.
#[derive(Clone, Debug, PartialEq)]
pub enum TypedError {
    /// These texts cannot be laid out.
    NotAlone(TypedRefusal),
    /// The question names a paragraph, a text or an offset there is not, or the document could not
    /// be read.
    Failed(String),
}

impl std::fmt::Display for TypedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TypedError::NotAlone(r) => f.write_str(r.message()),
            TypedError::Failed(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for TypedError {}

impl From<TypedRefusal> for TypedError {
    fn from(r: TypedRefusal) -> TypedError {
        TypedError::NotAlone(r)
    }
}

impl From<ParaError> for TypedError {
    fn from(e: ParaError) -> TypedError {
        match e {
            ParaError::Refused(r) => TypedRefusal::Edit(r).into(),
            ParaError::Failed(m) => TypedError::Failed(m),
        }
    }
}

impl From<TextError> for TypedError {
    fn from(e: TextError) -> TypedError {
        TypedError::Failed(e.to_string())
    }
}

fn failed(what: &str) -> TypedError {
    TypedError::Failed(what.to_string())
}

fn composed(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    Composed::of(&chars).text.into_iter().collect()
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// The spacing of a paragraph, for the space between it and the next one.
#[derive(Clone, Debug)]
struct Spacing {
    before: f32,
    after: f32,
    style: Option<String>,
    contextual: bool,
}

impl Spacing {
    fn of(p: &Para) -> Spacing {
        Spacing {
            before: p.fmt.before,
            after: p.fmt.after,
            style: p.style.clone(),
            contextual: p.fmt.contextual,
        }
    }
}

/// What stands below a paragraph.
#[derive(Clone, Debug)]
enum Next {
    Paragraph(Spacing),
    /// A table, or the end of the document or of the cell.
    Other,
}

/// What paragraphs stand in: each has rules of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    /// The pages: text goes around objects, and breaks break.
    Body,
    Cell,
    Endnote,
    Footnote,
    /// A header, a footer, a text box or a frame.
    Box,
}

/// The numbers fields show: of the page, of the pages, of the pages of the section.
type Numbers = Arc<[String; 3]>;

/// What the page fields show on page `page`.
fn numbers(doc: &PagedDocument, page: u32, stands: Stands) -> Numbers {
    let shown = doc.pages.get(page as usize);
    let Some(p) = shown.filter(|_| stands != Stands::Footnote) else {
        let kinds = [
            FieldKind::Page,
            FieldKind::NumPages,
            FieldKind::SectionPages,
        ];
        return Arc::new(kinds.map(|k| placeholder(k, "")));
    };
    let own = doc.pages.iter().filter(|q| q.section == p.section).count();
    let all = doc.pages.len();
    Arc::new([p.number.clone(), all.to_string(), own.to_string()])
}

/// Where a part of a paragraph stands on its page.
#[derive(Clone, Debug)]
struct Spot {
    page: u32,
    /// Its column: the left edge and the width.
    col: (f32, f32),
    y: f32,
    /// The width its lines have.
    width: f32,
    /// It stands after a break: no text above moves it.
    fresh: bool,
    /// The pages show something there. Otherwise it is where the part before it stands.
    known: bool,
    /// What its lines keep clear of, but the objects in its own text.
    around: Vec<Excl>,
    numbers: Numbers,
}

/// A part of a paragraph on the pages: all of it between two breaks.
struct Shown {
    page: u32,
    /// The piece with its first line.
    rect: Rect,
    /// Of all its lines.
    height: f32,
    /// The bottom of its last line, when all are in one column.
    bottom: Option<f32>,
    /// The end of its characters.
    end: u32,
    beside: Option<Arc<Beside>>,
}

/// The parts of paragraph `id`, on page `page` or on all pages. A header row of a table is there
/// once for each page, and counted once.
fn shown(lines: &[RecordedLines], id: u32, page: Option<u32>) -> Vec<Shown> {
    let mut pieces: BTreeMap<(u32, usize), (u32, Standing<'_>)> = BTreeMap::new();
    for (i, lines) in lines.iter().enumerate() {
        let i = i as u32;
        if page.is_some_and(|p| p != i) {
            continue;
        }
        for piece in lines.stands(id) {
            pieces
                .entry((piece.segment, piece.line))
                .or_insert((i, piece));
        }
    }
    let mut out: Vec<Shown> = Vec::new();
    let mut last = None;
    for ((segment, _), (page, piece)) in pieces {
        let r = piece.rect;
        match out.last_mut().filter(|_| last == Some(segment)) {
            Some(part) => {
                part.height += r.h;
                part.end = piece.end;
                let below = part.page == page && part.rect.x == r.x && r.y >= part.rect.y;
                part.bottom = part.bottom.filter(|_| below).map(|_| r.y + r.h);
            }
            None => out.push(Shown {
                page,
                rect: r,
                height: r.h,
                bottom: Some(r.y + r.h),
                end: piece.end,
                beside: piece.beside.cloned(),
            }),
        }
        last = Some(segment);
    }
    out
}

impl Shown {
    fn spot(&self, doc: &PagedDocument, stands: Stands, fresh: bool) -> Spot {
        let beside = self.beside.as_deref();
        Spot {
            page: self.page,
            col: beside.map_or((self.rect.x, self.rect.w), |b| b.col),
            y: beside.map_or(self.rect.y, |b| b.y),
            width: self.rect.w,
            fresh,
            known: true,
            around: beside.map_or_else(Vec::new, |b| b.around.clone()),
            numbers: numbers(doc, self.page, stands),
        }
    }
}

/// A paragraph that is kept.
#[derive(Clone, Debug)]
struct Known {
    /// The height of each part and where it stands.
    parts: Vec<(f32, Spot)>,
    spacing: Spacing,
    /// The width its widest line takes, in a frame that is as wide as its text.
    widest: f32,
}

/// A frame that is as wide as its text.
#[derive(Clone, Copy, Debug)]
struct Fitted {
    /// The most it can be.
    limit: f32,
    /// What its paragraphs that are not kept take.
    others: f32,
}

/// A few paragraphs of one version of a document, kept to lay out what is typed in them.
///
/// It holds their elements and texts, the document's style sheet, list definitions with the
/// numbers counted so far and the relationships of their part. It holds neither the document, nor
/// its layout, nor its pictures.
#[derive(Debug)]
pub struct TypedBase {
    scope: ParaScope,
    first: u32,
    /// The number of the first one on the pages.
    id: u32,
    /// The page they are on, when others show them too.
    page: Option<u32>,
    held: Held,
    /// Only the first and the last one of so many are kept.
    ends_of: Option<u32>,
    /// The height of all of them then, when they stand in one column.
    whole: Option<f32>,
    /// The composed text of each.
    texts: Vec<String>,
    known: Vec<Known>,
    before: Before,
    styles: StyleSheet,
    /// Numbers of the notes referenced in them, or of the note they are in.
    labels: Vec<String>,
    section: Section,
    stands: Stands,
    fitted: Option<Fitted>,
    default_tab: f32,
    markup: bool,
    /// A paragraph mark right after a page break takes a line on the new page.
    marks_take_lines: bool,
    /// The first one starts the document or a cell.
    starts: bool,
    /// The last one ends a cell.
    ends_cell: bool,
    next: Next,
    /// Alone they have the lines they have on the pages.
    same: bool,
}

/// Paragraphs as they stand in the model.
struct Siblings<'a> {
    /// All, or the first and the last one.
    paras: Vec<&'a Para>,
    all: bool,
    starts: bool,
    ends_cell: bool,
    next: Option<&'a Block>,
    stands: Stands,
    frame: Option<Frame<'a>>,
}

/// A frame without a width.
#[derive(Clone, Copy)]
struct Frame<'a> {
    /// The number of the paragraph it is anchored in.
    host: Option<u32>,
    blocks: &'a [Block],
}

/// The number of a paragraph on the pages.
fn number(p: &Para) -> Option<u32> {
    p.id.or(p.sid.map(|s| STORY_BASE + s))
}

/// Paragraphs `first` to `last` in `blocks`, or in a cell, a text box or a frame below. `None` when
/// they are not in one of them.
fn siblings<'a>(
    blocks: &'a [Block],
    (first, last): (u32, u32),
    stands: Stands,
    frame: Option<Frame<'a>>,
    depth: usize,
) -> Option<Siblings<'a>> {
    let place = |id: u32| {
        let is = |b: &Block| matches!(b, Block::Para(p) if number(p) == Some(id));
        blocks.iter().position(is)
    };
    let para = |i: usize| match &blocks[i] {
        Block::Para(p) => Some(&**p),
        Block::Table(_) => None,
    };
    if let Some(from) = place(first) {
        let to = place(last).filter(|&to| to >= from)?;
        let all: Option<Vec<&Para>> = (from..=to).map(para).collect();
        let count = (last - first) as usize + 1;
        let all = all.filter(|a| a.len() == count && count <= MAX_TYPED_PARAGRAPHS);
        return Some(Siblings {
            all: all.is_some(),
            paras: match all {
                Some(all) => all,
                None => vec![para(from)?, para(to)?],
            },
            starts: from == 0 && matches!(stands, Stands::Body | Stands::Cell),
            ends_cell: stands == Stands::Cell && to + 1 == blocks.len(),
            next: blocks.get(to + 1),
            stands,
            frame,
        });
    }
    if depth > read::MAX_DEPTH {
        return None;
    }
    let ids = (first, last);
    blocks.iter().find_map(|b| match b {
        Block::Para(p) => p.inlines.iter().find_map(|i| match i {
            Inline::Float(f) => in_float(f, ids, number(p), depth + 1),
            _ => None,
        }),
        Block::Table(t) => {
            let mut cells = t.rows.iter().flat_map(|r| &r.cells);
            cells.find_map(|c| siblings(&c.blocks, ids, Stands::Cell, None, depth + 1))
        }
    })
}

fn in_float(f: &Float, ids: (u32, u32), host: Option<u32>, depth: usize) -> Option<Siblings<'_>> {
    match &f.content {
        FloatContent::TextBox(blocks, _) => {
            let frame = (f.w <= 0.0 && is_frame(f)).then_some(Frame { host, blocks });
            siblings(blocks, ids, Stands::Box, frame, depth)
        }
        FloatContent::Group(parts) => parts.iter().find_map(|p| {
            let text = p.text.as_deref()?;
            siblings(&text.0, ids, Stands::Box, None, depth)
        }),
        _ => None,
    }
}

/// [`siblings`] in the body, the headers and footers and the notes.
fn find(model: &DocModel, ids: (u32, u32)) -> Option<Siblings<'_>> {
    let body = siblings(&model.body, ids, Stands::Body, None, 0);
    let mut stories = model.stories.values();
    let mut notes = model.notes.iter();
    body.or_else(|| stories.find_map(|b| siblings(b, ids, Stands::Box, None, 0)))
        .or_else(|| {
            notes.find_map(|n| {
                let stands = match n.kind {
                    NoteKind::Foot => Stands::Footnote,
                    NoteKind::End => Stands::Endnote,
                };
                siblings(&n.blocks, ids, stands, None, 0)
            })
        })
}

/// Whether `s` is a paragraph of `scope`.
fn is_in(s: &StoryPara, scope: &ParaScope) -> bool {
    match scope {
        ParaScope::Body => false,
        ParaScope::Part(part) => s.note.is_none() && s.part.as_ref() == Some(part),
        ParaScope::TextBox { host, ordinal } => {
            s.part.is_none() && (s.host, s.ordinal) == (*host, *ordinal)
        }
        ParaScope::Note { part, id } => {
            s.part.as_ref() == Some(part) && s.note.as_ref() == Some(id)
        }
    }
}

/// The number on the pages of paragraph `first` of `scope` and the texts from it on, `count` of
/// them.
fn numbered(
    doc: &PagedDocument,
    scope: &ParaScope,
    (first, count): (u32, u32),
) -> Option<(u32, Vec<String>)> {
    let (at, count) = (first as usize, count as usize);
    if *scope == ParaScope::Body {
        let end = at.checked_add(count)?;
        return Some((first, doc.texts.get(at..end)?.to_vec()));
    }
    let starts = |s: &StoryPara| s.index == first && is_in(s, scope);
    let at = doc.stories.iter().position(starts)?;
    let paras = doc.stories.get(at..at.checked_add(count)?)?;
    let texts = paras.iter().filter(|s| is_in(s, scope));
    let texts: Vec<String> = texts.map(|s| s.text.clone()).collect();
    (texts.len() == count).then_some((STORY_BASE + at as u32, texts))
}

/// Paragraphs laid out one below the other.
struct Laid {
    parts: Vec<LaidPart>,
    /// The spacing of each paragraph and what its widest line takes in a frame.
    paras: Vec<(Spacing, f32)>,
    /// Where the lines after the last break start, and where they end.
    last: (f32, f32),
    /// The next paragraph starts a page.
    turned: bool,
    exact: bool,
}

struct LaidPart {
    /// Its paragraph.
    text: usize,
    lines: MPara,
    top: f32,
    spot: Spot,
    /// Its lines are drawn. A mark right after a page break is not.
    drawn: bool,
}

impl LaidPart {
    fn height(&self) -> f32 {
        match self.drawn {
            true => self.lines.height(),
            false => 0.0,
        }
    }
}

impl Laid {
    /// What is known of the paragraphs from now on.
    fn known(self) -> Vec<Known> {
        let paras = self.paras.into_iter().map(|(spacing, widest)| Known {
            parts: Vec::new(),
            spacing,
            widest,
        });
        let mut known: Vec<Known> = paras.collect();
        for part in self.parts {
            known[part.text].parts.push((part.height(), part.spot));
        }
        known
    }
}

impl TypedBase {
    /// Keeps the paragraphs `ask` replaces, of the document `package`. `doc` is its layout, with
    /// `lines` the text lines of the pages (those in [`PagedDocument::lines`], when they were not
    /// taken out of it). `markup` says whether that shows tracked changes. A paragraph of a header, a
    /// footer, a text box or a note is asked about [`within`](target::within) its scope.
    ///
    /// The document is read once for this, so it takes as long as its size asks for. Every
    /// [`type_lines`](Self::type_lines) after it takes the time of the paragraph.
    pub fn new(
        package: &[u8],
        (doc, lines): (&PagedDocument, &[RecordedLines]),
        ask: &TypedAsk,
        markup: bool,
        fonts: &FontLibrary,
    ) -> Result<TypedBase, TypedError> {
        if lines.len() != doc.pages.len() {
            return Err(failed("the layout has no text lines"));
        }
        let scope = target::current();
        let asked = (ask.first, ask.count);
        let known = numbered(doc, &scope, asked).filter(|_| ask.count > 0);
        let (id, texts) = known.ok_or_else(|| failed("no such paragraph"))?;
        let ids = (id, id + ask.count - 1);
        // The document is read as a whole, then edited in the scope that was asked for.
        let read = || -> EResult<_> {
            let mut file = Document::open(package.to_vec())?;
            let main = file.main.clone();
            let (model, place) = read::read_at(&mut file, &main, markup, fonts, id)?;
            Ok((file, model, place))
        };
        let read = target::within(&ParaScope::Body, read).map_err(TypedError::Failed)?;
        let (file, model, place) = read;
        let mut file = target::apply_ambient(file).map_err(TypedError::Failed)?;
        let Place { before, styles } = place.ok_or_else(|| failed("no such paragraph"))?;
        let found = find(&model, ids).ok_or(TypedRefusal::Apart)?;
        let last = ask.first + ask.count - 1;
        let held = match found.all {
            true => Held::take(&mut file, ask.first, ask.count as usize)?,
            false => Held::take_ends(&mut file, ask.first, last)?,
        };
        let ends = [&texts[0], &texts[texts.len() - 1]];
        let texts: Vec<String> = match found.all {
            true => texts.iter().map(|t| composed(t)).collect(),
            false => ends.iter().map(|t| composed(t)).collect(),
        };
        if texts.iter().map(|t| chars(t)).sum::<usize>() > MAX_TYPED_CHARS {
            return Err(TypedRefusal::TooLong.into());
        }

        // A header is on many pages.
        let page = match &scope {
            ParaScope::Part(_) => {
                let has = |l: &RecordedLines| l.stands(id).next().is_some();
                let first = || lines.iter().position(has).map(|i| i as u32);
                Some(ask.page.or_else(first).ok_or(TypedRefusal::NotShown)?)
            }
            _ => None,
        };
        let on_pages: Vec<Vec<Shown>> = match found.all {
            true => (ids.0..=ids.1).map(|i| shown(lines, i, page)).collect(),
            false => vec![shown(lines, ids.0, page), shown(lines, ids.1, page)],
        };
        if on_pages.iter().any(Vec::is_empty) {
            return Err(TypedRefusal::NotShown.into());
        }
        let stands = found.stands;
        let spots = |parts: &Vec<Shown>| {
            let spot = |(k, s): (usize, &Shown)| {
                let fresh = k > 0 && stands == Stands::Body;
                (s.height, s.spot(doc, stands, fresh))
            };
            parts.iter().enumerate().map(spot).collect::<Vec<_>>()
        };
        let refs = found.paras.iter().flat_map(|p| &p.inlines);
        let refs = refs.filter_map(|i| match i {
            Inline::NoteRef { note, .. } => Some(*note),
            _ => None,
        });
        let notes: Vec<usize> = before
            .note
            .map_or_else(|| refs.collect(), |note| vec![note]);
        let labels = notes.iter().filter_map(|&n| model.notes.get(n));
        let section = on_pages[0][0].page as usize;
        let section = doc.pages.get(section).map_or(0, |p| p.section as usize);
        let section = model.sections.get(section).or(model.sections.last());
        let mut base = TypedBase {
            scope,
            first: ask.first,
            id,
            page,
            held,
            ends_of: (!found.all).then_some(ask.count),
            whole: (!found.all).then(|| whole(&on_pages)).flatten(),
            texts,
            known: (found.paras.iter().zip(&on_pages))
                .map(|(p, parts)| Known {
                    parts: spots(parts),
                    spacing: Spacing::of(p),
                    widest: 0.0,
                })
                .collect(),
            labels: labels.map(|n| n.label.clone()).collect(),
            before,
            styles,
            section: section.cloned().unwrap_or_default(),
            stands,
            fitted: None,
            default_tab: model.default_tab,
            markup,
            marks_take_lines: model.split_break_mark,
            starts: found.starts,
            ends_cell: found.ends_cell,
            next: match found.next {
                Some(Block::Para(p)) => Next::Paragraph(Spacing::of(p)),
                _ => Next::Other,
            },
            same: true,
        };
        if let Some(frame) = found.frame {
            base.fit_frame(frame, (lines, page), &found.paras, fonts)?;
        }
        // Alone they have the lines they have on the pages, or the new ones are not certain either.
        let held = base.held.clone();
        let paras = base.paras(&held)?;
        for (k, on_page) in on_pages.iter().enumerate() {
            let alone = base.lay(&paras[k..=k], k..k + 1, fonts)?;
            let drawn: Vec<&LaidPart> = alone.parts.iter().filter(|p| p.drawn).collect();
            let as_shown = |(a, b): (&&LaidPart, &Shown)| {
                let end = a.lines.lines.last().map_or(0, |l| l.chars.1);
                (a.lines.height() - b.height).abs() <= SAME_HEIGHT && end == b.end
            };
            base.same &= drawn.len() == on_page.len() && drawn.iter().zip(on_page).all(as_shown);
            if let Some(next) = base.known.get_mut(k + 1).filter(|_| alone.turned) {
                next.parts[0].1.fresh = true;
            }
            base.known.splice(k..k + 1, alone.known());
        }
        Ok(base)
    }

    /// Notes how wide the paragraphs of a frame without a width are.
    fn fit_frame(
        &mut self,
        frame: Frame<'_>,
        (lines, page): (&[RecordedLines], Option<u32>),
        kept: &[&Para],
        fonts: &FontLibrary,
    ) -> Result<(), TypedError> {
        let host = frame.host.map(|id| shown(lines, id, page));
        let Some(limit) = host.and_then(|h| h.first().map(|s| s.rect.w)) else {
            return Ok(());
        };
        let mut others = 0.0f32;
        for b in frame.blocks {
            others = match b {
                Block::Table(_) => limit,
                Block::Para(p) if kept.iter().any(|k| std::ptr::eq(*k, &**p)) => others,
                Block::Para(p) => others.max(self.widest(p, limit, fonts)?),
            };
        }
        self.fitted = Some(Fitted { limit, others });
        for (known, p) in kept.iter().enumerate() {
            self.known[known].widest = self.widest(p, limit, fonts)?;
        }
        Ok(())
    }

    /// The width the widest line of `p` takes, `limit` at most.
    fn widest(&self, p: &Para, limit: f32, fonts: &FontLibrary) -> Result<f32, TypedError> {
        let spot = self.known.first().and_then(|k| k.parts.first());
        let numbers = &spot.ok_or_else(|| failed("no such paragraph"))?.1.numbers;
        let mut w = 0.0f32;
        for segment in 0..segment_count(p) {
            w = w.max(widest(&self.measure(
                (p, segment),
                limit,
                numbers,
                None,
                fonts,
            )?));
        }
        Ok(w)
    }

    /// Whether it has the paragraphs `ask` replaces, as its page shows them.
    pub fn covers(&self, ask: &TypedAsk) -> bool {
        let page = match (self.page, ask.page) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        };
        page && self.scope == target::current() && self.replaced(ask).is_some()
    }

    /// Which of the kept paragraphs `ask` replaces.
    fn replaced(&self, ask: &TypedAsk) -> Option<Range<usize>> {
        if let Some(count) = self.ends_of {
            return ((ask.first, ask.count) == (self.first, count)).then_some(0..self.held.len());
        }
        let at = ask.first.checked_sub(self.first)? as usize;
        let end = at.checked_add(ask.count as usize)?;
        (at < end && end <= self.held.len()).then_some(at..end)
    }

    /// Whether it has the paragraphs `ask` replaces, with these texts: of all of them, or of the
    /// first and the last one.
    pub fn reads(&self, ask: &TypedAsk, texts: &[&str]) -> bool {
        let Some(at) = self.replaced(ask).filter(|_| self.covers(ask)) else {
            return false;
        };
        let known = &self.texts[at];
        let ends = [&known[0], &known[known.len() - 1]];
        let known: Vec<&String> = match (texts.len(), known.len()) {
            (2, 3..) => ends.to_vec(),
            _ => known.iter().collect(),
        };
        known.len() == texts.len() && known.iter().zip(texts).all(|(a, b)| **a == composed(b))
    }

    /// The paragraphs it has: the first one, and how many.
    pub fn paragraphs(&self) -> (u32, u32) {
        let count = self.ends_of.unwrap_or(self.held.len() as u32);
        (self.first, count)
    }

    /// The space between a paragraph and what is below it.
    fn gap(&self, above: &Spacing, below: &Next) -> f32 {
        let Next::Paragraph(below) = below else {
            return above.after;
        };
        let stacked = matches!(self.stands, Stands::Box | Stands::Footnote);
        let same = above.style == below.style && !stacked;
        let kept = |space: f32, contextual: bool| match contextual && same {
            true => 0.0,
            false => space,
        };
        para_gap(
            kept(above.after, above.contextual),
            kept(below.before, below.contextual),
        )
    }

    /// The paragraphs of `held` as the document reads them.
    fn paras(&mut self, held: &Held) -> Result<Vec<Para>, TypedError> {
        let body = held.body();
        let first = (self.id < STORY_BASE).then_some(self.id);
        let read = (self.before).read(&body, first, &mut self.styles, &self.labels, self.markup);
        let mut paras = read.unwrap_or_default();
        if paras.len() != held.len() {
            return Err(TypedRefusal::Differs.into());
        }
        // Automatic space goes at the ends of a story.
        if let Some(p) = paras
            .first_mut()
            .filter(|p| self.starts && p.fmt.before_auto)
        {
            p.fmt.before = 0.0;
        }
        if let Some(p) = (paras.last_mut()).filter(|p| self.ends_cell && p.fmt.after_auto) {
            p.fmt.after = 0.0;
        }
        for p in &mut paras {
            p.text_map = TextMap::of(&p.inlines);
        }
        Ok(paras)
    }

    /// Part `segment` of `p`.
    fn measure(
        &self,
        (p, segment): (&Para, usize),
        width: f32,
        numbers: &Numbers,
        bands: Option<Bands<'_>>,
        fonts: &FontLibrary,
    ) -> Result<MPara, TextError> {
        let field = |kind: FieldKind, _: &str| {
            let k = match kind {
                FieldKind::Page => 0,
                FieldKind::NumPages => 1,
                FieldKind::SectionPages => 2,
            };
            numbers[k].clone()
        };
        measure_wrapped(fonts, p, segment, width, self.default_tab, &field, bands)
    }

    /// Lays out `paras` in the place of the kept paragraphs `replaced`.
    fn lay(
        &self,
        paras: &[Para],
        replaced: Range<usize>,
        fonts: &FontLibrary,
    ) -> Result<Laid, TypedError> {
        let old = self.known[replaced.clone()].iter();
        let mut spots = old.flat_map(|k| &k.parts).map(|p| &p.1);
        let mut spot = match spots.next() {
            Some(spot) => spot.clone(),
            None => return Err(failed("no such paragraph")),
        };
        let mut breaks = spots.filter(|s| s.fresh);
        let mut out = Laid {
            parts: Vec::new(),
            paras: Vec::new(),
            last: (0.0, 0.0),
            turned: false,
            exact: self.same && self.fitted.is_none(),
        };
        let mut frame = None;
        if let Some(f) = self.fitted {
            let mut w = f.others;
            for (k, known) in self.known.iter().enumerate() {
                if !replaced.contains(&k) {
                    w = w.max(known.widest);
                }
            }
            for p in paras {
                let own = self.widest(p, f.limit, fonts)?;
                out.paras.push((Spacing::of(p), own));
                w = w.max(own);
            }
            frame = Some(fitted(w, f.limit).max(1.0));
        } else {
            out.paras
                .extend(paras.iter().map(|p| (Spacing::of(p), 0.0)));
        }

        let (mut y, mut start) = (0.0f32, 0.0f32);
        for (text, p) in paras.iter().enumerate() {
            if text > 0 {
                let (above, below) = (&out.paras[text - 1].0, &out.paras[text].0);
                y += self.gap(above, &Next::Paragraph(below.clone()));
            }
            out.exact &= !p.has_fields();
            let count = segment_count(p);
            for segment in 0..count {
                let breaks_here = segment > 0 && self.stands == Stands::Body;
                if std::mem::take(&mut out.turned) || breaks_here {
                    spot = breaks.next().cloned().unwrap_or(Spot {
                        fresh: true,
                        known: false,
                        around: Vec::new(),
                        ..spot
                    });
                    start = y;
                } else if text > 0 || segment > 0 {
                    spot.fresh = false;
                }
                let here = spot.y + (y - start);
                let own = Spot {
                    y: here,
                    ..spot.clone()
                };
                let width = frame.unwrap_or(spot.width);
                let mut lines = self.measure((p, segment), width, &spot.numbers, None, fonts)?;
                let bare = breaks_here && segment + 1 == count && !self.marks_take_lines;
                if bare && lines.break_before == Brk::Page && lines.is_bare_mark() {
                    // It stays beside the break, and the next paragraph starts the page.
                    out.turned = true;
                    out.parts.push(LaidPart {
                        text,
                        lines,
                        top: y,
                        spot: own,
                        drawn: false,
                    });
                    continue;
                }
                out.exact &= spot.known;
                if self.stands == Stands::Body {
                    for f in &lines.floats {
                        let rect = float_rect(f, &self.section, spot.col, here);
                        spot.around.extend(exclusion(f, rect));
                    }
                }
                let (left, right) = (spot.col.0, spot.col.0 + spot.col.1);
                let beside =
                    |e: &Excl| e.rect.bottom() > here && e.rect.x < right && e.rect.right() > left;
                if spot.around.iter().any(beside) {
                    out.exact = false;
                    let bands = |a: f32, b: f32| band(&spot.around, spot.col, here, a, b);
                    let at = (p, segment);
                    lines = self.measure(at, width, &spot.numbers, Some(&bands), fonts)?;
                }
                let top = y;
                y += lines.height();
                out.parts.push(LaidPart {
                    text,
                    lines,
                    top,
                    spot: own,
                    drawn: true,
                });
            }
        }
        if out.turned {
            start = y;
        }
        out.last = (start, y);
        Ok(out)
    }

    /// The lines of the texts of `ask`. Nothing that is kept changes.
    pub fn type_lines(
        &mut self,
        ask: &TypedAsk,
        fonts: &FontLibrary,
    ) -> Result<TypedLines, TypedError> {
        let (_, _, laid, at) = self.typed(ask, fonts)?;
        // The kept paragraphs can start above the ones that are asked about.
        let id = self.id + at.start as u32;
        let below = self.below(at.end);
        let before = self.height(at.clone(), &below);
        let above = laid.paras.last().map(|p| &p.0);
        let (start, end) = laid.last;
        let height = end - start + above.map_or(0.0, |s| self.gap(s, &below));
        // What was in several columns is drawn in the first one, and what is below moves in each.
        let mut spots = self.known[at].iter().flat_map(|k| &k.parts).map(|p| &p.1);
        let mut one = spots.next().map(|s| (s.page, s.col.0));
        let in_one = spots.all(|s| {
            let now = Some((s.page, s.col.0));
            let stays = s.fresh || now == one;
            one = now;
            stays
        });
        let ends = self.ends_of.is_none() || self.whole.is_some();
        let exact = laid.exact && in_one && ends && !ask.breaks.iter().any(|b| b.drop);
        answer(ask, id, &laid, (height, before), exact)
    }

    /// Takes over the texts of `ask`, which were written: from now on this is the base for the
    /// version the write gave the file.
    pub fn follow(&mut self, ask: &TypedAsk, fonts: &FontLibrary) -> Result<(), TypedError> {
        let (held, texts, laid, at) = self.typed(ask, fonts)?;
        if held.len() > MAX_TYPED_PARAGRAPHS {
            return Err(TypedRefusal::TooLong.into());
        }
        let below = self.below(at.end);
        let before = self.height(at.clone(), &below);
        let above = laid.paras.last().map(|p| &p.0);
        let (start, end) = laid.last;
        let grown = end - start + above.map_or(0.0, |s| self.gap(s, &below)) - before;
        let rest = self.known[at.end..].iter_mut().flat_map(|k| &mut k.parts);
        for (_, spot) in rest.take_while(|p| !p.1.fresh) {
            spot.y += grown;
        }
        self.known.splice(at.clone(), laid.known());
        self.texts.splice(at, texts);
        self.held = held;
        (self.ends_of, self.whole) = (None, None);
        Ok(())
    }

    /// What stands below the paragraph before index `end`.
    fn below(&self, end: usize) -> Next {
        match self.known.get(end) {
            Some(known) => Next::Paragraph(known.spacing.clone()),
            None => self.next.clone(),
        }
    }

    /// The height of the paragraphs `of` as they are, from the last break on, down to what is below.
    fn height(&self, of: Range<usize>, below: &Next) -> f32 {
        let mut y = 0.0;
        let mut above: Option<&Spacing> = None;
        for known in &self.known[of] {
            if let Some(above) = above {
                y += self.gap(above, &Next::Paragraph(known.spacing.clone()));
            }
            for (height, spot) in &known.parts {
                y = if spot.fresh { *height } else { y + height };
            }
            above = Some(&known.spacing);
        }
        self.whole.unwrap_or(y) + above.map_or(0.0, |s| self.gap(s, below))
    }

    /// The kept paragraphs with the texts of `ask` written, these texts, their lines, and which
    /// paragraphs they replace.
    #[allow(clippy::type_complexity)]
    fn typed(
        &mut self,
        ask: &TypedAsk,
        fonts: &FontLibrary,
    ) -> Result<(Held, Vec<String>, Laid, Range<usize>), TypedError> {
        let at = self.replaced(ask).filter(|_| self.covers(ask));
        let at = at.filter(|_| !ask.texts.is_empty());
        let at = at.ok_or_else(|| failed("no such paragraph"))?;
        let texts: Vec<String> = ask.texts.iter().map(|t| composed(t)).collect();
        if texts.len() > MAX_TYPED_TEXTS
            || texts.iter().map(|t| chars(t)).sum::<usize>() > MAX_TYPED_CHARS
        {
            return Err(TypedRefusal::TooLong.into());
        }
        let fits = |text: usize, start: u32, end: u32| {
            start <= end && (texts.get(text)).is_some_and(|t| end as usize <= chars(t))
        };
        let format = ask.format.as_ref();
        let behind = |k: usize| texts.iter().skip(k).map(|t| chars(t)).sum::<usize>();
        let formats = |r: TypedRange| {
            fits(r.text, r.start, r.start) && r.start <= r.end && r.end as usize <= behind(r.text)
        };
        if !fits(ask.caret.text, 0, ask.caret.offset)
            || !(ask.composing).is_none_or(|r| fits(r.text, r.start, r.end))
            || !format.is_none_or(|f| formats(f.0))
            || ask.breaks.iter().any(|b| b.paragraph >= at.len())
        {
            return Err(failed("no such place in the text"));
        }
        let breaks = ask.breaks.iter();
        let breaks = breaks.map(|b| (b.paragraph, b.offset as usize, b.drop));
        let breaks: Vec<(usize, usize, bool)> = breaks.collect();
        let typing = Typing {
            first: at.start,
            expected: &self.texts[at.clone()],
            texts: &texts,
            caret: Some((ask.caret.text, ask.caret.offset as usize)),
            cut: ask.cut.map(|c| c as usize),
            format: format
                .filter(|(r, _)| r.start < r.end)
                .map(|(r, change)| (r.text, r.start as usize, r.end as usize, change)),
            breaks: &breaks,
        };
        let styles = &mut self.styles;
        let held = self.held.typed(&typing, styles)?;
        let paras = self.paras(&held)?;
        let new = &paras[at.start..at.start + texts.len()];
        let laid = self.lay(new, at.clone(), fonts)?;
        Ok((held, texts, laid, at))
    }
}

/// The height of all that stands from the first of `paras` to the last one, when that is in one
/// column.
fn whole(paras: &[Vec<Shown>]) -> Option<f32> {
    let [first, .., last] = paras else {
        return None;
    };
    let (first, last) = (first.first()?, last.last()?);
    let bottom = first.bottom.and(last.bottom)?;
    let below = (first.page, first.rect.x) == (last.page, last.rect.x);
    (below && bottom > first.rect.y).then_some(bottom - first.rect.y)
}

fn answer(
    ask: &TypedAsk,
    id: u32,
    laid: &Laid,
    (height, height_before): (f32, f32),
    exact: bool,
) -> Result<TypedLines, TypedError> {
    let drawn: Vec<&LaidPart> = laid.parts.iter().filter(|p| p.drawn).collect();
    let part = |p: &&LaidPart| TypedPart {
        text: p.text,
        after_break: p.spot.fresh && p.top > 0.0,
        top: p.top,
        height: p.lines.height(),
        width: p.lines.width,
    };
    let parts: Vec<TypedPart> = drawn.iter().map(part).collect();
    let size = |of: fn(&TypedPart) -> f32| parts.iter().map(of).fold(1.0, f32::max);
    let (width, bottom) = (size(|p| p.width), size(|p| p.top + p.height));
    let mut recorded = RecordedLines::default();
    let mut b = DisplayListBuilder::new(width, bottom);
    let mut pictures = Vec::new();
    for (part, p) in drawn.iter().zip(&parts) {
        let m = &part.lines;
        let n = m.lines.len();
        let line_top = p.top + m.lines.first().map_or(0.0, |l| l.top);
        let source = PieceSource::of(m, 0, n, 0.0, line_top);
        let objects = super::paint::line_objects(m, 0, n, 0.0, line_top);
        for (o, at) in objects.iter().zip(source.objects()) {
            pictures.push(TypedPicture {
                text: p.text,
                offset: at,
                rect: Rect::new(o.x0, o.top, o.x1 - o.x0, o.baseline - o.top),
            });
        }
        let rect = Rect::new(0.0, p.top, p.width, p.height);
        recorded.push(id + p.text as u32, rect, (None, None), source);
        let mut text = m.clone();
        for l in &mut text.lines {
            l.objects.clear();
        }
        for (i, l) in m.lines.iter().enumerate() {
            super::paint::draw_line(&mut b, &text, i, 0.0, p.top + l.top, &Default::default());
        }
    }
    let lines = recorded.encoded().ok_or_else(|| failed("no lines"))?;
    let page = lines.decode().map_err(|e| failed(&e.to_string()))?;
    let of = Pieces {
        page: &page,
        parts: &parts,
        turned: recorded.turned(),
    };
    Ok(TypedLines {
        caret: of.caret(ask.caret).ok_or_else(|| failed("no caret"))?,
        composing: ask.composing.map_or_else(Vec::new, |r| of.boxes(r)),
        lines: lines.clone(),
        turned: recorded.turned().to_vec(),
        parts,
        exact,
        drawing: encode(&b.finish()),
        pictures,
        height,
        height_before,
    })
}

/// The lines of an answer.
struct Pieces<'a> {
    page: &'a PageLines,
    parts: &'a [TypedPart],
    turned: &'a [TurnedText],
}

impl Pieces<'_> {
    /// The lines of text `text`: the piece, the index there and the line.
    fn lines(&self, text: usize) -> Vec<(usize, usize, &TextLine)> {
        let pieces = self.page.pieces.iter().zip(self.parts).enumerate();
        let own = pieces.filter(|(_, (_, part))| part.text == text);
        own.flat_map(|(k, (piece, _))| {
            let lines = piece.lines.iter().enumerate();
            lines.map(move |(i, l)| (k, i, l))
        })
        .collect()
    }

    /// The x of `offset` on `line`, line `i` of piece `piece`, and whether a caret stands exactly
    /// there.
    fn x_at(&self, (piece, i, line): (usize, usize, &TextLine), offset: u32) -> (f32, bool) {
        let left = line.places.iter().take_while(|p| p.offset <= offset).last();
        let Some(left) = left.or(line.places.first()) else {
            return (0.0, false);
        };
        if left.offset == offset {
            return (left.x, true);
        }
        let inside = |t: &&TurnedText| {
            (t.piece as usize, t.line as usize) == (piece, i) && t.start < offset && offset < t.end
        };
        let Some(part) = self.turned.iter().find(inside) else {
            return (left.x, false);
        };
        let start = line.places.iter().find(|p| p.offset == part.start);
        let mut x = start.map_or(left.x, |p| p.x);
        for l in &part.letters {
            if l.offset == offset {
                // A caret before a letter that reads from right to left stands on its right.
                return (x + if l.right_to_left { l.width } else { 0.0 }, false);
            }
            x += l.width;
        }
        (left.x, false)
    }

    fn caret(&self, place: TypedPlace) -> Option<TypedCaret> {
        let lines = self.lines(place.text);
        let on = |(_, _, l): &&(usize, usize, &TextLine)| {
            let goes_on = matches!(l.ending, LineEnding::Wrap | LineEnding::PageBreak);
            place.offset < l.end || (place.offset == l.end && place.before && goes_on)
        };
        let &at = lines.iter().find(on).or(lines.last())?;
        let (piece, line, l) = at;
        let (x, exact) = self.x_at(at, place.offset);
        Some(TypedCaret {
            text: place.text,
            piece,
            line,
            x,
            top: l.top,
            bottom: l.bottom,
            baseline: l.baseline,
            exact,
        })
    }

    /// The boxes of characters `r`, one on each line.
    fn boxes(&self, r: TypedRange) -> Vec<Rect> {
        let mut out = Vec::new();
        for at in self.lines(r.text) {
            let l = at.2;
            let (from, to) = (r.start.max(l.start), r.end.min(l.end));
            if from >= to {
                continue;
            }
            // Text from right to left ends on the left of where it starts.
            let edges = (from..=to).map(|offset| self.x_at(at, offset).0);
            let (left, right) = edges.fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
            out.push(Rect::new(left, l.top, right - left, l.bottom - l.top));
        }
        out
    }
}
