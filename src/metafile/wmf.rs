//! WMF (MS-WMF) records played on the GDI model.

use super::gdi::{
    colorref, decode_ansi, ArcKind, Brush, FontSpec, Gdi, Obj, Pen, Xf, MM_ANISOTROPIC,
};
use super::{i16_at, u16_at, u32_at, Limits, MetafileError, Report};
use crate::color::Rgba;
use crate::display::{DisplayList, FillRule};
use crate::text::FontLibrary;

const PLACEABLE_KEY: u32 = 0x9AC6_CDD7;
const SRCCOPY: u32 = 0x00CC_0020;
const PATCOPY: u32 = 0x00F0_0021;
const BLACKNESS: u32 = 0x0000_0042;
const WHITENESS: u32 = 0x00FF_0062;

pub(crate) fn is_wmf(b: &[u8]) -> bool {
    u32_at(b, 0) == Some(PLACEABLE_KEY)
        || (matches!(u16_at(b, 0), Some(1 | 2))
            && u16_at(b, 2) == Some(9)
            && matches!(u16_at(b, 4), Some(0x100 | 0x300)))
}

struct Header {
    /// The placeable header's bounding box (left, top, right, bottom) and units per inch.
    bbox: Option<([i16; 4], u16)>,
    first_record: usize,
}

fn header(b: &[u8]) -> Result<Header, MetafileError> {
    let mut at = 0;
    let mut bbox = None;
    if u32_at(b, 0) == Some(PLACEABLE_KEY) {
        let rect = (i16_at(b, 6), i16_at(b, 8), i16_at(b, 10), i16_at(b, 12));
        let (Some(l), Some(t), Some(r), Some(bt), Some(inch)) =
            (rect.0, rect.1, rect.2, rect.3, u16_at(b, 14))
        else {
            return Err(MetafileError::Malformed("short placeable header"));
        };
        bbox = Some(([l, t, r, bt], inch));
        at = 22;
    }
    if !matches!(u16_at(b, at), Some(1 | 2)) || u16_at(b, at + 2) != Some(9) {
        return Err(MetafileError::Malformed("bad WMF header"));
    }
    Ok(Header {
        bbox,
        first_record: at + 18,
    })
}

/// One record: function and parameter bytes.
struct Rec<'a> {
    func: u16,
    params: &'a [u8],
}

/// The records of a stream. Stops after EOF or at a damaged record (`cut` is then set).
struct Records<'a> {
    b: &'a [u8],
    at: usize,
    done: bool,
    cut: bool,
}

