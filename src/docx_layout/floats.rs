//! Floating objects on a page: where an anchored object goes (relative to the page, the
//! margins, the column or its paragraph), the area text keeps clear of it, the free space
//! beside it for a band of lines, and drawing pictures, shapes and text boxes (in front of
//! the text, or behind it).

use super::drawing::{Float, FloatContent, Geom, HRel, Part, Pos, VRel, Wrap, WrapSide};
use super::measure::Band;
use super::paint::draw_picture;
use super::read::{Block, Section};
use super::stack::{draw_stack, stack, StackCtx};
use super::vml::draw_word_art;
use crate::color::Rgba;
use crate::display::{DisplayListBuilder, FillRule, Path, PathCmd, Rect, Stroke};

/// Narrowest space beside an object that text is laid out in, points.
const MIN_TEXT: f32 = 24.0;

/// Item ranges of a page drawn behind the text (moved to the back when the page is done).
pub(crate) type Behind = Vec<(usize, usize)>;

/// An area of a page text keeps clear of.
#[derive(Clone, Debug)]
pub(crate) struct Excl {
    /// The object's box grown by its distance from the text, page coordinates.
    pub rect: Rect,
    pub wrap: Wrap,
}

/// What the text of a paragraph keeps clear of, for laying it out again where it stands.
#[derive(Clone, Debug)]
pub(crate) struct Beside {
    /// The areas in its column. On a page the objects its own text holds are left out: they go
    /// where the paragraph goes. In a table cell they are here too.
    pub around: Vec<Excl>,
    /// The column: its left edge and width.
    pub col: (f32, f32),
    /// The paragraph's top.
    pub y: f32,
}

/// Where something `size` long starts in the `len` points from `start`.
pub(crate) fn position(pos: Pos, start: f32, len: f32, size: f32) -> f32 {
    match pos {
        Pos::Offset(o) => start + o,
        Pos::Start => start,
        Pos::Center => start + (len - size) / 2.0,
        Pos::End => start + len - size,
    }
}

/// The object's box on the page. `col` is the column's left edge and width (page
/// coordinates), `para_y` the top of the anchor paragraph.
pub(crate) fn float_rect(f: &Float, sec: &Section, col: (f32, f32), para_y: f32) -> Rect {
    let (x0, w0) = match f.h_rel {
        HRel::Page => (0.0, sec.page_w),
        HRel::Margin => (sec.left, sec.text_width()),
        HRel::Column => col,
        HRel::LeftMargin => (0.0, sec.left),
        HRel::RightMargin => (sec.page_w - sec.right, sec.right),
    };
    let (y0, h0) = match f.v_rel {
        VRel::Page => (0.0, sec.page_h),
        VRel::Margin => (sec.top, sec.page_h - sec.top - sec.bottom),
        VRel::Paragraph => (para_y, 0.0),
        VRel::TopMargin => (0.0, sec.top),
        VRel::BottomMargin => (sec.page_h - sec.bottom, sec.bottom),
    };
    let x = position(f.h_pos, x0, w0, f.w);
    let y = position(f.v_pos, y0, h0, f.h);
    on_page(Rect::new(x, y, f.w, f.h), sec)
}

/// `r` moved so that it is on the page.
pub(crate) fn on_page(mut r: Rect, sec: &Section) -> Rect {
    // Keep the object on the page, as Word does, when it fits; one larger than the page
    // (a WordArt watermark box) stays where its position puts it, centred if centred.
    if r.w <= sec.page_w {
        r.x = r.x.min(sec.page_w - r.w).max(0.0);
    }
    if r.h <= sec.page_h {
        r.y = r.y.min(sec.page_h - r.h).max(0.0);
    }
    r
}

/// The area text keeps clear of, or `None` when text ignores the object.
pub(crate) fn exclusion(f: &Float, rect: Rect) -> Option<Excl> {
    if matches!(f.wrap, Wrap::None { .. }) {
        return None;
    }
    let [t, b, l, r] = f.dist;
    Some(Excl {
        rect: Rect::new(rect.x - l, rect.y - t, rect.w + l + r, rect.h + t + b),
        wrap: f.wrap,
    })
}

