//! Header and footer texts: Excel's `&` codes expanded into left, centre and right sections.

use crate::numfmt::{DateOrder, Language, Locale};

/// What the codes of one page expand to.
pub(super) struct Fields<'a> {
    pub page: usize,
    pub pages: usize,
    pub sheet: &'a str,
    pub file: &'a str,
    pub now: chrono::NaiveDateTime,
    pub locale: Locale,
}

/// One section of a header or footer, expanded.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Section {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Font size in points, `None` for the default.
    pub size: Option<f32>,
    /// Font family, `None` for the default.
    pub font: Option<String>,
}

/// Left, centre and right sections of `code`.
pub(super) fn sections(code: &str, f: &Fields<'_>) -> [Section; 3] {
    let mut out: [Section; 3] = Default::default();
    // Text before any `&L`/`&C`/`&R` belongs to the centre, as in Excel.
    let mut cur = 1usize;
    let mut chars = code.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '&' {
            out[cur].text.push(ch);
            continue;
        }
        let Some(&next) = chars.peek() else {
            break;
        };
        chars.next();
        let s = &mut out[cur];
        match next {
            '&' => s.text.push('&'),
            'L' => cur = 0,
            'C' => cur = 1,
            'R' => cur = 2,
            'P' => {
                // `&P+n` / `&P-n` offset the number.
                let mut n = f.page as i64;
                if let Some(&sign @ ('+' | '-')) = chars.peek() {
                    chars.next();
                    let mut d = String::new();
                    while let Some(c) = chars.peek().filter(|c| c.is_ascii_digit()) {
                        d.push(*c);
                        chars.next();
                    }
                    let v: i64 = d.parse().unwrap_or(0);
                    n += if sign == '+' { v } else { -v };
                }
                s.text.push_str(&n.to_string());
            }
            'N' => s.text.push_str(&f.pages.to_string()),
            'A' => s.text.push_str(f.sheet),
            'F' => s.text.push_str(f.file),
            'D' => s.text.push_str(&date(f)),
            'T' => s.text.push_str(&time(f)),
            'B' => s.bold = !s.bold,
            'I' => s.italic = !s.italic,
            'U' | 'E' => s.underline = !s.underline,
            'S' => s.strike = !s.strike,
            'K' => {
                // Colour: six hex digits, or a theme colour `tt±nnn`; not drawn.
                for _ in 0..6 {
                    chars.next_if(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '-');
                }
            }
            '"' => {
                let mut spec = String::new();
                for c in chars.by_ref() {
                    if c == '"' {
                        break;
                    }
                    spec.push(c);
                }
                let (font, style) = spec.split_once(',').unwrap_or((&spec, ""));
                let font = font.trim();
                if !font.is_empty() && font != "-" {
                    s.font = Some(font.to_string());
                }
                let style = style.to_ascii_lowercase();
                if style.contains("bold") {
                    s.bold = true;
                }
                if style.contains("italic") || style.contains("oblique") {
                    s.italic = true;
                }
            }
            d if d.is_ascii_digit() => {
                let mut num = String::from(d);
                while let Some(c) = chars.peek().filter(|c| c.is_ascii_digit()) {
                    num.push(*c);
                    chars.next();
                }
                if let Ok(v) = num.parse::<f32>() {
                    if (1.0..=409.0).contains(&v) {
                        s.size = Some(v);
                    }
                }
            }
            // `&Z` path, `&G` picture, `&X`/`&Y` super/subscript, `&O`/`&H` outline/shadow:
            // nothing drawn.
            _ => {}
        }
    }
    out
}

fn date(f: &Fields<'_>) -> String {
    let n = f.locale.numbers();
    let s = n.date_sep();
    let code = match n.date_order() {
        DateOrder::Dmy => format!("%d{s}%m{s}%Y"),
        DateOrder::Mdy => format!("%-m{s}%-d{s}%Y"),
        DateOrder::Ymd => format!("%Y{s}%m{s}%d"),
    };
    f.now.format(&code).to_string()
}

fn time(f: &Fields<'_>) -> String {
    match f.locale.language() {
        Language::ViVn => f.now.format("%H:%M").to_string(),
        _ => f.now.format("%-I:%M %p").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> Fields<'static> {
        Fields {
            page: 2,
            pages: 5,
            sheet: "BCTC",
            file: "bao-cao.xlsx",
            now: chrono::NaiveDate::from_ymd_opt(2026, 11, 7)
                .unwrap()
                .and_hms_opt(14, 5, 0)
                .unwrap(),
            locale: Locale::ViVn,
        }
    }

    #[test]
    fn expands_codes_into_sections() {
        let [l, c, r] = sections(
            "&L&\"Arial,Bold\"&A&CTrang &P/&N&R&10&D &T &F &&",
            &fields(),
        );
        assert_eq!(l.text, "BCTC");
        assert!(l.bold && l.font.as_deref() == Some("Arial"));
        assert_eq!(c.text, "Trang 2/5");
        assert_eq!(r.text, "07/11/2026 14:05 bao-cao.xlsx &");
        assert_eq!(r.size, Some(10.0));
        let [_, c, _] = sections("Page &P+1 of &N&KFF0000", &fields());
        assert_eq!(c.text, "Page 3 of 5");
    }
}
