//! Glyph widths for the grid's geometry (X2P-F12): the maximum digit width (MDW) that column
//! widths are counted in, and how wide a cell's text is.
//!
//! Excel takes the widest digit `0`–`9` of the workbook's Normal-style font at its pixel size
//! (96 DPI), rounded to whole pixels. A font with a bundled metric twin is measured
//! from the twin: from its file with the `bundled-fonts` feature, from the same advances kept
//! as numbers (`twin_advances.rs`) without it (Carlito's digits are 1038/2048 em: 7.43 → 7 px at
//! Calibri 11; Liberation Sans 1139/2048: 7.41 → 7 px at Arial 10, 8.16 → 8 px at Arial 11).
//! Other fonts use [`DIGIT_EM`], then Arial's proportion, which matches the reference renderer on
//! fonts it substitutes (Aptos, Clear Sans).
//!
//! Text width is the sum of the glyph advances, each rounded to whole pixels as on the screen
//! at 100 %. Without a twin, digits, `E` and `+` count one MDW and `.`, `,`, `-` less.

use crate::xlsx::style_table::Font;

/// Arial's digit advance in em, for fonts without a known width.
const FALLBACK_DIGIT_EM: f64 = 1139.0 / 2048.0;

/// Digit advances in em of common spreadsheet fonts without a bundled twin (their `hmtx`).
const DIGIT_EM: [(&str, f64); 12] = [
    ("helvetica neue", 1139.0 / 2048.0),
    ("microsoft yahei", 1131.0 / 2048.0),
    ("微软雅黑", 1131.0 / 2048.0),
    ("simsun", 0.5),
    ("宋体", 0.5),
    ("tahoma", 1118.0 / 2048.0),
    ("verdana", 1302.0 / 2048.0),
    ("segoe ui", 1171.0 / 2048.0),
    ("trebuchet ms", 1075.0 / 2048.0),
    ("arial narrow", 933.0 / 2048.0),
    ("century gothic", 1130.0 / 2048.0),
    ("ms sans serif", 1139.0 / 2048.0),
];

/// The pixel size of `font` at 96 DPI (11 pt when the size is missing).
fn size_px(font: &Font) -> f64 {
    let pt = if font.size.is_finite() && font.size > 0.0 {
        font.size
    } else {
        11.0
    };
    pt * 96.0 / 72.0
}

/// The maximum digit width of `font` in whole pixels (at least 1).
pub fn max_digit_width(font: &Font) -> f64 {
    let em = twin_digit_em(font).unwrap_or_else(|| table_digit_em(&font.name));
    (em * size_px(font)).round().max(1.0)
}

fn table_digit_em(family: &str) -> f64 {
    let key = family.trim().to_ascii_lowercase();
    DIGIT_EM
        .iter()
        .find(|(name, _)| *name == key)
        .map_or(FALLBACK_DIGIT_EM, |&(_, em)| em)
}

/// Width of `text` in `font` in pixels at 100 %: whole-pixel glyph advances.
pub fn text_width_px(text: &str, font: &Font) -> f64 {
    if let Some(w) = twin_text_px(text, font) {
        return w;
    }
    let mdw = max_digit_width(font);
    text.chars()
        .map(|c| match c {
            '.' | ',' => (mdw * 4.0 / 7.0).round(),
            '-' => (mdw * 5.0 / 7.0).round(),
            _ => mdw,
        })
        .sum()
}

