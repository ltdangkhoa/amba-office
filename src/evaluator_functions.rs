//! Functions of a flat argument list: the aggregates, rounding, and the text
//! functions models write in derived columns (`="Q"&ROUNDUP(VALUE(RIGHT(A2,2))/3,0)`).
//! A function the evaluator does not know leaves the formula without a value and is named
//! in [`SheetGrid::unsupported`](super::SheetGrid) for the workbook warning.

use super::decimal::{round_to, Toward};
use super::{numeric_text, text_of, FnArg, Parser, Token, Val};
use crate::numfmt::{FormatOptions, NumFormat, Value, HASHES};

/// `TEXT(value, format)` rendered by the crate's number-format engine ([`NumFormat`]), so
/// number, date, time, elapsed, literal and multi-section codes give the text a cell with
/// that format shows. Codes are read as en-US (`,` thousands, `.` decimal, English month
/// and day names unless the code carries a locale tag such as `[$-42A]`), as Excel stores
/// them in the file; `date1904` is the date system of the serials. `Err` is Excel's `#VALUE!`: a date
/// or time code given a serial it cannot show (negative or past 9999-12-31).
fn text_format(v: &Val, fmt: &str, date1904: bool) -> Result<String, ()> {
    let trimmed = fmt.trim();
    if trimmed.eq_ignore_ascii_case("general") || trimmed == "@" {
        return Ok(text_of(v));
    }
    let value = match v {
        Val::Num(n) => Value::Number(*n),
        Val::Empty => Value::Number(0.0),
        // Numeric text is converted (`TEXT("45000","yyyy")`); other text goes through the
        // code's text section, or comes back unchanged when it has none.
        Val::Text(t) => match numeric_text(t) {
            Some(n) => Value::Number(n),
            None => Value::Text(t),
        },
        // `TEXT(TRUE,"0")` is "TRUE".
        Val::Bool(_) => return Ok(text_of(v)),
    };
    let options = FormatOptions {
        date1904,
        ..Default::default()
    };
    let out = NumFormat::parse(fmt).format(value, &options).text;
    if matches!(value, Value::Number(_)) && out == HASHES {
        return Err(());
    }
    Ok(out)
}

/// Whether an argument that is left empty (`FV(1%,12,,-1000)`) is 0 or "" for this function. For any
/// other it is not known, and the formula has no value.
pub(super) fn empty_counts(name: &str, at: usize) -> bool {
    matches!(
        (name, at),
        ("SUBSTITUTE", 2)
            | ("REPLACE", 3)
            | ("PMT" | "NPER", 3 | 4)
            | ("PV" | "FV", 2..=4)
            | ("IPMT" | "PPMT", 4 | 5)
            | ("RATE", 1 | 3 | 4)
            | ("TEXTBEFORE" | "TEXTAFTER", 2..=5)
            | ("ADDRESS", 2)
    )
}

