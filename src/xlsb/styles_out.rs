//! New cell styles saved into an `.xlsb` styles part: the twin's cell formats past the
//! original cell XF count become BrtFont, BrtFill, BrtBorder, BrtFmt and BrtXF records
//! appended at the end of their lists, so every existing index (and every record that refers
//! to one) stays valid and the twin's style index is the `.xlsb` XF index. BIFF12 holds RGB
//! colours, so colours are kept exactly. Gradient fills are refused.

use super::records::{self, put_record, rt};
use crate::xls::SaveError;
use crate::xlsx::style_table::{CellStyle, Edge, Pattern, StyleTable, Underline, VertAlign};

/// Most cell XFs an `.xlsb` holds (Excel's limit on cell formats).
const MAX_XFS: usize = 65_000;

fn refuse(why: &str) -> SaveError {
    SaveError {
        code: "xlsb_style_unsupported",
        reason: why.to_string(),
    }
}

fn corrupt(e: super::XlsbError) -> SaveError {
    SaveError {
        code: "xlsb_corrupt",
        reason: e.to_string(),
    }
}

/// The number of cell XFs in a styles part.
pub(super) fn cell_xf_count(part: &[u8]) -> Result<usize, SaveError> {
    let mut inside = false;
    let mut n = 0;
    for rec in records::Records::new(part) {
        match rec.map_err(corrupt)?.rt {
            rt::BEGIN_CELL_XFS => inside = true,
            rt::END_CELL_XFS => inside = false,
            rt::XF if inside => n += 1,
            _ => {}
        }
    }
    Ok(n)
}

/// A wide string body: character count and UTF-16 units.
fn wide(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend((units.len() as u32).to_le_bytes());
    out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
}

/// BrtColor: an RGB colour, or automatic.
fn color(out: &mut Vec<u8>, c: Option<crate::color::Rgba>) {
    match c {
        Some(c) => {
            let [r, g, b, _] = c.0.to_be_bytes();
            out.extend([0x05, 0, 0, 0, r, g, b, 0xFF]);
        }
        None => out.extend([0x01, 0, 0, 0, 0, 0, 0, 0xFF]),
    }
}

fn font_body(s: &CellStyle) -> Vec<u8> {
    let f = &s.font;
    let mut b = Vec::new();
    let height = (f.size * 20.0).round().clamp(20.0, 8191.0) as u16;
    let grbit: u16 = if f.italic { 2 } else { 0 } | if f.strike { 8 } else { 0 };
    let weight: u16 = if f.bold { 700 } else { 400 };
    let script: u16 = match f.vert_align {
        VertAlign::Baseline => 0,
        VertAlign::Superscript => 1,
        VertAlign::Subscript => 2,
    };
    for v in [height, grbit, weight, script] {
        b.extend(v.to_le_bytes());
    }
    let underline = match f.underline {
        Underline::None => 0,
        Underline::Single => 1,
        Underline::Double => 2,
        Underline::SingleAccounting => 0x21,
        Underline::DoubleAccounting => 0x22,
    };
    b.extend([underline, 0, 0, 0]);
    color(&mut b, f.color);
    b.push(0);
    wide(&mut b, &f.name);
    b
}

fn fill_body(s: &CellStyle) -> Vec<u8> {
    let mut b = (s.fill.pattern as u32).to_le_bytes().to_vec();
    let (fg, bg) = match s.fill.pattern {
        Pattern::None => (None, None),
        _ => (s.fill.fg, s.fill.bg),
    };
    color(&mut b, fg);
    color(&mut b, bg);
    b.extend([0; 48]);
    b
}

fn border_body(s: &CellStyle) -> Vec<u8> {
    let d = &s.border;
    let mut b = vec![u8::from(d.diagonal_down) | u8::from(d.diagonal_up) << 1];
    let line = |b: &mut Vec<u8>, e: &Edge| {
        b.extend([e.style as u8, 0]);
        color(b, e.color.filter(|_| e.style as u8 != 0));
    };
    for e in [&d.top, &d.bottom, &d.left, &d.right, &d.diagonal] {
        line(&mut b, e);
    }
    b
}

fn xf_body(s: &CellStyle, ids: [u16; 4]) -> Vec<u8> {
    let a = &s.alignment;
    let flags: u16 = (a.horizontal as u16 & 7)
        | (a.vertical as u16 & 7) << 3
        | u16::from(a.wrap) << 6
        | u16::from(a.shrink_to_fit) << 8
        | 0x1000
        | u16::from(s.quote_prefix) << 15;
    let mut b = 0u16.to_le_bytes().to_vec();
    for v in ids {
        b.extend(v.to_le_bytes());
    }
    b.extend([a.rotation.min(255) as u8, a.indent.min(250) as u8]);
    b.extend(flags.to_le_bytes());
    b.extend([0, 0]);
    b
}

