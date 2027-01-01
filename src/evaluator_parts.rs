//! Parts of texts and texts of numbers: `TEXTBEFORE`, `TEXTAFTER`, `FIXED`, `T`, `NUMBERVALUE`, `ADDRESS`,
//! `DATEVALUE` and `TIMEVALUE`.
//!
//! Without a value, as it depends on the region or is not certain:
//!
//! - `DATEVALUE` of a date that does not begin with the year, `TIMEVALUE` of a time without a colon;
//! - `NUMBERVALUE` of a text with a `.` or a `,` when the signs are not given;
//! - `TEXTBEFORE` and `TEXTAFTER` with an empty delimiter, or with the end of the text as one.

use super::decimal::{round_to, Toward};
use super::text_fns::forms_differ;
use super::{FnArg, Parser, Val};
use crate::a1::col_idx_to_letters;
use crate::numfmt::{FormatOptions, NumFormat, Value};
use crate::verifier::refs::quote_sheet;

/// Digits behind the decimal sign that `FIXED` shows here.
const MAX_DECIMALS: f64 = 30.0;

/// A time of the day as it is written everywhere: `7:05`, `19:05:30`, `7:05 PM`. As a part of the day.
fn time_of(text: &str) -> Option<f64> {
    let text = text.trim().to_ascii_uppercase();
    let (clock, half) = match (text.strip_suffix("AM"), text.strip_suffix("PM")) {
        (Some(t), _) => (t, Some(0)),
        (_, Some(t)) => (t, Some(12)),
        _ => (text.as_str(), None),
    };
    // A space stands before the half of the day.
    let clock = match half {
        Some(_) => clock.strip_suffix(' ')?,
        None => clock,
    };
    let mut parts = Vec::new();
    for (at, p) in clock.split(':').enumerate() {
        let fits = if at == 0 {
            (1..=2).contains(&p.len())
        } else {
            p.len() == 2
        };
        if !fits || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(p.parse::<u32>().ok()?);
    }
    let (h, m, s) = match parts[..] {
        [h, m] => (h, m, 0),
        [h, m, s] => (h, m, s),
        _ => return None,
    };
    let h = match half {
        Some(add) if (1..=12).contains(&h) => h % 12 + add,
        Some(_) => return None,
        None => h,
    };
    (h < 24 && m < 60 && s < 60).then(|| f64::from(h * 3600 + m * 60 + s) / 86_400.0)
}

/// Where `find` stands in `text`, from the left and without one over another.
fn places(text: &[char], find: &[char]) -> Vec<usize> {
    let (mut out, mut at) = (Vec::new(), 0);
    while at + find.len() <= text.len() {
        if text[at..].starts_with(find) {
            out.push(at);
            at += find.len();
        } else {
            at += 1;
        }
    }
    out
}

fn is_left_out(a: Option<&FnArg>) -> bool {
    matches!(a, None | Some(FnArg::Scalar(Val::Empty)))
}

