//! Scripts that no bundled face covers, and the installed faces that stand in for them.
//!
//! When a character has no glyph in the run's face or in any bundled face, the text engine
//! tries the installed (system) faces listed for the character's script, in order
//! ([`FallbackScript::families`]). Only faces the [`super::FontLibrary`] has loaded count, so
//! a library without system fonts (every test and golden) lays out exactly as before.
//!
//! Han characters are shared by Chinese, Japanese and Korean, whose glyph shapes differ; the
//! variant is chosen per paragraph and run ([`han_order`]): kana in the paragraph means
//! Japanese and Hangul means Korean (both are unambiguous), else the run's East Asian
//! language (Word's `w:lang w:eastAsia`, or the export locale a Markdown document writes
//! there), else Japanese, then Simplified Chinese.

use serde::{Deserialize, Serialize};

/// A script with an ordered list of installed faces to fall back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FallbackScript {
    /// Japanese: kana, and Han in a Japanese context.
    Japanese,
    /// Simplified Chinese Han.
    SimplifiedChinese,
    /// Traditional Chinese Han (and Bopomofo).
    TraditionalChinese,
    /// Korean: Hangul, and Han in a Korean context.
    Korean,
    /// Thai.
    Thai,
}

/// macOS first, then Windows, then the Noto CJK families (Linux and manual installs).
const JAPANESE: &[&str] = &[
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Yu Gothic",
    "Meiryo",
    "MS Gothic",
    "Noto Sans CJK JP",
    "Noto Sans JP",
];
const SIMPLIFIED_CHINESE: &[&str] = &[
    "PingFang SC",
    "Hiragino Sans GB",
    "Microsoft YaHei",
    "SimSun",
    "Noto Sans CJK SC",
    "Heiti SC",
];
const TRADITIONAL_CHINESE: &[&str] = &[
    "PingFang TC",
    "Microsoft JhengHei",
    "Noto Sans CJK TC",
    "Heiti TC",
];
const KOREAN: &[&str] = &["Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans CJK KR"];
const THAI: &[&str] = &["Thonburi", "Leelawadee UI", "Noto Sans Thai"];

impl FallbackScript {
    /// The installed families tried for this script, in order.
    pub fn families(self) -> &'static [&'static str] {
        match self {
            FallbackScript::Japanese => JAPANESE,
            FallbackScript::SimplifiedChinese => SIMPLIFIED_CHINESE,
            FallbackScript::TraditionalChinese => TRADITIONAL_CHINESE,
            FallbackScript::Korean => KOREAN,
            FallbackScript::Thai => THAI,
        }
    }

    /// The Han variant a BCP 47 tag asks for: `ja…` Japanese, `ko…` Korean, `zh-TW`,
    /// `zh-HK`, `zh-MO` and `zh-Hant…` Traditional Chinese, any other `zh…` Simplified
    /// Chinese. `None` for other languages.
    pub fn from_lang(tag: &str) -> Option<FallbackScript> {
        let t = tag.trim().to_ascii_lowercase().replace('_', "-");
        let primary = t.split('-').next().unwrap_or("");
        match primary {
            "ja" => Some(FallbackScript::Japanese),
            "ko" => Some(FallbackScript::Korean),
            "zh" => {
                let traditional = t
                    .split('-')
                    .skip(1)
                    .any(|s| matches!(s, "tw" | "hk" | "mo" | "hant"));
                Some(if traditional {
                    FallbackScript::TraditionalChinese
                } else {
                    FallbackScript::SimplifiedChinese
                })
            }
            _ => None,
        }
    }
}

/// What a character needs from a fallback face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CharScript {
    Kana,
    Han,
    Bopomofo,
    Hangul,
    Thai,
    Other,
}

pub(crate) fn char_script(c: char) -> CharScript {
    match c as u32 {
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF65..=0xFF9F | 0x1B000..=0x1B16F => CharScript::Kana,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xFFA0..=0xFFDC => {
            CharScript::Hangul
        }
        0x3100..=0x312F | 0x31A0..=0x31BF => CharScript::Bopomofo,
        0x2E80..=0x2FDF
        | 0x3000..=0x303F
        | 0x31C0..=0x31EF
        | 0x3200..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFFEF
        | 0x20000..=0x3FFFF => CharScript::Han,
        0x0E00..=0x0E7F => CharScript::Thai,
        _ => CharScript::Other,
    }
}

/// The paragraph-level hint for Han characters: Japanese when the text has kana, Korean when
/// it has Hangul (kana first), else `None`.
pub(crate) fn paragraph_hint(text: &str) -> Option<FallbackScript> {
    let mut korean = false;
    for c in text.chars() {
        match char_script(c) {
            CharScript::Kana => return Some(FallbackScript::Japanese),
            CharScript::Hangul => korean = true,
            _ => {}
        }
    }
    korean.then_some(FallbackScript::Korean)
}