/// The styles part with the twin's cell formats `first..upto` appended, and how many XFs
/// were added; `None` when nothing is needed.
pub(super) fn plan(
    part: &[u8],
    twin: &StyleTable,
    first: usize,
    upto: usize,
) -> Result<Option<Vec<u8>>, SaveError> {
    if upto <= first {
        return Ok(None);
    }
    if first == 0 {
        return Err(refuse("the .xlsb has no cell formats to extend"));
    }
    if upto > MAX_XFS {
        return Err(refuse("too many cell formats"));
    }
    let recs = records::all(part).map_err(corrupt)?;
    let body = |r: &records::Record| part.get(r.body.clone()).unwrap_or_default();
    let count = |t: u16| recs.iter().filter(|r| r.rt == t).count();
    let (fonts0, fills0, borders0) = (count(rt::FONT), count(rt::FILL), count(rt::BORDER));
    let mut formats: Vec<(u16, String)> = recs
        .iter()
        .filter(|r| r.rt == rt::FMT)
        .map(|r| {
            let mut c = records::Rd::new(body(r));
            (c.u16(), c.wide())
        })
        .collect();
    let (mut fonts, mut fills, mut borders, mut fmts, mut xfs) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let slot = |list: &mut Vec<Vec<u8>>, base: usize, item: Vec<u8>| -> u16 {
        let i = match list.iter().position(|x| *x == item) {
            Some(i) => i,
            None => {
                list.push(item);
                list.len() - 1
            }
        };
        (base + i) as u16
    };
    for n in first..upto {
        let style = twin
            .styles
            .get(n)
            .ok_or_else(|| refuse("a cell format is missing from the edit"))?;
        if style.fill.pattern == Pattern::Gradient {
            return Err(refuse("gradient fills are not saved to .xlsb yet"));
        }
        let font = slot(&mut fonts, fonts0, font_body(style));
        let fill = slot(&mut fills, fills0, fill_body(style));
        let border = slot(&mut borders, borders0, border_body(style));
        let code = &style.num_fmt.code;
        let fmt = if style.num_fmt.id < 164 {
            style.num_fmt.id as u16
        } else if let Some((id, _)) = formats.iter().find(|(_, c)| c == code) {
            *id
        } else {
            let id = formats.iter().map(|f| f.0).max().unwrap_or(0).max(163) + 1;
            let mut b = id.to_le_bytes().to_vec();
            wide(&mut b, code);
            fmts.push(b);
            formats.push((id, code.clone()));
            id
        };
        xfs.push(xf_body(style, [fmt, font, fill, border]));
    }
    let added = |t: u16| -> &[Vec<u8>] {
        match t {
            rt::END_FONTS | rt::BEGIN_FONTS => &fonts,
            rt::END_FILLS | rt::BEGIN_FILLS => &fills,
            rt::END_BORDERS | rt::BEGIN_BORDERS => &borders,
            rt::END_FMTS | rt::BEGIN_FMTS => &fmts,
            rt::END_CELL_XFS | rt::BEGIN_CELL_XFS => &xfs,
            _ => &[],
        }
    };
    let item_rt = |t: u16| match t {
        rt::END_FONTS => rt::FONT,
        rt::END_FILLS => rt::FILL,
        rt::END_BORDERS => rt::BORDER,
        rt::END_FMTS => rt::FMT,
        _ => rt::XF,
    };
    let has_fmts = recs.iter().any(|r| r.rt == rt::BEGIN_FMTS);
    let mut out = Vec::with_capacity(part.len() + 256);
    for r in &recs {
        let t = r.rt;
        match t {
            rt::BEGIN_FONTS
            | rt::BEGIN_FILLS
            | rt::BEGIN_BORDERS
            | rt::BEGIN_FMTS
            | rt::BEGIN_CELL_XFS
                if !added(t).is_empty() =>
            {
                let mut b = body(r).to_vec();
                if b.len() >= 4 {
                    let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                    let n = n.saturating_add(added(t).len() as u32);
                    b[..4].copy_from_slice(&n.to_le_bytes());
                }
                put_record(&mut out, t, &b);
                continue;
            }
            rt::END_FONTS | rt::END_FILLS | rt::END_BORDERS | rt::END_FMTS | rt::END_CELL_XFS => {
                for item in added(t) {
                    put_record(&mut out, item_rt(t), item);
                }
            }
            _ => {}
        }
        out.extend_from_slice(&part[r.header.start..r.body.end]);
        if t == rt::BEGIN_STYLE_SHEET && !has_fmts && !fmts.is_empty() {
            put_record(&mut out, rt::BEGIN_FMTS, &(fmts.len() as u32).to_le_bytes());
            for item in &fmts {
                put_record(&mut out, rt::FMT, item);
            }
            put_record(&mut out, rt::END_FMTS, &[]);
        }
    }
    if [fonts0, fills0, borders0].contains(&0) {
        return Err(refuse(
            "the .xlsb styles part has an empty font, fill or border list",
        ));
    }
    Ok(Some(out))
}
