//! EMF (MS-EMF) records played on the GDI model. EMF+ comments are ignored: dual files carry
//! the same picture as plain EMF records.

use super::gdi::{colorref, decode_ansi, ArcKind, Brush, FontSpec, Gdi, Obj, Pen, Xf};
use super::{f32_at, i16_at, i32_at, u32_at, Limits, MetafileError, Report};
use crate::color::Rgba;
use crate::display::{DisplayList, FillRule};
use crate::text::FontLibrary;

const SIGNATURE: u32 = 0x464D_4520;
const SRCCOPY: u32 = 0x00CC_0020;
const PATCOPY: u32 = 0x00F0_0021;
const BLACKNESS: u32 = 0x0000_0042;
const WHITENESS: u32 = 0x00FF_0062;
const HEADER_MIN: usize = 88;

pub(crate) fn is_emf(b: &[u8]) -> bool {
    u32_at(b, 0) == Some(1) && u32_at(b, 40) == Some(SIGNATURE) && b.len() >= HEADER_MIN
}

/// One record: type and its bytes (type and size fields included, so offsets are the ones of
/// the specification).
struct Rec<'a> {
    kind: u32,
    d: &'a [u8],
}

impl Rec<'_> {
    fn i(&self, at: usize) -> i32 {
        i32_at(self.d, at).unwrap_or(0)
    }

    fn u(&self, at: usize) -> u32 {
        u32_at(self.d, at).unwrap_or(0)
    }

    fn f(&self, at: usize) -> f64 {
        f64::from(f32_at(self.d, at).unwrap_or(0.0))
    }

    fn fi(&self, at: usize) -> f64 {
        f64::from(self.i(at))
    }
}

/// The records of a stream; stops after EOF or at a damaged record (`cut` is then set).
struct Records<'a> {
    b: &'a [u8],
    at: usize,
    done: bool,
    cut: bool,
}

impl<'a> Iterator for Records<'a> {
    type Item = Rec<'a>;

    fn next(&mut self) -> Option<Rec<'a>> {
        if self.done || self.at >= self.b.len() {
            return None;
        }
        let kind = u32_at(self.b, self.at);
        let size = u32_at(self.b, self.at + 4).map(|s| s as usize);
        let (Some(kind), Some(size)) = (
            kind,
            size.filter(|s| *s >= 8 && self.at + s <= self.b.len()),
        ) else {
            self.cut = true;
            self.done = true;
            return None;
        };
        let rec = Rec {
            kind,
            d: &self.b[self.at..self.at + size],
        };
        self.at += size;
        self.done = kind == 14;
        Some(rec)
    }
}

fn records(b: &[u8]) -> Records<'_> {
    let first = u32_at(b, 4).map_or(HEADER_MIN, |s| (s as usize).max(HEADER_MIN));
    Records {
        b,
        at: first.min(b.len()),
        done: false,
        cut: false,
    }
}

pub(crate) fn check(b: &[u8], limits: &Limits) -> Result<(), MetafileError> {
    frame(b)?;
    let mut n = 0usize;
    for _ in records(b) {
        n += 1;
        if n > limits.max_records {
            return Err(MetafileError::Limit("too many records"));
        }
    }
    Ok(())
}

/// What the header says about the picture's place and the reference device.
struct Frame {
    /// Device units per millimetre (x, y).
    dev_per_mm: (f64, f64),
    /// Frame origin and size, millimetres.
    origin: (f64, f64),
    size: (f64, f64),
}

