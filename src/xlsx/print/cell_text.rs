//! The text of one cell on a page: number format, font, alignment, wrap, rotation, `*` fills,
//! `#` for numbers that do not fit, and overflow into empty neighbours (the canvas grid's
//! rules in `paintCells.ts`, in points).

use crate::color::Rgba;
use crate::display::{Affine, DisplayListBuilder, Rect};
use crate::numfmt::{AlignHint, Value};
#[cfg(feature = "bundled-fonts")]
use crate::text::{layout_paragraph_with, Faces};
use crate::text::{Align, FontLibrary, LaidParagraph, Paragraph, ParagraphProps, RunStyle};
use crate::xlsx::style_table::{CellStyle, HAlign, Underline, VAlign};
use crate::xlsx::view::CellValue;

use super::paint::{Block, SheetCtx};

/// Space between the cell edge and its text (2 px).
pub(super) const PAD: f32 = 1.5;
/// Indent per level (9 px).
const INDENT: f32 = 6.75;
/// Columns a text may overflow into.
const OVERFLOW_LIMIT: u32 = 24;

/// Laid-out text ready to draw: paragraphs at their box positions, inside an optional clip
/// and rotation about a centre.
pub(super) struct TextJob {
    clip: Option<Rect>,
    rotate: Option<(f32, f32, f32)>,
    parts: Vec<(LaidParagraph, f32, f32)>,
}

impl TextJob {
    pub(super) fn draw(&self, b: &mut DisplayListBuilder) {
        let mut pushes = 0;
        if let Some(c) = self.clip {
            b.push_clip_rect(c);
            pushes += 1;
        }
        if let Some((cx, cy, deg)) = self.rotate {
            b.push_transform(Affine::translate(cx, cy));
            b.push_transform(Affine::rotate(-deg));
            pushes += 2;
        }
        for (laid, x, y) in &self.parts {
            b.paragraph(laid, *x, *y);
        }
        for _ in 0..pushes {
            b.pop();
        }
    }
}

/// The metric twin of `run`'s family, when that is an Office family with a bundled one
/// ([`crate::text::DEFAULT_ALIASES`], or the twin itself) that `lib` draws with some other
/// face: neither the family nor the twin is loaded. `None` when the library has either, or when
/// the caller replaced the family's metric alias.
fn twin_not_loaded(lib: &FontLibrary, run: &RunStyle) -> Option<&'static str> {
    use crate::text::DEFAULT_ALIASES;
    let family = run.family.trim();
    let twin = match DEFAULT_ALIASES
        .iter()
        .find(|(f, _)| f.eq_ignore_ascii_case(family))
    {
        Some((_, twin)) => {
            if !lib
                .alias(family)
                .is_some_and(|a| a.eq_ignore_ascii_case(twin))
            {
                return None;
            }
            *twin
        }
        None => DEFAULT_ALIASES
            .iter()
            .map(|(_, twin)| *twin)
            .find(|twin| twin.eq_ignore_ascii_case(family))?,
    };
    let drawn = lib.resolve(family, run.bold, run.italic)?;
    let drawn = &lib.face_info(drawn.face)?.family;
    if drawn.eq_ignore_ascii_case(family) || drawn.eq_ignore_ascii_case(twin) {
        return None;
    }
    Some(twin)
}

/// The width of `text` on one line in the twin's advances kept as numbers.
#[cfg(any(test, not(feature = "bundled-fonts")))]
fn table_width(text: &str, run: &RunStyle, twin: &str) -> Option<f32> {
    let style = (run.bold, run.italic);
    crate::xlsx::view::twin_width_pt(text, twin, style, run.effective_size())
}

/// The value as the number format engine sees it.
pub(super) fn value_of<'a>(v: &CellValue<'a>) -> Option<Value<'a>> {
    match *v {
        CellValue::Empty => None,
        CellValue::Number(n) => Some(Value::Number(n)),
        CellValue::Text(t) => Some(Value::Text(t)),
        CellValue::Bool(b) => Some(Value::Bool(b)),
        CellValue::Error(e) => Some(Value::Error(e)),
    }
}

fn run_style(s: &CellStyle, color: Rgba) -> RunStyle {
    let f = &s.font;
    let mut r = RunStyle::new(
        f.name.clone(),
        if f.size.is_finite() && f.size > 0.0 {
            f.size as f32
        } else {
            11.0
        },
    );
    r.bold = f.bold;
    r.italic = f.italic;
    r.strike = f.strike;
    r.underline = matches!(f.underline, Underline::Single | Underline::Double);
    r.color = color;
    r
}

