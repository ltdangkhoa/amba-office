//! The text lines of a slide for an editor: the lines a page of a document has
//! ([`crate::docx_layout::PageLines`]), so that a caret, a click and a selection follow one set of
//! rules in both.
//!
//! Each paragraph is a piece. Text that is turned or mirrored has none: its places do not stand on
//! a level line, and [`Slide::texts`](super::Slide::texts) has its lines as boxes.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::xform::aabb;
use super::SlideText;
use crate::display::{Affine, Rect};
use crate::docx_layout::{LineBytes, PageLines, PieceLines, TextOffsets, TurnedText};
use crate::text::{LaidParagraph, Line};

/// The text lines of a slide, when [`SlideOptions::lines`](super::SlideOptions::lines) asks for
/// them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SlideLines {
    /// The lines, encoded. A piece's paragraph is a [`SlideText::paragraph`].
    pub lines: LineBytes,
    /// The text of each piece in the letters of the file, bullet excluded.
    pub texts: Vec<String>,
    /// The text body each piece belongs to, counted on the slide: that of a shape or a table cell.
    pub bodies: Vec<u32>,
    /// The lines without a letter or a sign in a text that can be edited: empty paragraphs and
    /// lines of blanks. [`Slide::texts`](super::Slide::texts) leaves them out.
    pub blank: Vec<SlideText>,
    /// The boxes of the table cells with turned text, by [`SlideText::paragraph`]; of text that has
    /// lines the box is in them.
    pub turned_cells: Vec<(u32, Rect)>,
    /// The letters between the places of text drawn from right to left. Not serialized.
    #[serde(skip)]
    pub turned: Vec<TurnedText>,
}

/// A paragraph as it was laid out.
#[derive(Clone, Debug)]
pub(crate) struct LocalParagraph {
    pub laid: Arc<LaidParagraph>,
    /// Length of the bullet or number in front of its text, bytes.
    pub label: usize,
    /// The text without it, in the letters of the file.
    pub text: String,
    /// The offsets in it of the characters as they are drawn.
    pub offsets: TextOffsets,
    /// Which runs are drawn in capitals.
    pub capitals: Vec<bool>,
    pub x: f32,
    pub y: f32,
}

/// Collects the lines of a slide while it is drawn.
#[derive(Default)]
pub(crate) struct LineCollector {
    page: PageLines,
    texts: Vec<String>,
    bodies: Vec<u32>,
    blank: Vec<SlideText>,
    turned_cells: Vec<(u32, Rect)>,
    turned: Vec<TurnedText>,
    count: u32,
}

/// Whether a line has a letter or a sign on it.
fn has_text(laid: &LaidParagraph, label: usize, line: &Line) -> bool {
    let text = laid.text.get(line.range.start.max(label)..line.range.end);
    text.is_some_and(|t| !t.trim().is_empty())
}

impl LineCollector {
    /// Adds the paragraphs of a text body that `t` draws, the first of which is number `first` on
    /// the slide; `blank`: with its empty lines and those of blanks. `cell` is the box of its table cell, `clip` what cuts the text off.
    pub(super) fn body(
        &mut self,
        paragraphs: &[LocalParagraph],
        (first, blank): (u32, bool),
        (cell, clip): (Option<Rect>, Option<Rect>),
        t: &Affine,
    ) {
        let body = self.count;
        self.count += 1;
        for (n, p) in paragraphs.iter().enumerate() {
            let shown = |l: &Line| blank || has_text(&p.laid, p.label, l);
            let text = (p.offsets.clone(), &p.capitals[..]);
            let mut lines =
                PieceLines::of_paragraph(p.laid.clone(), p.label, (p.x, p.y), text, shown);
            if lines.is_empty() {
                continue;
            }
            lines.place(t);
            self.turned.extend(lines.take_turned(&self.page));
            let rect = Rect::new(p.x, p.y, p.laid.width, p.laid.height);
            let on_slide = |r: Rect| aabb(t, r);
            let cut = (cell.map(on_slide), clip.map(on_slide));
            self.page.push(first + n as u32, on_slide(rect), cut, lines);
            self.texts.push(p.text.clone());
            self.bodies.push(body);
        }
    }

    /// Adds a line without a letter or a sign, of a text whose blank lines were asked for.
    pub(super) fn blank(&mut self, line: SlideText) {
        self.blank.push(line);
    }

    /// Adds the box on the slide of a table cell with turned text, for each of its paragraphs.
    pub(super) fn turned_cell(&mut self, paragraphs: std::ops::Range<u32>, cell: Rect) {
        self.turned_cells.extend(paragraphs.map(|p| (p, cell)));
    }

    pub(super) fn finish(self) -> SlideLines {
        SlideLines {
            lines: LineBytes::of(&self.page),
            texts: self.texts,
            bodies: self.bodies,
            blank: self.blank,
            turned_cells: self.turned_cells,
            turned: self.turned,
        }
    }
}

/// Whether text that `t` draws stands level and reads from left to right.
pub(super) fn is_level(t: &Affine) -> bool {
    t.b.abs() < 1e-5 && t.c.abs() < 1e-5 && t.a > 0.0
}
