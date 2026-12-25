//! The text lines of a page, for an editor: where each drawn line stands, which characters are
//! on it, and every place a caret can take on it. They are taken from the layout itself, so a
//! caret, a click or a selection needs no second calculation of the text's geometry.
//!
//! [`super::LayoutOptions::lines`] records them, and [`super::PagedDocument::lines`] has one entry
//! per page: what its lines are made of ([`RecordedLines`]). [`RecordedLines::encoded`] builds them
//! as bytes ([`LineBytes`]) for the pages somebody asks for.
//!
//! * Lengths and places are page points, as in the page's display list.
//! * Offsets count the characters (Unicode scalar values) of the paragraph's composed (NFC) text
//!   without its list label, as an edit names them. Text shown in capitals and the number a
//!   field shows are mapped back to the text: `ß` shown as `SS` has no caret place in its middle,
//!   and neither has a page number with more or fewer digits than the file has for it, nor the
//!   number of a footnote or an endnote, which an edit never cuts.
//! * A tab, an inline picture and the spaces at the end of a wrapped line are characters with
//!   places like any other.
//! * Text no edit can name (a drawing's own labels, for example) has no lines.
//!
//! Copying gives the text as shown: `TIẾNG` for text in capitals, the number a field shows. That
//! text is in the glyph runs of the page's display list only. The paragraph's text has the
//! letters and the field's number of the file, whichever offsets cut it. So a copy takes the
//! selection's ends from the places here, and for text in capitals and fields the characters of
//! the glyph runs between them. Tabs and line breaks are not in the runs: they come from the
//! paragraph's text, at these offsets.
//!
//! Limits:
//!
//! * Text written right to left has a place at both ends of each part drawn as one, but none
//!   between its letters: the layout places letters left to right, and a viewer draws them the
//!   other way. A closing bracket, a percent sign or a currency sign that is drawn with such text
//!   belongs to its part. The offset grows from the left end to the right end.
//!   [`TextLine::gaps`] says that a line has such text, and [`RecordedLines::turned`] has the letters
//!   between, with an estimate of where they stand.
//! * An emoji whose parts have different formatting has a place between them.
//! * A letter whose accent stands after a page or column break counts as before the break.

mod codec;
mod offsets;
mod recorded;
mod single;
mod turned;

use std::cell::OnceCell;
use std::ops::Range;

use serde::{Deserialize, Serialize};

pub use codec::{join_page, LineBytes, LineError};
pub(crate) use offsets::{map_texts, TextMap, TextOffsets};
pub use recorded::RecordedLines;
pub(crate) use recorded::{PieceSource, Standing};
pub use turned::{TurnedLetter, TurnedText};

use super::measure::LineBox;
use crate::color::Rgba;
use crate::display::{css_font, Rect};
use crate::text::{
    rtl, DecorationKind, GlyphSpan, LaidParagraph, Line, LineEnd, ResolvedFont, RunStyle, SpanKind,
};

/// The text lines of one page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PageLines {
    /// The looks of the text, named by index ([`StyleRun::style`]).
    pub styles: Vec<LineStyle>,
    /// The paragraphs on the page: one piece for each of its fragments, in the same order, those
    /// of the body first.
    pub pieces: Vec<TextPiece>,
}

/// How text looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LineStyle {
    /// The CSS font, as the display list names it.
    pub font: String,
    /// The font size, points.
    pub size: f32,
    /// How far the text stands below the line's baseline (negative: raised), points.
    pub shift: f32,
    /// The colour.
    pub color: Rgba,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
    /// Its letters are drawn as capitals: a line has the letters of the file, so who draws them
    /// has to change them (`ß` to `SS`, which has no caret place inside).
    pub caps: bool,
    /// As [`caps`](Self::caps), in small capitals: `font` and `size` are the smaller ones already.
    pub small_caps: bool,
}

/// Whether a run is drawn in capitals, and in small ones.
pub(crate) type Capitals = (bool, bool);

/// The lines of a paragraph, or of the part of it in one column of the page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TextPiece {
    /// The paragraph, as [`super::ParagraphFragment::paragraph`] counts.
    pub paragraph: u32,
    /// The box of the lines: the column's or cell's width.
    pub rect: Rect,
    /// In a table cell: the cell's box on this page inside its border lines.
    pub cell: Option<Rect>,
    /// In a text box: the box on this page. What reaches out of it is not drawn.
    pub clip: Option<Rect>,
    /// The lines, top to bottom.
    pub lines: Vec<TextLine>,
}