fn frame(b: &[u8]) -> Result<Frame, MetafileError> {
    let n = |at: usize| f64::from(i32_at(b, at).unwrap_or(0));
    let (dev, mm) = ((n(72), n(76)), (n(80), n(84)));
    let dpm = |d: f64, m: f64| {
        if d > 0.0 && m > 0.0 {
            d / m
        } else {
            96.0 / 25.4
        }
    };
    let dev_per_mm = (dpm(dev.0, mm.0), dpm(dev.1, mm.1));
    // Frame in 0.01 mm; bounds in device units (inclusive).
    let (fl, ft, fr, fb) = (n(24), n(28), n(32), n(36));
    let (bl, bt, br, bb) = (n(8), n(12), n(16), n(20));
    let (origin, size) = if fr > fl && fb > ft {
        (
            (fl / 100.0, ft / 100.0),
            ((fr - fl) / 100.0, (fb - ft) / 100.0),
        )
    } else if br >= bl && bb >= bt {
        (
            (bl / dev_per_mm.0, bt / dev_per_mm.1),
            (
                (br - bl + 1.0) / dev_per_mm.0,
                (bb - bt + 1.0) / dev_per_mm.1,
            ),
        )
    } else {
        return Err(MetafileError::Malformed("empty frame"));
    };
    let sane = |v: f64| (1e-3..1e5).contains(&v);
    if !(sane(size.0) && sane(size.1)) {
        return Err(MetafileError::Malformed("empty frame"));
    }
    Ok(Frame {
        dev_per_mm,
        origin,
        size,
    })
}

pub(crate) fn render(
    b: &[u8],
    fonts: &FontLibrary,
    limits: &Limits,
) -> Result<(DisplayList, Report), MetafileError> {
    let fr = frame(b)?;
    let k = 72.0 / 25.4;
    let mut g = Gdi::new(
        fonts,
        limits,
        (fr.size.0 * k) as f32,
        (fr.size.1 * k) as f32,
    );
    g.dev_per_mm = fr.dev_per_mm.0;
    g.dev = Xf {
        a: k / fr.dev_per_mm.0,
        b: 0.0,
        c: 0.0,
        d: k / fr.dev_per_mm.1,
        e: -fr.origin.0 * k,
        f: -fr.origin.1 * k,
    };
    let mut recs = records(b);
    for rec in recs.by_ref() {
        g.tick()?;
        play(&mut g, &rec)?;
    }
    let truncated = recs.cut;
    let (list, mut report) = g.finish();
    report.truncated = truncated;
    Ok((list, report))
}

/// Points of 32-bit (or 16-bit) pairs: `count` of them from byte `at`.
fn points(
    r: &Rec<'_>,
    at: usize,
    count: usize,
    wide: bool,
    limits: &Limits,
) -> Result<Vec<(f64, f64)>, MetafileError> {
    if count > limits.max_path_cmds {
        return Err(MetafileError::Limit("too many points"));
    }
    let step = if wide { 8 } else { 4 };
    let n = count.min(r.d.len().saturating_sub(at) / step);
    Ok((0..n)
        .map(|i| {
            let o = at + i * step;
            if wide {
                (r.fi(o), r.fi(o + 4))
            } else {
                (
                    f64::from(i16_at(r.d, o).unwrap_or(0)),
                    f64::from(i16_at(r.d, o + 2).unwrap_or(0)),
                )
            }
        })
        .collect())
}

/// Several polygons or polylines of a `PolyPolygon` or `PolyPolyline` record.
fn polys(r: &Rec<'_>, wide: bool, limits: &Limits) -> Result<Vec<Vec<(f64, f64)>>, MetafileError> {
    let n = r.u(24) as usize;
    let total = r.u(28) as usize;
    if n > limits.max_path_cmds {
        return Err(MetafileError::Limit("too many polygons"));
    }
    let counts: Vec<usize> = (0..n).map(|i| r.u(32 + i * 4) as usize).collect();
    let sum: usize = counts.iter().fold(0usize, |a, c| a.saturating_add(*c));
    let all = points(r, 32 + n * 4, total.min(sum), wide, limits)?;
    let mut out = Vec::with_capacity(n);
    let mut at = 0usize;
    for c in counts {
        let end = at.saturating_add(c).min(all.len());
        out.push(all[at..end].to_vec());
        at = end;
    }
    Ok(out)
}

fn rect(r: &Rec<'_>, at: usize) -> (f64, f64, f64, f64) {
    (r.fi(at), r.fi(at + 4), r.fi(at + 8), r.fi(at + 12))
}

