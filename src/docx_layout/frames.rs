//! Frames (`w:framePr`) and positioned tables (`w:tblpPr`): taken out of the text flow and
//! laid out as floating boxes anchored in the next paragraph, so they go where the position
//! says and text wraps around them like around a text box.

use std::sync::Arc;

use super::drawing::{Float, FloatContent, Geom, HRel, Pos, VRel, Wrap, WrapSide};
use super::flow::placeholder;
use super::measure::{FieldText, MPara};
use super::props::{attr, twips};
use super::read::{Block, Inline, Section};
use super::stack::{stack, StackItem};
use crate::text::FontLibrary;
use crate::verifier::xml::El;

/// Where a frame or a positioned table goes, in points.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Anchor {
    pub h_rel: HRel,
    pub h_pos: Pos,
    pub v_rel: VRel,
    pub v_pos: Pos,
    /// Width; 0 takes the anchor paragraph's width.
    pub w: f32,
    /// Least height, or the exact one when `exact`.
    pub h: f32,
    pub exact: bool,
    pub wrap: Wrap,
    /// Distance from the text: top, bottom, left, right.
    pub dist: [f32; 4],
}

fn h_rel(v: Option<&str>) -> HRel {
    match v {
        Some("page") => HRel::Page,
        Some("margin") => HRel::Margin,
        _ => HRel::Column,
    }
}

fn v_rel(v: Option<&str>) -> VRel {
    match v {
        Some("page") => VRel::Page,
        Some("text") => VRel::Paragraph,
        _ => VRel::Margin,
    }
}

fn h_pos(e: &El, at: &str, align: &str) -> Pos {
    match attr(e, align) {
        Some("center") => Pos::Center,
        Some("right" | "outside") => Pos::End,
        Some("left" | "inside") => Pos::Start,
        _ => Pos::Offset(twips(e, at).unwrap_or(0.0)),
    }
}

/// The vertical position; `None` for a table kept in line with the text.
fn v_pos(e: &El, at: &str, align: &str) -> Option<Pos> {
    Some(match attr(e, align) {
        Some("inline") => return None,
        Some("center") => Pos::Center,
        Some("bottom" | "outside") => Pos::End,
        Some("top" | "inside") => Pos::Start,
        _ => Pos::Offset(twips(e, at).unwrap_or(0.0)),
    })
}

/// A `w:framePr`; `None` for a drop cap or a frame that keeps the paragraph in the flow.
pub(crate) fn frame_pr(e: &El) -> Option<Anchor> {
    if attr(e, "dropCap").is_some_and(|d| d != "none") {
        return None;
    }
    let h = twips(e, "h").unwrap_or(0.0).max(0.0);
    let (hs, vs) = (
        twips(e, "hSpace").unwrap_or(0.0),
        twips(e, "vSpace").unwrap_or(0.0),
    );
    let wrap = match attr(e, "wrap") {
        Some("none" | "notBeside") => Wrap::TopBottom,
        _ => Wrap::Square(WrapSide::Both),
    };
    Some(Anchor {
        h_rel: h_rel(attr(e, "hAnchor")),
        h_pos: h_pos(e, "x", "xAlign"),
        v_rel: v_rel(attr(e, "vAnchor")),
        v_pos: v_pos(e, "y", "yAlign")?,
        w: twips(e, "w").unwrap_or(0.0).clamp(0.0, 2000.0),
        h: h.min(2000.0),
        exact: h > 0.0 && attr(e, "hRule") == Some("exact"),
        wrap,
        dist: [vs, vs, hs, hs].map(|d| d.clamp(0.0, 200.0)),
    })
}

/// A `w:tblpPr`; `None` for a table kept in line with the text.
pub(crate) fn tblp_pr(e: &El) -> Option<Anchor> {
    let d = |n: &str| twips(e, n).unwrap_or(0.0).clamp(0.0, 200.0);
    Some(Anchor {
        h_rel: h_rel(attr(e, "horzAnchor")),
        h_pos: h_pos(e, "tblpX", "tblpXSpec"),
        v_rel: v_rel(attr(e, "vertAnchor")),
        v_pos: v_pos(e, "tblpY", "tblpYSpec")?,
        w: 0.0,
        h: 0.0,
        exact: false,
        wrap: Wrap::Square(WrapSide::Both),
        dist: [
            d("topFromText"),
            d("bottomFromText"),
            d("leftFromText"),
            d("rightFromText"),
        ],
    })
}