/// Why a line ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineEnding {
    /// The next word did not fit. The offset at the end is also the first one of the next line.
    Wrap,
    /// A line break. It is the line's last character, and the last caret place is before it.
    Break,
    /// A page or column break inside the paragraph. It is no character of the text,
    /// and the paragraph's last line ends so when nothing follows the break.
    PageBreak,
    /// The end of the paragraph.
    #[default]
    End,
}

/// One drawn line.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TextLine {
    /// The offset of the first character.
    pub start: u32,
    /// The offset after the last character (spaces at a wrap and a line break included).
    pub end: u32,
    /// Why it ends.
    pub ending: LineEnding,
    /// The top of the line, spacing included.
    pub top: f32,
    /// The bottom of the line.
    pub bottom: f32,
    /// The baseline.
    pub baseline: f32,
    /// How far the text's fonts reach above the baseline; the height of the tallest picture on a
    /// line with pictures alone.
    pub ascent: f32,
    /// How far they reach below it.
    pub descent: f32,
    /// The list label, on the paragraph's first line.
    pub label: Option<LineLabel>,
    /// The caret places, left to right, at least one. The offsets grow from one to the next, and
    /// the x never gets smaller.
    pub places: Vec<CaretPlace>,
    /// Places are missing, because the line has text drawn from right to left: two places with
    /// more than one character between them can be the ends of such text.
    pub gaps: bool,
    /// The looks of the characters in order, without pictures. A line without text has one run
    /// of no length: the look of text typed there.
    pub styles: Vec<StyleRun>,
}

/// The number or bullet in front of a list item. It is no part of the paragraph's text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LineLabel {
    /// As drawn, with the tab or space after it.
    pub text: String,
    /// Its left edge.
    pub x0: f32,
    /// Where the paragraph's text starts.
    pub x1: f32,
    /// Its look: an index of [`PageLines::styles`].
    pub style: u32,
}

/// A place a caret can take: before the character at `offset`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CaretPlace {
    /// The offset in the paragraph's text.
    pub offset: u32,
    /// The x on the page.
    pub x: f32,
}

/// Characters that look alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleRun {
    /// The offset of the first one.
    pub start: u32,
    /// The offset after the last one.
    pub end: u32,
    /// An index of [`PageLines::styles`].
    pub style: u32,
}

impl Default for LineStyle {
    /// Black, without a font.
    fn default() -> LineStyle {
        LineStyle {
            font: String::new(),
            size: 0.0,
            shift: 0.0,
            color: Rgba::BLACK,
            underline: false,
            strike: false,
            caps: false,
            small_caps: false,
        }
    }
}

impl LineStyle {
    /// The look of text typed with `style`, which `font` serves.
    pub(crate) fn of_run(
        style: &RunStyle,
        font: &ResolvedFont,
        (caps, small_caps): Capitals,
    ) -> LineStyle {
        let size = style.effective_size();
        LineStyle {
            font: css_font(font, size),
            size,
            shift: -style.rise(),
            color: style.color,
            underline: style.underline,
            strike: style.strike,
            caps,
            small_caps,
        }
    }
}

/// The looks of the spans of a paragraph the text engine laid out.
struct Looks<'a> {
    laid: &'a LaidParagraph,
    /// For each run whether it is underlined and struck through, once a span asks.
    runs: OnceCell<Vec<(bool, bool)>>,
    /// Of the runs of `laid`; empty when none is in capitals.
    capitals: &'a [Capitals],
}

/// Whether `sp` is underlined and struck through.
fn decorated(sp: &GlyphSpan) -> (bool, bool) {
    let has = |kind| sp.decorations.iter().any(|d| d.kind == kind);
    (has(DecorationKind::Underline), has(DecorationKind::Strike))
}

