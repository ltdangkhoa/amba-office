//! Excel 2007+ colours of a BIFF8 workbook: XFExt ([MS-XLS] 2.4.355) gives an XF its real
//! fill, border and text colours (RGB or theme colour with tint) next to the nearest palette
//! index in the XF itself, and Theme (2.4.326) holds the workbook theme they refer to. Excel
//! and ONLYOFFICE draw the XFExt colours, so the xlsx twin carries them.

use std::io::{Cursor as IoCursor, Read};

use crate::color::Rgba;
use crate::xlsx::style_table::Theme;

use super::globals::Book;

/// The Theme record and the ContinueFrt11 records after it.
pub const THEME: u16 = 0x0896;
pub const CONTINUE_FRT11: u16 = 0x0875;
/// `dwThemeVersion` of a workbook on the default theme, which then stores no theme part.
const DEFAULT_THEME: u32 = 124_226;

/// A FullColorExt ([MS-XLS] 2.5.155).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtColor {
    /// `xclrType`: 1 indexed, 2 RGB, 3 theme (0 automatic and 4 not set are dropped).
    pub kind: u16,
    /// `nTintShade / 32767`, −1 darkest to 1 lightest.
    pub tint: f64,
    /// Palette index, `LongRGBA` (red in the low byte) or theme colour index.
    pub value: u32,
}

/// The XFExt colours of one XF.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct XfColors {
    /// Pattern (foreground) and background colour of the fill.
    pub fg: Option<ExtColor>,
    pub bg: Option<ExtColor>,
    /// Left, right, top, bottom, diagonal, in the order of `Xf::borders`.
    pub borders: [Option<ExtColor>; 5],
    /// Text colour.
    pub text: Option<ExtColor>,
}

/// Applies one XFExt record to the XF it names.
pub fn read_xf_ext(book: &mut Book, d: &[u8]) {
    let u16_at = |at: usize| d.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let (Some(ixfe), Some(count)) = (u16_at(14), u16_at(18)) else {
        return;
    };
    let Some(xf) = book.xfs.get_mut(ixfe as usize) else {
        return;
    };
    let mut at = 20;
    for _ in 0..count {
        let (Some(kind), Some(cb)) = (u16_at(at), u16_at(at + 2)) else {
            break;
        };
        let cb = cb as usize;
        if cb < 4 {
            break;
        }
        let color = d.get(at + 4..at + 12).and_then(full_color);
        let slot = match kind {
            0x04 => Some(&mut xf.ext.fg),
            0x05 => Some(&mut xf.ext.bg),
            0x07 => Some(&mut xf.ext.borders[2]),
            0x08 => Some(&mut xf.ext.borders[3]),
            0x09 => Some(&mut xf.ext.borders[0]),
            0x0A => Some(&mut xf.ext.borders[1]),
            0x0B => Some(&mut xf.ext.borders[4]),
            0x0D => Some(&mut xf.ext.text),
            _ => None,
        };
        if let Some(slot) = slot {
            *slot = color;
        }
        at += cb;
    }
}

fn full_color(b: &[u8]) -> Option<ExtColor> {
    let kind = u16::from_le_bytes([b[0], b[1]]);
    let tint = i16::from_le_bytes([b[2], b[3]]) as f64 / 32767.0;
    let value = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    matches!(kind, 1..=3).then_some(ExtColor { kind, tint, value })
}

/// The theme part of a Theme record body (with its ContinueFrt11 parts appended), or the
/// default theme of Excel 2007–2010 when the workbook keeps that one.
pub fn read_theme(d: &[u8]) -> Theme {
    let version = d
        .get(12..16)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .unwrap_or(DEFAULT_THEME);
    if version == DEFAULT_THEME {
        return office_2007();
    }
    let xml = d.get(16..).and_then(theme_xml);
    xml.and_then(|x| Theme::parse(&x).ok())
        .unwrap_or_else(office_2007)
}

fn theme_xml(zip_bytes: &[u8]) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(IoCursor::new(zip_bytes)).ok()?;
    crate::zip_limits::check_archive(&mut zip, &crate::zip_limits::Limits::default()).ok()?;
    let name = zip
        .file_names()
        .filter_map(Result::ok)
        .find(|n| n.starts_with("theme/theme/theme") && n.ends_with(".xml"))?
        .to_string();
    let mut out = Vec::new();
    zip.by_name(&name)
        .ok()?
        .take(4 << 20)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

/// The Office theme of Excel 2007 and 2010, which `.xls` files of those versions refer to.
pub fn office_2007() -> Theme {
    let hex = [
        0xFFFFFF, 0x000000, 0xEEECE1, 0x1F497D, 0x4F81BD, 0xC0504D, 0x9BBB59, 0x8064A2, 0x4BACC6,
        0xF79646, 0x0000FF, 0x800080,
    ];
    let mut t = Theme::office();
    for (slot, h) in t.colors.iter_mut().zip(hex) {
        *slot = Rgba((h << 8) | 0xFF);
    }
    t.major_font = "Cambria".into();
    t
}

/// `0xRRGGBB` of an XFExt colour.
pub fn resolve(book: &Book, c: ExtColor) -> Option<u32> {
    let base = match c.kind {
        1 => Rgba(book.rgb(c.value as u16)? << 8 | 0xFF),
        2 => {
            let [r, g, b, _] = c.value.to_le_bytes();
            Rgba::rgb(r, g, b)
        }
        _ => book
            .theme
            .as_ref()
            .unwrap_or(&office_2007())
            .color(c.value)?,
    };
    Some(base.tinted(c.tint).0 >> 8)
}

#[cfg(test)]
#[path = "tests_xf_ext.rs"]
mod tests;