/// The free space of the lines between page y `a` and `b` in the column `col` (page
/// coordinates), as extra indents; `y0` turns page y into paragraph y.
pub(crate) fn band(excl: &[Excl], col: (f32, f32), y0: f32, a: f32, b: f32) -> Band {
    let (cl, cw) = col;
    let cr = cl + cw;
    let (mut l, mut r) = (0.0f32, 0.0f32);
    let mut until = f32::INFINITY;
    let mut hit = false;
    for e in excl {
        let er = e.rect;
        if !(er.y < y0 + b && er.bottom() > y0 + a && er.x < cr && er.right() > cl) {
            continue;
        }
        hit = true;
        until = until.min(er.bottom() - y0);
        match e.wrap {
            Wrap::TopBottom => return Band::Blocked(er.bottom() - y0),
            Wrap::Square(side) => {
                let left_room = er.x - cl;
                let right_room = cr - er.right();
                let text_left = match side {
                    WrapSide::Left => true,
                    WrapSide::Right => false,
                    WrapSide::Both | WrapSide::Largest => left_room > right_room,
                };
                if text_left {
                    r = r.max(cr - er.x);
                } else {
                    l = l.max(er.right() - cl);
                }
            }
            Wrap::None { .. } => {}
        }
    }
    if hit && cw - l - r < MIN_TEXT {
        return Band::Blocked(until);
    }
    Band::Free(l, r)
}

/// Draws a floating object into `rect`; objects behind the text are recorded in `behind`.
pub(crate) fn draw_float(
    b: &mut DisplayListBuilder,
    ctx: &StackCtx<'_>,
    f: &Float,
    rect: Rect,
    behind: &mut Behind,
) {
    let start = b.items().len();
    fill_geom(b, &f.geom, rect, f.fill);
    match &f.content {
        FloatContent::Picture(part) => draw_picture(b, part, rect, ctx.images),
        FloatContent::TextBox(blocks, insets) => {
            draw_text_box(b, ctx, blocks, *insets, rect, behind)
        }
        FloatContent::Shape => {}
        FloatContent::WordArt(wa) => draw_word_art(b, ctx, wa, rect),
        FloatContent::Group(parts) => {
            for p in parts {
                draw_part(b, p, rect, ctx);
            }
        }
    }
    stroke_geom(b, &f.geom, rect, f.line);
    if matches!(f.wrap, Wrap::None { behind: true }) {
        behind.push((start, b.items().len()));
    }
}

fn draw_part(b: &mut DisplayListBuilder, p: &Part, group: Rect, ctx: &StackCtx<'_>) {
    let [x, y, w, h] = p.at;
    let rect = Rect::new(
        group.x + x * group.w,
        group.y + y * group.h,
        w * group.w,
        h * group.h,
    );
    fill_geom(b, &p.geom, rect, p.fill);
    if let Some(part) = &p.picture {
        draw_picture(b, part, rect, ctx.images);
    }
    if let Some((blocks, insets)) = p.text.as_deref() {
        draw_text_box(b, ctx, blocks, *insets, rect, &mut Behind::new());
    }
    stroke_geom(b, &p.geom, rect, p.line);
}

/// Draws a text box's `blocks` inside `rect` less its `insets`, clipped to `rect`.
fn draw_text_box(
    b: &mut DisplayListBuilder,
    ctx: &StackCtx<'_>,
    blocks: &[Block],
    [l, t, r, _]: [f32; 4],
    rect: Rect,
    behind: &mut Behind,
) {
    let width = (rect.w - l - r).max(1.0);
    if let Ok((items, _)) = stack(ctx.fonts, blocks, width, ctx.default_tab, ctx.field) {
        b.push_clip_rect(rect);
        let inner = StackCtx {
            depth: ctx.depth + 1,
            ..*ctx
        };
        let mut nested = Behind::new();
        let before = ctx.sink.borrow().len();
        draw_stack(b, &inner, &items, rect.x + l, rect.y + t, &mut nested);
        for p in ctx.sink.borrow_mut().iter_mut().skip(before) {
            // A box in this one has no lines: no edit names its text.
            p.clip = Some(rect);
        }
        b.pop();
        behind.extend(nested);
    }
}

