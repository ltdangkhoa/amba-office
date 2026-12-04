//! Column auto-width (TASK-688): the display-length rule shared with the table writer
//! (`excel_writer::compute_column_width`) and the engine pass that sizes the columns an op
//! batch wrote values into, when their width is still the sheet default. A width the file
//! or the batch set (`set_col_width`, template widths, copied whole-column widths) is never
//! touched, and a column is never narrowed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::verifier::refs;
use crate::verifier::xml::El;

use super::cells::{col_at, read_cols, set_col, write_spans};
use super::scope::{EditScope, Obj};
use super::{fmt_num, parse_range, EResult, Workbook};

/// Narrowest auto width in characters.
pub const MIN_WIDTH: f64 = 12.0;
/// Widest auto width in characters (long free text is clipped, not wrapped).
pub const MAX_WIDTH: f64 = 45.0;
/// Excel's column width when a sheet sets none.
const EXCEL_DEFAULT_WIDTH: f64 = 8.43;
/// Characters General shows of a number before rounding.
const GENERAL_DIGITS: usize = 11;

/// Column width for content `len` characters long: 2 characters of padding, within
/// [`MIN_WIDTH`]..=[`MAX_WIDTH`].
pub fn width_for_len(len: usize) -> f64 {
    ((len + 2) as f64).clamp(MIN_WIDTH, MAX_WIDTH)
}

/// Display length of text: the longest line, combining marks (decomposed Vietnamese
/// accents) not counted, East Asian wide characters counted twice.
pub fn text_len(s: &str) -> usize {
    s.trim()
        .lines()
        .map(|l| l.chars().map(char_width).sum::<usize>())
        .max()
        .unwrap_or(0)
}

fn char_width(c: char) -> usize {
    match c as u32 {
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F => {
            0
        }
        0x1100..=0x115F
        | 0x2E80..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6 => 2,
        _ => 1,
    }
}

fn general_len(val: f64) -> usize {
    if val.fract() == 0.0 && val.abs() < 1e11 {
        return format!("{val:.0}").len();
    }
    format!("{val}").len().min(GENERAL_DIGITS)
}

/// Splits a format code into sections on `;` outside quotes.
fn sections(fmt: &str) -> Vec<&str> {
    let (mut out, mut start, mut quoted) = (vec![], 0, false);
    for (i, c) in fmt.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&fmt[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&fmt[start..]);
    out
}

/// A section without `[...]` blocks, quoted text, escapes and fill/padding codes, plus the
/// number of literal characters those contribute to the display.
fn strip_literals(section: &str) -> (String, usize) {
    let (mut code, mut literal) = (String::new(), 0);
    let mut it = section.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '[' => {
                for x in it.by_ref() {
                    if x == ']' {
                        break;
                    }
                }
            }
            '"' => {
                for x in it.by_ref() {
                    if x == '"' {
                        break;
                    }
                    literal += char_width(x);
                }
            }
            '\\' | '_' => {
                if it.next().is_some() {
                    literal += 1;
                }
            }
            '*' => {
                it.next();
            }
            _ => code.push(c),
        }
    }
    (code, literal)
}

fn is_date_code(lower: &str) -> bool {
    lower.contains(['y', 'd', 'h']) || (lower.contains('m') && !lower.contains(['0', '#']))
}