/// The position of a block taken out of the flow.
///
/// Headers and footers too: Word's page number frame floats over the empty paragraph after
/// it, so such a footer is one line tall, not two.
fn anchor_of(b: &Block) -> Option<&Anchor> {
    match b {
        Block::Para(p) if p.section_end.is_none() => p.fmt.frame.as_deref(),
        Block::Para(_) => None,
        Block::Table(t) => t.fmt.float.as_deref(),
    }
}

/// Whether `f` was made of blocks that stand in the file in front of the paragraph it is anchored
/// in: a frame or a positioned table.
pub(crate) fn is_frame(f: &Float) -> bool {
    match &f.content {
        FloatContent::TextBox(blocks, _) => blocks.first().is_some_and(|b| anchor_of(b).is_some()),
        _ => false,
    }
}

/// The floating box of a frame's paragraphs or of one positioned table.
fn float_of(a: &Anchor, mut blocks: Vec<Block>) -> Float {
    let mut w = a.w;
    for b in &mut blocks {
        if let Block::Table(t) = b {
            // The position replaces the table's indent and alignment.
            t.fmt.indent = 0.0;
            t.fmt.align = Default::default();
            w = w.max(t.grid.iter().sum::<f32>());
        }
    }
    Float {
        content: FloatContent::TextBox(blocks, [0.0; 4]),
        geom: Geom::Rect,
        w,
        h: a.h,
        h_rel: a.h_rel,
        h_pos: a.h_pos,
        v_rel: a.v_rel,
        v_pos: a.v_pos,
        wrap: a.wrap,
        in_cell: true,
        dist: a.dist,
        fill: None,
        line: None,
        fit: !a.exact,
    }
}

/// Takes the frames and positioned tables of `out[from..]` out of the flow and anchors each
/// in the next paragraph. Ones without a paragraph after them stay in place (an outer call
/// may still anchor them).
pub(crate) fn anchor(out: &mut Vec<Block>, from: usize) {
    if !out[from.min(out.len())..]
        .iter()
        .any(|b| anchor_of(b).is_some())
    {
        return;
    }
    let rest: Vec<Block> = out.drain(from..).collect();
    // Boxes waiting for a paragraph: their anchor and blocks.
    let mut waiting: Vec<(Anchor, Vec<Block>)> = Vec::new();
    for b in rest {
        if let Some(a) = anchor_of(&b).cloned() {
            let joins = matches!(b, Block::Para(_))
                && waiting
                    .last()
                    .is_some_and(|(wa, wb)| *wa == a && matches!(wb.last(), Some(Block::Para(_))));
            match waiting.last_mut() {
                Some((_, blocks)) if joins => blocks.push(b),
                _ => waiting.push((a, vec![b])),
            }
            continue;
        }
        match b {
            Block::Para(mut p) if !waiting.is_empty() => {
                let floats = waiting
                    .drain(..)
                    .map(|(a, blocks)| Inline::Float(Arc::new(float_of(&a, blocks))));
                p.inlines.splice(0..0, floats);
                out.push(Block::Para(p));
            }
            b => out.push(b),
        }
    }
    out.extend(waiting.into_iter().flat_map(|(_, b)| b));
}

/// Ends a header or footer story whose last paragraph is a frame with an empty paragraph the
/// frame floats over, as Word keeps one after it: a footer's page-number frame placed on the
/// page goes where its position says instead of staying in the text. A frame placed by the
/// text stays in it, keeping the story's height.
pub(crate) fn anchor_trailing(blocks: &mut Vec<Block>) {
    let Some(Block::Para(last)) = blocks.last() else {
        return;
    };
    let on_page = last
        .fmt
        .frame
        .as_ref()
        .is_some_and(|a| a.v_rel != VRel::Paragraph);
    if !on_page || last.section_end.is_some() {
        return;
    }
    let mut mark = last.clone();
    mark.id = None;
    mark.sid = None;
    mark.fmt.frame = None;
    mark.fmt.borders = Default::default();
    mark.fmt.shading = None;
    mark.label = None;
    mark.inlines.clear();
    mark.bars.clear();
    mark.bar_all = false;
    blocks.push(Block::Para(mark));
    anchor(blocks, 0);
}