#[cfg(feature = "bundled-fonts")]
fn with_twin<T>(font: &Font, f: impl FnOnce(&ttf_parser::Face<'_>) -> Option<T>) -> Option<T> {
    use crate::text::FontLibrary;
    use std::sync::OnceLock;
    static FONTS: OnceLock<FontLibrary> = OnceLock::new();
    if !super::autosize::has_bundled_twin(&font.name) {
        return None;
    }
    let fonts = FONTS.get_or_init(FontLibrary::bundled);
    let resolved = fonts.resolve(&font.name, font.bold, font.italic)?;
    let (data, index) = fonts.face_data(resolved.face)?;
    let face = ttf_parser::Face::parse(data, index).ok()?;
    f(&face)
}

#[cfg(not(feature = "bundled-fonts"))]
use by_table::{twin_digit_em, twin_text_px};

/// The twins' widths without their files.
#[cfg(any(test, not(feature = "bundled-fonts")))]
mod by_table {
    use super::super::twin_advances::{Glyph, Twin};
    use super::{size_px, Font};

    pub(super) fn twin_digit_em(font: &Font) -> Option<f64> {
        let twin = Twin::of(font)?;
        Some(f64::from(twin.widest_digit()) / f64::from(twin.em()))
    }

    pub(super) fn twin_text_px(text: &str, font: &Font) -> Option<f64> {
        let twin = Twin::of(font)?;
        let scale = size_px(font) / f64::from(twin.em());
        let px = |c| {
            let units = match twin.glyph(c) {
                Glyph::Advance(a) => a,
                Glyph::Missing | Glyph::Unknown => twin.zero(),
            };
            (f64::from(units) * scale).round()
        };
        Some(text.chars().map(px).sum())
    }
}

#[cfg(feature = "bundled-fonts")]
fn twin_digit_em(font: &Font) -> Option<f64> {
    with_twin(font, |face| {
        let em = f64::from(face.units_per_em());
        ('0'..='9')
            .filter_map(|c| face.glyph_hor_advance(face.glyph_index(c)?))
            .max()
            .map(|a| f64::from(a) / em)
    })
}

#[cfg(feature = "bundled-fonts")]
fn twin_text_px(text: &str, font: &Font) -> Option<f64> {
    let px = size_px(font);
    with_twin(font, |face| {
        let scale = px / f64::from(face.units_per_em());
        let digit = face
            .glyph_index('0')
            .and_then(|g| face.glyph_hor_advance(g))?;
        Some(
            text.chars()
                .map(|c| {
                    let a = face
                        .glyph_index(c)
                        .and_then(|g| face.glyph_hor_advance(g))
                        .unwrap_or(digit);
                    (f64::from(a) * scale).round()
                })
                .sum(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font(name: &str, size: f64) -> Font {
        Font {
            name: name.into(),
            size,
            ..Font::default()
        }
    }

    #[test]
    fn digit_width_of_common_normal_fonts() {
        assert_eq!(max_digit_width(&font("Calibri", 11.0)), 7.0);
        assert_eq!(max_digit_width(&font("Arial", 10.0)), 7.0);
        assert_eq!(max_digit_width(&font("Tahoma", 8.0)), 6.0);
        assert_eq!(max_digit_width(&font("Verdana", 10.0)), 8.0);
        assert_eq!(max_digit_width(&font("Aptos", 11.0)), 8.0);
        assert_eq!(max_digit_width(&font("Clear Sans", 8.0)), 6.0);
        assert_eq!(max_digit_width(&font("Arial", 11.0)), 8.0);
        assert_eq!(max_digit_width(&font("Times New Roman", 12.0)), 8.0);
    }

    /// Column and text widths are the same numbers with and without the font files.
    #[cfg(feature = "bundled-fonts")]
    #[test]
    fn the_tables_give_the_widths_of_the_files() {
        let texts = [
            "1,234,567.89",
            "-1.5E+07",
            "Báo cáo tài chính quý 3 – Đơn vị: ₫",
            "Fluffy office “traffic” in Łódź, Ærø… 50 €",
            "tie\u{302}\u{301}ng Vie\u{323}\u{302}t",
        ];
        for name in [
            "Calibri",
            "Cambria",
            "Arial",
            "Times New Roman",
            "Courier New",
        ] {
            for style in 0..4 {
                for half_pt in 8..=144 {
                    let mut f = font(name, f64::from(half_pt) / 2.0);
                    (f.bold, f.italic) = (style & 1 == 1, style & 2 == 2);
                    assert_eq!(by_table::twin_digit_em(&f), twin_digit_em(&f), "{f:?}");
                    for t in texts {
                        assert_eq!(
                            by_table::twin_text_px(t, &f),
                            twin_text_px(t, &f),
                            "{t} {f:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn text_width_counts_narrow_separators() {
        let f = font("Unknown Sans", 11.0);
        assert_eq!(text_width_px("12.5", &f), 29.0);
        let calibri = font("Calibri", 11.0);
        assert_eq!(text_width_px("00", &calibri), 14.0);
        assert!(text_width_px("1.5", &calibri) < 21.0);
    }
}