/// Estimated display length of a number under an Excel format code (`None`, `General`
/// and `@` show it as is). Dates show as long as their format code.
pub fn number_len(val: f64, fmt: Option<&str>) -> usize {
    let fmt = fmt.map(str::trim).filter(|f| {
        !f.is_empty()
            && !f.eq_ignore_ascii_case("general")
            && *f != "@"
            && !f.starts_with("builtin")
    });
    let Some(fmt) = fmt else {
        return general_len(val);
    };
    let secs = sections(fmt);
    let negative_section = val < 0.0 && secs.len() > 1;
    let (code, literal) = strip_literals(if negative_section { secs[1] } else { secs[0] });
    let lower = code.to_ascii_lowercase();
    if lower.trim().eq_ignore_ascii_case("general") {
        return general_len(val) + literal;
    }
    if is_date_code(&lower) {
        return code.chars().count() + literal;
    }
    let percent = lower.contains('%');
    let scaled = if percent {
        val.abs() * 100.0
    } else {
        val.abs()
    };
    let (int_code, dec_code) = lower.split_once('.').unwrap_or((&lower, ""));
    let decimals = dec_code
        .chars()
        .take_while(|c| matches!(c, '0' | '#' | '?'))
        .count();
    let shown = format!("{scaled:.decimals$}");
    let int_digits = shown.split('.').next().map_or(1, str::len);
    let min_digits = int_code.chars().filter(|c| *c == '0').count();
    let int_digits = int_digits.max(min_digits);
    let commas = if int_code.contains(',') {
        int_digits.saturating_sub(1) / 3
    } else {
        0
    };
    let others = lower
        .chars()
        .filter(|c| !matches!(c, '#' | '0' | '?' | '.' | ',' | '%'))
        .count();
    let sign = usize::from(val < 0.0 && !negative_section);
    int_digits
        + commas
        + if decimals > 0 { 1 + decimals } else { 0 }
        + usize::from(percent)
        + others
        + literal
        + sign
}

/// What a written cell shows, before its number format is resolved.
enum Shown {
    Text(usize),
    Number(f64, u32),
}

/// Width of the sheet's default column (`sheetFormatPr`), else Excel's.
fn default_width(root: &El) -> f64 {
    let pr = root.child("sheetFormatPr");
    let attr = |k: &str| {
        pr.and_then(|p| p.get(k))
            .and_then(|v| v.parse::<f64>().ok())
    };
    attr("defaultColWidth")
        .or_else(|| attr("baseColWidth").map(|b| b + 0.71))
        .unwrap_or(EXCEL_DEFAULT_WIDTH)
}

/// Columns covered by a merge wider than one column, keyed by its top-left cell.
fn wide_merges(root: &El) -> HashSet<(u32, u32)> {
    root.child("mergeCells")
        .into_iter()
        .flat_map(|m| m.els())
        .filter_map(|m| parse_range(m.get("ref")?).ok())
        .filter(|(a, b)| b.col > a.col)
        .map(|(a, _)| (a.row, a.col))
        .collect()
}

