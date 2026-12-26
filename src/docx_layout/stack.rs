//! Stories laid out as one box without page breaks: headers, footers and text boxes. Their
//! floating objects are drawn without wrapping text around them.

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::floats::{draw_float, float_rect, Behind};
use super::measure::{measure_para, para_gap, FieldText, MPara};
use super::paint::{draw_line, draw_para_decor, place, Images, Pieces, Placed, StoryPlaced};
use super::read::{Block, Section};
use super::table::{measure_table, MTable, RowFrag};
use crate::display::{DisplayListBuilder, Rect};
use crate::text::{FontLibrary, TextError};

/// Deepest nesting of text boxes drawn inside text boxes.
pub(crate) const MAX_BOX_DEPTH: usize = 4;

/// A measured item of a story, with its top from the story's top.
pub(crate) enum StackItem {
    Para(Box<MPara>, f32),
    Table(MTable, f32),
}

impl StackItem {
    /// Its top from the story's top.
    pub(crate) fn top(&self) -> f32 {
        match self {
            StackItem::Para(_, y) | StackItem::Table(_, y) => *y,
        }
    }
}

/// Lays out `blocks` at `width`: the items and the total height.
pub(crate) fn stack(
    fonts: &FontLibrary,
    blocks: &[Block],
    width: f32,
    default_tab: f32,
    field: FieldText<'_>,
) -> Result<(Vec<StackItem>, f32), TextError> {
    stack_tops(fonts, blocks, width, default_tab, field, &mut Vec::new())
}

/// [`stack`], with the top of every block in `tops`.
pub(crate) fn stack_tops(
    fonts: &FontLibrary,
    blocks: &[Block],
    width: f32,
    default_tab: f32,
    field: FieldText<'_>,
    tops: &mut Vec<f32>,
) -> Result<(Vec<StackItem>, f32), TextError> {
    let mut items: Vec<StackItem> = Vec::new();
    let mut y = 0.0f32;
    let mut prev_after = 0.0f32;
    for b in blocks {
        let first = items.len();
        match b {
            Block::Para(p) => {
                for m in measure_para(fonts, p, width, default_tab, field)? {
                    y += para_gap(prev_after, m.before);
                    let h = m.height();
                    prev_after = m.after;
                    items.push(StackItem::Para(Box::new(m), y));
                    y += h;
                }
            }
            Block::Table(t) => {
                y += prev_after;
                prev_after = 0.0;
                let mt = measure_table(fonts, t, width, default_tab, field)?;
                let h: f32 = mt.rows.iter().map(|r| r.height).sum();
                items.push(StackItem::Table(mt, y));
                y += h;
            }
        }
        tops.push(items.get(first).map_or(y, StackItem::top));
    }
    Ok((items, y + prev_after))
}

/// What drawing a story needs besides the builder.
pub(crate) struct StackCtx<'a> {
    pub fonts: &'a FontLibrary,
    pub images: &'a Images,
    pub default_tab: f32,
    pub field: FieldText<'a>,
    pub section: &'a Section,
    pub page: u32,
    pub depth: usize,
    /// Where the pieces of addressable paragraphs (header, footer, text box) are recorded.
    pub sink: &'a RefCell<Pieces<StoryPlaced>>,
    /// Where the pieces of the body's own paragraphs are recorded: those of a frame and of a
    /// positioned table's cells.
    pub body: &'a RefCell<Pieces<Placed>>,
}

/// Draws stacked items with the story's top-left corner at (`x`, `y`); floating objects of
/// its paragraphs are drawn relative to the page (no text wraps around them).
pub(crate) fn draw_stack(
    b: &mut DisplayListBuilder,
    ctx: &StackCtx<'_>,
    items: &[StackItem],
    x: f32,
    y: f32,
    behind: &mut Behind,
) {
    let mut cursors = BTreeMap::new();
    for it in items {
        match it {
            StackItem::Para(m, dy) => {
                let n = m.lines.len();
                if n > 0 {
                    draw_para_decor(b, m, x, y + dy, y + dy + m.height(), true, true);
                }
                for j in 0..n {
                    draw_line(b, m, j, x, y + dy + m.lines[j].top, ctx.images);
                }
                if let Some(first) = m.lines.first().filter(|_| m.id.is_some()) {
                    let (top, bottom) = (y + dy, y + dy + m.height());
                    let out = &mut ctx.body.borrow_mut();
                    place(
                        out,
                        ctx.page,
                        m,
                        0,
                        n,
                        x,
                        top,
                        bottom,
                        top + first.top,
                        None,
                    );
                }
                if let (Some(sid), Some(first), Some(last)) =
                    (m.sid, m.lines.first(), m.lines.last())
                {
                    let line_top = y + dy + first.top;
                    let mut out = ctx.sink.borrow_mut();
                    let lines = out.lines_of(m, 0, n, x, line_top);
                    out.push(StoryPlaced {
                        sid,
                        page: ctx.page,
                        rect: Rect::new(x, y + dy, m.width, m.height()),
                        chars: (first.chars.0, last.chars.1),
                        align: m.fmt.align,
                        cell: None,
                        clip: None,
                        objects: super::paint::line_objects(m, 0, n, x, line_top),
                        lines,
                    });
                }
                if ctx.depth < MAX_BOX_DEPTH {
                    let col = (ctx.section.left, ctx.section.text_width());
                    for f in &m.floats {
                        let rect = float_rect(f, ctx.section, col, y + dy);
                        draw_float(b, ctx, f, rect, behind);
                    }
                }
            }
            StackItem::Table(t, dy) => {
                let mut ty = y + dy;
                let frags: Vec<RowFrag> = t
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(r, row)| {
                        let f = RowFrag {
                            row: r,
                            y: ty,
                            height: row.height,
                            starts: vec![0; row.cells.len()],
                            ends: row.cells.iter().map(|c| c.lines.len()).collect(),
                        };
                        ty += row.height;
                        f
                    })
                    .collect();
                let mut placed = ctx.body.borrow().like();
                t.draw(b, &frags, x + t.x, ctx, &mut cursors, &mut placed, behind);
                for p in placed.drain(..) {
                    // The rest are paragraphs of a header or footer table's cells.
                    if p.id < super::STORY_BASE {
                        ctx.body.borrow_mut().push(p);
                        continue;
                    }
                    ctx.sink.borrow_mut().push(StoryPlaced {
                        sid: p.id - super::STORY_BASE,
                        page: p.page,
                        rect: p.rect,
                        chars: p.chars,
                        align: p.align,
                        cell: p.cell,
                        clip: None,
                        objects: p.objects,
                        lines: p.lines,
                    });
                }
            }
        }
    }
}
