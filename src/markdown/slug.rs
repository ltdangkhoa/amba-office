//! Heading anchors: the same slugs as the app's Markdown preview (`src/utils/slug.ts`
//! `slugifyHeading` with `HeadingSlugRegistry`), so `[x](#gioi-thieu)` jumps to the heading
//! "Giới thiệu" in the PDF as it does in the preview.

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

/// `"1. Giới thiệu & Tổng quan"` → `"1-gioi-thieu-tong-quan"`: `*_~` and backticks removed,
/// accents removed (đ → d),
/// lowercase, characters other than ASCII letters, digits, `_`, `-` and white space dropped,
/// runs of white space and `_` as one `-`, no dash at either end; `"heading"` when empty.
pub(super) fn slugify(text: &str) -> String {
    // The preview slugs the raw heading line with `*`, `_`, `~` and `` ` `` removed.
    let plain: String = text
        .replace(['*', '_', '~', '`'], "")
        .replace('đ', "d")
        .replace('Đ', "D")
        .nfd()
        .filter(|c| !('\u{300}'..='\u{36F}').contains(c))
        .collect::<String>()
        .to_lowercase();
    let kept: String = plain
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || c.is_whitespace())
        .collect();
    let mut out = String::new();
    let mut gap = false;
    for c in kept.trim().chars() {
        if c.is_whitespace() || c == '_' {
            gap = true;
        } else {
            if gap {
                out.push('-');
            }
            gap = false;
            out.push(c);
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "heading".into()
    } else {
        out
    }
}

/// Unique slugs in document order: the second "Tổng quan" is `tong-quan-1`.
#[derive(Default)]
pub(super) struct Slugs(HashMap<String, usize>);

impl Slugs {
    pub(super) fn next(&mut self, text: &str) -> String {
        let base = slugify(text);
        let n = self.0.entry(base.clone()).or_insert(0);
        let slug = if *n == 0 { base } else { format!("{base}-{n}") };
        *n += 1;
        slug
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_match_the_preview() {
        assert_eq!(
            slugify("1. Giới thiệu & Tổng quan"),
            "1-gioi-thieu-tong-quan"
        );
        assert_eq!(slugify("API Reference (v2.51)"), "api-reference-v251");
        assert_eq!(slugify("Đánh giá rủi_ro"), "danh-gia-ruiro");
        assert_eq!(slugify("!!!"), "heading");
        let mut s = Slugs::default();
        assert_eq!(s.next("Overview"), "overview");
        assert_eq!(s.next("Overview"), "overview-1");
        assert_eq!(s.next("Overview"), "overview-2");
    }
}
