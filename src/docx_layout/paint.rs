//! Drawing measured content into a display list: text lines, pictures, paragraph shading and
//! borders, border lines.

pub(crate) use super::images::Images;
use super::lines::PieceSource;
use super::measure::MPara;
use super::props::{Border, BorderStyle};
use crate::color::Rgba;
use crate::display::{DisplayListBuilder, LineCap, Path, Rect, Stroke};
use crate::text::{DecorationKind, SpanKind};

/// Draws picture `part` into `dest`, or a grey placeholder when its bytes are missing.
pub(crate) fn draw_picture(b: &mut DisplayListBuilder, part: &str, dest: Rect, images: &Images) {
    match images.get(part) {
        Some((mime, data)) if mime == super::images::LIST_MIME => {
            if let Ok(list) = crate::display::decode(data) {
                b.draw_list(&list, dest);
            }
        }
        Some((mime, _)) if mime == super::images::FAILED_MIME => grey_box(b, dest),
        Some((mime, data)) => {
            let id = b.image(mime, data);
            b.draw_image(id, dest, None);
        }
        None => grey_box(b, dest),
    }
}

/// The stand-in of a picture that is missing or cannot be drawn.
fn grey_box(b: &mut DisplayListBuilder, dest: Rect) {
    b.fill_rect(dest, Rgba::rgb(0xEE, 0xEE, 0xEE));
    b.stroke_rect(dest, Stroke::new(0.5), Rgba::rgb(0xAA, 0xAA, 0xAA));
}

/// A piece of a body paragraph drawn on a page.
#[derive(Clone, Debug)]
pub(crate) struct Placed {
    pub id: u32,
    pub page: u32,
    pub rect: Rect,
    pub chars: (u32, u32),
    /// Heading level and list label, when this piece holds the paragraph's first line.
    pub heading: Option<(u32, Option<String>)>,
    /// The paragraph's alignment.
    pub align: crate::text::Align,
    /// Inside a table cell: the cell's box on this page inside its border lines.
    pub cell: Option<Rect>,
    /// Tops and bottoms of the lines that get a change bar (markup view).
    pub bars: Vec<(f32, f32)>,
    /// Where the text starts after the list label (page x), on the piece with the first line.
    pub text_x: Option<f32>,
    /// The paragraph's tab stops when they are not the default ones.
    pub tabs: Option<super::FragmentTabs>,
    /// A piece without text: its paragraph mark's font and baseline.
    pub mark: Option<super::FragmentMark>,
    /// Space between the paragraph and the one an Enter splits off it (same style), points.
    pub split_gap: f32,
    /// All lines of the paragraph stay on one page.
    pub keep_lines: bool,
    /// The paragraph stays on the page of the next one.
    pub keep_next: bool,
    /// A line of the paragraph may stand alone on a page: widow control is off.
    pub lone_lines: bool,
    /// Inline pictures on this piece.
    pub objects: Vec<super::FragmentObject>,
    /// What its text lines are made of, when they are recorded.
    pub lines: Option<Box<PieceSource>>,
}

/// The pieces drawn so far.
#[derive(Debug)]
pub(crate) struct Pieces<T> {
    list: Vec<T>,
    /// Record the text lines of each piece ([`super::LayoutOptions::lines`]).
    lines: bool,
}

impl<T> Pieces<T> {
    pub(crate) fn new(lines: bool) -> Pieces<T> {
        let list = Vec::new();
        Pieces { list, lines }
    }

    /// An empty list that records lines when this one does.
    pub(crate) fn like<U>(&self) -> Pieces<U> {
        Pieces::new(self.lines)
    }

    /// What the text lines `k..j` of `m` are made of, drawn with the box at `x` and line `k`'s top at `top`, when
    /// lines are recorded.
    pub(crate) fn lines_of(
        &self,
        m: &MPara,
        k: usize,
        j: usize,
        x: f32,
        top: f32,
    ) -> Option<Box<PieceSource>> {
        self.lines
            .then(|| Box::new(PieceSource::of(m, k, j, x, top)))
    }
}

impl<T> std::ops::Deref for Pieces<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        &self.list
    }
}

impl<T> std::ops::DerefMut for Pieces<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        &mut self.list
    }
}

/// The inline pictures on `m`'s lines `k..j`, drawn with the box at `x` and line `k`'s top at
/// `top` (as [`draw_line`] places them).
pub(crate) fn line_objects(
    m: &MPara,
    k: usize,
    j: usize,
    x: f32,
    top: f32,
) -> Vec<super::FragmentObject> {
    let Some(first) = m.lines.get(k) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for lb in m.lines.iter().take(j).skip(k) {
        let Some(line) = m.laid.get(lb.piece).and_then(|l| l.lines.get(lb.line)) else {
            continue;
        };
        let base = top + lb.top - first.top + lb.rise + (line.baseline - line.y_top);
        for (_, ix, w, h, at) in &lb.objects {
            out.push(super::FragmentObject {
                at: *at,
                text_at: None,
                x0: x + ix,
                x1: x + ix + w,
                top: base - h,
                baseline: base,
            });
        }
    }
    out
}

