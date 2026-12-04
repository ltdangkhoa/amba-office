//! New cell styles saved into a `.xls`: the twin's cell formats past the original XF count
//! become FONT, FORMAT and XF records appended after the existing ones, so every existing
//! index (and every record that refers to one) stays valid and the twin's style index is the
//! `.xls` XF index.
//!
//! A BIFF8 colour is an index into the workbook palette: a colour the palette does not hold is
//! saved as the nearest palette colour (a documented normalisation; [`quantize`] gives the
//! style as the `.xls` keeps it, which the gate compares). Gradient fills are refused.

use super::globals::{Book, Font, DEFAULT_PALETTE};
use super::save::SaveError;
use crate::color::Rgba;
use crate::xlsx::style_table::{CellStyle, Pattern, StyleTable, Underline, VertAlign};

/// Excel 97-2003 keeps at most this many XF records.
const MAX_XFS: usize = 4050;
const AUTO: u16 = 0x40;
const AUTO_FONT: u16 = 0x7FFF;

/// Records to append to the globals substream (bodies, without headers).
#[derive(Default)]
pub(crate) struct NewStyles {
    pub fonts: Vec<Vec<u8>>,
    pub formats: Vec<Vec<u8>>,
    pub xfs: Vec<Vec<u8>>,
}

impl NewStyles {
    pub fn is_empty(&self) -> bool {
        self.xfs.is_empty()
    }
}

/// The palette index nearest to `c` (exact when the palette holds it).
fn icv(book: &Book, c: Option<Rgba>, auto: u16) -> u16 {
    let Some(c) = c else { return auto };
    let rgb = c.0 >> 8;
    let channels = |v: u32| {
        [
            (v >> 16 & 0xFF) as i32,
            (v >> 8 & 0xFF) as i32,
            (v & 0xFF) as i32,
        ]
    };
    let want = channels(rgb);
    let palette = if book.palette.len() == 56 {
        &book.palette[..]
    } else {
        &DEFAULT_PALETTE[..]
    };
    let dist = |v: u32| {
        channels(v)
            .iter()
            .zip(want)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<i32>()
    };
    (0..palette.len())
        .min_by_key(|&i| dist(palette[i]))
        .map_or(auto, |i| i as u16 + 8)
}

fn palette_rgba(book: &Book, icv: u16) -> Option<Rgba> {
    book.rgb(icv).map(|v| Rgba(v << 8 | 0xFF))
}

/// `style` as a `.xls` keeps it: its colours moved to the nearest palette colour.
pub(crate) fn quantize(book: &Book, style: &CellStyle) -> CellStyle {
    let q = |c: Option<Rgba>| c.and_then(|c| palette_rgba(book, icv(book, Some(c), AUTO)));
    let mut s = style.clone();
    s.font.color = q(s.font.color);
    s.fill.fg = q(s.fill.fg);
    for e in [
        &mut s.border.left,
        &mut s.border.right,
        &mut s.border.top,
        &mut s.border.bottom,
        &mut s.border.diagonal,
    ] {
        e.color = q(e.color);
    }
    s
}

fn font_of(book: &Book, style: &CellStyle) -> Font {
    let f = &style.font;
    Font {
        height: (f.size * 20.0).round().clamp(20.0, 8191.0) as u16,
        italic: f.italic,
        strike: f.strike,
        color: icv(book, f.color, AUTO_FONT),
        weight: if f.bold { 700 } else { 400 },
        script: match f.vert_align {
            VertAlign::Baseline => 0,
            VertAlign::Superscript => 1,
            VertAlign::Subscript => 2,
        },
        underline: match f.underline {
            Underline::None => 0,
            Underline::Single => 1,
            Underline::Double => 2,
            Underline::SingleAccounting => 0x21,
            Underline::DoubleAccounting => 0x22,
        },
        family: 0,
        charset: 0,
        name: f.name.clone(),
    }
}

fn same_font(a: &Font, b: &Font) -> bool {
    a.name == b.name
        && a.height == b.height
        && (a.weight >= 700) == (b.weight >= 700)
        && a.italic == b.italic
        && a.strike == b.strike
        && a.underline == b.underline
        && a.script == b.script
        && (a.color == b.color || (a.color >= AUTO && b.color >= AUTO))
}

fn font_body(f: &Font) -> Vec<u8> {
    let grbit: u16 = if f.italic { 2 } else { 0 } | if f.strike { 8 } else { 0 };
    let mut b = Vec::with_capacity(16 + 2 * f.name.len());
    for v in [f.height, grbit, f.color, f.weight, f.script] {
        b.extend(v.to_le_bytes());
    }
    b.extend([f.underline, f.family, f.charset, 0]);
    let wide: Vec<u16> = f.name.encode_utf16().take(255).collect();
    b.extend([wide.len() as u8, 1]);
    for u in wide {
        b.extend(u.to_le_bytes());
    }
    b
}

/// FORMAT body: id and the code as an XLUnicodeString (UTF-16).
fn format_body(id: u16, code: &str) -> Vec<u8> {
    let wide: Vec<u16> = code.encode_utf16().collect();
    let mut b = id.to_le_bytes().to_vec();
    b.extend((wide.len() as u16).to_le_bytes());
    b.push(1);
    for u in wide {
        b.extend(u.to_le_bytes());
    }
    b
}