impl Parser<'_> {
    /// The value of one of the functions of this file, or `None` when `name` is not one.
    pub(super) fn part_function(&mut self, name: &str, args: &[FnArg]) -> Option<Option<Val>> {
        let (least, most) = match name {
            "T" | "DATEVALUE" | "TIMEVALUE" => (1, 1),
            "FIXED" | "NUMBERVALUE" => (1, 3),
            "ADDRESS" => (2, 5),
            "TEXTBEFORE" | "TEXTAFTER" => (2, 6),
            _ => return None,
        };
        if !self.takes(name, args.len(), least, most) {
            return Some(None);
        }
        Some(match name {
            "T" => match args.first() {
                Some(FnArg::Scalar(Val::Text(t))) => Some(Val::Text(t.clone())),
                Some(FnArg::Scalar(_)) => Some(Val::Text(String::new())),
                _ => self.unknown("T of a range"),
            },
            "DATEVALUE" | "TIMEVALUE" => self.moment_of_text(name, args),
            "FIXED" => self.fixed(args),
            "NUMBERVALUE" => self.number_value(args),
            "ADDRESS" => self.address(args),
            _ => self.part_of_text(name, args),
        })
    }

    fn moment_of_text(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        let text = match args.first() {
            Some(FnArg::Scalar(Val::Text(t))) => t,
            Some(FnArg::Scalar(_)) => return self.excel_error(&format!("{name} of no text")),
            _ => return self.gap_error("#VALUE!", "a range where one value is needed"),
        };
        let found = match name {
            "DATEVALUE" => self.grid.day_of(text),
            _ => time_of(text),
        };
        match found {
            Some(n) => Some(Val::Num(n)),
            None => self.text_error(text, &format!("{name} of a text that is none here")),
        }
    }

    /// Whether an argument is not 0 or `FALSE`; `default` when it is left out.
    fn flag(&mut self, a: Option<&FnArg>, default: bool) -> Option<bool> {
        match a {
            None => Some(default),
            some => Some(self.one_num(some)? != 0.0),
        }
    }

    fn fixed(&mut self, args: &[FnArg]) -> Option<Val> {
        let n = self.one_num(args.first())?;
        let decimals = match args.get(1) {
            None => 2.0,
            some => self.one_num(some)?.trunc(),
        };
        let plain = self.flag(args.get(2), false)?;
        if decimals.abs() > MAX_DECIMALS || n.abs() >= 1e15 {
            return self.unknown("FIXED: more digits than a number has");
        }
        let n = round_to(n, decimals, Toward::Nearest);
        let mut code = String::from(if plain { "0" } else { "#,##0" });
        if decimals > 0.0 {
            code.push('.');
            code.push_str(&"0".repeat(decimals as usize));
        }
        let shown = NumFormat::parse(&code).format(Value::Number(n), &FormatOptions::default());
        Some(Val::Text(shown.text))
    }

    /// `NUMBERVALUE(text, [decimal_separator], [group_separator])`.
    fn number_value(&mut self, args: &[FnArg]) -> Option<Val> {
        let text = self.scalar_text(args.first())?;
        let mut sign = |at: usize| -> Option<Option<char>> {
            match args.get(at) {
                None => Some(None),
                some => match self.scalar_text(some)?.chars().next() {
                    Some(c) => Some(Some(c)),
                    None => self.excel_error("NUMBERVALUE: an empty sign"),
                },
            }
        };
        let (decimal, group) = (sign(1)?, sign(2)?);
        let signs = |c: char| matches!(c, '.' | ',');
        if (decimal.is_none() || group.is_none())
            && text.contains(|c| signs(c) && Some(c) != decimal)
        {
            return self.unknown("NUMBERVALUE: the signs are those of the region");
        }
        if decimal.is_some() && decimal == group {
            return self.unknown("NUMBERVALUE: one sign for two things");
        }
        let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        if text.is_empty() {
            return Some(Val::Num(0.0));
        }
        let number = text.trim_end_matches('%');
        let percents = text.len() - number.len();
        let (mut plain, mut behind) = (String::new(), false);
        for c in number.chars() {
            if Some(c) == decimal {
                if behind {
                    return self.excel_error("NUMBERVALUE: two decimal signs");
                }
                behind = true;
                plain.push('.');
            } else if Some(c) == group {
                if behind {
                    return self.excel_error("NUMBERVALUE: a group sign behind the decimal sign");
                }
            } else {
                plain.push(c);
            }
        }
        let known = plain
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'));
        match plain.parse::<f64>().ok().filter(|n| known && n.is_finite()) {
            Some(n) if percents == 0 => Some(Val::Num(n)),
            Some(n) if percents <= 10 => Some(Val::Num(n / 100_f64.powi(percents as i32))),
            _ => self.text_error(&text, "NUMBERVALUE of a text that is no number"),
        }
    }

    /// `ADDRESS(row, column, [abs], [a1], [sheet])`.
    fn address(&mut self, args: &[FnArg]) -> Option<Val> {
        let (row, col) = (self.one_num(args.first())?, self.one_num(args.get(1))?);
        let kind = match is_left_out(args.get(2)) {
            true => 1.0,
            false => self.one_num(args.get(2))?.trunc(),
        };
        let a1 = self.flag(args.get(3), true)?;
        let (row, col) = (row.trunc(), col.trunc());
        let inside = (1.0..=1_048_576.0).contains(&row) && (1.0..=16_384.0).contains(&col);
        if !inside || !(1.0..=4.0).contains(&kind) {
            return self.excel_error("ADDRESS: no such cell");
        }
        let (fixed_row, fixed_col) = (kind == 1.0 || kind == 2.0, kind == 1.0 || kind == 3.0);
        let mut out = String::new();
        if !is_left_out(args.get(4)) {
            let sheet = self.scalar_text(args.get(4))?;
            if !sheet.is_empty() {
                out.push_str(&quote_sheet(&sheet));
            }
            out.push('!');
        }
        if a1 {
            let dollar = |on: bool| if on { "$" } else { "" };
            out.push_str(dollar(fixed_col));
            out.push_str(&col_idx_to_letters(col as usize));
            out.push_str(dollar(fixed_row));
            out.push_str(&row.to_string());
        } else {
            let place = |sign: char, n: f64, fixed: bool| match fixed {
                true => format!("{sign}{n}"),
                false => format!("{sign}[{n}]"),
            };
            out.push_str(&place('R', row, fixed_row));
            out.push_str(&place('C', col, fixed_col));
        }
        Some(Val::Text(out))
    }

    /// `TEXTBEFORE(text, delimiter, [instance], [match_mode], [match_end], [if_not_found])`.
    fn part_of_text(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        let text = self.scalar_text(args.first())?;
        let find = self.scalar_text(args.get(1))?;
        let instance = match is_left_out(args.get(2)) {
            true => 1.0,
            false => self.one_num(args.get(2))?.trunc(),
        };
        let any_case = self.flag(args.get(3), false)?;
        if self.flag(args.get(4), false)? {
            return self.unknown(&format!("{name}: the end of the text as a delimiter"));
        }
        if find.is_empty() {
            return self.unknown(&format!("{name}: an empty delimiter"));
        }
        if forms_differ(&text, &find) {
            return self.unknown(&format!("{name}: letters in two forms"));
        }
        let chars: Vec<char> = text.chars().collect();
        let units = text.encode_utf16().count() as f64;
        if instance == 0.0 || instance.abs() > units.max(1.0) {
            return self.excel_error(&format!("{name}: no such place"));
        }
        let fold = |c: char| {
            let mut low = c.to_lowercase();
            match (any_case, low.next(), low.next()) {
                (true, Some(one), None) => one,
                _ => c,
            }
        };
        let sought: Vec<char> = find.chars().map(fold).collect();
        let folded: Vec<char> = chars.iter().map(|c| fold(*c)).collect();
        let found = places(&folded, &sought);
        let nth = instance.abs() as usize;
        let at = match instance > 0.0 {
            true => found.get(nth - 1),
            false => found.len().checked_sub(nth).and_then(|i| found.get(i)),
        };
        let Some(&at) = at else {
            return match args.get(5) {
                Some(FnArg::Scalar(Val::Empty)) => Some(Val::Text(String::new())),
                Some(FnArg::Scalar(v)) => Some(v.clone()),
                Some(FnArg::Range(_)) => self.unknown(&format!("{name}: a range for an answer")),
                None => self.excel_error_as("#N/A", &format!("{name}: the delimiter is not there")),
            };
        };
        let part = match name {
            "TEXTBEFORE" => &chars[..at],
            _ => &chars[at + sought.len()..],
        };
        Some(Val::Text(part.iter().collect()))
    }
}

#[cfg(test)]
#[path = "evaluator_parts_tests.rs"]
mod tests;