impl<'a> Looks<'a> {
    /// `capitals`: of the runs of the whole paragraph, the last of which `laid` has.
    fn new(laid: &'a LaidParagraph, capitals: &'a [Capitals]) -> Looks<'a> {
        let before = capitals.len().saturating_sub(laid.run_ranges.len());
        Looks {
            laid,
            runs: OnceCell::new(),
            capitals: &capitals[before..],
        }
    }

    fn of_run(&self, run: usize) -> (bool, bool) {
        let runs = self.runs.get_or_init(|| {
            let mut runs = Vec::new();
            for sp in self.laid.lines.iter().flat_map(|l| &l.spans) {
                if runs.len() <= sp.run {
                    runs.resize(sp.run + 1, (false, false));
                }
                let (known, own) = (&mut runs[sp.run], decorated(sp));
                *known = (known.0 || own.0, known.1 || own.1);
            }
            runs
        });
        runs.get(run).copied().unwrap_or_default()
    }

    fn of(&self, sp: &GlyphSpan) -> LineStyle {
        // Spaces at the end of a line have no underline of their own: their run tells.
        let (underline, strike) = match sp.text.chars().all(char::is_whitespace) {
            true => self.of_run(sp.run),
            false => decorated(sp),
        };
        let (caps, small_caps) = self.capitals.get(sp.run).copied().unwrap_or_default();
        LineStyle {
            font: sp.css_font(),
            size: sp.size,
            shift: sp.baseline_shift,
            color: sp.color,
            underline,
            strike,
            caps,
            small_caps,
        }
    }
}

/// The index of `style` in `styles`, where it is added when it is new.
fn style_index(styles: &mut Vec<LineStyle>, style: LineStyle) -> u32 {
    let known = styles.iter().position(|s| *s == style);
    let i = known.unwrap_or_else(|| {
        styles.push(style);
        styles.len() - 1
    });
    i as u32
}

impl PageLines {
    /// Adds the lines of a paragraph, with the table cell and the text box it is in.
    pub(crate) fn push(
        &mut self,
        paragraph: u32,
        rect: Rect,
        (cell, clip): (Option<Rect>, Option<Rect>),
        piece: PieceLines,
    ) {
        let styles = piece.styles.into_iter();
        let to: Vec<u32> = styles.map(|s| style_index(&mut self.styles, s)).collect();
        let mut lines = piece.lines;
        for l in &mut lines {
            let runs = l.styles.iter_mut().map(|r| &mut r.style);
            for s in runs.chain(l.label.iter_mut().map(|l| &mut l.style)) {
                *s = to[*s as usize];
            }
        }
        self.pieces.push(TextPiece {
            paragraph,
            rect,
            cell,
            clip,
            lines,
        });
    }
}

/// The lines of one piece of a paragraph, with styles of its own.
#[derive(Clone, Debug, Default)]
pub(crate) struct PieceLines {
    styles: Vec<LineStyle>,
    lines: Vec<TextLine>,
    turned: Vec<TurnedText>,
}

impl PieceLines {
    /// The lines `m` tells of; `None` when its text was released.
    fn of(m: &PieceSource) -> Option<PieceLines> {
        let mut out = PieceLines::default();
        let looks = m
            .laid
            .iter()
            .map(|l| Some(Looks::new(l.get()?, &m.capitals)));
        let looks: Option<Vec<Looks<'_>>> = looks.collect();
        let looks = looks?;
        let (x, top) = (m.x, m.top);
        let Some(first) = m.lines.first() else {
            return Some(out);
        };
        for (i, lb) in m.lines.iter().enumerate() {
            let looks = looks.get(lb.piece);
            let Some((looks, line)) = looks.and_then(|l| Some((l, l.laid.lines.get(lb.line)?)))
            else {
                continue;
            };
            let mut l = out.line(m, lb, looks, line, x);
            l.top = top + lb.top - first.top;
            l.bottom = top + lb.bottom - first.top;
            l.baseline = l.top + lb.rise + (line.baseline - line.y_top);
            let closing = m.closing.filter(|_| i + 1 == m.lines.len());
            l.ending = closing.unwrap_or(match line.end {
                LineEnd::Break => LineEnding::Break,
                LineEnd::Wrap | LineEnd::End => LineEnding::Wrap,
            });
            out.lines.push(l);
        }
        Some(out)
    }

