//! Output model: lines of positioned glyph spans. Coordinates are points, y grows downward,
//! and x = 0 is the left edge of the layout box.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::fonts::ResolvedFont;
use crate::color::Rgba;

/// A laid-out paragraph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaidParagraph {
    /// The paragraph text after NFC normalisation; every byte offset in this model refers to it.
    pub text: String,
    /// Byte range of each input run in `text` (same order as [`super::Paragraph::runs`]).
    pub run_ranges: Vec<Range<usize>>,
    /// The width of the layout box the paragraph was laid out in.
    pub width: f32,
    /// The lines, top to bottom. A paragraph always has at least one line (an empty paragraph
    /// has one line without spans, as tall as its font).
    pub lines: Vec<Line>,
    /// Total height: `space_before`, the lines, and `space_after`.
    pub height: f32,
}

/// Why a line ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineEnd {
    /// The next word did not fit (a soft wrap).
    Wrap,
    /// A line-break character inside the paragraph.
    Break,
    /// The end of the paragraph.
    End,
}

/// One line of a paragraph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// Top of the line box (from the top of the paragraph, `space_before` included).
    pub y_top: f32,
    /// The baseline: `y_top + height - descent`.
    pub baseline: f32,
    /// Height of the line box (after the line-spacing rule).
    pub height: f32,
    /// Largest ascent on the line (above the baseline, superscript rise included).
    pub ascent: f32,
    /// Largest descent on the line (below the baseline, subscript drop included).
    pub descent: f32,
    /// Width of the content from the line's start edge (the left indent, plus the first-line
    /// indent on the first line) to the end of its last non-space grapheme, before alignment.
    /// Trailing spaces are excluded; justification gaps are not counted.
    pub width_used: f32,
    /// Byte range of the line in [`LaidParagraph::text`], trailing spaces and a line-break
    /// character included.
    pub range: Range<usize>,
    /// Why the line ended.
    pub end: LineEnd,
    /// The drawable spans, left to right.
    pub spans: Vec<GlyphSpan>,
    /// Every caret position on the line, left to right: one per grapheme start, plus the end
    /// of the line for a wrapped or last line. Used by [`super::hit_test`] and
    /// [`super::caret_rect`].
    pub carets: Vec<CaretStop>,
}

/// A caret position on a line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaretStop {
    /// Byte offset in [`LaidParagraph::text`] (a grapheme boundary).
    pub offset: usize,
    /// The caret's x.
    pub x: f32,
}

/// What a span draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpanKind {
    /// Text from the paragraph.
    Text,
    /// The gap of a tab character (no glyphs; decorations only).
    Tab,
    /// The leader that fills a tab's gap (glyphs of the repeated leader character; its
    /// `range` is the tab character's).
    Leader,
}

/// A run of glyphs drawn with one font, size and colour.
///
/// Spans serve two consumers:
/// * raster/PDF output use `font.face` with each [`Glyph`]'s `id` and position;
/// * a canvas draws `text` with `fillText(text, x, baseline + baseline_shift)` in
///   [`GlyphSpan::css_font`] (and `letterSpacing` when `letter_spacing` is not zero).
///
/// So that the canvas never has to reproduce justification or tab arithmetic, a span never
/// contains a stretched gap or a tab in its middle: a span ends after every space widened by
/// justification (so a justified line has one span per word, each word carrying its own
/// trailing space), after every grapheme of a [`super::Align::Distributed`] line, and at
/// every tab. Spans also split where the run, font or fallback face changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlyphSpan {
    /// Text, tab or tab leader.
    pub kind: SpanKind,
    /// Left edge of the span.
    pub x: f32,
    /// Advance width of the span (stretched spaces and letter spacing included).
    pub width: f32,
    /// Byte range in [`LaidParagraph::text`].
    pub range: Range<usize>,
    /// What to draw: the source text for `Text` spans, the repeated leader for `Leader`
    /// spans, `"\t"` for `Tab` spans.
    pub text: String,
    /// Index of the input run.
    pub run: usize,
    /// Resolved font (face, family, weight, italic, synthesis).
    pub font: ResolvedFont,
    /// Font size in points actually drawn (superscript/subscript scale applied).
    pub size: f32,
    /// Vertical offset from the line's baseline, y-down (negative for superscript).
    pub baseline_shift: f32,
    /// Extra space after every grapheme, points.
    pub letter_spacing: f32,
    /// Fill colour.
    pub color: Rgba,
    /// Positioned glyphs.
    pub glyphs: Vec<Glyph>,
    /// Underline, strike-through and highlight, in draw order (highlight first).
    pub decorations: Vec<Decoration>,
}

impl GlyphSpan {
    /// The CSS `font` shorthand for a canvas, e.g. `italic 700 12px "Noto Sans"`.
    ///
    /// The size is the point size written as `px`: the canvas transform scales points to
    /// device pixels, so one CSS px stands for one point. The WebView must have the same
    /// face loaded under the same family name for the drawn advances to match.
    pub fn css_font(&self) -> String {
        crate::display::css_font(&self.font, self.size)
    }

    /// Right edge of the span.
    pub fn right(&self) -> f32 {
        self.x + self.width
    }
}

/// One positioned glyph.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Glyph {
    /// Glyph id in the span's face (0 is `.notdef`: no loaded face has the character).
    pub id: u16,
    /// Pen position relative to the span's `x` (shaping offsets included).
    pub x: f32,
    /// Vertical offset from the span's baseline, y-down (mark positioning).
    pub y_offset: f32,
    /// Advance width.
    pub advance: f32,
    /// Byte offset in [`LaidParagraph::text`] of the cluster the glyph belongs to.
    pub cluster: usize,
}

/// Kind of a [`Decoration`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DecorationKind {
    /// Background highlight (drawn before the glyphs).
    Highlight,
    /// Underline.
    Underline,
    /// Strike-through.
    Strike,
}

/// A filled rectangle that decorates a span: x from `x0` to `x1`, y from `y` to
/// `y + thickness`, where `y` is relative to the line's baseline (y-down).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decoration {
    /// Highlight, underline or strike-through.
    pub kind: DecorationKind,
    /// Left edge (same coordinates as [`GlyphSpan::x`]).
    pub x0: f32,
    /// Right edge (trailing spaces at a line end are not decorated).
    pub x1: f32,
    /// Top edge, relative to the line's baseline.
    pub y: f32,
    /// Height of the rectangle.
    pub thickness: f32,
    /// Fill colour.
    pub color: Rgba,
}

/// Which side of a line boundary a caret offset belongs to.
///
/// The offset where a line wraps is both the end of one line and the start of the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Affinity {
    /// The caret belongs to the text before the offset (end of the upper line).
    Upstream,
    /// The caret belongs to the text after the offset (start of the lower line).
    Downstream,
}

/// A rectangle in paragraph coordinates (points, y-down).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextRect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width (0 for a caret).
    pub width: f32,
    /// Height.
    pub height: f32,
}
