//! The styles part (`xl/styles.bin`): number formats, fonts, fills, borders and the cell
//! XFs, mapped onto the BIFF8 model so the `.xls` xlsx writer writes them. Every cell XF
//! keeps its index; fills and borders are copied into each XF (BIFF8 stores them inline).
//! Colours become palette indexes: indexed colours stay, RGB and theme colours (with their
//! tint) are appended to the palette past the system colours.

use std::collections::HashMap;

use super::records::{rt, Rd, Records};
use super::XlsbError;
use crate::color::Rgba;
use crate::xls::globals::{Font, Xf, DEFAULT_PALETTE};
use crate::xlsx::style_table::Theme;

/// Colour index BIFF8 uses for "automatic".
const AUTO: u16 = 0x7FFF;

/// The palette plus the RGB colours appended to it.
pub(super) struct Palette<'a> {
    /// Colours of indexes 8.. (the BIFF8 `Book::palette` layout).
    pub colors: Vec<u32>,
    custom: HashMap<u32, u16>,
    theme: &'a Theme,
}

impl<'a> Palette<'a> {
    pub(super) fn new(theme: &'a Theme) -> Self {
        Self {
            colors: DEFAULT_PALETTE.to_vec(),
            custom: HashMap::new(),
            theme,
        }
    }

    /// The palette index of an RGB colour, appending it when new.
    fn rgb(&mut self, rgb: u32) -> u16 {
        if let Some(&icv) = self.custom.get(&rgb) {
            return icv;
        }
        // Indexes 64 and 65 stay system colours.
        self.colors.resize(self.colors.len().max(58), 0);
        let icv = 8 + self.colors.len();
        if icv >= AUTO as usize {
            return AUTO;
        }
        self.colors.push(rgb);
        self.custom.insert(rgb, icv as u16);
        icv as u16
    }

    /// The palette index of a BrtColor ([MS-XLSB] 2.4.324).
    pub(super) fn color(&mut self, c: &mut Rd) -> u16 {
        let kind = c.u8() >> 1;
        let index = c.u8();
        let tint = c.i16() as f64 / 32767.0;
        let [r, g, b, _a] = [c.u8(), c.u8(), c.u8(), c.u8()];
        let rgb = (r as u32) << 16 | (g as u32) << 8 | b as u32;
        let tinted = |v: u32| Rgba((v << 8) | 0xFF).tinted(tint).0 >> 8;
        match kind {
            1 if tint == 0.0 || index >= 64 => index as u16,
            1 => match self.indexed(index) {
                Some(v) => self.rgb(tinted(v)),
                None => index as u16,
            },
            2 => self.rgb(tinted(rgb)),
            3 => match self.theme.color(index as u32) {
                Some(t) => self.rgb(t.tinted(tint).0 >> 8),
                None => AUTO,
            },
            _ => AUTO,
        }
    }

    fn indexed(&self, i: u8) -> Option<u32> {
        const BASE: [u32; 8] = [
            0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
        ];
        match i {
            0..=7 => BASE.get(i as usize).copied(),
            _ => self.colors.get(i as usize - 8).copied(),
        }
    }
}

/// The decoded styles part.
#[derive(Default)]
pub(super) struct Styles {
    pub formats: Vec<(u16, String)>,
    pub fonts: Vec<Font>,
    pub xfs: Vec<Xf>,
}

/// A fill: pattern and foreground/background colour indexes.
#[derive(Clone, Copy, Default)]
struct Fill(u8, u16, u16);

/// A border: diagonal flags and (line style, colour) for left, right, top, bottom, diagonal.
#[derive(Clone, Copy, Default)]
struct Border(u8, [(u8, u16); 5]);

/// BIFF8 font index of a BIFF12 one (BIFF8 skips index 4).
pub(super) fn font_index(f: u16) -> u16 {
    if f >= 4 {
        f.saturating_add(1)
    } else {
        f
    }
}