/// The mark of `m`'s line `k` drawn with the box at `x` from `top` (None when the segment has
/// text).
fn fragment_mark(m: &MPara, k: usize, x: f32, top: f32) -> Option<super::FragmentMark> {
    let (font, size) = m.mark.clone()?;
    let lb = m.lines.get(k)?;
    let line = m.laid.get(lb.piece)?.lines.get(lb.line)?;
    Some(super::FragmentMark {
        font,
        size,
        x: x + line.carets.first().map_or(0.0, |c| c.x),
        baseline: top + lb.rise + (line.baseline - line.y_top),
    })
}

/// `m`'s tab stops on a page whose box starts at `x` (None for the default 0.5" stops only).
fn fragment_tabs(m: &MPara, x: f32) -> Option<super::FragmentTabs> {
    let f = &m.fmt;
    let hang = (f.first_line < 0.0 && f.ind_left > 0.0).then_some(x + f.ind_left);
    if f.tabs.is_empty() && hang.is_none() && (m.default_tab - 36.0).abs() < 0.01 {
        return None;
    }
    Some(super::FragmentTabs {
        stops: f.tabs.iter().map(|t| (x + t.pos, t.kind)).collect(),
        interval: m.default_tab,
        hang,
    })
}

/// A piece of a header, footer or text-box paragraph drawn on a page (`StoryPara`).
#[derive(Clone, Debug)]
pub(crate) struct StoryPlaced {
    pub sid: u32,
    pub page: u32,
    pub rect: Rect,
    pub chars: (u32, u32),
    pub align: crate::text::Align,
    /// Inside a table cell: the cell's box on this page.
    pub cell: Option<Rect>,
    /// Inside a text box: the box, which nothing is drawn outside of.
    pub clip: Option<Rect>,
    /// Inline pictures on this piece.
    pub objects: Vec<super::FragmentObject>,
    /// What its text lines are made of, when they are recorded.
    pub lines: Option<Box<PieceSource>>,
}

/// Records lines `k..j` of `m`, drawn with the box at `x` from `top` to `bottom` (inside
/// table cell `cell`, when it is in one) and line `k`'s top at `line_top`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place(
    out: &mut Pieces<Placed>,
    page: u32,
    m: &MPara,
    k: usize,
    j: usize,
    x: f32,
    top: f32,
    bottom: f32,
    line_top: f32,
    cell: Option<Rect>,
) {
    // A header or footer paragraph (no body id, a story id) is recorded as `STORY_BASE + sid`;
    // `draw_stack` turns those into story pieces.
    let Some(id) = m.id.or(m.sid.map(|s| super::STORY_BASE + s)) else {
        return;
    };
    if k >= j || j > m.lines.len() {
        return;
    }
    let first = m.lines[k].top;
    let bars = m.lines[k..j]
        .iter()
        .filter(|l| l.bar)
        .map(|l| (top + l.top - first, top + l.bottom - first))
        .collect();
    let heading = if k == 0 && m.break_before == super::measure::Brk::None {
        m.heading.map(|h| (h, m.label.clone()))
    } else {
        None
    };
    let lines = out.lines_of(m, k, j, x, line_top);
    out.push(Placed {
        id,
        page,
        rect: Rect::new(x, top, m.width, (bottom - top).max(0.0)),
        chars: (m.lines[k].chars.0, m.lines[j - 1].chars.1),
        heading,
        align: m.fmt.align,
        cell,
        bars,
        text_x: m.text_x.filter(|_| k == 0).map(|t| x + t),
        tabs: fragment_tabs(m, x),
        mark: fragment_mark(m, k, x, top),
        objects: line_objects(m, k, j, x, top),
        split_gap: if m.fmt.contextual {
            0.0
        } else {
            super::measure::para_gap(m.after, m.before)
        },
        keep_lines: m.fmt.keep_lines,
        keep_next: m.fmt.keep_next,
        lone_lines: !m.fmt.widow_control,
        lines,
    });
}

