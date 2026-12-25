//! Footnotes at the bottom of the page: measured notes, the slices of notes a page shows
//! (a note that does not fit continues on the next page, below Word's continuation
//! separator), and drawing the area with its separator line.

use super::measure::{measure_para, FieldText, MPara};
use super::paint::{draw_line, Images, Pieces, StoryPlaced};
use super::read::Block;
use crate::color::Rgba;
use crate::display::{DisplayListBuilder, LineCap, Path, Stroke};
use crate::text::{FontLibrary, TextError};

/// Length of the separator line above the footnotes (Word: 2 inches).
const SEPARATOR_W: f32 = 144.0;

/// A note's text measured at the footnote width.
#[derive(Debug)]
pub(crate) struct MNote {
    pub paras: Vec<MPara>,
    /// (paragraph, line, top, bottom) from the note's top.
    pub lines: Vec<(usize, usize, f32, f32)>,
    pub height: f32,
}

impl MNote {
    /// Measures the paragraphs of a note (tables inside notes are not shown).
    pub(crate) fn measure(
        fonts: &FontLibrary,
        blocks: &[Block],
        width: f32,
        default_tab: f32,
        field: FieldText<'_>,
    ) -> Result<MNote, TextError> {
        let mut paras = Vec::new();
        let mut lines = Vec::new();
        let mut y = 0.0f32;
        let mut prev_after = 0.0f32;
        for b in blocks {
            let Block::Para(p) = b else { continue };
            for m in measure_para(fonts, p, width, default_tab, field)? {
                y += super::measure::para_gap(prev_after, m.before);
                let pi = paras.len();
                for (li, l) in m.lines.iter().enumerate() {
                    lines.push((pi, li, y + l.top, y + l.bottom));
                }
                y += m.height();
                prev_after = m.after;
                paras.push(m);
            }
        }
        Ok(MNote {
            paras,
            lines,
            height: y + prev_after,
        })
    }

    /// Height of lines `from..to`.
    pub(crate) fn span(&self, from: usize, to: usize) -> f32 {
        if to <= from {
            return 0.0;
        }
        let top = if from == 0 { 0.0 } else { self.lines[from].2 };
        let bottom = if to >= self.lines.len() {
            self.height
        } else {
            self.lines[to - 1].3
        };
        (bottom - top).max(0.0)
    }

    /// How many lines from `from` fit in `avail` points (at least `min`).
    pub(crate) fn fit(&self, from: usize, avail: f32, min: usize) -> usize {
        let mut to = from;
        while to < self.lines.len() && self.span(from, to + 1) <= avail + 0.01 {
            to += 1;
        }
        to.max((from + min).min(self.lines.len()))
    }
}

/// Lines `from..to` of note `note` shown on a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NoteSlice {
    pub note: usize,
    pub from: usize,
    pub to: usize,
}

/// Draws the footnote area: the separator (a full-width line when the page starts with a
/// continued note) and the slices, from `top`; `x`, `width` is the text area. Each note
/// paragraph's piece on page `page` goes to `sink` (the editor's caret target, F-w-edit WE2).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_area(
    b: &mut DisplayListBuilder,
    notes: &dyn Fn(usize) -> Option<std::rc::Rc<MNote>>,
    slices: &[NoteSlice],
    continued: bool,
    sep_h: f32,
    x: f32,
    width: f32,
    top: f32,
    images: &Images,
    page: u32,
    sink: &mut Pieces<StoryPlaced>,
) {
    let w = if continued {
        width
    } else {
        SEPARATOR_W.min(width)
    };
    let ly = top + sep_h / 2.0;
    let stroke = Stroke {
        cap: LineCap::Butt,
        ..Stroke::new(0.5)
    };
    b.stroke_path(
        Path::new().move_to(x, ly).line_to(x + w, ly),
        stroke,
        Rgba::BLACK,
    );
    let mut y = top + sep_h;
    for s in slices {
        let Some(n) = notes(s.note) else { continue };
        let base = if s.from == 0 { 0.0 } else { n.lines[s.from].2 };
        for &(pi, li, lt, _) in n.lines.iter().take(s.to).skip(s.from) {
            draw_line(b, &n.paras[pi], li, x, y + lt - base, images);
        }
        place_slice(&n, s, x, y - base, page, sink);
        y += n.span(s.from, s.to);
    }
}

/// One [`StoryPlaced`] per note paragraph with lines in slice `s`, the note's top at `y0`.
fn place_slice(
    n: &MNote,
    s: &NoteSlice,
    x: f32,
    y0: f32,
    page: u32,
    sink: &mut Pieces<StoryPlaced>,
) {
    let lines = &n.lines[s.from.min(n.lines.len())..s.to.min(n.lines.len())];
    let mut k = 0;
    while k < lines.len() {
        let pi = lines[k].0;
        let mut j = k;
        while j + 1 < lines.len() && lines[j + 1].0 == pi {
            j += 1;
        }
        let m = &n.paras[pi];
        if let (Some(sid), Some(first), Some(last)) =
            (m.sid, m.lines.get(lines[k].1), m.lines.get(lines[j].1))
        {
            let (top, bottom) = (lines[k].2, lines[j].3);
            let recorded = sink.lines_of(m, lines[k].1, lines[j].1 + 1, x, y0 + top);
            sink.push(StoryPlaced {
                sid,
                page,
                rect: crate::display::Rect::new(x, y0 + top, m.width, (bottom - top).max(0.0)),
                chars: (first.chars.0, last.chars.1),
                align: m.fmt.align,
                cell: None,
                clip: None,
                objects: super::paint::line_objects(m, lines[k].1, lines[j].1 + 1, x, y0 + top),
                lines: recorded,
            });
        }
        k = j + 1;
    }
}