impl<'a> Records<'a> {
    fn new(b: &'a [u8], at: usize) -> Records<'a> {
        Records {
            b,
            at,
            done: false,
            cut: false,
        }
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = Rec<'a>;

    fn next(&mut self) -> Option<Rec<'a>> {
        if self.done || self.at >= self.b.len() {
            return None;
        }
        let words = u32_at(self.b, self.at);
        let func = u16_at(self.b, self.at + 4);
        let len = words.and_then(|w| (w as usize).checked_mul(2));
        let (Some(func), Some(len)) =
            (func, len.filter(|l| *l >= 6 && self.at + l <= self.b.len()))
        else {
            self.cut = true;
            self.done = true;
            return None;
        };
        let rec = Rec {
            func,
            params: &self.b[self.at + 6..self.at + len],
        };
        self.at += len;
        self.done = func == 0;
        Some(rec)
    }
}

pub(crate) fn check(b: &[u8], limits: &Limits) -> Result<(), MetafileError> {
    let h = header(b)?;
    if h.bbox.is_none() && window(b, h.first_record).is_none() {
        return Err(MetafileError::Malformed("no frame"));
    }
    let mut n = 0usize;
    for _ in Records::new(b, h.first_record) {
        n += 1;
        if n > limits.max_records {
            return Err(MetafileError::Limit("too many records"));
        }
    }
    if n == 0 {
        return Err(MetafileError::Malformed("no records"));
    }
    Ok(())
}

/// The first window origin and extent a file sets (for files without a placeable header).
fn window(b: &[u8], first: usize) -> Option<((f64, f64), (f64, f64))> {
    let (mut org, mut ext) = (None, None);
    for r in Records::new(b, first) {
        let at = |i: usize| f64::from(i16_at(r.params, i * 2).unwrap_or(0));
        match r.func {
            0x020B if org.is_none() => org = Some((at(1), at(0))),
            0x020C if ext.is_none() => ext = Some((at(1), at(0))),
            _ => {}
        }
        if ext.is_some() && org.is_some() {
            break;
        }
    }
    let ext = ext?;
    (ext.0 != 0.0 && ext.1 != 0.0).then_some((org.unwrap_or((0.0, 0.0)), ext))
}

pub(crate) fn render(
    b: &[u8],
    fonts: &FontLibrary,
    limits: &Limits,
) -> Result<(DisplayList, Report), MetafileError> {
    let h = header(b)?;
    let (org, ext, width, height) = match h.bbox {
        Some(([l, t, r, bt], inch)) => {
            let inch = if inch == 0 { 1440.0 } else { f64::from(inch) };
            let (ew, eh) = (f64::from(r) - f64::from(l), f64::from(bt) - f64::from(t));
            (
                (f64::from(l), f64::from(t)),
                (ew, eh),
                ew.abs() / inch * 72.0,
                eh.abs() / inch * 72.0,
            )
        }
        None => {
            let (org, ext) =
                window(b, h.first_record).ok_or(MetafileError::Malformed("no frame"))?;
            // Without a placeable header the unit is unknown: one point per unit.
            (org, ext, ext.0.abs(), ext.1.abs())
        }
    };
    let sane = |v: f64| (1e-3..1e6).contains(&v);
    if !(sane(width) && sane(height) && ext.0 != 0.0 && ext.1 != 0.0) {
        return Err(MetafileError::Malformed("empty frame"));
    }
    let mut g = Gdi::new(fonts, limits, width as f32, height as f32);
    // The viewport is the frame; viewport records are ignored (there is nothing else to
    // draw on), and the window starts as the frame.
    g.dc.map_mode = MM_ANISOTROPIC;
    g.dc.w_org = org;
    g.dc.w_ext = ext;
    g.dc.v_org = org;
    g.dc.v_ext = ext;
    g.dev = Xf {
        a: width / ext.0,
        b: 0.0,
        c: 0.0,
        d: height / ext.1,
        e: -org.0 * width / ext.0,
        f: -org.1 * height / ext.1,
    };
    let mut recs = Records::new(b, h.first_record);
    for rec in recs.by_ref() {
        g.tick()?;
        if rec.func != 0 {
            play(&mut g, &rec)?;
        }
    }
    let truncated = recs.cut;
    let (list, mut report) = g.finish();
    report.truncated = truncated;
    Ok((list, report))
}

fn play(g: &mut Gdi<'_>, r: &Rec<'_>) -> Result<(), MetafileError> {
    let p = r.params;
    // Parameter word `i` as a coordinate, unsigned word and 32-bit value.
    let w = |i: usize| f64::from(i16_at(p, i * 2).unwrap_or(0));
    let u = |i: usize| u16_at(p, i * 2).unwrap_or(0);
    let long = |i: usize| u32_at(p, i * 2).unwrap_or(0);
    match r.func {
        0x001E => g.save()?,
        0x0127 => g.restore(i32::from(i16_at(p, 0).unwrap_or(-1))),
        0x0102 => g.dc.bk_opaque = u(0) == 2,
        0x0201 => g.dc.bk_color = colorref(long(0)),
        0x0209 => g.dc.text_color = colorref(long(0)),
        0x012E => g.dc.text_align = u32::from(u(0)),
        0x0106 => {
            g.dc.fill_rule = if u(0) == 2 {
                FillRule::NonZero
            } else {
                FillRule::EvenOdd
            }
        }
        0x020B => g.dc.w_org = (w(1), w(0)),
        0x020C => g.dc.w_ext = (w(1), w(0)),
        0x020F => {
            g.dc.w_org.0 += w(1);
            g.dc.w_org.1 += w(0);
        }
        0x0410 => {
            // ScaleWindowExt: yDenom, yNum, xDenom, xNum.
            let scale = |v: f64, num: f64, den: f64| if den == 0.0 { v } else { v * num / den };
            g.dc.w_ext = (
                scale(g.dc.w_ext.0, w(3), w(2)),
                scale(g.dc.w_ext.1, w(1), w(0)),
            );
        }
        // Map mode, viewport, ROP2, stretch mode, justification, palettes, mapper flags,
        // layout, escapes: no effect on this player.
        0x0103 | 0x020D | 0x020E | 0x0211 | 0x0412 | 0x0104 | 0x0105 | 0x0107 | 0x0108 | 0x020A
        | 0x0231 | 0x0234 | 0x0035 | 0x0436 | 0x0037 | 0x0139 | 0x0149 | 0x0626 => {}
        0x0214 => g.move_to(w(1), w(0)),
        0x0213 => g.line_to(w(1), w(0)),
        0x0416 => g.intersect_clip(w(3), w(2), w(1), w(0)),
        0x0418 => g.ellipse(w(3), w(2), w(1), w(0)),
        0x041B => g.rectangle(w(3), w(2), w(1), w(0)),
        0x061C => g.round_rect(w(5), w(4), w(3), w(2), w(1), w(0)),
        0x0817 | 0x081A | 0x0830 => {
            let kind = match r.func {
                0x0817 => ArcKind::Arc,
                0x081A => ArcKind::Pie,
                _ => ArcKind::Chord,
            };
            g.arc(kind, (w(7), w(6), w(5), w(4)), (w(3), w(2)), (w(1), w(0)));
        }
        0x0324 | 0x0325 => {
            let pts = points(p, 2, usize::from(u(0)), g.limits)?;
            if r.func == 0x0324 {
                g.polygon(&pts);
            } else {
                g.polyline(&pts);
            }
        }
        0x0538 => {
            let n = usize::from(u(0));
            let counts: Vec<usize> = (0..n).map(|i| usize::from(u(1 + i))).collect();
            let total: usize = counts.iter().sum();
            let all = points(p, 2 + n * 2, total, g.limits)?;
            let mut polys = Vec::with_capacity(n);
            let mut at = 0;
            for c in counts {
                let end = (at + c).min(all.len());
                polys.push(all[at..end].to_vec());
                at = end;
            }
            g.poly_polygon(&polys);
        }
        0x041F => g.fill_logical_rect((w(3), w(2), 1.0, 1.0), Some(colorref(long(0)))),
        0x0521 => {
            let n = usize::from(u(0));
            let Some(s) = p.get(2..2 + n) else {
                g.report.skipped += 1;
                return Ok(());
            };
            let at = 2 + n + (n & 1);
            let y = f64::from(i16_at(p, at).unwrap_or(0));
            let x = f64::from(i16_at(p, at + 2).unwrap_or(0));
            let text = decode_ansi(s, g.charset());
            g.text_out(x, y, &text, 0, None);
        }
        0x0A32 => {
            let (y, x, n, opts) = (w(0), w(1), usize::from(u(2)), u32::from(u(3)));
            let (mut at, mut rect) = (8, None);
            if opts & 6 != 0 {
                rect = Some([w(4), w(5), w(6), w(7)]);
                at = 16;
            }
            let Some(s) = p.get(at..at + n) else {
                g.report.skipped += 1;
                return Ok(());
            };
            let text = decode_ansi(s, g.charset());
            g.text_out(x, y, &text, opts, rect);
        }
        0x02FA => {
            let pen = Pen::new(u32::from(u(0)), w(1).max(0.0), colorref(long(3)), false);
            g.add_object(Obj::Pen(pen))?;
        }
        0x02FC => {
            let brush = Gdi::brush_from(u32::from(u(0)), colorref(long(1)));
            g.add_object(Obj::Brush(brush))?;
        }
        0x0142 | 0x01F9 => {
            g.add_object(Obj::Brush(Brush::Solid(Rgba::rgb(0xB0, 0xB0, 0xB0))))?;
        }
        0x02FB => {
            let face = p.get(18..50).unwrap_or(&[]);
            let end = face.iter().position(|&c| c == 0).unwrap_or(face.len());
            let charset = *p.get(13).unwrap_or(&0);
            let face = decode_ansi(&face[..end], charset);
            g.add_object(Obj::Font(FontSpec {
                height: i32::from(i16_at(p, 0).unwrap_or(-12)),
                escapement: i32::from(i16_at(p, 4).unwrap_or(0)),
                weight: i32::from(i16_at(p, 8).unwrap_or(400)),
                italic: p.get(10).is_some_and(|v| *v != 0),
                underline: p.get(11).is_some_and(|v| *v != 0),
                strike: p.get(12).is_some_and(|v| *v != 0),
                charset,
                face: if face.trim().is_empty() {
                    "Arial".into()
                } else {
                    face
                },
            }))?;
        }
        0x00F7 | 0x06FF => {
            g.add_object(Obj::Other)?;
        }
        0x012D => g.select_object(usize::from(u(0))),
        0x01F0 => g.delete_object(usize::from(u(0))),
        // PatBlt: rop, height, width, y, x.
        0x061D => blit(g, long(0), None, (0, 0, 0, 0), (w(5), w(4), w(3), w(2))),
        // StretchDIBits: rop, usage, srcH, srcW, ySrc, xSrc, destH, destW, yDst, xDst, DIB.
        0x0F43 => blit(
            g,
            long(0),
            p.get(22..),
            (w(6) as i32, w(5) as i32, w(4) as i32, w(3) as i32),
            (w(10), w(9), w(8), w(7)),
        ),
        // DibStretchBlt: rop, srcH, srcW, ySrc, xSrc, destH, destW, yDst, xDst, DIB.
        0x0B41 => blit(
            g,
            long(0),
            p.get(20..),
            (w(5) as i32, w(4) as i32, w(3) as i32, w(2) as i32),
            (w(9), w(8), w(7), w(6)),
        ),
        // DibBitBlt: rop, ySrc, xSrc, height, width, yDst, xDst, DIB.
        0x0940 => blit(
            g,
            long(0),
            p.get(16..),
            (w(3) as i32, w(2) as i32, w(5) as i32, w(4) as i32),
            (w(7), w(6), w(5), w(4)),
        ),
        // SetDIBitsToDevice: usage, scans, start, yDib, xDib, height, width, yDst, xDst, DIB.
        0x0D33 => blit(
            g,
            SRCCOPY,
            p.get(18..),
            (w(4) as i32, w(3) as i32, w(6) as i32, w(5) as i32),
            (w(8), w(7), w(6), w(5)),
        ),
        _ => g.report.skipped += 1,
    }
    Ok(())
}

/// A raster operation with an optional source DIB. Copies draw the picture; pattern copies and
/// the two fills draw a rectangle; the rest are skipped.
fn blit(
    g: &mut Gdi<'_>,
    rop: u32,
    dib: Option<&[u8]>,
    src: (i32, i32, i32, i32),
    dest: (f64, f64, f64, f64),
) {
    match (rop, dib.filter(|d| d.len() > 12)) {
        (SRCCOPY, Some(d)) => g.draw_packed_dib(d, src, dest),
        (PATCOPY, _) => g.fill_logical_rect(dest, None),
        (BLACKNESS, _) => g.fill_logical_rect(dest, Some(Rgba::BLACK)),
        (WHITENESS, _) => g.fill_logical_rect(dest, Some(Rgba::WHITE)),
        _ => g.report.skipped += 1,
    }
}

/// Up to `count` points (16-bit pairs) starting at byte `start` of the parameters.
fn points(
    p: &[u8],
    start: usize,
    count: usize,
    limits: &Limits,
) -> Result<Vec<(f64, f64)>, MetafileError> {
    if count > limits.max_path_cmds {
        return Err(MetafileError::Limit("too many points"));
    }
    let n = count.min(p.len().saturating_sub(start) / 4);
    Ok((0..n)
        .map(|i| {
            let at = start + i * 4;
            (
                f64::from(i16_at(p, at).unwrap_or(0)),
                f64::from(i16_at(p, at + 2).unwrap_or(0)),
            )
        })
        .collect())
}