fn xf_body(book: &Book, s: &CellStyle, font: u16, fmt: u16) -> Vec<u8> {
    let a = &s.alignment;
    let align = (a.horizontal as u8 & 7) | (a.wrap as u8) << 3 | (a.vertical as u8 & 7) << 4;
    let indent = (a.indent.min(15) as u8) | (a.shrink_to_fit as u8) << 4;
    let b = &s.border;
    let line = |e: &crate::xlsx::style_table::Edge| e.style as u32 & 0x0F;
    let colour = |e: &crate::xlsx::style_table::Edge| {
        if e.style as u8 == 0 {
            0
        } else {
            icv(book, e.color, AUTO) as u32 & 0x7F
        }
    };
    let diag = (b.diagonal_down as u32) | (b.diagonal_up as u32) << 1;
    let b1 = line(&b.left)
        | line(&b.right) << 4
        | line(&b.top) << 8
        | line(&b.bottom) << 12
        | colour(&b.left) << 16
        | colour(&b.right) << 23
        | diag << 30;
    let pattern = s.fill.pattern as u32 & 0x3F;
    let b2 = colour(&b.top)
        | colour(&b.bottom) << 7
        | colour(&b.diagonal) << 14
        | line(&b.diagonal) << 21
        | pattern << 26;
    let (fore, back) = match s.fill.pattern {
        Pattern::None => (AUTO, AUTO + 1),
        _ => (icv(book, s.fill.fg, AUTO), icv(book, s.fill.bg, AUTO + 1)),
    };
    let colors = (fore & 0x7F) | (back & 0x7F) << 7;
    let mut out = Vec::with_capacity(20);
    out.extend(font.to_le_bytes());
    out.extend(fmt.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // locked, a cell XF whose parent is style XF 0
    out.extend([align, a.rotation.min(255) as u8, indent, 0xFC]);
    out.extend(b1.to_le_bytes());
    out.extend(b2.to_le_bytes());
    out.extend(colors.to_le_bytes());
    out
}

/// The records for the twin's cell formats `book.xfs.len()..upto` (exclusive), in order.
pub(crate) fn plan(book: &Book, twin: &StyleTable, upto: usize) -> Result<NewStyles, SaveError> {
    let refuse = |why: &str| SaveError {
        code: "xls_style_unsupported",
        reason: why.to_string(),
    };
    let mut out = NewStyles::default();
    let first = book.xfs.len();
    if upto <= first {
        return Ok(out);
    }
    if first == 0 {
        return Err(refuse("the .xls has no cell formats to extend"));
    }
    if upto > MAX_XFS {
        return Err(refuse("Excel 97-2003 keeps at most 4050 cell formats"));
    }
    let mut fonts = book.fonts.clone();
    let mut formats = book.formats.clone();
    for n in first..upto {
        let style = twin
            .styles
            .get(n)
            .ok_or_else(|| refuse("a cell format is missing from the edit"))?;
        if style.fill.pattern == Pattern::Gradient {
            return Err(refuse("gradient fills are not in Excel 97-2003"));
        }
        let font = font_of(book, style);
        let slot = match fonts.iter().position(|f| same_font(f, &font)) {
            Some(i) => i,
            None => {
                out.fonts.push(font_body(&font));
                fonts.push(font);
                fonts.len() - 1
            }
        };
        let ifnt = if slot >= 4 { slot + 1 } else { slot } as u16;
        let fmt = if style.num_fmt.id < 50 {
            style.num_fmt.id as u16
        } else if let Some((id, _)) = formats.iter().find(|(_, c)| *c == style.num_fmt.code) {
            *id
        } else {
            let id = formats
                .iter()
                .map(|(id, _)| *id)
                .max()
                .unwrap_or(0)
                .max(163)
                + 1;
            out.formats.push(format_body(id, &style.num_fmt.code));
            formats.push((id, style.num_fmt.code.clone()));
            id
        };
        out.xfs.push(xf_body(book, style, ifnt, fmt));
    }
    Ok(out)
}

/// What the saved `.xls` (`out_stream`, converted to `converted`) does not keep of the twin's
/// cell formats past the original `first` ones, compared as the `.xls` stores them.
pub(crate) fn check(
    out_stream: &[u8],
    first: usize,
    edited_xlsx: &[u8],
    converted: &[u8],
) -> Vec<String> {
    use crate::numfmt::Locale;
    let (Ok(book), Ok(saved), Ok(twin)) = (
        super::globals::read(out_stream),
        StyleTable::from_xlsx(converted, Locale::EnUs),
        StyleTable::from_xlsx(edited_xlsx, Locale::EnUs),
    ) else {
        return vec!["styles: cannot read the cell formats".into()];
    };
    let mut problems = Vec::new();
    for n in first..twin.styles.len().min(saved.styles.len()) {
        let (a, b) = (&saved.styles[n], quantize(&book, &twin.styles[n]));
        let edges = |s: &CellStyle| {
            let b = &s.border;
            [b.left, b.right, b.top, b.bottom, b.diagonal]
                .map(|e| (e.style, e.color.filter(|_| e.style as u8 != 0)))
        };
        let fill = |s: &CellStyle| {
            (
                s.fill.pattern,
                s.fill.fg.filter(|_| s.fill.pattern != Pattern::None),
            )
        };
        if a.font != b.font
            || fill(a) != fill(&b)
            || edges(a) != edges(&b)
            || a.alignment != b.alignment
            || a.num_fmt.code != b.num_fmt.code
        {
            problems.push(format!("styles: cell format {n} is not kept as written"));
        }
    }
    problems
}
