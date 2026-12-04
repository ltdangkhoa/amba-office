//! Stories laid out as one box without page breaks: headers, footers and text boxes. Their
//! floating objects are drawn without wrapping text around them.

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::floats::{draw_float, float_rect, Behind};
use super::measure::{measure_para, para_gap, FieldText, MPara};
use super::paint::{draw_line, draw_para_decor, Images, StoryPlaced};
use super::read::{Block, Section};
use super::table::{measure_table, MTable, RowFrag};
use crate::display::{DisplayListBuilder, Rect};
use crate::text::{FontLibrary, TextError};

/// Deepest nesting of text boxes drawn inside text boxes.
const MAX_BOX_DEPTH: usize = 4;

/// A measured item of a story, with its top from the story's top.
pub(crate) enum StackItem {
    Para(Box<MPara>, f32),
    Table(MTable, f32),
}

/// Lays out `blocks` at `width`: the items and the total height.
pub(crate) fn stack(
    fonts: &FontLibrary,
    blocks: &[Block],
    width: f32,
    default_tab: f32,
    field: FieldText<'_>,
) -> Result<(Vec<StackItem>, f32), TextError> {
    let mut items = Vec::new();
    let mut y = 0.0f32;
    let mut prev_after = 0.0f32;
    for b in blocks {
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
    pub sink: &'a RefCell<Vec<StoryPlaced>>,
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
    let mut sink = Vec::new();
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
                if let (Some(sid), Some(first), Some(last)) =
                    (m.sid, m.lines.first(), m.lines.last())
                {
                    ctx.sink.borrow_mut().push(StoryPlaced {
                        sid,
                        page: ctx.page,
                        rect: Rect::new(x, y + dy, m.width, m.height()),
                        chars: (first.chars.0, last.chars.1),
                        align: m.fmt.align,
                        cell: None,
                        objects: super::paint::line_objects(
                            m,
                            0,
                            m.lines.len(),
                            x,
                            y + dy + m.lines.first().map_or(0.0, |l| l.top),
                        ),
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
                t.draw(
                    b,
                    &frags,
                    x + t.x,
                    ctx.images,
                    &mut cursors,
                    ctx.page,
                    &mut sink,
                );
                // Paragraphs of a header or footer table's cells.
                for p in sink.drain(..).filter(|p| p.id >= super::STORY_BASE) {
                    ctx.sink.borrow_mut().push(StoryPlaced {
                        sid: p.id - super::STORY_BASE,
                        page: p.page,
                        rect: p.rect,
                        chars: p.chars,
                        align: p.align,
                        cell: p.cell,
                        objects: p.objects,
                    });
                }
            }
        }
    }
}