/// The outline of `geom` in `rect`; `None` for a rectangle (drawn as one).
fn outline(geom: &Geom, r: Rect) -> Option<Path> {
    match geom {
        Geom::Rect => None,
        Geom::Ellipse => Some(Path::ellipse(r)),
        Geom::RoundRect(f) => {
            let rad = (f * r.w.min(r.h)).min(r.w / 2.0).min(r.h / 2.0).max(0.0);
            let k = rad * (1.0 - 0.552_284_8);
            let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
            Some(
                Path::new()
                    .move_to(x0 + rad, y0)
                    .line_to(x1 - rad, y0)
                    .cubic_to(x1 - k, y0, x1, y0 + k, x1, y0 + rad)
                    .line_to(x1, y1 - rad)
                    .cubic_to(x1, y1 - k, x1 - k, y1, x1 - rad, y1)
                    .line_to(x0 + rad, y1)
                    .cubic_to(x0 + k, y1, x0, y1 - k, x0, y1 - rad)
                    .line_to(x0, y0 + rad)
                    .cubic_to(x0, y0 + k, x0 + k, y0, x0 + rad, y0)
                    .close(),
            )
        }
        Geom::Line { rising: false } => {
            Some(Path::new().move_to(r.x, r.y).line_to(r.right(), r.bottom()))
        }
        Geom::Line { rising: true } => {
            Some(Path::new().move_to(r.x, r.bottom()).line_to(r.right(), r.y))
        }
        Geom::Path(unit) => {
            let at = |x: f32, y: f32| (r.x + x * r.w, r.y + y * r.h);
            let cmds = unit
                .cmds
                .iter()
                .map(|c| match *c {
                    PathCmd::MoveTo(x, y) => {
                        let (x, y) = at(x, y);
                        PathCmd::MoveTo(x, y)
                    }
                    PathCmd::LineTo(x, y) => {
                        let (x, y) = at(x, y);
                        PathCmd::LineTo(x, y)
                    }
                    PathCmd::QuadTo(a, b, x, y) => {
                        let ((a, b), (x, y)) = (at(a, b), at(x, y));
                        PathCmd::QuadTo(a, b, x, y)
                    }
                    PathCmd::CubicTo(a, b, c, d, x, y) => {
                        let ((a, b), (c, d), (x, y)) = (at(a, b), at(c, d), at(x, y));
                        PathCmd::CubicTo(a, b, c, d, x, y)
                    }
                    PathCmd::Close => PathCmd::Close,
                })
                .collect();
            Some(Path { cmds })
        }
    }
}

/// Fills `geom` in `rect` (lines are not filled).
fn fill_geom(b: &mut DisplayListBuilder, geom: &Geom, rect: Rect, fill: Option<Rgba>) {
    let Some(fill) = fill else {
        return;
    };
    match outline(geom, rect) {
        None => {
            b.fill_rect(rect, fill);
        }
        Some(_) if matches!(geom, Geom::Line { .. }) => {}
        Some(path) => {
            b.fill_path(path, FillRule::NonZero, fill);
        }
    }
}

/// Strokes the outline of `geom` in `rect`.
fn stroke_geom(b: &mut DisplayListBuilder, geom: &Geom, rect: Rect, line: Option<(f32, Rgba)>) {
    let Some((w, c)) = line.filter(|(w, _)| *w > 0.0) else {
        return;
    };
    match outline(geom, rect) {
        None => {
            b.stroke_rect(rect, Stroke::new(w), c);
        }
        Some(path) => {
            b.stroke_path(path, Stroke::new(w), c);
        }
    }
}

/// Moves the item ranges in `behind` to position `at` of `items`, keeping their order.
pub(crate) fn send_back<T>(items: &mut Vec<T>, behind: &Behind, at: usize) {
    if behind.is_empty() {
        return;
    }
    let mut back = Vec::new();
    let mut rest = Vec::with_capacity(items.len());
    let mut ranges: Vec<(usize, usize)> = behind.clone();
    ranges.sort_unstable();
    for (i, it) in std::mem::take(items).into_iter().enumerate() {
        if ranges.iter().any(|(s, e)| i >= *s && i < *e) && i >= at {
            back.push(it);
        } else {
            rest.push(it);
        }
    }
    let at = at.min(rest.len());
    rest.splice(at..at, back);
    *items = rest;
}