impl Workbook {
    /// Sizes each column the batch wrote values into whose width is still the sheet
    /// default, from the written cells' displayed values (after recalculation, so formula
    /// results count). Text alone in its row (a title or note, which Excel lets spill into
    /// the empty cells to its right) and the top-left of a multi-column merge are not
    /// measured. Returns the number of columns sized.
    pub(crate) fn autofit_written(&mut self, scope: &mut EditScope) -> EResult<usize> {
        let sst = super::recalc::sst_texts(self)?;
        let mut sized = 0;
        let sheets: Vec<String> = scope.cells.keys().cloned().collect();
        for sheet in sheets {
            let Ok(part) = self.sheet_part(&sheet) else {
                continue;
            };
            let declared = &scope.cells[&sheet];
            let targets: HashSet<(u32, u32)> = self
                .written
                .iter()
                .filter(|(p, r, c)| p == &part && declared.contains(&(*r, *c)))
                .map(|(_, r, c)| (*r, *c))
                .collect();
            if targets.is_empty() {
                continue;
            }
            let d = self.doc(&part)?;
            let spans = read_cols(&d.root);
            let open: BTreeSet<u32> = targets
                .iter()
                .map(|(_, c)| *c)
                .filter(|c| {
                    col_at(&spans, c + 1)
                        .is_none_or(|e| e.get("width").is_none() && e.get("hidden") != Some("1"))
                })
                .collect();
            if open.is_empty() {
                continue;
            }
            let default = default_width(&d.root);
            let merges = wide_merges(&d.root);
            let several_cols = targets.iter().map(|(_, c)| c).collect::<HashSet<_>>().len() > 1;
            let mut shown: Vec<(u32, Shown)> = vec![];
            for row in d
                .root
                .child("sheetData")
                .into_iter()
                .flat_map(|sd| sd.els())
            {
                let filled = row
                    .els()
                    .filter(|c| {
                        c.child("v").is_some_and(|v| !v.text().is_empty())
                            || c.child("is").is_some()
                    })
                    .count();
                for c in row.els() {
                    let Some(at) = c.get("r").and_then(refs::parse_cell) else {
                        continue;
                    };
                    let (r, col) = (at.row, at.col);
                    if !open.contains(&col)
                        || !targets.contains(&(r, col))
                        || merges.contains(&(r, col))
                    {
                        continue;
                    }
                    let v = c.child("v").map(|v| v.text()).unwrap_or_default();
                    let text = match c.get("t") {
                        Some("s") => v.parse::<usize>().ok().and_then(|i| sst.get(i)).cloned(),
                        Some("str") | Some("e") => Some(v.clone()),
                        Some("inlineStr") => {
                            Some(c.find_all("t").iter().map(|t| t.text()).collect())
                        }
                        Some("b") => Some(if v == "1" {
                            "TRUE".into()
                        } else {
                            "FALSE".into()
                        }),
                        _ => None,
                    };
                    let item = match text {
                        Some(t) if t.trim().is_empty() => continue,
                        Some(_) if filled == 1 && several_cols => continue,
                        Some(t) => Shown::Text(text_len(&t)),
                        None => match v.parse::<f64>() {
                            Ok(n) => Shown::Number(
                                n,
                                c.get("s").and_then(|s| s.parse().ok()).unwrap_or(0),
                            ),
                            Err(_) => continue,
                        },
                    };
                    shown.push((col, item));
                }
            }
            let mut formats: HashMap<u32, String> = HashMap::new();
            let mut longest: BTreeMap<u32, usize> = BTreeMap::new();
            for (col, item) in shown {
                let len = match item {
                    Shown::Text(n) => n,
                    Shown::Number(n, xf) => {
                        if let std::collections::hash_map::Entry::Vacant(e) = formats.entry(xf) {
                            e.insert(self.num_format_of(xf)?);
                        }
                        number_len(n, formats.get(&xf).map(String::as_str))
                    }
                };
                let e = longest.entry(col).or_default();
                *e = (*e).max(len);
            }
            let widths: Vec<(u32, f64)> = longest
                .into_iter()
                .map(|(c, len)| (c, width_for_len(len)))
                .filter(|(_, w)| *w > default)
                .collect();
            if widths.is_empty() {
                continue;
            }
            let d = self.doc(&part)?;
            let mut cols = read_cols(&d.root);
            for (c, w) in &widths {
                set_col(&mut cols, c + 1, |e| {
                    e.set("width", &fmt_num(*w));
                    e.set("customWidth", "1");
                });
            }
            write_spans(&mut d.root, cols);
            self.touch(&part);
            scope.object(&sheet, Obj::ColWidths);
            sized += widths.len();
        }
        Ok(sized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_lengths_follow_the_format() {
        assert_eq!(number_len(2_868_000.0, Some("#,##0")), 9);
        assert_eq!(number_len(-2_868_000.0, Some("#,##0")), 10);
        assert_eq!(number_len(-2_868_000.0, Some("#,##0;(#,##0)")), 11);
        assert_eq!(number_len(184_200.5, Some("$#,##0.00")), 11);
        assert_eq!(number_len(0.155, Some("0.0%")), 5);
        assert_eq!(number_len(1_500_000.0, Some("#,##0 \"₫\"")), 11);
        assert_eq!(number_len(45_930.0, Some("dd/mm/yyyy")), 10);
        assert_eq!(number_len(45_930.0, Some("mm-dd-yy")), 8);
        assert_eq!(number_len(2_868_000.0, None), 7);
        assert_eq!(number_len(1.0 / 3.0, Some("General")), 11);
        assert_eq!(number_len(0.5, Some("0.00")), 4);
    }

    #[test]
    fn text_length_ignores_combining_marks() {
        let composed = "Số dư (công thức)";
        let decomposed: String =
            "So\u{0302}\u{0301} du\u{031B} (co\u{0302}ng thu\u{031B}\u{0301}c)".into();
        assert_eq!(text_len(composed), 17);
        assert_eq!(text_len(&decomposed), 17);
        assert_eq!(text_len("a\nlonger line"), 11);
        assert_eq!(text_len("売上"), 4);
    }

    #[test]
    fn widths_are_padded_and_bounded() {
        assert_eq!(width_for_len(1), MIN_WIDTH);
        assert_eq!(width_for_len(17), 19.0);
        assert_eq!(width_for_len(400), MAX_WIDTH);
    }
}