    /// The line without its vertical places.
    fn line(
        &mut self,
        m: &PieceSource,
        lb: &LineBox,
        looks: &Looks<'_>,
        line: &Line,
        x: f32,
    ) -> TextLine {
        let laid = looks.laid;
        let hidden = m.hidden.get(lb.piece).map_or(&[][..], Vec::as_slice);
        let drawn = |sp: &&GlyphSpan| sp.kind != SpanKind::Leader && !hidden.contains(&sp.run);
        let text = laid.text.get(line.range.clone()).unwrap_or("");
        // The label is drawn in front of the characters the line counts.
        let own = lb.chars.1.saturating_sub(lb.chars.0) as usize;
        let label = text.chars().count().saturating_sub(own);
        let label = text.char_indices().nth(label).map_or(text.len(), |c| c.0);
        let from = line.range.start + label;
        let mut seen = (from, lb.chars.0);
        let mut shown_at = |b: usize| {
            let b = b.max(from);
            if b < seen.0 {
                seen = (from, lb.chars.0);
            }
            let more = laid.text.get(seen.0..b).unwrap_or("");
            seen = (b, seen.1 + more.chars().count() as u32);
            seen.1
        };

        let mut out = TextLine {
            start: m.offsets.floor(lb.chars.0),
            end: m.offsets.floor(lb.chars.1),
            ascent: line.ascent,
            descent: line.descent,
            ..TextLine::default()
        };
        if !lb.objects.is_empty() && !line.spans.iter().any(|sp| drawn(&sp)) {
            out.ascent = lb.objects.iter().map(|o| o.3).fold(0.0, f32::max);
            out.descent = 0.0;
        }

        // Each span is drawn as one: what is right to left is so inside its span.
        let turned = line.spans.iter().filter(drawn).flat_map(|sp| {
            let text = laid.text.get(sp.range.clone()).unwrap_or("");
            let parts = rtl::stretches(text).into_iter();
            let from = sp.range.start;
            parts.map(move |r| Range {
                start: from + r.start,
                end: from + r.end,
            })
        });
        let turned: Vec<_> = turned.collect();
        for r in &turned {
            let at = |b: usize| {
                let before = laid.text.get(from..b)?.chars().count() as u32;
                m.offsets.get(lb.chars.0 + before)
            };
            let sp = line.spans.iter().find(|sp| sp.range.contains(&r.start));
            let sp = sp.and_then(|sp| Some((sp.range.start, laid.text.get(sp.range.clone())?)));
            if let Some(letters) = sp.and_then(|sp| turned::letters(r, &line.carets, sp, at)) {
                self.turned.push(TurnedText {
                    line: self.lines.len() as u32,
                    ..letters
                });
            }
        }

        let (mut shown, mut at) = (lb.chars.0, from);
        for c in line.carets.iter().filter(|c| c.offset >= from) {
            shown += laid.text[at..c.offset].chars().count() as u32;
            at = c.offset;
            if turned.iter().any(|r| r.start < at && at < r.end) {
                out.gaps = true;
                continue;
            }
            let Some(offset) = m.offsets.get(shown) else {
                continue;
            };
            let left = out.places.last().map_or(f32::MIN, |p| p.x);
            let x = (x + c.x).max(left);
            match out.places.last_mut() {
                // A field without text in the file: the caret stands after what it shows.
                Some(p) if p.offset >= offset => p.x = x,
                _ => out.places.push(CaretPlace { offset, x }),
            }
        }
        if out.places.is_empty() {
            let x = x + line.carets.last().map_or(0.0, |c| c.x);
            let offset = out.start;
            out.places.push(CaretPlace { offset, x });
        }

        for sp in line.spans.iter().filter(drawn) {
            if sp.range.end <= from {
                continue;
            }
            let start = m.offsets.floor(shown_at(sp.range.start));
            let end = m.offsets.floor(shown_at(sp.range.end));
            if end <= start {
                continue;
            }
            let style = style_index(&mut self.styles, looks.of(sp));
            match out.styles.last_mut() {
                Some(r) if r.style == style && r.end == start => r.end = end,
                _ => out.styles.push(StyleRun { start, end, style }),
            }
        }
        if out.styles.is_empty() {
            // The text above goes on here, else the text below starts here.
            let (above, below) = laid.lines.split_at(lb.line);
            let above = above.iter().rev().flat_map(|l| l.spans.iter().rev());
            let mut near = above.chain(below.iter().flat_map(|l| &l.spans));
            let near = || near.find(drawn).map(|sp| looks.of(sp));
            if let Some(style) = m.typed.clone().or_else(near) {
                let (start, style) = (out.start, style_index(&mut self.styles, style));
                let end = start;
                out.styles.push(StyleRun { start, end, style });
            }
        }

        let sign = line.spans.iter().find(drawn);
        if let Some(sp) = sign.filter(|sp| sp.range.start < from) {
            out.label = Some(LineLabel {
                text: text[..label].to_string(),
                x0: x + line.carets.first().map_or(sp.x, |c| c.x),
                x1: out.places[0].x,
                style: style_index(&mut self.styles, looks.of(sp)),
            });
        }
        out
    }
}