pub(super) fn read(data: &[u8], palette: &mut Palette) -> Result<Styles, XlsbError> {
    let mut out = Styles::default();
    let mut fills: Vec<Fill> = Vec::new();
    let mut borders: Vec<Border> = Vec::new();
    let mut raw_xfs: Vec<[u16; 5]> = Vec::new();
    let mut xf_flags: Vec<(u8, u8, u16)> = Vec::new();
    let mut in_cell_xfs = false;
    let mut indexed = 0usize;
    for rec in Records::new(data) {
        let rec = rec?;
        let mut c = Rd::new(data.get(rec.body.clone()).unwrap_or_default());
        match rec.rt {
            rt::BEGIN_CELL_XFS => in_cell_xfs = true,
            rt::END_CELL_XFS => in_cell_xfs = false,
            rt::FMT => {
                let id = c.u16();
                out.formats.push((id, c.wide()));
            }
            rt::FONT => out.fonts.push(font(&mut c, palette)),
            rt::FILL => {
                let fls = c.u32();
                let fg = palette.color(&mut c);
                let bg = palette.color(&mut c);
                // Gradient fills (0x28) have no pattern equivalent.
                let pattern = u8::try_from(fls).ok().filter(|p| *p <= 18).unwrap_or(0);
                fills.push(Fill(pattern, fg, bg));
            }
            rt::BORDER => {
                let flags = c.u8();
                let mut line = || {
                    let dg = c.u8();
                    c.skip(1);
                    (dg, palette.color(&mut c))
                };
                let (top, bottom, left, right, diag) = (line(), line(), line(), line(), line());
                borders.push(Border(flags & 3, [left, right, top, bottom, diag]));
            }
            rt::XF if in_cell_xfs => {
                let ids = [c.u16(), c.u16(), c.u16(), c.u16(), c.u16()];
                let (trot, indent, flags) = (c.u8(), c.u8(), c.u16());
                raw_xfs.push(ids);
                xf_flags.push((trot, indent, flags));
            }
            rt::INDEXED_COLOR => {
                let rgb = (c.u8() as u32) << 16 | (c.u8() as u32) << 8 | c.u8() as u32;
                if (8..64).contains(&indexed) {
                    if let Some(slot) = palette.colors.get_mut(indexed - 8) {
                        *slot = rgb;
                    }
                }
                indexed += 1;
            }
            _ => continue,
        }
        if c.short {
            return Err(XlsbError::Corrupt(format!(
                "styles record 0x{:04X} is truncated",
                rec.rt
            )));
        }
    }
    for (ids, (trot, indent, flags)) in raw_xfs.iter().zip(xf_flags) {
        let [_parent, fmt, font, fill, border] = *ids;
        let Fill(pattern, fg, bg) = fills.get(fill as usize).copied().unwrap_or_default();
        let Border(diagonal, lines) = borders.get(border as usize).copied().unwrap_or_default();
        out.xfs.push(Xf {
            font: font_index(font),
            fmt,
            locked: flags & 0x1000 != 0,
            hidden: flags & 0x2000 != 0,
            h_align: (flags & 7) as u8,
            wrap: flags & 0x40 != 0,
            v_align: (flags >> 3 & 7) as u8,
            rotation: trot,
            indent: indent.min(15),
            shrink: flags & 0x100 != 0,
            reading_order: (flags >> 10 & 3) as u8,
            borders: lines,
            diagonal,
            pattern,
            fg,
            bg,
            ext: Default::default(),
        });
    }
    Ok(out)
}

fn font(c: &mut Rd, palette: &mut Palette) -> Font {
    let height = c.u16();
    let grbit = c.u16();
    let weight = c.u16();
    let script = c.u16();
    let underline = c.u8();
    let family = c.u8();
    let charset = c.u8();
    c.skip(1);
    let color = palette.color(c);
    c.skip(1);
    let name = c.wide();
    Font {
        height,
        italic: grbit & 0x02 != 0,
        strike: grbit & 0x08 != 0,
        color,
        weight,
        script,
        underline,
        family,
        charset,
        name,
    }
}
