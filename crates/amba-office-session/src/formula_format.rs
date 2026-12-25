//! The number format a typed formula gives a `General` cell, as Excel does: the format
//! of the first cell the formula refers to (Microsoft KB 131332 / 191160, "the number format
//! used in the first cell in the range that you are referencing is applied"), or a date for
//! a formula that starts from `TODAY`, `NOW`, `DATE` or `TIME` (each function's help page:
//! "If the cell format was General before the function was entered, Excel changes the cell
//! format"). The first of these the formula reads decides; a `General` source leaves the
//! cell `General`. A text (`@`) source is not copied: the cell would then take the next
//! typed formula as text.

use amba_office::a1::{parse_cell_ref, split_sheet_prefix};
use amba_office::numfmt::{parse_input, FormatOptions};

/// What decides a typed formula's number format.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum FormatSource {
    /// The first referenced cell, 0-based, on the named sheet (`None`: the edited sheet).
    Cell {
        /// The sheet's name.
        sheet: Option<String>,
        /// The row, from 0.
        row: u32,
        /// The column, from 0.
        col: u32,
    },
    /// A function that sets its own format.
    DateFn(DateFn),
}

/// The kind of value a date function gives.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum DateFn {
    /// A date (`TODAY`, `DATE`).
    Date,
    /// A date with a time (`NOW`).
    DateTime,
    /// A time (`TIME`).
    Time,
}

impl DateFn {
    /// The format code a `General` cell takes for the function's result: the one a typed
    /// date (and time) takes in the viewer's locale.
    pub fn code(self, opts: &FormatOptions) -> Option<String> {
        match self {
            DateFn::Date => parse_input("2000-01-02", opts).map(|t| t.format),
            DateFn::DateTime => parse_input("2000-01-02 08:00", opts).map(|t| t.format),
            DateFn::Time => Some("h:mm".to_string()),
        }
    }
}

fn date_fn(name: &str) -> Option<DateFn> {
    match name.to_ascii_uppercase().trim_start_matches("_XLFN.") {
        "TODAY" | "DATE" => Some(DateFn::Date),
        "NOW" => Some(DateFn::DateTime),
        "TIME" => Some(DateFn::Time),
        _ => None,
    }
}

/// The first reference or format-setting function `formula` (without `=`) reads, skipping
/// string literals, other functions' names, defined names and numbers.
pub fn first_format_source(formula: &str) -> Option<FormatSource> {
    let chars: Vec<char> = formula.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '"' {
                    if chars.get(i + 1) == Some(&'"') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        let quoted = c == '\'';
        if !(quoted || c.is_alphanumeric() || matches!(c, '_' | '$' | '\\')) {
            i += 1;
            continue;
        }
        let start = i;
        if quoted {
            // 'Sheet name'!A1: up to the closing quote ('' is an escaped quote), then the ref.
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
        }
        while i < chars.len()
            && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '$' | '.' | '!' | '\\'))
        {
            i += 1;
        }
        let word: String = chars[start..i].iter().collect();
        let mut j = i;
        while j < chars.len() && chars[j] == ' ' {
            j += 1;
        }
        if chars.get(j) == Some(&'(') {
            if let Some(f) = date_fn(&word) {
                return Some(FormatSource::DateFn(f));
            }
            continue;
        }
        let (sheet, at) = split_sheet_prefix(&word);
        if let Some((col, row)) = parse_cell_ref(at) {
            return Some(FormatSource::Cell {
                sheet,
                row: row as u32 - 1,
                col: col as u32 - 1,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(sheet: Option<&str>, row: u32, col: u32) -> Option<FormatSource> {
        Some(FormatSource::Cell {
            sheet: sheet.map(str::to_string),
            row,
            col,
        })
    }

    #[test]
    fn the_first_reference_or_date_function_decides() {
        assert_eq!(first_format_source("CĐKT!C5"), cell(Some("CĐKT"), 4, 2));
        assert_eq!(
            first_format_source("'Bảng 1'!$B$2*2"),
            cell(Some("Bảng 1"), 1, 1)
        );
        assert_eq!(first_format_source("'It''s'!A1"), cell(Some("It's"), 0, 0));
        assert_eq!(first_format_source("SUM(B2:B9)+A1"), cell(None, 1, 1));
        assert_eq!(
            first_format_source("ROUND( C3 / 1000 , 0)"),
            cell(None, 2, 2)
        );
        assert_eq!(first_format_source("\"A1\"&B1"), cell(None, 0, 1));
        assert_eq!(
            first_format_source("TODAY()-A1"),
            Some(FormatSource::DateFn(DateFn::Date))
        );
        assert_eq!(
            first_format_source("DATE(A1,1,1)"),
            Some(FormatSource::DateFn(DateFn::Date))
        );
        assert_eq!(
            first_format_source("now ()"),
            Some(FormatSource::DateFn(DateFn::DateTime))
        );
        assert_eq!(
            first_format_source("TIME(8,0,0)"),
            Some(FormatSource::DateFn(DateFn::Time))
        );
        // Numbers, names, functions without a reference: nothing to take.
        assert_eq!(first_format_source("1.5E3*2"), None);
        assert_eq!(first_format_source("PI()*Rate"), None);
        assert_eq!(first_format_source("LOG10(100)"), None);
    }

    #[test]
    fn date_functions_use_the_locales_short_date() {
        let opts = |locale| FormatOptions {
            locale,
            ..FormatOptions::default()
        };
        assert_eq!(
            DateFn::Date
                .code(&opts(amba_office::numfmt::Locale::ViVn))
                .as_deref(),
            Some("dd/mm/yyyy")
        );
        assert_eq!(
            DateFn::DateTime
                .code(&opts(amba_office::numfmt::Locale::EnUs))
                .as_deref(),
            Some("m/d/yyyy h:mm")
        );
    }
}