impl Parser<'_> {
    /// `IF(cond, then, else)`, evaluating only the branch taken: `IF(B4=0,0,C4/B4)` has a
    /// value when B4 is 0.
    pub(super) fn lazy_if(&mut self) -> Option<Val> {
        let cond = self.parse_expression()?;
        let truthy = match cond {
            Val::Num(n) => {
                // So near to 0, a spreadsheet may take the other branch.
                self.doubt |= n != 0.0 && n.abs() <= 1e-9;
                self.settled(n) != 0.0
            }
            Val::Bool(b) => b,
            Val::Empty => false,
            Val::Text(t) => match t.to_ascii_uppercase().as_str() {
                "TRUE" => true,
                "FALSE" => false,
                _ => return self.excel_error("IF condition is a text"),
            },
        };
        // `IF(test, yes)` is FALSE when the test fails; `IF(test, yes, )` is 0.
        let mut result = if truthy { None } else { Some(Val::Bool(false)) };
        match self.next_token() {
            Some(Token::Comma) => {}
            Some(Token::RParen) => return Some(Val::Bool(truthy)),
            _ => return None,
        }
        if truthy {
            result = Some(self.parse_expression()?);
        } else {
            self.skip_arg();
        }
        match self.next_token() {
            Some(Token::RParen) => return result,
            Some(Token::Comma) => {}
            _ => return None,
        }
        if truthy {
            self.skip_arg();
        } else if matches!(self.peek(), Some(Token::RParen)) {
            result = Some(Val::Num(0.0));
        } else {
            result = Some(self.parse_expression()?);
        }
        match self.next_token() {
            Some(Token::RParen) => result,
            _ => None,
        }
    }

    pub(super) fn scalar_num(&mut self, a: Option<&FnArg>) -> Option<f64> {
        match a {
            Some(FnArg::Scalar(v)) => self.num(v.clone()),
            Some(FnArg::Range(_)) => self.gap_error("#VALUE!", "a range where one value is needed"),
            None => None,
        }
    }

    pub(super) fn evaluate_function(&mut self, name: &str, args: Vec<FnArg>) -> Option<Val> {
        // Numbers for the aggregates: a range gives its numbers; a value that is a text
        // which does not read as a number is skipped (a referenced text cell).
        let numbers = |args: &[FnArg]| -> Vec<f64> {
            args.iter()
                .flat_map(|a| match a {
                    FnArg::Range(v) => v.clone(),
                    FnArg::Scalar(Val::Num(n)) => vec![*n],
                    // A logical typed as an argument counts (`SUM(TRUE,1)` is 2).
                    FnArg::Scalar(Val::Bool(b)) => vec![f64::from(u8::from(*b))],
                    FnArg::Scalar(Val::Text(t)) => numeric_text(t).into_iter().collect(),
                    FnArg::Scalar(Val::Empty) => vec![],
                })
                .collect()
        };
        let n = |p: &mut Self, i: usize| p.scalar_num(args.get(i));
        let num = |v: f64| Some(Val::Num(v));
        match name {
            // `+ 0.0`: the sum of no numbers is 0, not -0.
            "SUM" => num(numbers(&args).iter().sum::<f64>() + 0.0),
            "AVERAGE" | "AVG" => {
                let v = numbers(&args);
                if v.is_empty() {
                    let why = "AVERAGE of no numbers";
                    // A text as an argument is an error of its own.
                    return if args.iter().all(|a| matches!(a, FnArg::Range(_))) {
                        self.sure_error("#DIV/0!", why)
                    } else {
                        self.excel_error_as("#DIV/0!", why)
                    };
                }
                num(v.iter().sum::<f64>() / v.len() as f64)
            }
            "COUNT" => num(numbers(&args).len() as f64),
            "MAX" => num(numbers(&args).into_iter().reduce(f64::max).unwrap_or(0.0)),
            "MIN" => num(numbers(&args).into_iter().reduce(f64::min).unwrap_or(0.0)),
            "PRODUCT" => num(numbers(&args).iter().product()),
            "ABS" => num(n(self, 0)?.abs()),
            "INT" => num(n(self, 0)?.floor()),
            "SQRT" => {
                let v = n(self, 0)?;
                if v < 0.0 {
                    return self.excel_error("SQRT of a negative number");
                }
                num(v.sqrt())
            }
            "POWER" => {
                let (a, b) = (n(self, 0)?, n(self, 1)?);
                num(self.power(a, b)?)
            }
            "MOD" => {
                let (a, d) = (n(self, 0)?, n(self, 1)?);
                if self.settled(d) == 0.0 {
                    return self.no_division(a, d);
                }
                num(a - d * (a / d).floor())
            }
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
                let v = n(self, 0)?;
                let digits = if args.len() > 1 { n(self, 1)? } else { 0.0 };
                let toward = match name {
                    "ROUND" => Toward::Nearest,
                    "ROUNDUP" => Toward::Away,
                    _ => Toward::Zero,
                };
                let out = round_to(v, digits, toward);
                if out.is_infinite() {
                    return self.excel_error_as("#NUM!", "a number too large");
                }
                num(out)
            }
            "AND" | "OR" => {
                let v = numbers(&args);
                if v.is_empty() {
                    return self.excel_error("AND/OR without values");
                }
                let hit = if name == "AND" {
                    v.iter().all(|x| self.settled(*x) != 0.0)
                } else {
                    v.iter().any(|x| self.settled(*x) != 0.0)
                };
                Some(Val::Bool(hit))
            }
            "XOR" => {
                // A text typed as an argument is a #VALUE!; texts of ranges are skipped.
                if args
                    .iter()
                    .any(|a| matches!(a, FnArg::Scalar(Val::Text(_))))
                {
                    return self.excel_error("XOR of a text");
                }
                let v = numbers(&args);
                if v.is_empty() {
                    return self.excel_error("XOR without values");
                }
                Some(Val::Bool(
                    v.iter().filter(|x| self.settled(**x) != 0.0).count() % 2 == 1,
                ))
            }
            "NOT" => {
                let v = n(self, 0)?;
                Some(Val::Bool(self.settled(v) == 0.0))
            }
            "TRUE" | "FALSE" if args.is_empty() => Some(Val::Bool(name == "TRUE")),
            // `N(TRUE)` is 1, `N("x")` is 0.
            "N" => match args.first() {
                Some(FnArg::Scalar(Val::Num(v))) => num(*v),
                Some(FnArg::Scalar(Val::Bool(b))) => num(f64::from(u8::from(*b))),
                Some(FnArg::Scalar(_)) => num(0.0),
                _ => self.gap_error("#VALUE!", "N needs one value"),
            },
            "EXACT" => {
                let (a, b) = (
                    self.scalar_text(args.first())?,
                    self.scalar_text(args.get(1))?,
                );
                Some(Val::Bool(a == b))
            }
            "LEFT" | "RIGHT" => {
                let t = self.scalar_text(args.first())?;
                let count = if args.len() > 1 { n(self, 1)? } else { 1.0 };
                if count < 0.0 {
                    return self.excel_error("negative length");
                }
                let chars = self.counted(name, &t)?;
                let k = (count as usize).min(chars.len());
                let s: String = if name == "LEFT" {
                    chars[..k].iter().collect()
                } else {
                    chars[chars.len() - k..].iter().collect()
                };
                Some(Val::Text(s))
            }
            "MID" => {
                let t = self.scalar_text(args.first())?;
                let (start, count) = (n(self, 1)?, n(self, 2)?);
                if start < 1.0 || count < 0.0 {
                    return self.excel_error("MID start or length out of range");
                }
                let chars = self.counted(name, &t)?;
                Some(Val::Text(
                    chars
                        .into_iter()
                        .skip(start as usize - 1)
                        .take(count as usize)
                        .collect(),
                ))
            }
            "LEN" => {
                let t = self.scalar_text(args.first())?;
                num(self.counted(name, &t)?.len() as f64)
            }
            "TRIM" => {
                let t = self.scalar_text(args.first())?;
                Some(Val::Text(
                    t.split_whitespace().collect::<Vec<_>>().join(" "),
                ))
            }
            "UPPER" | "LOWER" => {
                let t = self.scalar_text(args.first())?;
                Some(Val::Text(if name == "UPPER" {
                    t.to_uppercase()
                } else {
                    t.to_lowercase()
                }))
            }
            "VALUE" => match args.first() {
                Some(FnArg::Scalar(Val::Num(v))) => num(*v),
                Some(FnArg::Scalar(Val::Empty)) => num(0.0),
                Some(FnArg::Scalar(Val::Text(t))) => {
                    match numeric_text(t).or_else(|| self.grid.day_of(t)) {
                        Some(v) => num(v),
                        None => self.text_error(t, &format!("VALUE of \"{t}\"")),
                    }
                }
                _ => self.gap_error("#VALUE!", "VALUE needs one value"),
            },
            "CONCATENATE" => {
                let mut out = String::new();
                for a in &args {
                    match a {
                        FnArg::Scalar(v) => out.push_str(&text_of(v)),
                        FnArg::Range(_) => {
                            return self.gap_error("#VALUE!", "a range in CONCATENATE")
                        }
                    }
                }
                Some(Val::Text(out))
            }
            "TEXT" => {
                let v = match args.first() {
                    Some(FnArg::Scalar(v)) => v.clone(),
                    _ => return self.gap_error("#VALUE!", "TEXT needs one value"),
                };
                let fmt = self.scalar_text(args.get(1))?;
                match text_format(&v, &fmt, self.grid.date1904) {
                    Ok(s) => Some(Val::Text(s)),
                    Err(()) if self.grid.date1904 => {
                        self.note("TEXT of a day before 1904");
                        None
                    }
                    Err(()) => self.excel_error("TEXT date or time out of range"),
                }
            }
            _ => {
                if let Some(v) = self.date_function(name, &args) {
                    return v;
                }
                if let Some(v) = self.text_function(name, &args) {
                    return v;
                }
                if let Some(v) = self.math_function(name, &args) {
                    return v;
                }
                if let Some(v) = self.statistic(name, &args) {
                    return v;
                }
                if let Some(v) = self.finance_function(name, &args) {
                    return v;
                }
                if let Some(v) = self.time_function(name, &args) {
                    return v;
                }
                if let Some(v) = self.number_function(name, &args) {
                    return v;
                }
                if let Some(v) = self.asset_function(name, &args) {
                    return v;
                }
                if let Some(v) = self.part_function(name, &args) {
                    return v;
                }
                self.grid.unsupported.insert(name.to_string());
                self.note(format!("unsupported function {name}"));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{evaluate_formula, evaluate_formula_value, SheetGrid, Val};
    use super::text_format;

    fn text(f: &str, g: &mut SheetGrid) -> Option<String> {
        match evaluate_formula_value(f, g) {
            Some(Val::Text(t)) => Some(t),
            other => panic!("{f}: {other:?}"),
        }
    }

    #[test]
    fn the_quarter_label_formula_of_the_live_run() {
        let mut g = SheetGrid::named("Du lieu");
        g.set_text(2, 1, "2025-04".into());
        g.set_text(3, 1, "2025-09".into());
        assert_eq!(
            text("=\"Q\"&ROUNDUP(VALUE(RIGHT(A2,2))/3,0)", &mut g).as_deref(),
            Some("Q2")
        );
        assert_eq!(
            text("=\"Q\"&ROUNDUP(VALUE(RIGHT(A3,2))/3,0)", &mut g).as_deref(),
            Some("Q3")
        );
    }

    #[test]
    fn text_functions() {
        let mut g = SheetGrid::new();
        g.set_text(1, 1, "  Hà   Nội ".into());
        g.set_number(1, 2, 1234.5);
        assert_eq!(text("=LEFT(\"Cần Thơ\",3)", &mut g).as_deref(), Some("Cần"));
        assert_eq!(
            text("=MID(\"2025-07-01\",6,2)", &mut g).as_deref(),
            Some("07")
        );
        assert_eq!(text("=TRIM(A1)", &mut g).as_deref(), Some("Hà Nội"));
        assert_eq!(text("=UPPER(\"q\")&B1", &mut g).as_deref(), Some("Q1234.5"));
        assert_eq!(
            text("=CONCATENATE(\"A\",1,\"-\",B1)", &mut g).as_deref(),
            Some("A1-1234.5")
        );
        assert_eq!(
            text("=TEXT(B1,\"#,##0.00\")", &mut g).as_deref(),
            Some("1,234.50")
        );
        assert_eq!(text("=TEXT(7,\"00\")", &mut g).as_deref(), Some("07"));
        assert_eq!(
            text("=\"Say \"\"hi\"\"\"", &mut g).as_deref(),
            Some("Say \"hi\"")
        );
        assert_eq!(evaluate_formula("=LEN(\"Cần Thơ\")", &mut g), Some(7.0));
        assert_eq!(evaluate_formula("=VALUE(\"04\")", &mut g), Some(4.0));
        assert_eq!(evaluate_formula("=VALUE(\"x\")", &mut g), None);
        assert_eq!(
            evaluate_formula("=IFERROR(VALUE(\"x\"),-1)", &mut g),
            Some(-1.0)
        );
    }

    #[test]
    fn rounding_and_logic() {
        let mut g = SheetGrid::new();
        assert_eq!(evaluate_formula("=ROUNDUP(4/3,0)", &mut g), Some(2.0));
        assert_eq!(
            evaluate_formula("=ROUNDUP(6/3,0)", &mut g),
            Some(2.0),
            "no binary noise"
        );
        assert_eq!(evaluate_formula("=ROUNDUP(-1.21,1)", &mut g), Some(-1.3));
        assert_eq!(evaluate_formula("=ROUNDDOWN(1.29,1)", &mut g), Some(1.2));
        assert_eq!(evaluate_formula("=ROUND(2.5,0)", &mut g), Some(3.0));
        assert_eq!(
            evaluate_formula("=ROUND(1234.5678,-2)", &mut g),
            Some(1200.0)
        );
        assert_eq!(evaluate_formula("=MOD(-7,3)", &mut g), Some(2.0));
        assert_eq!(evaluate_formula("=INT(-1.5)", &mut g), Some(-2.0));
        assert_eq!(evaluate_formula("=AND(1>0,2>1)", &mut g), Some(1.0));
        assert_eq!(
            evaluate_formula("=IF(0=0,0,1/0)", &mut g),
            Some(0.0),
            "the branch not taken is not evaluated"
        );
        assert_eq!(
            evaluate_formula("=IF(\"Q2\"=\"q2\",5,6)", &mut g),
            Some(5.0),
            "texts compare without case"
        );
        assert_eq!(
            text("=IF(1>2,\"Lãi\",\"Lỗ\")", &mut g).as_deref(),
            Some("Lỗ")
        );
    }

    #[test]
    fn unknown_functions_are_named() {
        let mut g = SheetGrid::new();
        assert_eq!(evaluate_formula("=FORECAST(1,A1:A3,B1:B3)", &mut g), None);
        assert!(g.unsupported.contains("FORECAST"), "{:?}", g.unsupported);
    }

    #[test]
    fn text_formats() {
        assert_eq!(
            text_format(&Val::Num(0.1257), "0.0%", false).as_deref(),
            Ok("12.6%")
        );
        assert_eq!(
            text_format(&Val::Num(-1234567.0), "#,##0", false).as_deref(),
            Ok("-1,234,567")
        );
        assert_eq!(
            text_format(&Val::Num(0.4), "0.00", false).as_deref(),
            Ok("0.40")
        );
        assert_eq!(
            text_format(&Val::Num(7.0), "00", false).as_deref(),
            Ok("07")
        );
    }

    fn tf(v: f64, fmt: &str) -> String {
        text_format(&Val::Num(v), fmt, false).unwrap_or_else(|()| panic!("{v} {fmt}: #VALUE!"))
    }

    #[test]
    fn text_date_codes() {
        // 45000 is Wednesday 15 March 2023.
        assert_eq!(tf(45000.0, "dd/mm/yyyy"), "15/03/2023");
        assert_eq!(tf(45000.0, "d/m/yy"), "15/3/23");
        assert_eq!(tf(45000.0, "ddd dd mmm yyyy"), "Wed 15 Mar 2023");
        assert_eq!(tf(45000.0, "dddd, mmmm d"), "Wednesday, March 15");
        assert_eq!(tf(46081.0, "dd/mm/yyyy"), "28/02/2026");
        // The 1900 leap-year bug: serial 60 is the day that never was.
        assert_eq!(tf(60.0, "dd/mm/yyyy"), "29/02/1900");
        assert_eq!(tf(61.0, "dd/mm/yyyy"), "01/03/1900");
    }

    #[test]
    fn text_time_codes() {
        assert_eq!(tf(45000.75, "dd/mm/yyyy hh:mm"), "15/03/2023 18:00");
        assert_eq!(tf(0.75, "h:mm AM/PM"), "6:00 PM");
        assert_eq!(tf(0.25, "hh:mm:ss AM/PM"), "06:00:00 AM");
        // `m` after `h` or before `s` is minutes.
        assert_eq!(tf(0.5 + 5.0 / 1440.0, "h:m"), "12:5");
        assert_eq!(tf(7.0 / 1440.0 + 9.0 / 86400.0, "mm:ss"), "07:09");
        assert_eq!(tf(1.5, "[h]:mm:ss"), "36:00:00");
        assert_eq!(tf(1.5, "[m]"), "2160");
        assert_eq!(tf(0.5, "[s]"), "43200");
        assert_eq!(tf(1.5 / 86400.0, "ss.000"), "01.500");
    }

    #[test]
    fn text_literals_and_sections() {
        assert_eq!(tf(45000.0, "\"Ngày\" dd \\T mm"), "Ngày 15 T 03");
        assert_eq!(tf(45000.0, "yyyy\"-Q\""), "2023-Q");
        assert_eq!(tf(-5.0, "0;(0);\"zero\""), "(5)");
        assert_eq!(tf(0.0, "0;(0);\"zero\""), "zero");
        assert_eq!(tf(45000.0, "[$-42A]mmmm"), "Tháng Ba");
    }

    #[test]
    fn text_inputs_excel_rejects_or_passes_through() {
        assert_eq!(text_format(&Val::Num(-1.0), "dd/mm/yyyy", false), Err(()));
        assert_eq!(text_format(&Val::Num(3e6), "yyyy", false), Err(()));
        assert_eq!(
            text_format(&Val::Text("Q1".into()), "dd/mm/yyyy", false).as_deref(),
            Ok("Q1")
        );
        assert_eq!(
            text_format(&Val::Text("45000".into()), "yyyy", false).as_deref(),
            Ok("2023")
        );
        assert_eq!(
            text_format(&Val::Bool(true), "dd/mm/yyyy", false).as_deref(),
            Ok("TRUE")
        );
        let mut g = SheetGrid::new();
        g.set_number(1, 2, 46081.0);
        assert_eq!(
            text("=TEXT(B1,\"dd/mm/yyyy\")", &mut g).as_deref(),
            Some("28/02/2026")
        );
        assert_eq!(evaluate_formula_value("=TEXT(-1,\"yyyy\")", &mut g), None);
        assert_eq!(
            evaluate_formula_value("=IFERROR(TEXT(-1,\"yyyy\"),\"bad\")", &mut g),
            Some(Val::Text("bad".into()))
        );
    }
}
