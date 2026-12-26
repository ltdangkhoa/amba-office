//! Floating objects anchored in a table cell: where they go in the cell, how the cell's text keeps
//! clear of them, and how far down the cell reaches for them.

use std::sync::Arc;

use super::drawing::{Float, HRel, Pos, VRel, Wrap};
use super::floats::{band, draw_float, exclusion, float_rect, on_page, position, Beside, Excl};
use super::measure::{Band, MPara};
use super::props::Margins;
use super::stack::{StackCtx, MAX_BOX_DEPTH};
use super::{floats::Behind, read::Section};
use crate::display::{DisplayListBuilder, Rect};

/// An object anchored in a cell.
#[derive(Clone, Debug)]
pub(crate) struct CellFloat {
    float: Arc<Float>,
    /// Its box in the cell's content coordinates.
    rect: Rect,
    /// The first line of its paragraph: it is drawn on the page this line is on.
    pub line: usize,
    /// Top of its paragraph, in content coordinates.
    para_y: f32,
}

impl CellFloat {
    pub(crate) fn object(&self) -> &Float {
        &self.float
    }
}

/// The objects of a cell while its content is measured.
#[derive(Default)]
pub(crate) struct CellFloats {
    pub list: Vec<CellFloat>,
    excl: Vec<Excl>,
    /// How far down the cell has to reach for them.
    pub bottom: f32,
}

impl CellFloats {
    /// Adds the objects of `m`, whose top is at `y` and whose first line is the cell's line
    /// `line`, and answers how far down they need the cell to reach. `inner` is the width of the
    /// content.
    pub(crate) fn add(
        &mut self,
        m: &MPara,
        y: f32,
        line: usize,
        inner: f32,
        margins: &Margins,
    ) -> f32 {
        let mut bottom = 0.0f32;
        for f in &m.floats {
            let rect = rect_in_cell(f, y, inner, margins);
            if f.in_cell {
                if let Some(e) = exclusion(f, rect) {
                    bottom = bottom.max(e.rect.bottom());
                    self.excl.push(e);
                }
            }
            self.list.push(CellFloat {
                float: f.clone(),
                rect,
                line,
                para_y: y,
            });
        }
        self.bottom = self.bottom.max(bottom);
        bottom
    }

    /// Whether text from `y` on can meet an object.
    pub(crate) fn reach(&self, y: f32) -> bool {
        self.excl.iter().any(|e| e.rect.bottom() > y)
    }

    /// The objects around a paragraph at `y`, in content coordinates.
    pub(crate) fn beside(&self, inner: f32, y: f32) -> Beside {
        Beside {
            around: self.excl.clone(),
            col: (0.0, inner),
            y,
        }
    }

    /// The free space of the lines between `a` and `b` of a paragraph at `y`.
    pub(crate) fn band(&self, inner: f32, y: f32, a: f32, b: f32) -> Band {
        band(&self.excl, (0.0, inner), y, a, b)
    }
}

/// The box of an object that is laid out in its cell: the page and the margins are the cell and
/// its content area. One aligned to the middle or the bottom starts at the top; [`CellFloat::at`]
/// moves it once the height of the cell is known.
fn rect_in_cell(f: &Float, para_y: f32, inner: f32, m: &Margins) -> Rect {
    let (x0, w0) = match f.h_rel {
        HRel::Page => (-m.left, m.left + inner + m.right),
        HRel::Margin | HRel::Column => (0.0, inner),
        HRel::LeftMargin => (-m.left, m.left),
        HRel::RightMargin => (inner, m.right),
    };
    let y = match (f.v_rel, f.v_pos) {
        (VRel::Paragraph, pos) => position(pos, para_y, 0.0, f.h),
        (rel, pos) => {
            let top = if rel == VRel::Margin { 0.0 } else { -m.top };
            match pos {
                Pos::Offset(o) => top + o,
                _ => top,
            }
        }
    };
    Rect::new(position(f.h_pos, x0, w0, f.w), y, f.w, f.h)
}

impl CellFloat {
    /// The box on the page, in the cell `cell` whose content starts at `content` and is `inner`
    /// wide. `goes_on`: the cell started on a page before.
    pub(crate) fn at(
        &self,
        cell: Rect,
        content: (f32, f32),
        inner: f32,
        sec: &Section,
        goes_on: bool,
    ) -> Rect {
        let f = &self.float;
        if !f.in_cell {
            return float_rect(f, sec, (content.0, inner), content.1 + self.para_y);
        }
        let mut rect = self.rect;
        rect.x += content.0;
        rect.y += content.1;
        let aligned = matches!(f.v_pos, Pos::Center | Pos::End) && f.v_rel != VRel::Paragraph;
        if aligned && matches!(f.wrap, Wrap::None { .. }) {
            rect.y = position(f.v_pos, cell.y, cell.h, f.h);
        }
        if goes_on && f.v_rel != VRel::Paragraph {
            // It is placed from the top of the cell, which is not on this page.
            rect.y = rect.y.max(cell.y);
        }
        on_page(rect, sec)
    }

    /// Draws it into `rect`. Paragraphs of the body in it belong to `cell`.
    pub(crate) fn draw(
        &self,
        b: &mut DisplayListBuilder,
        ctx: &StackCtx<'_>,
        rect: Rect,
        cell: Rect,
        behind: &mut Behind,
    ) {
        if ctx.depth >= MAX_BOX_DEPTH {
            return;
        }
        let before = ctx.body.borrow().len();
        draw_float(b, ctx, &self.float, rect, behind);
        let mut drawn = ctx.body.borrow_mut();
        if !self.float.fit {
            // As in the body: only frames and positioned tables hold paragraphs of it.
            drawn.truncate(before);
        }
        for p in drawn.iter_mut().skip(before) {
            p.cell = p.cell.or(Some(cell));
        }
    }
}