fn play(g: &mut Gdi<'_>, r: &Rec<'_>) -> Result<(), MetafileError> {
    let lim = g.limits;
    match r.kind {
        // Polybezier, polygon, polyline, polybezierto, polylineto (32-bit, then 16-bit).
        2..=6 | 85..=89 => {
            let wide = r.kind < 10;
            let kind = if wide { r.kind } else { r.kind - 83 };
            let pts = points(r, 28, r.u(24) as usize, wide, lim)?;
            match kind {
                2 => g.poly_bezier(&pts),
                3 => g.polygon(&pts),
                4 => g.polyline(&pts),
                5 => g.poly_bezier_to(&pts),
                _ => g.poly_line_to(&pts),
            }
        }
        7 | 90 => {
            let p = polys(r, r.kind == 7, lim)?;
            g.poly_polyline(&p);
        }
        8 | 91 => {
            let p = polys(r, r.kind == 8, lim)?;
            g.poly_polygon(&p);
        }
        56 | 92 => {
            let wide = r.kind == 56;
            let n = r.u(24) as usize;
            let pts = points(r, 28, n, wide, lim)?;
            let at = 28 + pts.len() * if wide { 8 } else { 4 };
            let types = r.d.get(at..at + pts.len()).unwrap_or(&[]);
            g.poly_draw(&pts, types);
        }
        9 => g.dc.w_ext = (r.fi(8), r.fi(12)),
        10 => g.dc.w_org = (r.fi(8), r.fi(12)),
        11 => g.dc.v_ext = (r.fi(8), r.fi(12)),
        12 => g.dc.v_org = (r.fi(8), r.fi(12)),
        17 => g.dc.map_mode = r.u(8),
        18 => g.dc.bk_opaque = r.u(8) == 2,
        19 => {
            g.dc.fill_rule = if r.u(8) == 2 {
                FillRule::NonZero
            } else {
                FillRule::EvenOdd
            }
        }
        22 => g.dc.text_align = r.u(8),
        24 => g.dc.text_color = colorref(r.u(8)),
        25 => g.dc.bk_color = colorref(r.u(8)),
        27 => g.move_to(r.fi(8), r.fi(12)),
        54 => g.line_to(r.fi(8), r.fi(12)),
        30 => {
            let (l, t, rr, b) = rect(r, 8);
            g.intersect_clip(l, t, rr, b);
        }
        31 | 32 => {
            // ScaleViewportExtEx / ScaleWindowExtEx: xNum, xDenom, yNum, yDenom.
            let scale = |v: f64, num: f64, den: f64| if den == 0.0 { v } else { v * num / den };
            let (xn, xd, yn, yd) = (r.fi(8), r.fi(12), r.fi(16), r.fi(20));
            let e = if r.kind == 31 {
                &mut g.dc.v_ext
            } else {
                &mut g.dc.w_ext
            };
            *e = (scale(e.0, xn, xd), scale(e.1, yn, yd));
        }
        33 => g.save()?,
        34 => g.restore(r.i(8)),
        35 | 36 => {
            let x = Xf {
                a: r.f(8),
                b: r.f(12),
                c: r.f(16),
                d: r.f(20),
                e: r.f(24),
                f: r.f(28),
            };
            let cur = g.dc.world;
            g.dc.world = match (r.kind, r.u(32)) {
                (35, _) | (36, 4) => x,
                (36, 1) => Xf::IDENTITY,
                // Left: the new matrix applies first, then the current one. Right: reverse.
                (36, 2) => x.then(cur),
                (36, 3) => cur.then(x),
                _ => cur,
            };
        }
        37 => {
            let h = r.u(8);
            if h & 0x8000_0000 != 0 {
                g.select_stock(h & 0x7FFF_FFFF);
            } else {
                g.select_object(h as usize);
            }
        }
        38 => {
            let pen = Pen::new(r.u(12), r.fi(16).max(0.0), colorref(r.u(24)), false);
            g.set_object(r.u(8) as usize, Obj::Pen(pen))?;
        }
        95 => {
            let style = r.u(28);
            let cosmetic = style & 0x0001_0000 == 0;
            let pen = Pen::new(style, f64::from(r.u(32)), colorref(r.u(40)), cosmetic);
            g.set_object(r.u(8) as usize, Obj::Pen(pen))?;
        }
        39 => {
            let brush = Gdi::brush_from(r.u(12), colorref(r.u(16)));
            g.set_object(r.u(8) as usize, Obj::Brush(brush))?;
        }
        93 | 94 => {
            let gray = Brush::Solid(Rgba::rgb(0xB0, 0xB0, 0xB0));
            g.set_object(r.u(8) as usize, Obj::Brush(gray))?;
        }
        49 | 99 | 122 => g.set_object(r.u(8) as usize, Obj::Other)?,
        40 => g.delete_object(r.u(8) as usize),
        82 => {
            let units: Vec<u16> = (0..32)
                .map_while(|i| {
                    let v = super::u16_at(r.d, 44 + i * 2)?;
                    (v != 0).then_some(v)
                })
                .collect();
            let face = String::from_utf16_lossy(&units);
            g.set_object(
                r.u(8) as usize,
                Obj::Font(FontSpec {
                    height: r.i(12),
                    escapement: r.i(20),
                    weight: r.i(28),
                    italic: r.d.get(32).is_some_and(|v| *v != 0),
                    underline: r.d.get(33).is_some_and(|v| *v != 0),
                    strike: r.d.get(34).is_some_and(|v| *v != 0),
                    charset: *r.d.get(35).unwrap_or(&0),
                    face: if face.trim().is_empty() {
                        "Arial".into()
                    } else {
                        face
                    },
                }),
            )?;
        }
        42 => {
            let (l, t, rr, b) = rect(r, 8);
            g.ellipse(l, t, rr, b);
        }
        43 => {
            let (l, t, rr, b) = rect(r, 8);
            g.rectangle(l, t, rr, b);
        }
        44 => {
            let (l, t, rr, b) = rect(r, 8);
            g.round_rect(l, t, rr, b, r.fi(24), r.fi(28));
        }
        45 | 46 | 47 | 55 => {
            let kind = match r.kind {
                46 => ArcKind::Chord,
                47 => ArcKind::Pie,
                _ => ArcKind::Arc,
            };
            let end = (r.fi(32), r.fi(36));
            g.arc(kind, rect(r, 8), (r.fi(24), r.fi(28)), end);
            if r.kind == 55 {
                g.dc.cur = end;
            }
        }
        57 => g.dc.arc_ccw = r.u(8) != 2,
        59 => g.begin_path(),
        60 => g.end_path(),
        61 => g.close_figure(),
        62 => g.paint_done_path(true, false),
        63 => g.paint_done_path(true, true),
        64 => g.paint_done_path(false, true),
        67 => g.clip_done_path(r.u(8)),
        68 => g.abort_path(),
        // A comment: EMF+ and others are opaque.
        70 => {}
        76 | 77 | 114 | 116 => stretch_blt(g, r),
        80 => {
            let (sx, sy, cx, cy) = (r.i(32), r.i(36), r.i(40), r.i(44));
            let dest = (r.fi(24), r.fi(28), f64::from(cx), f64::from(cy));
            dib_draw(g, r, 48, SRCCOPY, (sx, sy, cx, cy), dest, false);
        }
        81 => {
            let src = (r.i(32), r.i(36), r.i(40), r.i(44));
            let dest = (r.fi(24), r.fi(28), r.fi(72), r.fi(76));
            dib_draw(g, r, 48, r.u(68), src, dest, false);
        }
        83 | 84 => {
            let n = r.u(44) as usize;
            let off = r.u(48) as usize;
            let opts = r.u(52);
            let text = if r.kind == 84 {
                let units: Vec<u16> = (0..n.min(r.d.len() / 2))
                    .map_while(|i| super::u16_at(r.d, off.checked_add(i * 2)?))
                    .collect();
                Some(String::from_utf16_lossy(&units))
            } else {
                off.checked_add(n)
                    .and_then(|e| r.d.get(off..e))
                    .map(|s| decode_ansi(s, g.charset()))
            };
            match text {
                Some(t) => {
                    let (l, tp, rr, b) = rect(r, 56);
                    g.text_out(r.fi(36), r.fi(40), &t, opts, Some([l, tp, rr, b]));
                }
                None => g.report.skipped += 1,
            }
        }
        108 => {
            let (n, opts) = (r.u(16) as usize, r.u(20));
            let mut at = 36usize;
            let mut clip = None;
            if opts & 0x100 == 0 {
                let (l, t, rr, b) = rect(r, 36);
                clip = Some([l, t, rr, b]);
                at = 52;
            }
            let text = if opts & 0x200 != 0 {
                r.d.get(at..at.saturating_add(n))
                    .map(|s| decode_ansi(s, g.charset()))
            } else {
                let units: Vec<u16> = (0..n.min(r.d.len() / 2))
                    .map_while(|i| super::u16_at(r.d, at.checked_add(i * 2)?))
                    .collect();
                Some(String::from_utf16_lossy(&units))
            };
            if let Some(t) = text {
                g.text_out(r.fi(8), r.fi(12), &t, opts, clip);
            }
        }
        // Header, EOF, and state that does not change a drawing: brush origin, mapper flags,
        // ROP2, stretch mode, colour adjustment, meta region, miter limit, palettes, colour
        // spaces, ICM, layout, text justification.
        1
        | 14
        | 13
        | 16
        | 20
        | 21
        | 23
        | 28
        | 48
        | 50..=52
        | 58
        | 98
        | 100
        | 101
        | 112
        | 113
        | 115
        | 120 => {}
        _ => g.report.skipped += 1,
    }
    Ok(())
}