/// Draws line `i` of `m` with the paragraph box's left edge at `x` and the line's top at `y`.
pub(crate) fn draw_line(
    b: &mut DisplayListBuilder,
    m: &MPara,
    i: usize,
    x: f32,
    y: f32,
    images: &Images,
) {
    let Some(lb) = m.lines.get(i) else { return };
    let Some(laid) = m.laid.get(lb.piece) else {
        return;
    };
    let Some(line) = laid.lines.get(lb.line) else {
        return;
    };
    let hidden = m.hidden.get(lb.piece).map(Vec::as_slice).unwrap_or(&[]);
    let base = y + lb.rise + (line.baseline - line.y_top);
    let spans = || line.spans.iter().filter(|sp| !hidden.contains(&sp.run));
    for sp in spans() {
        for d in sp
            .decorations
            .iter()
            .filter(|d| d.kind == DecorationKind::Highlight)
        {
            b.fill_rect(
                Rect::new(x + d.x0, base + d.y, d.x1 - d.x0, d.thickness),
                d.color,
            );
        }
    }
    for (part, ix, w, h, _) in &lb.objects {
        draw_picture(b, part, Rect::new(x + ix, base - h, *w, *h), images);
    }
    let links = m.links.get(lb.piece).map(Vec::as_slice).unwrap_or(&[]);
    for sp in spans() {
        if let Some((_, target)) = links.iter().find(|(r, _)| *r == sp.run) {
            let h = (lb.bottom - lb.top).max(0.0);
            b.link(
                Rect::new(x + sp.x, y, sp.width, h),
                super::links::link_target(target),
            );
        }
        if sp.kind != SpanKind::Tab && !sp.glyphs.is_empty() {
            let run = b.span_run(sp, x, base);
            b.glyph_run(run);
        }
        for d in sp
            .decorations
            .iter()
            .filter(|d| d.kind != DecorationKind::Highlight)
        {
            b.fill_rect(
                Rect::new(x + d.x0, base + d.y, d.x1 - d.x0, d.thickness),
                d.color,
            );
        }
    }
}

/// A straight border line from `(x0, y0)` to `(x1, y1)`, centred on that line.
pub(crate) fn draw_border(
    b: &mut DisplayListBuilder,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    br: &Border,
) {
    let stroke = |w: f32| {
        let s = Stroke {
            cap: LineCap::Butt,
            ..Stroke::new(w)
        };
        match br.style {
            BorderStyle::Dotted => s.with_dash(vec![w, w * 2.0], 0.0),
            BorderStyle::Dashed => s.with_dash(vec![w * 4.0, w * 2.0], 0.0),
            _ => s,
        }
    };
    if br.style == BorderStyle::Double {
        let w = (br.width / 3.0).max(0.25);
        let (dx, dy) = if (y0 - y1).abs() < 0.001 {
            (0.0, w)
        } else {
            (w, 0.0)
        };
        for k in [-1.0f32, 1.0] {
            let p = Path::new()
                .move_to(x0 + dx * k, y0 + dy * k)
                .line_to(x1 + dx * k, y1 + dy * k);
            b.stroke_path(p, stroke(w), br.color);
        }
    } else {
        let p = Path::new().move_to(x0, y0).line_to(x1, y1);
        b.stroke_path(p, stroke(br.width), br.color);
    }
}

/// Paragraph shading and borders for the lines `first..end` of `m` drawn from `top` to
/// `bottom` (page coordinates), the box's left edge at `x`.
pub(crate) fn draw_para_decor(
    b: &mut DisplayListBuilder,
    m: &MPara,
    x: f32,
    top: f32,
    bottom: f32,
    first: bool,
    last: bool,
) {
    let f = &m.fmt;
    if f.shading.is_none() && f.borders.is_empty() {
        return;
    }
    let left = x + f.ind_left + f.first_line.min(0.0);
    let right = x + m.width - f.ind_right;
    let pad = |b: &Option<Border>| b.as_ref().map(|b| b.space + b.width / 2.0).unwrap_or(0.0);
    let (t, bt) = (
        if first { pad(&f.borders.top) } else { 0.0 },
        if last { pad(&f.borders.bottom) } else { 0.0 },
    );
    let (l, r) = (pad(&f.borders.left), pad(&f.borders.right));
    if let Some(c) = f.shading {
        b.fill_rect(
            Rect::new(
                left - l,
                top - t,
                right - left + l + r,
                bottom - top + t + bt,
            ),
            c,
        );
    }
    if let (Some(br), true) = (&f.borders.top, first) {
        draw_border(b, left - l, top - t, right + r, top - t, br);
    }
    if let (Some(br), true) = (&f.borders.bottom, last) {
        draw_border(b, left - l, bottom + bt, right + r, bottom + bt, br);
    }
    if let Some(br) = &f.borders.left {
        draw_border(b, left - l, top - t, left - l, bottom + bt, br);
    }
    if let Some(br) = &f.borders.right {
        draw_border(b, right + r, top - t, right + r, bottom + bt, br);
    }
}
