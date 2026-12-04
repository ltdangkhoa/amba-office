//! The GDI device context shared by the WMF and EMF readers: coordinate mapping, pens, brushes,
//! fonts, clipping, paths, and drawing into a display list.

use std::f64::consts::{PI, TAU};

use super::dib::{self, Picture};
use super::{Limits, MetafileError, Report};
use crate::color::Rgba;
use crate::display::{
    Affine, DisplayList, DisplayListBuilder, FillRule, LineCap, LineJoin, Path, PathCmd, Rect,
    Stroke,
};
use crate::text::{layout_paragraph, FontLibrary, Paragraph, RunStyle};

/// A 2D affine map in f64: `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Xf {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Xf {
    pub const IDENTITY: Xf = Xf {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// The map that applies `self` first and `outer` second.
    pub fn then(self, outer: Xf) -> Xf {
        Xf {
            a: outer.a * self.a + outer.c * self.b,
            b: outer.b * self.a + outer.d * self.b,
            c: outer.a * self.c + outer.c * self.d,
            d: outer.b * self.c + outer.d * self.d,
            e: outer.a * self.e + outer.c * self.f + outer.e,
            f: outer.b * self.e + outer.d * self.f + outer.f,
        }
    }

    pub fn det(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    fn affine(&self) -> Affine {
        Affine {
            a: self.a as f32,
            b: self.b as f32,
            c: self.c as f32,
            d: self.d as f32,
            e: self.e as f32,
            f: self.f as f32,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Pen {
    /// Style word: dash pattern in the low nibble, cap and join flags above.
    pub style: u32,
    pub width: f64,
    pub color: Rgba,
    /// A cosmetic pen is always one device unit wide.
    pub cosmetic: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Brush {
    Solid(Rgba),
    Null,
}

#[derive(Clone, Debug)]
pub(crate) struct FontSpec {
    pub height: i32,
    /// Rotation, tenths of a degree counter-clockwise.
    pub escapement: i32,
    pub weight: i32,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub charset: u8,
    pub face: String,
}

impl Default for FontSpec {
    fn default() -> FontSpec {
        FontSpec {
            height: -12,
            escapement: 0,
            weight: 400,
            italic: false,
            underline: false,
            strike: false,
            charset: 0,
            face: "Arial".into(),
        }
    }
}

/// An entry of the object table.
#[derive(Clone, Debug)]
pub(crate) enum Obj {
    Pen(Pen),
    Brush(Brush),
    Font(FontSpec),
    /// Palettes, regions and the like: selecting them changes nothing.
    Other,
}

#[derive(Clone, Debug)]
pub(crate) struct Dc {
    pen: Pen,
    brush: Brush,
    font: FontSpec,
    pub text_color: Rgba,
    pub bk_color: Rgba,
    pub bk_opaque: bool,
    pub text_align: u32,
    pub fill_rule: FillRule,
    pub map_mode: u32,
    pub w_org: (f64, f64),
    pub w_ext: (f64, f64),
    pub v_org: (f64, f64),
    pub v_ext: (f64, f64),
    pub world: Xf,
    pub cur: (f64, f64),
    pub arc_ccw: bool,
    /// Clips pushed on the builder so far (inherited ones included).
    clips: usize,
}

fn black_pen() -> Pen {
    Pen {
        style: 0,
        width: 0.0,
        color: Rgba::BLACK,
        cosmetic: true,
    }
}

impl Dc {
    fn new() -> Dc {
        Dc {
            pen: black_pen(),
            brush: Brush::Solid(Rgba::WHITE),
            font: FontSpec::default(),
            text_color: Rgba::BLACK,
            bk_color: Rgba::WHITE,
            bk_opaque: true,
            text_align: 0,
            fill_rule: FillRule::EvenOdd,
            map_mode: 1,
            w_org: (0.0, 0.0),
            w_ext: (1.0, 1.0),
            v_org: (0.0, 0.0),
            v_ext: (1.0, 1.0),
            world: Xf::IDENTITY,
            cur: (0.0, 0.0),
            arc_ccw: true,
            clips: 0,
        }
    }
}

pub(crate) const MM_ISOTROPIC: u32 = 7;
pub(crate) const MM_ANISOTROPIC: u32 = 8;
const TA_UPDATECP: u32 = 1;
const ETO_OPAQUE: u32 = 2;

/// How an arc closes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArcKind {
    Arc,
    Pie,
    Chord,
}

/// A decoded colour (`COLORREF`, 0x00BBGGRR).
pub(crate) fn colorref(v: u32) -> Rgba {
    Rgba::rgb(v as u8, (v >> 8) as u8, (v >> 16) as u8)
}

/// Rough colour of a hatched or patterned brush: its colour, lightened.
fn lighten(c: Rgba) -> Rgba {
    let f = |v: u8| ((u16::from(v) + 255 * 2) / 3) as u8;
    Rgba::rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// The stock objects of `GetStockObject` (EMF `SelectObject` with the high bit set).
pub(crate) fn stock_object(n: u32) -> Option<Obj> {
    let gray = |v: u8| Obj::Brush(Brush::Solid(Rgba::rgb(v, v, v)));
    Some(match n {
        0 => gray(255),
        1 => gray(0xC0),
        2 => gray(0x80),
        3 => gray(0x40),
        4 => gray(0),
        5 => Obj::Brush(Brush::Null),
        6 => Obj::Pen(Pen {
            style: 0,
            width: 0.0,
            color: Rgba::WHITE,
            cosmetic: true,
        }),
        7 => Obj::Pen(black_pen()),
        8 => Obj::Pen(Pen {
            style: 5,
            width: 0.0,
            color: Rgba::BLACK,
            cosmetic: true,
        }),
        10..=14 | 16 => Obj::Font(FontSpec::default()),
        _ => Obj::Other,
    })
}

pub(crate) struct Gdi<'a> {
    pub b: DisplayListBuilder,
    fonts: &'a FontLibrary,
    pub limits: &'a Limits,
    pub dc: Dc,
    saved: Vec<Dc>,
    objects: Vec<Option<Obj>>,
    /// Freed WMF handles, lowest first (a new object takes the lowest free one).
    free: std::collections::BTreeSet<usize>,
    /// Device units to points.
    pub dev: Xf,
    /// Device units per millimetre (sets the scale of the fixed mapping modes).
    pub dev_per_mm: f64,
    path: Option<Vec<PathCmd>>,
    path_open: bool,
    done_path: Vec<PathCmd>,
    pixels: u64,
    chars: usize,
    pub report: Report,
}

impl<'a> Gdi<'a> {
    pub fn new(fonts: &'a FontLibrary, limits: &'a Limits, width: f32, height: f32) -> Gdi<'a> {
        Gdi {
            b: DisplayListBuilder::new(width, height),
            fonts,
            limits,
            dc: Dc::new(),
            saved: Vec::new(),
            objects: Vec::new(),
            free: std::collections::BTreeSet::new(),
            dev: Xf::IDENTITY,
            dev_per_mm: 96.0 / 25.4,
            path: None,
            path_open: false,
            done_path: Vec::new(),
            pixels: 0,
            chars: 0,
            report: Report::default(),
        }
    }

    pub fn finish(self) -> (DisplayList, Report) {
        (self.b.finish(), self.report)
    }

    /// Checks the output stays within the limits; called once per record.
    pub fn tick(&mut self) -> Result<(), MetafileError> {
        self.report.records += 1;
        if self.report.records > self.limits.max_records {
            return Err(MetafileError::Limit("too many records"));
        }
        if self.b.items().len() > self.limits.max_items {
            return Err(MetafileError::Limit("too many drawing items"));
        }
        Ok(())
    }

    // ---- objects -------------------------------------------------------------------------

    /// Stores `obj` at `index` (EMF: the handle the record names).
    pub fn set_object(&mut self, index: usize, obj: Obj) -> Result<(), MetafileError> {
        if index >= self.limits.max_objects {
            return Err(MetafileError::Limit("object table too large"));
        }
        if self.objects.len() <= index {
            self.objects.resize(index + 1, None);
        }
        self.objects[index] = Some(obj);
        Ok(())
    }

    /// Stores `obj` in the first free slot (WMF handles); returns the slot.
    pub fn add_object(&mut self, obj: Obj) -> Result<usize, MetafileError> {
        let index = self.free.pop_first().unwrap_or(self.objects.len());
        self.set_object(index, obj)?;
        Ok(index)
    }

    pub fn delete_object(&mut self, index: usize) {
        if let Some(slot) = self.objects.get_mut(index) {
            if slot.take().is_some() {
                self.free.insert(index);
            }
        }
    }

    pub fn select_object(&mut self, index: usize) {
        match self.objects.get(index).and_then(Clone::clone) {
            Some(Obj::Pen(p)) => self.dc.pen = p,
            Some(Obj::Brush(b)) => self.dc.brush = b,
            Some(Obj::Font(f)) => self.dc.font = f,
            _ => {}
        }
    }

    pub fn select_stock(&mut self, n: u32) {
        match stock_object(n) {
            Some(Obj::Pen(p)) => self.dc.pen = p,
            Some(Obj::Brush(b)) => self.dc.brush = b,
            Some(Obj::Font(f)) => self.dc.font = f,
            _ => {}
        }
    }

    pub fn brush_from(style: u32, color: Rgba) -> Brush {
        match style {
            0 => Brush::Solid(color),
            1 => Brush::Null,
            2 => Brush::Solid(lighten(color)),
            _ => Brush::Solid(Rgba::rgb(0xB0, 0xB0, 0xB0)),
        }
    }

    // ---- device context ------------------------------------------------------------------

    pub fn save(&mut self) -> Result<(), MetafileError> {
        if self.saved.len() >= self.limits.max_save_depth {
            return Err(MetafileError::Limit("device contexts nested too deep"));
        }
        self.saved.push(self.dc.clone());
        Ok(())
    }

    /// `RestoreDC`: negative counts back from the last save, positive is an absolute level.
    pub fn restore(&mut self, rel: i32) {
        let n = self.saved.len();
        let target = if rel < 0 {
            n.checked_sub(rel.unsigned_abs() as usize)
        } else {
            (rel as usize).checked_sub(1)
        };
        let Some(target) = target.filter(|t| *t < n) else {
            return;
        };
        let dc = self.saved[target].clone();
        self.saved.truncate(target);
        for _ in dc.clips..self.dc.clips {
            self.b.pop();
        }
        self.dc = dc;
    }

    fn scales(&self) -> (f64, f64) {
        let nz = |v: f64| if v == 0.0 { 1.0 } else { v };
        let unit = |mm: f64| self.dev_per_mm * mm;
        match self.dc.map_mode {
            1 => (1.0, 1.0),
            2 => (unit(0.1), -unit(0.1)),
            3 => (unit(0.01), -unit(0.01)),
            4 => (unit(0.254), -unit(0.254)),
            5 => (unit(0.0254), -unit(0.0254)),
            6 => (unit(25.4 / 1440.0), -unit(25.4 / 1440.0)),
            m => {
                let sx = self.dc.v_ext.0 / nz(self.dc.w_ext.0);
                let sy = self.dc.v_ext.1 / nz(self.dc.w_ext.1);
                if m == MM_ISOTROPIC {
                    let s = sx.abs().min(sy.abs());
                    (s * sx.signum(), s * sy.signum())
                } else {
                    (sx, sy)
                }
            }
        }
    }

    /// Logical units to points, world transform included.
    pub fn total(&self) -> Xf {
        let (sx, sy) = self.scales();
        let map = Xf {
            a: sx,
            b: 0.0,
            c: 0.0,
            d: sy,
            e: self.dc.v_org.0 - self.dc.w_org.0 * sx,
            f: self.dc.v_org.1 - self.dc.w_org.1 * sy,
        };
        self.dc.world.then(map).then(self.dev)
    }

    /// Points per logical unit (geometric mean of the axis scales).
    fn unit(&self) -> f64 {
        self.total().det().abs().sqrt()
    }

    pub fn pt(&self, x: f64, y: f64) -> (f64, f64) {
        self.total().apply(x, y)
    }

    // ---- paths ---------------------------------------------------------------------------

    pub fn begin_path(&mut self) {
        self.path = Some(Vec::new());
        self.path_open = false;
    }

    pub fn end_path(&mut self) {
        if let Some(p) = self.path.take() {
            self.done_path = p;
        }
    }

    pub fn abort_path(&mut self) {
        self.path = None;
        self.done_path.clear();
    }

    pub fn close_figure(&mut self) {
        if let Some(p) = self.path.as_mut() {
            p.push(PathCmd::Close);
            self.path_open = false;
        }
    }

    /// Paints the finished path: fill and/or stroke.
    pub fn paint_done_path(&mut self, fill: bool, stroke: bool) {
        let cmds = std::mem::take(&mut self.done_path);
        self.paint_cmds(cmds, fill, stroke);
    }

    /// `SelectClipPath`: modes copy (5) and intersect (1) clip to the path.
    pub fn clip_done_path(&mut self, mode: u32) {
        let cmds = std::mem::take(&mut self.done_path);
        if !matches!(mode, 1 | 5) || !finite(&cmds) || cmds.is_empty() {
            self.report.skipped += 1;
            return;
        }
        self.b.push_clip_path(Path { cmds }, self.dc.fill_rule);
        self.dc.clips += 1;
    }

    // ---- drawing -------------------------------------------------------------------------

    /// Fills and/or strokes `cmds` (points), or adds them to the open path bracket.
    fn paint_cmds(&mut self, cmds: Vec<PathCmd>, fill: bool, stroke: bool) {
        if let Some(path) = self.path.as_mut() {
            if path.len() + cmds.len() > self.limits.max_path_cmds {
                return;
            }
            path.extend(cmds);
            return;
        }
        if cmds.is_empty() || !finite(&cmds) {
            return;
        }
        if fill {
            if let Brush::Solid(c) = self.dc.brush {
                self.b
                    .fill_path(Path { cmds: cmds.clone() }, self.dc.fill_rule, c);
            }
        }
        if stroke {
            if let Some((s, c)) = self.stroke() {
                self.b.stroke_path(Path { cmds }, s, c);
            }
        }
    }

    fn stroke(&self) -> Option<(Stroke, Rgba)> {
        let pen = &self.dc.pen;
        let kind = pen.style & 0xF;
        if kind == 5 {
            return None;
        }
        let hair = 0.75;
        let w = if pen.cosmetic || pen.width <= 0.0 {
            hair
        } else {
            (pen.width * self.unit()).max(0.25)
        };
        let mut s = Stroke::new(w as f32);
        if pen.cosmetic || pen.style & 0x10000 == 0 {
            s.cap = LineCap::Round;
            s.join = LineJoin::Round;
        } else {
            s.cap = match pen.style & 0xF00 {
                0x100 => LineCap::Square,
                0x200 => LineCap::Butt,
                _ => LineCap::Round,
            };
            s.join = match pen.style & 0xF000 {
                0x1000 => LineJoin::Bevel,
                0x2000 => LineJoin::Miter,
                _ => LineJoin::Round,
            };
        }
        let unit = w.max(1.0);
        let dash: &[f64] = match kind {
            1 => &[3.0, 1.0],
            2 => &[1.0, 1.0],
            3 => &[3.0, 1.0, 1.0, 1.0],
            4 => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            _ => &[],
        };
        if !dash.is_empty() {
            s.cap = LineCap::Butt;
            s.dash = dash.iter().map(|d| (d * unit) as f32).collect();
        }
        Some((s, pen.color))
    }

    fn poly_cmds(&self, pts: &[(f64, f64)], close: bool) -> Vec<PathCmd> {
        let t = self.total();
        let mut out = Vec::with_capacity(pts.len() + 1);
        for (i, &(x, y)) in pts.iter().enumerate() {
            let (px, py) = t.apply(x, y);
            let (px, py) = (px as f32, py as f32);
            out.push(if i == 0 {
                PathCmd::MoveTo(px, py)
            } else {
                PathCmd::LineTo(px, py)
            });
        }
        if close && !pts.is_empty() {
            out.push(PathCmd::Close);
        }
        out
    }

    pub fn move_to(&mut self, x: f64, y: f64) {
        self.dc.cur = (x, y);
        if self.path.is_some() {
            let (px, py) = self.pt(x, y);
            let cmd = PathCmd::MoveTo(px as f32, py as f32);
            self.paint_cmds(vec![cmd], false, false);
            self.path_open = true;
        }
    }

    pub fn line_to(&mut self, x: f64, y: f64) {
        self.poly_line_to(&[(x, y)]);
    }

    /// `PolylineTo`: lines from the current position through `pts`.
    pub fn poly_line_to(&mut self, pts: &[(f64, f64)]) {
        let Some(&last) = pts.last() else { return };
        let mut all = vec![self.dc.cur];
        all.extend_from_slice(pts);
        let mut cmds = self.poly_cmds(&all, false);
        if self.path.is_some() {
            if self.path_open {
                cmds.remove(0);
            }
            self.path_open = true;
            self.paint_cmds(cmds, false, false);
        } else {
            self.paint_cmds(cmds, false, true);
        }
        self.dc.cur = last;
    }

    pub fn polyline(&mut self, pts: &[(f64, f64)]) {
        if self.path.is_some() {
            self.path_open = true;
        }
        let cmds = self.poly_cmds(pts, false);
        self.paint_cmds(cmds, false, true);
        if let Some(&p) = pts.last() {
            self.dc.cur = p;
        }
    }

    pub fn polygon(&mut self, pts: &[(f64, f64)]) {
        let cmds = self.poly_cmds(pts, true);
        self.path_open = false;
        self.paint_cmds(cmds, true, true);
    }

    /// Several closed polygons filled together (even-odd or winding by the DC) and outlined.
    pub fn poly_polygon(&mut self, polys: &[Vec<(f64, f64)>]) {
        let mut cmds = Vec::new();
        for p in polys {
            cmds.extend(self.poly_cmds(p, true));
        }
        self.path_open = false;
        self.paint_cmds(cmds, true, true);
    }

    pub fn poly_polyline(&mut self, polys: &[Vec<(f64, f64)>]) {
        let mut cmds = Vec::new();
        for p in polys {
            cmds.extend(self.poly_cmds(p, false));
        }
        self.paint_cmds(cmds, false, true);
    }

    fn bezier_cmds(&self, start: Option<(f64, f64)>, pts: &[(f64, f64)]) -> Vec<PathCmd> {
        let t = self.total();
        let f = |p: (f64, f64)| {
            let (x, y) = t.apply(p.0, p.1);
            (x as f32, y as f32)
        };
        let mut out = Vec::new();
        let mut rest = pts;
        if let Some(s) = start {
            let (x, y) = f(s);
            out.push(PathCmd::MoveTo(x, y));
        } else if let Some((&first, tail)) = pts.split_first() {
            let (x, y) = f(first);
            out.push(PathCmd::MoveTo(x, y));
            rest = tail;
        }
        for i in 0..rest.len() / 3 {
            let c = &rest[i * 3..i * 3 + 3];
            let (a, b, d) = (f(c[0]), f(c[1]), f(c[2]));
            out.push(PathCmd::CubicTo(a.0, a.1, b.0, b.1, d.0, d.1));
        }
        out
    }

    /// `PolyBezier`: a start point, then three points per curve.
    pub fn poly_bezier(&mut self, pts: &[(f64, f64)]) {
        let cmds = self.bezier_cmds(None, pts);
        if self.path.is_some() {
            self.path_open = true;
        }
        self.paint_cmds(cmds, false, true);
        if let Some(&p) = pts.last() {
            self.dc.cur = p;
        }
    }

    /// `PolyBezierTo`: curves from the current position, three points each.
    pub fn poly_bezier_to(&mut self, pts: &[(f64, f64)]) {
        let mut cmds = self.bezier_cmds(Some(self.dc.cur), pts);
        if self.path.is_some() {
            if self.path_open {
                cmds.remove(0);
            }
            self.path_open = true;
            self.paint_cmds(cmds, false, false);
        } else {
            self.paint_cmds(cmds, false, true);
        }
        if pts.len() >= 3 {
            self.dc.cur = pts[pts.len() - 1];
        }
    }

    /// `PolyDraw`: points with a type each (move 6, line 2, bezier 4, plus 1 to close).
    pub fn poly_draw(&mut self, pts: &[(f64, f64)], types: &[u8]) {
        let t = self.total();
        let f = |p: (f64, f64)| {
            let (x, y) = t.apply(p.0, p.1);
            (x as f32, y as f32)
        };
        let mut cmds = Vec::new();
        let mut i = 0;
        while i < pts.len().min(types.len()) {
            let ty = types[i] & !1;
            let close = types[i] & 1 != 0;
            match ty {
                6 => {
                    let (x, y) = f(pts[i]);
                    cmds.push(PathCmd::MoveTo(x, y));
                    self.dc.cur = pts[i];
                }
                2 => {
                    let (x, y) = f(pts[i]);
                    cmds.push(PathCmd::LineTo(x, y));
                    self.dc.cur = pts[i];
                }
                4 if i + 2 < pts.len().min(types.len()) => {
                    let (a, b, c) = (f(pts[i]), f(pts[i + 1]), f(pts[i + 2]));
                    cmds.push(PathCmd::CubicTo(a.0, a.1, b.0, b.1, c.0, c.1));
                    self.dc.cur = pts[i + 2];
                    i += 2;
                }
                _ => {}
            }
            if close {
                cmds.push(PathCmd::Close);
            }
            i += 1;
        }
        self.paint_cmds(cmds, false, true);
    }

    pub fn rectangle(&mut self, l: f64, t: f64, r: f64, b: f64) {
        let pts = [(l, t), (r, t), (r, b), (l, b)];
        self.polygon(&pts);
    }

    pub fn ellipse(&mut self, l: f64, t: f64, r: f64, b: f64) {
        let mut cmds = self.arc_cmds(l, t, r, b, 0.0, TAU);
        cmds.push(PathCmd::Close);
        self.paint_cmds(cmds, true, true);
    }

    pub fn round_rect(&mut self, l: f64, t: f64, r: f64, b: f64, cw: f64, ch: f64) {
        let (l, r) = (l.min(r), l.max(r));
        let (t, b) = (t.min(b), t.max(b));
        let rx = (cw.abs() / 2.0).min((r - l) / 2.0);
        let ry = (ch.abs() / 2.0).min((b - t) / 2.0);
        if rx <= 0.0 || ry <= 0.0 {
            self.rectangle(l, t, r, b);
            return;
        }
        let tf = self.total();
        let p = |x: f64, y: f64| {
            let (x, y) = tf.apply(x, y);
            (x as f32, y as f32)
        };
        let k = 0.552_284_75;
        let mut cmds = Vec::new();
        let m = p(l + rx, t);
        cmds.push(PathCmd::MoveTo(m.0, m.1));
        let line = |c: &mut Vec<PathCmd>, x, y| {
            let q = p(x, y);
            c.push(PathCmd::LineTo(q.0, q.1));
        };
        let curve = |c: &mut Vec<PathCmd>, a: (f64, f64), b: (f64, f64), d: (f64, f64)| {
            let (a, b, d) = (p(a.0, a.1), p(b.0, b.1), p(d.0, d.1));
            c.push(PathCmd::CubicTo(a.0, a.1, b.0, b.1, d.0, d.1));
        };
        line(&mut cmds, r - rx, t);
        curve(
            &mut cmds,
            (r - rx + rx * k, t),
            (r, t + ry - ry * k),
            (r, t + ry),
        );
        line(&mut cmds, r, b - ry);
        curve(
            &mut cmds,
            (r, b - ry + ry * k),
            (r - rx + rx * k, b),
            (r - rx, b),
        );
        line(&mut cmds, l + rx, b);
        curve(
            &mut cmds,
            (l + rx - rx * k, b),
            (l, b - ry + ry * k),
            (l, b - ry),
        );
        line(&mut cmds, l, t + ry);
        curve(
            &mut cmds,
            (l, t + ry - ry * k),
            (l + rx - rx * k, t),
            (l + rx, t),
        );
        cmds.push(PathCmd::Close);
        self.paint_cmds(cmds, true, true);
    }

    /// Cubic segments of the ellipse in box (`l`,`t`,`r`,`b`) from parametric angle `a0`
    /// through `sweep` radians (logical y down), as points; starts with a `MoveTo`.
    fn arc_cmds(&self, l: f64, t: f64, r: f64, b: f64, a0: f64, sweep: f64) -> Vec<PathCmd> {
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        let (rx, ry) = ((r - l).abs() / 2.0, (b - t).abs() / 2.0);
        let tf = self.total();
        let p = |x: f64, y: f64| {
            let (x, y) = tf.apply(cx + rx * x, cy + ry * y);
            (x as f32, y as f32)
        };
        let n = ((sweep.abs() / (PI / 2.0)).ceil() as usize).clamp(1, 4);
        let step = sweep / n as f64;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        let s = p(a0.cos(), a0.sin());
        let mut out = vec![PathCmd::MoveTo(s.0, s.1)];
        for i in 0..n {
            let (t0, t1) = (a0 + step * i as f64, a0 + step * (i + 1) as f64);
            let c1 = p(t0.cos() - k * t0.sin(), t0.sin() + k * t0.cos());
            let c2 = p(t1.cos() + k * t1.sin(), t1.sin() - k * t1.cos());
            let e = p(t1.cos(), t1.sin());
            out.push(PathCmd::CubicTo(c1.0, c1.1, c2.0, c2.1, e.0, e.1));
        }
        out
    }

    /// Arc, pie or chord of the ellipse in the box, from the ray through `start` to the ray
    /// through `end`, counter-clockwise on the page unless the DC says otherwise.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(
        &mut self,
        kind: ArcKind,
        (l, t, r, b): (f64, f64, f64, f64),
        start: (f64, f64),
        end: (f64, f64),
    ) {
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        let (rx, ry) = (
            ((r - l) / 2.0).abs().max(1e-9),
            ((b - t) / 2.0).abs().max(1e-9),
        );
        let ang = |p: (f64, f64)| ((p.1 - cy) / ry).atan2((p.0 - cx) / rx);
        let (a0, a1) = (ang(start), ang(end));
        let decreasing = self.dc.arc_ccw == (self.total().det() > 0.0);
        let mut sweep = if decreasing {
            -(a0 - a1).rem_euclid(TAU)
        } else {
            (a1 - a0).rem_euclid(TAU)
        };
        if sweep.abs() < 1e-9 {
            sweep = if decreasing { -TAU } else { TAU };
        }
        let (l, r) = (l.min(r), l.max(r));
        let (t, b) = (t.min(b), t.max(b));
        let mut cmds = self.arc_cmds(l, t, r, b, a0, sweep);
        let tf = self.total();
        let c = tf.apply(cx, cy);
        match kind {
            ArcKind::Arc => self.paint_cmds(cmds, false, true),
            ArcKind::Chord => {
                cmds.push(PathCmd::Close);
                self.paint_cmds(cmds, true, true);
            }
            ArcKind::Pie => {
                let mut pie = vec![PathCmd::MoveTo(c.0 as f32, c.1 as f32)];
                if let Some(PathCmd::MoveTo(x, y)) = cmds.first().copied() {
                    pie.push(PathCmd::LineTo(x, y));
                }
                pie.extend(cmds.into_iter().skip(1));
                pie.push(PathCmd::Close);
                self.paint_cmds(pie, true, true);
            }
        }
    }

    // ---- clipping ------------------------------------------------------------------------

    pub fn intersect_clip(&mut self, l: f64, t: f64, r: f64, b: f64) {
        if self.dc.clips >= crate::display::MAX_DEPTH - 8 {
            self.report.skipped += 1;
            return;
        }
        let tf = self.total();
        if tf.b.abs() < 1e-9 && tf.c.abs() < 1e-9 {
            let (x0, y0) = tf.apply(l, t);
            let (x1, y1) = tf.apply(r, b);
            let rect = Rect::new(
                x0.min(x1) as f32,
                y0.min(y1) as f32,
                (x1 - x0).abs() as f32,
                (y1 - y0).abs() as f32,
            );
            self.b.push_clip_rect(rect);
        } else {
            let cmds = self.poly_cmds(&[(l, t), (r, t), (r, b), (l, b)], true);
            self.b.push_clip_path(Path { cmds }, FillRule::NonZero);
        }
        self.dc.clips += 1;
    }

    // ---- pictures ------------------------------------------------------------------------

    /// Draws the DIB `bmi` + `bits` (source rectangle in pixels) into the logical rectangle
    /// `dest` (width or height may be negative to mirror).
    pub fn draw_dib(
        &mut self,
        bmi: &[u8],
        bits: &[u8],
        src: (i32, i32, i32, i32),
        dest: (f64, f64, f64, f64),
        use_alpha: bool,
    ) {
        let left = self.limits.max_total_pixels.saturating_sub(self.pixels);
        let max = self.limits.max_bitmap_pixels.min(left);
        match dib::decode(bmi, bits, max, use_alpha) {
            Some(pic) => {
                self.pixels += u64::from(pic.width) * u64::from(pic.height);
                self.draw_picture(pic, src, dest);
            }
            None => {
                self.report.skipped += 1;
                self.gray_box(dest);
            }
        }
    }

    /// Like [`Gdi::draw_dib`] for a DIB in one block.
    pub fn draw_packed_dib(
        &mut self,
        dib: &[u8],
        src: (i32, i32, i32, i32),
        dest: (f64, f64, f64, f64),
    ) {
        let left = self.limits.max_total_pixels.saturating_sub(self.pixels);
        let max = self.limits.max_bitmap_pixels.min(left);
        match dib::decode_packed(dib, max, false) {
            Some(pic) => {
                self.pixels += u64::from(pic.width) * u64::from(pic.height);
                self.draw_picture(pic, src, dest);
            }
            None => {
                self.report.skipped += 1;
                self.gray_box(dest);
            }
        }
    }

    fn gray_box(&mut self, dest: (f64, f64, f64, f64)) {
        let (x, y, w, h) = dest;
        let cmds = self.poly_cmds(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true);
        if finite(&cmds) && self.path.is_none() {
            self.b.fill_path(
                Path { cmds },
                FillRule::NonZero,
                Rgba::rgb(0xE6, 0xE6, 0xE6),
            );
        }
    }

    fn draw_picture(
        &mut self,
        pic: Picture,
        src: (i32, i32, i32, i32),
        dest: (f64, f64, f64, f64),
    ) {
        if self.path.is_some() {
            return;
        }
        let (x, y, w, h) = dest;
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite())
            || w == 0.0
            || h == 0.0
        {
            return;
        }
        let (pw, ph) = (f64::from(pic.width), f64::from(pic.height));
        let (sx, sy, sw, sh) = src;
        let crop = if sw > 0
            && sh > 0
            && (sx, sy, sw, sh) != (0, 0, pic.width as i32, pic.height as i32)
        {
            let x0 = (f64::from(sx) / pw).clamp(0.0, 1.0);
            let y0 = (f64::from(sy) / ph).clamp(0.0, 1.0);
            let x1 = (f64::from(sx + sw) / pw).clamp(0.0, 1.0);
            let y1 = (f64::from(sy + sh) / ph).clamp(0.0, 1.0);
            (x1 > x0 && y1 > y0)
                .then(|| Rect::new(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32))
        } else {
            None
        };
        let id = self.b.image(pic.mime, &pic.data);
        let rect = Rect::new(
            x.min(x + w) as f32,
            y.min(y + h) as f32,
            w.abs() as f32,
            h.abs() as f32,
        );
        self.b.push_transform(self.total().affine());
        let flip_x = w < 0.0;
        let flip_y = h < 0.0;
        if flip_x || flip_y {
            let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            let (fx, fy) = (
                if flip_x { -1.0 } else { 1.0 },
                if flip_y { -1.0 } else { 1.0 },
            );
            self.b.push_transform(Affine {
                a: fx,
                b: 0.0,
                c: 0.0,
                d: fy,
                e: cx - fx * cx,
                f: cy - fy * cy,
            });
            self.b.draw_image(id, rect, crop);
            self.b.pop();
        } else {
            self.b.draw_image(id, rect, crop);
        }
        self.b.pop();
    }

    /// `PatBlt`-like fill of a logical rectangle with the brush, black or white.
    pub fn fill_logical_rect(&mut self, rect: (f64, f64, f64, f64), color: Option<Rgba>) {
        let (x, y, w, h) = rect;
        let cmds = self.poly_cmds(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true);
        if self.path.is_some() || !finite(&cmds) {
            return;
        }
        let c = color.or(match self.dc.brush {
            Brush::Solid(c) => Some(c),
            Brush::Null => None,
        });
        if let Some(c) = c {
            self.b.fill_path(Path { cmds }, FillRule::NonZero, c);
        }
    }

    // ---- text ----------------------------------------------------------------------------

    pub fn charset(&self) -> u8 {
        self.dc.font.charset
    }

    /// Draws `text` with its reference point at logical (`x`, `y`) (the current position when
    /// the alignment says so). `opaque` is the logical rectangle to fill with the background
    /// colour first (`ExtTextOut` with `ETO_OPAQUE`).
    pub fn text_out(&mut self, x: f64, y: f64, text: &str, opts: u32, rect: Option<[f64; 4]>) {
        if self.path.is_some() {
            return;
        }
        let text: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        if text.trim().is_empty() && opts & ETO_OPAQUE == 0 {
            return;
        }
        self.chars = self.chars.saturating_add(text.len());
        if self.chars > self.limits.max_text_chars {
            self.report.skipped += 1;
            return;
        }
        if let (Some([l, t, r, b]), true) = (rect, opts & ETO_OPAQUE != 0) {
            self.fill_logical_rect((l, t, r - l, b - t), Some(self.dc.bk_color));
        }
        let (x, y) = if self.dc.text_align & TA_UPDATECP != 0 {
            self.dc.cur
        } else {
            (x, y)
        };
        let f = self.dc.font.clone();
        let h = f64::from(f.height.unsigned_abs());
        let h = if h == 0.0 { 12.0 } else { h };
        let em = if f.height > 0 { h * 0.87 } else { h };
        let tf = self.total();
        let y_scale = tf.b.hypot(tf.d);
        let size = em * y_scale;
        if !(size.is_finite() && (0.5..=2000.0).contains(&size)) || text.trim().is_empty() {
            return;
        }
        let mut style = RunStyle::new(f.face.clone(), size as f32);
        style.bold = f.weight >= 600;
        style.italic = f.italic;
        style.underline = f.underline;
        style.strike = f.strike;
        style.color = self.dc.text_color;
        let para = Paragraph::plain(text, style);
        let Ok(laid) = layout_paragraph(self.fonts, &para, 1.0e6) else {
            self.report.skipped += 1;
            return;
        };
        let Some(line) = laid.lines.first() else {
            return;
        };
        let (w, height, base) = (line.width_used, line.height, line.baseline);
        let align = self.dc.text_align;
        let ox = match align & 6 {
            2 => -w,
            6 => -w / 2.0,
            _ => 0.0,
        };
        let oy = match align & 24 {
            24 => -base,
            8 => -height,
            _ => 0.0,
        };
        let (px, py) = tf.apply(x, y);
        if !(px.is_finite() && py.is_finite()) {
            return;
        }
        let rot = Affine::translate(px as f32, py as f32)
            .then_after(Affine::rotate(-(f.escapement as f32) / 10.0));
        self.b.push_transform(rot);
        if self.dc.bk_opaque && opts & ETO_OPAQUE == 0 {
            self.b
                .fill_rect(Rect::new(ox, oy, w, height), self.dc.bk_color);
        }
        self.b.paragraph(&laid, ox, oy);
        self.b.pop();
        if align & TA_UPDATECP != 0 && tf.a.abs() > 1e-12 {
            self.dc.cur.0 += f64::from(w) / tf.a;
        }
    }
}

fn finite(cmds: &[PathCmd]) -> bool {
    cmds.iter().all(|c| match *c {
        PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => x.abs() < 1e9 && y.abs() < 1e9,
        PathCmd::QuadTo(a, b, c, d) => [a, b, c, d].iter().all(|v| v.abs() < 1e9),
        PathCmd::CubicTo(a, b, c, d, e, f) => [a, b, c, d, e, f].iter().all(|v| v.abs() < 1e9),
        PathCmd::Close => true,
    })
}

impl Pen {
    pub fn new(style: u32, width: f64, color: Rgba, cosmetic: bool) -> Pen {
        Pen {
            style,
            width,
            color,
            cosmetic,
        }
    }
}

/// Text of a byte string in the charset of the font (ANSI, with Vietnamese; other multi-byte
/// code pages keep only their ASCII part).
pub(crate) fn decode_ansi(bytes: &[u8], charset: u8) -> String {
    use unicode_normalization::UnicodeNormalization;
    let s: String = bytes
        .iter()
        .map(|&b| match (b, charset) {
            (0..=0x7F, _) => char::from(b),
            (_, 128 | 129 | 134 | 136) => ' ',
            (0xC0..=0xFF, 163) => VIET[usize::from(b - 0xC0)],
            (0x80..=0x9F, _) => CP1252[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect();
    if charset == 163 {
        s.nfc().collect()
    } else {
        s
    }
}

const CP1252: [char; 32] = [
    '€', ' ', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', ' ', 'Ž', ' ', ' ', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', ' ', 'ž', 'Ÿ',
];

/// Windows-1258 (Vietnamese) 0xC0..=0xFF; accents are combining marks, composed afterwards.
const VIET: [char; 64] = [
    'À', 'Á', 'Â', 'Ă', 'Ä', 'Å', 'Æ', 'Ç', 'È', 'É', 'Ê', 'Ë', '\u{300}', 'Í', 'Î', 'Ï', 'Đ', 'Ñ',
    '\u{309}', 'Ó', 'Ô', 'Ơ', 'Ö', '×', 'Ø', 'Ù', 'Ú', 'Û', 'Ü', 'Ư', '\u{303}', 'ß', 'à', 'á',
    'â', 'ă', 'ä', 'å', 'æ', 'ç', 'è', 'é', 'ê', 'ë', '\u{301}', 'í', 'î', 'ï', 'đ', 'ñ',
    '\u{323}', 'ó', 'ô', 'ơ', 'ö', '÷', 'ø', 'ù', 'ú', 'û', 'ü', 'ư', '\u{20AB}', 'ÿ',
];
