//! Chart text: measured, laid-out labels drawn through the crate's text engine.

use super::model::TextStyle;
use crate::display::{Affine, DisplayListBuilder};
use crate::text::{
    layout_paragraph, Align, FontLibrary, LaidParagraph, Paragraph, ParagraphProps, RunStyle,
};

/// Width of the layout box of unwrapped text.
const NO_WRAP: f32 = 100_000.0;

/// Laid-out text with its size.
pub(crate) struct Label {
    paras: Vec<LaidParagraph>,
    /// Width of the widest line.
    pub w: f32,
    /// Total height.
    pub h: f32,
}

fn run_style(s: &TextStyle) -> RunStyle {
    let mut r = RunStyle::new(s.family.clone(), s.size.max(1.0));
    r.bold = s.bold;
    r.italic = s.italic;
    r.color = s.color;
    r
}

/// Lays out `text` (lines split at `\n`), centred in `wrap` points when given, else on single
/// lines. `None` for empty text or text the fonts cannot lay out.
pub(crate) fn label(
    fonts: &FontLibrary,
    text: &str,
    style: &TextStyle,
    wrap: Option<f32>,
) -> Option<Label> {
    if text.trim().is_empty() {
        return None;
    }
    let width = wrap.map_or(NO_WRAP, |w| w.max(1.0));
    let mut paras = Vec::new();
    for line in text.split('\n') {
        let p = Paragraph::plain(line, run_style(style)).with_props(ParagraphProps {
            align: if wrap.is_some() {
                Align::Center
            } else {
                Align::Left
            },
            ..ParagraphProps::default()
        });
        paras.push(layout_paragraph(fonts, &p, width).ok()?);
    }
    let w = paras
        .iter()
        .flat_map(|p| p.lines.iter().map(|l| l.width_used))
        .fold(0.0f32, f32::max);
    let h = paras.iter().map(|p| p.height).sum();
    Some(Label { paras, w, h })
}

impl Label {
    /// Draws the label with its box's top-left corner at `(x, y)` (the box is `w` wide, or
    /// the wrap width for wrapped labels, whose lines are centred in it).
    pub fn draw(&self, b: &mut DisplayListBuilder, x: f32, y: f32) {
        b.paragraphs(&self.paras, x, y);
    }

    /// Draws the label turned by `degrees` (clockwise) about `(px, py)`, with its box placed
    /// relative to that point by `(dx, dy)` before turning.
    pub fn draw_turned(
        &self,
        b: &mut DisplayListBuilder,
        px: f32,
        py: f32,
        degrees: f32,
        dx: f32,
        dy: f32,
    ) {
        b.push_transform(Affine::translate(px, py).then_after(Affine::rotate(degrees)));
        self.draw(b, dx, dy);
        b.pop();
    }
}