/// `BitBlt`, `StretchBlt`, `AlphaBlend` and `TransparentBlt`.
fn stretch_blt(g: &mut Gdi<'_>, r: &Rec<'_>) {
    let (x, y, cx, cy) = (r.fi(24), r.fi(28), r.fi(32), r.fi(36));
    let (sx, sy) = (r.i(44), r.i(48));
    let (scx, scy) = match r.kind {
        76 => (r.i(32), r.i(36)),
        _ => (r.i(100), r.i(104)),
    };
    let rop = match r.kind {
        76 | 77 => r.u(40),
        _ => SRCCOPY,
    };
    let alpha = r.kind == 114 && r.d.get(43).is_some_and(|v| v & 1 != 0);
    dib_draw(g, r, 84, rop, (sx, sy, scx, scy), (x, y, cx, cy), alpha);
}

/// Draws the DIB whose offsets sit at `at` (offBmi, cbBmi, offBits, cbBits), or fills a
/// rectangle for the raster operations that need no source.
fn dib_draw(
    g: &mut Gdi<'_>,
    r: &Rec<'_>,
    at: usize,
    rop: u32,
    src: (i32, i32, i32, i32),
    dest: (f64, f64, f64, f64),
    alpha: bool,
) {
    let slice = |off: usize, len: usize| -> Option<&[u8]> {
        (len > 0).then_some(())?;
        r.d.get(off..off.checked_add(len)?)
    };
    let bmi = slice(r.u(at) as usize, r.u(at + 4) as usize);
    let bits = slice(r.u(at + 8) as usize, r.u(at + 12) as usize);
    match (rop, bmi, bits) {
        (SRCCOPY, Some(bmi), Some(bits)) => g.draw_dib(bmi, bits, src, dest, alpha),
        (PATCOPY, _, _) => g.fill_logical_rect(dest, None),
        (BLACKNESS, _, _) => g.fill_logical_rect(dest, Some(Rgba::BLACK)),
        (WHITENESS, _, _) => g.fill_logical_rect(dest, Some(Rgba::WHITE)),
        _ => g.report.skipped += 1,
    }
}
