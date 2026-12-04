//! Colours as SpreadsheetML stores them, resolved to plain RGBA.
//!
//! A colour in `styles.xml` is one of: an `rgb` ARGB hex value, an `indexed` entry of the
//! legacy 64-colour palette (which a workbook may override with `<indexedColors>`), a
//! `theme` slot of `xl/theme/theme1.xml`, or `auto` (the application's default). Theme and
//! rgb colours can carry a `tint` in `-1.0..=1.0` that darkens or lightens them.
//!
//! [`Rgba`] is the resolved form. `None` where an `Option<Rgba>` is expected means
//! "automatic": black text and borders, no fill.

use serde::{Deserialize, Serialize};

/// A resolved colour, packed as `0xRRGGBBAA`.
///
/// Excel ignores the alpha byte of cell colours (files written with `00` alpha still paint
/// opaque), so colours resolved from a workbook always have alpha `0xFF`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgba(pub u32);

impl Rgba {
    /// Opaque black, `#000000`.
    pub const BLACK: Rgba = Rgba::rgb(0, 0, 0);
    /// Opaque white, `#FFFFFF`.
    pub const WHITE: Rgba = Rgba::rgb(0xFF, 0xFF, 0xFF);

    /// An opaque colour.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba(((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | 0xFF)
    }

    /// Parses `RRGGBB`, `AARRGGBB` or `#RRGGBB`. The alpha byte is dropped (see the type docs).
    pub fn from_hex(s: &str) -> Option<Rgba> {
        let h = s.trim().trim_start_matches('#');
        let h = match h.len() {
            6 => h,
            8 => &h[2..],
            _ => return None,
        };
        let v = u32::from_str_radix(h, 16).ok()?;
        Some(Rgba((v << 8) | 0xFF))
    }

    /// Red channel (bits 24..32).
    pub const fn r(self) -> u8 {
        (self.0 >> 24) as u8
    }
    /// Green channel (bits 16..24).
    pub const fn g(self) -> u8 {
        (self.0 >> 16) as u8
    }
    /// Blue channel (bits 8..16).
    pub const fn b(self) -> u8 {
        (self.0 >> 8) as u8
    }
    /// Alpha channel (low byte); `0xFF` is opaque.
    pub const fn a(self) -> u8 {
        self.0 as u8
    }

    /// `#RRGGBB` (or `#RRGGBBAA` when not opaque), usable as a CSS colour.
    pub fn to_css(self) -> String {
        if self.a() == 0xFF {
            format!("#{:06X}", self.0 >> 8)
        } else {
            format!("#{:08X}", self.0)
        }
    }

    /// Applies an OOXML `tint` (ECMA-376 §18.8.19): negative values darken, positive values
    /// lighten, by scaling the HSL luminance.
    pub fn tinted(self, tint: f64) -> Rgba {
        if tint == 0.0 || !tint.is_finite() {
            return self;
        }
        let t = tint.clamp(-1.0, 1.0);
        let (h, s, l) = rgb_to_hsl(self.r(), self.g(), self.b());
        let l = if t < 0.0 {
            l * (1.0 + t)
        } else {
            l * (1.0 - t) + t
        };
        let (r, g, b) = hsl_to_rgb(h, s, l.clamp(0.0, 1.0));
        Rgba::rgb(r, g, b)
    }

    /// `self` drawn with `coverage` (0..=1) over `under`: how a pattern fill looks from afar.
    pub fn over(self, under: Rgba, coverage: f64) -> Rgba {
        let c = coverage.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (a as f64 * c + b as f64 * (1.0 - c)).round() as u8;
        Rgba::rgb(
            mix(self.r(), under.r()),
            mix(self.g(), under.g()),
            mix(self.b(), under.b()),
        )
    }
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let to = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    if s == 0.0 {
        return (to(l), to(l), to(l));
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (to(hue(h + 1.0 / 3.0)), to(hue(h)), to(hue(h - 1.0 / 3.0)))
}

/// Excel's default indexed palette (indices 0–63). Index 64 is the system foreground and 65
/// the system background; both resolve to "automatic".
pub const INDEXED_PALETTE: [u32; 64] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, //
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, //
    0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, //
    0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, //
    0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, //
    0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, //
    0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699, 0x969696, //
    0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333, //
];

/// Entry `i` of the default indexed palette; `None` for 64/65 (automatic) and out of range.
pub fn indexed(i: u32) -> Option<Rgba> {
    INDEXED_PALETTE
        .get(i as usize)
        .map(|&v| Rgba((v << 8) | 0xFF))
}

/// The colour of a number-format colour tag (`Red`, `color10`, …), case-insensitive.
/// `[ColorN]` (1–56) is entry `N + 7` of the default palette.
pub fn number_format_color(name: &str) -> Option<Rgba> {
    let n = name.to_ascii_lowercase();
    let hex = match n.as_str() {
        "black" => 0x000000,
        "blue" => 0x0000FF,
        "cyan" => 0x00FFFF,
        "green" => 0x00FF00,
        "magenta" => 0xFF00FF,
        "red" => 0xFF0000,
        "white" => 0xFFFFFF,
        "yellow" => 0xFFFF00,
        _ => {
            let k: u32 = n.strip_prefix("color")?.trim().parse().ok()?;
            return (1..=56).contains(&k).then(|| indexed(k + 7)).flatten();
        }
    };
    Some(Rgba((hex << 8) | 0xFF))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_css() {
        assert_eq!(Rgba::from_hex("FFFF0000"), Some(Rgba::rgb(255, 0, 0)));
        assert_eq!(Rgba::from_hex("00FF0000"), Some(Rgba::rgb(255, 0, 0)));
        assert_eq!(Rgba::from_hex("#1F497D").unwrap().to_css(), "#1F497D");
        assert_eq!(Rgba::from_hex("xyz"), None);
    }

    #[test]
    fn tint_matches_excel_theme_shades() {
        // Swatches of Excel's colour picker (Office 2007–2010 theme). Excel's integer HLS
        // arithmetic differs by at most one step per channel from the float conversion.
        let near = |a: Rgba, hex: &str| {
            let b = Rgba::from_hex(hex).unwrap();
            let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
            assert!(
                d(a.r(), b.r()) <= 1 && d(a.g(), b.g()) <= 1 && d(a.b(), b.b()) <= 1,
                "{} vs {hex}",
                a.to_css()
            );
        };
        let accent1 = Rgba::from_hex("4F81BD").unwrap();
        near(accent1.tinted(0.399_975_585_192_419_2), "95B3D7");
        near(accent1.tinted(-0.249_977_111_117_893), "366092");
        near(accent1.tinted(0.799_981_688_894_314_4), "DCE6F1");
        near(
            Rgba::from_hex("C0504D")
                .unwrap()
                .tinted(-0.249_977_111_117_893),
            "963634",
        );
        near(Rgba::WHITE.tinted(-0.149_998_474_074_526_2), "D9D9D9");
        near(Rgba::BLACK.tinted(0.499_984_740_745_262_3), "7F7F7F");
    }

    #[test]
    fn palette_and_format_colours() {
        assert_eq!(indexed(10), Some(Rgba::rgb(255, 0, 0)));
        assert_eq!(indexed(64), None);
        assert_eq!(number_format_color("RED"), Some(Rgba::rgb(255, 0, 0)));
        assert_eq!(number_format_color("Color10"), Some(Rgba::rgb(0, 128, 0)));
        assert_eq!(number_format_color("Color57"), None);
    }
}
