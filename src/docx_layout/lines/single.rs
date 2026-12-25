//! The lines of a paragraph that is no part of a document: text on a slide.

use std::sync::Arc;

use super::super::measure::LineBox;
use super::recorded::{PieceSource, Shaped};
use super::{LineEnding, PageLines, PieceLines, TextOffsets, TurnedText};
use crate::display::Affine;
use crate::text::{LaidParagraph, Line};

impl PieceLines {
    /// The lines of `laid` that `shown` takes, with its box at `x` and its top at `y`. The first
    /// `label` bytes of its text are the bullet or number; the offsets are those of the characters
    /// after them. `capitals`: which runs are drawn in capitals.
    pub(crate) fn of_paragraph(
        laid: Arc<LaidParagraph>,
        label: usize,
        (x, y): (f32, f32),
        (offsets, capitals): (TextOffsets, &[bool]),
        shown: impl Fn(&Line) -> bool,
    ) -> PieceLines {
        let label = label.min(laid.text.len());
        let at = |b: usize| laid.text[label..b.max(label)].chars().count() as u32;
        let lines = laid.lines.iter().enumerate().filter(|(_, l)| shown(l));
        let lines = lines.map(|(line, l)| LineBox {
            top: l.y_top,
            bottom: l.y_top + l.height,
            piece: 0,
            line,
            chars: (at(l.range.start), at(l.range.end)),
            rise: 0.0,
            objects: Vec::new(),
            notes: Vec::new(),
            bar: false,
        });
        let lines: Vec<LineBox> = lines.collect();
        let whole = lines.last().is_some_and(|l| l.line + 1 == laid.lines.len());
        let source = PieceSource {
            top: y + lines.first().map_or(0.0, |l| l.top),
            laid: vec![Shaped::Kept(laid)],
            hidden: Vec::new(),
            lines,
            offsets,
            typed: None,
            capitals: capitals.iter().map(|c| (*c, false)).collect(),
            closing: whole.then_some(LineEnding::End),
            x,
            segment: 0,
            line: 0,
            beside: None,
        };
        PieceLines::of(&source).unwrap_or_default()
    }

    /// There is no line.
    pub(crate) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Puts the lines where `t` draws them. It moves and scales, and may turn them upside down; it
    /// neither rotates them nor changes left and right.
    pub(crate) fn place(&mut self, t: &Affine) {
        if *t == Affine::IDENTITY {
            return;
        }
        for l in &mut self.lines {
            let (top, bottom) = (t.d * l.top + t.f, t.d * l.bottom + t.f);
            (l.top, l.bottom) = (top.min(bottom), top.max(bottom));
            l.baseline = t.d * l.baseline + t.f;
            if t.d < 0.0 {
                std::mem::swap(&mut l.ascent, &mut l.descent);
            }
            l.ascent *= t.d.abs();
            l.descent *= t.d.abs();
            for p in &mut l.places {
                p.x = t.a * p.x + t.e;
            }
            if let Some(label) = &mut l.label {
                (label.x0, label.x1) = (t.a * label.x0 + t.e, t.a * label.x1 + t.e);
            }
        }
        for letter in self.turned.iter_mut().flat_map(|t| &mut t.letters) {
            letter.width *= t.a;
        }
    }

    /// Takes the letters drawn from right to left out, for the piece that comes next in `page`.
    pub(crate) fn take_turned(&mut self, page: &PageLines) -> Vec<TurnedText> {
        let piece = page.pieces.len() as u32;
        let own = std::mem::take(&mut self.turned).into_iter();
        own.map(|t| TurnedText { piece, ..t }).collect()
    }
}