/// Natural width of a one-line paragraph, trailing spaces included (accounting formats end
/// in a space the width of `)` that must count when aligning right).
fn natural_width(laid: &LaidParagraph) -> f32 {
    laid.lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.right())
                .fold(l.width_used, f32::max)
        })
        .fold(0.0, f32::max)
}

/// One cell (or merge) to write: its anchor value and style, and the cell box in page
/// coordinates of the block.
pub(super) struct CellBox<'a> {
    pub row: u32,
    pub col: u32,
    pub merged: bool,
    pub style: u32,
    pub value: CellValue<'a>,
    pub rect: Rect,
}

impl SheetCtx<'_> {
    fn one_line(&self, text: &str, run: &RunStyle) -> Option<LaidParagraph> {
        let p = Paragraph::plain(text.to_string(), run.clone());
        self.lay(&p, 1.0e6)
    }

    /// The width that decides whether a number fits (else `#`s): `drawn`, the width of
    /// `text` in the face that draws it, unless the library draws an Office family with
    /// another face because neither the family nor its metric twin is loaded; then the
    /// width in the bundled twin, whose advances are the Office font's (as Excel decides).
    /// Which face draws the text does not change.
    fn fit_width(&self, text: &str, run: &RunStyle, drawn: f32) -> f32 {
        let Some(twin) = twin_not_loaded(self.fonts, run) else {
            return drawn;
        };
        self.twin_width(text, run, twin).unwrap_or(drawn)
    }

    #[cfg(not(feature = "bundled-fonts"))]
    fn twin_width(&self, text: &str, run: &RunStyle, twin: &str) -> Option<f32> {
        table_width(text, run, twin)
    }

    #[cfg(feature = "bundled-fonts")]
    fn twin_width(&self, text: &str, run: &RunStyle, twin: &str) -> Option<f32> {
        let twins = super::bundled_fonts();
        if !twins.has_family(twin) {
            return None;
        }
        let p = Paragraph::plain(text.to_string(), run.clone());
        let mut opened = self.twin_faces.borrow_mut();
        let faces = opened.get_or_insert_with(|| Faces::new(twins));
        let laid = layout_paragraph_with(faces, &p, 1.0e6).ok()?;
        Some(natural_width(&laid))
    }

    /// Lays out the text of `cell`; `overflow` receives `(row, boundary column)` of every
    /// gridline the text covers.
    pub(super) fn cell_text(
        &self,
        blk: &Block,
        cell: &CellBox<'_>,
        overflow: &mut Vec<(u32, u32)>,
    ) -> Option<TextJob> {
        let value = value_of(&cell.value)?;
        let style = self.table.style(cell.style);
        let shown = self.table.format_cell(cell.style, value);
        if shown.text.is_empty() {
            return None;
        }
        let color = shown.color.or(style.font.color).unwrap_or(Rgba::BLACK);
        let run = run_style(style, color);
        let al = &style.alignment;
        let is_number = matches!(cell.value, CellValue::Number(_));
        let r = cell.rect;
        let (x0, x1, y0, y1) = (r.x, r.right(), r.y, r.bottom());
        if r.w <= 0.5 || r.h <= 0.5 {
            return None;
        }
        let indent = al.indent as f32 * INDENT;
        let inner = (r.w - 2.0 * PAD - indent).max(1.0);
        let mut h = match al.horizontal {
            HAlign::General => match shown.align {
                AlignHint::Left => HAlign::Left,
                AlignHint::Right => HAlign::Right,
                AlignHint::Center => HAlign::Center,
            },
            other => other,
        };
        let wraps = al.wrap
            || matches!(h, HAlign::Justify | HAlign::Distributed)
            || matches!(al.vertical, VAlign::Justify | VAlign::Distributed);
        let v_top = |block_h: f32| match al.vertical {
            VAlign::Top => y0 + 1.0,
            VAlign::Center | VAlign::Justify | VAlign::Distributed => y0 + (r.h - block_h) / 2.0,
            VAlign::Bottom => y1 - 1.5 - block_h,
        };
        let cell_clip = Rect::new(x0, y0, r.w, r.h);

        if al.rotation != 0 && al.rotation != 255 {
            let deg = if al.rotation <= 90 {
                al.rotation as f32
            } else {
                -((al.rotation as f32) - 90.0)
            };
            let laid = self.one_line(&shown.text.replace(['\r', '\n'], " "), &run)?;
            let (tw, lh) = (natural_width(&laid), laid.height);
            let a = deg.to_radians();
            let bw = (tw * a.cos()).abs() + (lh * a.sin()).abs();
            let bh = (tw * a.sin()).abs() + (lh * a.cos()).abs();
            let cx = match h {
                HAlign::Right => x1 - PAD - bw / 2.0,
                HAlign::Center | HAlign::CenterContinuous => (x0 + x1) / 2.0,
                _ => x0 + PAD + bw / 2.0,
            };
            let cy = match al.vertical {
                VAlign::Top => y0 + 1.0 + bh / 2.0,
                VAlign::Bottom => y1 - 1.5 - bh / 2.0,
                _ => (y0 + y1) / 2.0,
            };
            return Some(TextJob {
                clip: Some(cell_clip),
                rotate: Some((cx, cy, deg)),
                parts: vec![(laid, -tw / 2.0, -lh / 2.0)],
            });
        }

        if al.rotation == 255 || (wraps && !is_number) {
            let text = if al.rotation == 255 {
                use unicode_segmentation::UnicodeSegmentation;
                shown
                    .text
                    .graphemes(true)
                    .filter(|g| !g.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                shown.text.replace("\r\n", "\n")
            };
            let align = match h {
                HAlign::Center | HAlign::CenterContinuous => Align::Center,
                HAlign::Right => Align::Right,
                HAlign::Justify | HAlign::Distributed => Align::Justify,
                _ => Align::Left,
            };
            let (bx, width) = if al.rotation == 255 {
                (x0, r.w)
            } else if h == HAlign::Left {
                (x0 + PAD + indent, inner)
            } else {
                (x0 + PAD, inner)
            };
            let p = Paragraph::plain(text, run).with_props(ParagraphProps {
                align,
                ..ParagraphProps::default()
            });
            let laid = self.lay(&p, width)?;
            let mut top = v_top(laid.height);
            if laid.lines.len() > 1 && top < y0 + 1.0 && al.vertical != VAlign::Bottom {
                top = y0 + 1.0;
            }
            let clip = (laid.height > r.h - 1.0).then_some(cell_clip);
            return Some(TextJob {
                clip,
                rotate: None,
                parts: vec![(laid, bx, top)],
            });
        }

        // One line.
        let mut text = shown.text.replace(['\r', '\n'], " ");
        let mut parts = Vec::new();
        let mut clip = None;
        if let Some(fill) = shown.fill {
            let at = fill.at.min(text.len());
            let (left, right) = (text[..at].to_string(), text[at..].to_string());
            let l = self.one_line(&left, &run)?;
            let rr = self.one_line(&right, &run)?;
            let (lw, rw) = (natural_width(&l), natural_width(&rr));
            let fit = |t: &str, w: f32| self.fit_width(t, &run, w);
            if is_number && fit(&left, lw) + fit(&right, rw) > inner {
                return self.hashes(&run, x0, inner, &v_top, cell_clip);
            }
            if fill.ch == ' ' {
                let top_l = v_top(l.height);
                let top_r = v_top(rr.height);
                parts.push((l, x0 + PAD + indent, top_l));
                parts.push((rr, x1 - PAD - rw, top_r));
            } else {
                let ch = self.one_line(&fill.ch.to_string(), &run)?;
                let cw = natural_width(&ch).max(0.1);
                let n = ((inner - lw - rw) / cw).floor().max(0.0) as usize;
                let full = format!("{left}{}{right}", fill.ch.to_string().repeat(n));
                let laid = self.one_line(&full, &run)?;
                let top = v_top(laid.height);
                parts.push((laid, x0 + PAD + indent, top));
            }
            return Some(TextJob {
                clip: Some(cell_clip),
                rotate: None,
                parts,
            });
        }
        if h == HAlign::Fill {
            let one = self.one_line(&text, &run)?;
            let w = natural_width(&one).max(0.1);
            text = text.repeat(((inner / w).floor() as usize).max(1));
            h = HAlign::Left;
        }
        let laid = self.one_line(&text, &run)?;
        let tw = natural_width(&laid);
        let (mut clip_l, mut clip_r) = (x0, x1);
        let (span_l, mut span_r) = (x0, x1);
        if is_number && self.fit_width(&text, &run, tw) > inner {
            return self.hashes(&run, x0, inner, &v_top, cell_clip);
        }
        let text_cell = matches!(cell.value, CellValue::Text(_));
        if h == HAlign::CenterContinuous && !cell.merged {
            // Centred across the empty cells to the right that also centre across.
            let mut c = cell.col;
            while c < blk.cols.last && c - cell.col < OVERFLOW_LIMIT {
                let next = c + 1;
                let ok = !blk.has_value(cell.row, next)
                    && !blk.in_merge(cell.row, next)
                    && blk.style_at(cell.row, next).is_some_and(|s| {
                        self.table.style(s).alignment.horizontal == HAlign::CenterContinuous
                    });
                if !ok {
                    break;
                }
                c = next;
                overflow.push((cell.row, c));
            }
            span_r = blk.col_x(self, c + 1);
            clip_r = span_r;
        } else if tw + 2.0 * PAD + indent > r.w && text_cell && !cell.merged && h != HAlign::Fill {
            let need = tw + 2.0 * PAD + indent - r.w;
            let (go_left, go_right, share) = match h {
                HAlign::Right => (true, false, need),
                HAlign::Center | HAlign::CenterContinuous => (true, true, need / 2.0),
                _ => (false, true, need),
            };
            if go_right {
                let (mut c, mut got) = (cell.col, 0.0);
                while got < share && c < blk.cols.last && c - cell.col < OVERFLOW_LIMIT {
                    let next = c + 1;
                    if blk.has_value(cell.row, next) || blk.in_merge(cell.row, next) {
                        break;
                    }
                    got += self.cols.size(next) as f32;
                    c = next;
                    overflow.push((cell.row, c));
                }
                clip_r = blk.col_x(self, c + 1);
            }
            if go_left {
                let (mut c, mut got) = (cell.col, 0.0);
                while got < share && c > blk.cols.first && cell.col - c < OVERFLOW_LIMIT {
                    let prev = c - 1;
                    if blk.has_value(cell.row, prev) || blk.in_merge(cell.row, prev) {
                        break;
                    }
                    got += self.cols.size(prev) as f32;
                    overflow.push((cell.row, c));
                    c = prev;
                }
                clip_l = blk.col_x(self, c);
            }
        }
        if h == HAlign::CenterContinuous {
            h = HAlign::Center;
        }
        let x = match h {
            HAlign::Right => x1 - PAD - indent - tw,
            HAlign::Center => (span_l + span_r - tw) / 2.0,
            _ => x0 + PAD + indent,
        };
        let top = v_top(laid.height);
        if x < clip_l + PAD - 0.01 || x + tw > clip_r - PAD + 0.01 || laid.height > r.h {
            clip = Some(Rect::new(clip_l, y0, clip_r - clip_l, r.h));
        }
        parts.push((laid, x, top));
        Some(TextJob {
            clip,
            rotate: None,
            parts,
        })
    }

    /// `#` repeated across the cell, for a number that does not fit.
    fn hashes(
        &self,
        run: &RunStyle,
        x0: f32,
        inner: f32,
        v_top: &dyn Fn(f32) -> f32,
        clip: Rect,
    ) -> Option<TextJob> {
        let one = self.one_line("#", run)?;
        let w = natural_width(&one).max(0.1);
        let n = ((inner / w).floor() as usize).max(1);
        let laid = self.one_line(&"#".repeat(n), run)?;
        let top = v_top(laid.height);
        Some(TextJob {
            clip: Some(clip),
            rotate: None,
            parts: vec![(laid, x0 + PAD, top)],
        })
    }
}

#[cfg(all(test, feature = "bundled-fonts", feature = "fallback-fonts"))]
mod tests {
    use super::*;

    /// Without the font files a number fits its cell, or not, by the same width.
    #[test]
    fn numbers_are_as_wide_by_the_tables_as_by_the_files() {
        let fonts = super::super::bundled_fonts();
        for (family, twin) in crate::text::DEFAULT_ALIASES {
            for style in 0..4 {
                let mut run = RunStyle::new(*family, 11.0);
                (run.bold, run.italic) = (style & 1 == 1, style & 2 == 2);
                for text in [
                    "1,234,567.89",
                    "(1.234.567,00) ₫",
                    "-12.5%",
                    "31/12/2026 08:30",
                ] {
                    let p = Paragraph::plain(text, run.clone());
                    let laid = layout_paragraph_with(&mut Faces::new(fonts), &p, 1.0e6).unwrap();
                    let (file, table) = (natural_width(&laid), table_width(text, &run, twin));
                    assert!(
                        table.is_some_and(|w| (w - file).abs() < 0.01),
                        "{family} {style} {text}: {file} {table:?}"
                    );
                }
            }
        }
    }
}