/// The scripts whose lists are tried for Han characters, in order: the paragraph's hint, else
/// the run's East Asian language, else Japanese; then the other variants.
pub(crate) fn han_order(
    paragraph: Option<FallbackScript>,
    run_lang: Option<&str>,
) -> [FallbackScript; 4] {
    use FallbackScript::*;
    let first = paragraph
        .or_else(|| run_lang.and_then(FallbackScript::from_lang))
        .unwrap_or(Japanese);
    match first {
        SimplifiedChinese => [SimplifiedChinese, TraditionalChinese, Japanese, Korean],
        TraditionalChinese => [TraditionalChinese, SimplifiedChinese, Japanese, Korean],
        Korean => [Korean, Japanese, SimplifiedChinese, TraditionalChinese],
        _ => [Japanese, SimplifiedChinese, TraditionalChinese, Korean],
    }
}

/// The fallback scripts tried for `c`, in order (empty for scripts without a list).
pub(crate) fn scripts_for(
    c: char,
    paragraph: Option<FallbackScript>,
    run_lang: Option<&str>,
) -> Vec<FallbackScript> {
    use FallbackScript::*;
    match char_script(c) {
        CharScript::Kana => vec![Japanese],
        CharScript::Hangul => vec![Korean],
        CharScript::Bopomofo => vec![TraditionalChinese, SimplifiedChinese],
        CharScript::Thai => vec![Thai],
        CharScript::Han => han_order(paragraph, run_lang).to_vec(),
        CharScript::Other => Vec::new(),
    }
}

/// The name a missing-font report uses for the script of `c` (see
/// [`crate::display::pdf::collect_missing_scripts`]): `japanese` (kana), `korean` (Hangul),
/// `cjk` (Han, CJK punctuation and full-width forms), `chinese` (Bopomofo), `thai`, `arabic`,
/// `hebrew`, `devanagari`, `emoji`, else `other`. `None` for characters that draw nothing
/// (spaces, controls).
pub fn script_name(c: char) -> Option<&'static str> {
    if c.is_whitespace() || c.is_control() {
        return None;
    }
    Some(match char_script(c) {
        CharScript::Kana => "japanese",
        CharScript::Hangul => "korean",
        CharScript::Han => "cjk",
        CharScript::Bopomofo => "chinese",
        CharScript::Thai => "thai",
        CharScript::Other => match c as u32 {
            0x200B..=0x200F | 0x2060..=0x206F | 0xFE00..=0xFE0F | 0xFEFF => return None,
            0x0600..=0x06FF
            | 0x0750..=0x077F
            | 0x08A0..=0x08FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFF => "arabic",
            0x0590..=0x05FF | 0xFB1D..=0xFB4F => "hebrew",
            0x0900..=0x097F | 0xA8E0..=0xA8FF => "devanagari",
            0x1F000..=0x1FAFF | 0x2600..=0x27BF => "emoji",
            _ => "other",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_characters_and_languages() {
        assert_eq!(char_script('あ'), CharScript::Kana);
        assert_eq!(char_script('カ'), CharScript::Kana);
        assert_eq!(char_script('한'), CharScript::Hangul);
        assert_eq!(char_script('漢'), CharScript::Han);
        assert_eq!(char_script('。'), CharScript::Han);
        assert_eq!(char_script('ไ'), CharScript::Thai);
        assert_eq!(char_script('a'), CharScript::Other);
        assert_eq!(
            FallbackScript::from_lang("ja-JP"),
            Some(FallbackScript::Japanese)
        );
        assert_eq!(
            FallbackScript::from_lang("zh-CN"),
            Some(FallbackScript::SimplifiedChinese)
        );
        assert_eq!(
            FallbackScript::from_lang("zh-Hant-TW"),
            Some(FallbackScript::TraditionalChinese)
        );
        assert_eq!(
            FallbackScript::from_lang("ko"),
            Some(FallbackScript::Korean)
        );
        assert_eq!(FallbackScript::from_lang("en-US"), None);
        assert_eq!(script_name('ह'), Some("devanagari"));
        assert_eq!(script_name(' '), None);
    }

    #[test]
    fn han_follows_the_paragraph_then_the_run_language() {
        use FallbackScript::*;
        assert_eq!(paragraph_hint("漢字とかな"), Some(Japanese));
        assert_eq!(paragraph_hint("한국어 漢字"), Some(Korean));
        assert_eq!(paragraph_hint("汉字"), None);
        assert_eq!(han_order(None, Some("zh-CN"))[0], SimplifiedChinese);
        assert_eq!(han_order(Some(Japanese), Some("zh-CN"))[0], Japanese);
        assert_eq!(
            han_order(None, None),
            [Japanese, SimplifiedChinese, TraditionalChinese, Korean]
        );
    }
}