/// A frame's box, sized to its widest line when it has no width ([`auto_width`]) and as tall
/// as its content unless its height is exact. Other floats are returned as they are.
pub(crate) fn fit(
    f: &Arc<Float>,
    fonts: &FontLibrary,
    width: f32,
    default_tab: f32,
    field: FieldText<'_>,
) -> Arc<Float> {
    let FloatContent::TextBox(blocks, _) = &f.content else {
        return f.clone();
    };
    if !f.fit && f.w > 0.0 {
        return f.clone();
    }
    let mut sized = (**f).clone();
    if sized.w <= 0.0 {
        sized.w = auto_width(blocks, fonts, width, default_tab, field).max(1.0);
    }
    if f.fit {
        let h = stack(fonts, blocks, sized.w, default_tab, field).map_or(0.0, |(_, h)| h);
        sized.h = sized.h.max(h).min(super::drawing::MAX_SIDE);
    }
    Arc::new(sized)
}

/// The width of a frame without one: Word sizes it to its widest line (indents included), at
/// most `width`. A frame holding a table takes the full `width`.
fn auto_width(
    blocks: &[Block],
    fonts: &FontLibrary,
    width: f32,
    default_tab: f32,
    field: FieldText<'_>,
) -> f32 {
    if blocks.iter().any(|b| !matches!(b, Block::Para(_))) {
        return width;
    }
    let Ok((items, _)) = stack(fonts, blocks, width, default_tab, field) else {
        return width;
    };
    let mut w = 0.0f32;
    for item in &items {
        let StackItem::Para(m, _) = item else {
            return width;
        };
        w = w.max(widest(m));
    }
    fitted(w, width)
}

/// The width the widest line of `m` takes, indents included.
pub(crate) fn widest(m: &MPara) -> f32 {
    let indents = m.fmt.ind_left.max(0.0) + m.fmt.first_line.max(0.0) + m.fmt.ind_right.max(0.0);
    let lines = m.laid.iter().flat_map(|l| l.lines.iter());
    lines.fold(0.0, |w, line| w.max(line.width_used + indents))
}

/// The width of a frame whose widest line takes `widest`, where `width` is the most there is.
pub(crate) fn fitted(widest: f32, width: f32) -> f32 {
    if widest <= 0.0 {
        width
    } else {
        widest.min(width)
    }
}

/// Share of a page's body height above which a positioned table goes back into the text
/// flow: Word splits such a table across pages, and a floating box cannot be split.
const TALL: f32 = 0.6;

/// Puts positioned tables of the body taller than [`TALL`] of their page back into the flow,
/// in front of the paragraph they were anchored in.
pub(crate) fn unfloat_tall(
    body: &mut Vec<Block>,
    sections: &[Section],
    fonts: &FontLibrary,
    default_tab: f32,
) {
    let mut sect = 0usize;
    let mut i = 0;
    while i < body.len() {
        let mut back = Vec::new();
        if let Block::Para(p) = &mut body[i] {
            let floats = p
                .inlines
                .iter()
                .any(|x| matches!(x, Inline::Float(f) if f.fit));
            if let Some(sec) = sections.get(sect).or(sections.last()).filter(|_| floats) {
                let limit = (sec.page_h - sec.top - sec.bottom) * TALL;
                p.inlines.retain(|inline| {
                    match tall_table(inline, sec, fonts, default_tab, limit) {
                        Some(blocks) => {
                            back.extend(blocks.iter().cloned());
                            false
                        }
                        None => true,
                    }
                });
            }
            if let Some(s) = p.section_end {
                sect = s + 1;
            }
        }
        let n = back.len();
        for b in &mut back {
            if let Block::Table(t) = b {
                t.fmt.float = None;
            }
        }
        body.splice(i..i, back);
        i += n + 1;
    }
}

/// The blocks of a positioned table taller than `limit`, or `None`.
fn tall_table<'a>(
    inline: &'a Inline,
    sec: &Section,
    fonts: &FontLibrary,
    default_tab: f32,
    limit: f32,
) -> Option<&'a [Block]> {
    let Inline::Float(f) = inline else {
        return None;
    };
    let FloatContent::TextBox(blocks, _) = &f.content else {
        return None;
    };
    if !f.fit || !blocks.iter().any(|b| matches!(b, Block::Table(_))) {
        return None;
    }
    let w = if f.w > 0.0 { f.w } else { sec.text_width() };
    let h = stack(fonts, blocks, w, default_tab, &placeholder).map_or(0.0, |(_, h)| h);
    (h > limit).then_some(blocks.as_slice())
}
