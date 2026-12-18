//! The scalar formula parser: operators by precedence, primaries and function arguments
//! (split from `evaluator.rs`). Functions live in `evaluator_functions.rs` and its siblings.

use std::collections::HashSet;

use super::{numeric_text, parse_cell_ref, split_sheet_prefix, SheetGrid, Token, Val};

pub(super) struct Parser<'a> {
    pub(super) tokens: &'a [Token],
    pub(super) pos: usize,
    pub(super) grid: &'a mut SheetGrid,
    pub(super) visited: &'a mut HashSet<(usize, usize)>,
    /// Set when a value is an Excel error the evaluator can tell (a division by zero, a text
    /// where a number is needed), for `IFERROR`.
    pub(super) error_value: bool,
    /// Which error (`#DIV/0!`, `#VALUE!`, `#N/A`) while `error_value` is set.
    pub(super) error_kind: Option<&'static str>,
    /// The first reason the formula has no value.
    pub(super) issue: Option<String>,
    /// Scratch sheets holding array arguments (see `evaluator_nested.rs`), dropped at the end.
    pub(super) scratch: Vec<String>,
}

impl<'a> Parser<'a> {
    pub(super) fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    pub(super) fn next_token(&mut self) -> Option<&Token> {
        let t = self.tokens.get(self.pos);
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    /// Records why the formula has no value (the first reason wins).
    pub(super) fn note(&mut self, why: impl Into<String>) {
        if self.issue.is_none() {
            self.issue = Some(why.into());
        }
    }

    /// An Excel error value (`#DIV/0!`, `#VALUE!`): `IFERROR` catches it.
    pub(super) fn excel_error<T>(&mut self, why: &str) -> Option<T> {
        let kind = if why == "division by zero" {
            "#DIV/0!"
        } else {
            "#VALUE!"
        };
        self.excel_error_as(kind, why)
    }

    /// An Excel error value of a given kind (`#N/A`, `#REF!`).
    pub(super) fn excel_error_as<T>(&mut self, kind: &'static str, why: &str) -> Option<T> {
        self.error_value = true;
        self.error_kind = Some(kind);
        self.note(why);
        None
    }

    /// A referenced cell whose value is an Excel error: the formula gets the same error.
    pub(super) fn takes_error(&mut self, kind: Option<&'static str>) {
        if let Some(k) = kind {
            self.error_value = true;
            self.error_kind = Some(k);
        }
    }

    pub(super) fn num(&mut self, v: Val) -> Option<f64> {
        match v {
            Val::Num(n) => Some(n),
            Val::Bool(b) => Some(f64::from(u8::from(b))),
            Val::Empty => Some(0.0),
            Val::Text(t) => match numeric_text(&t) {
                Some(n) => Some(n),
                None => {
                    self.excel_error(&format!("text \"{}\" where a number is needed", short(&t)))
                }
            },
        }
    }

    pub(super) fn parse_expression(&mut self) -> Option<Val> {
        self.parse_comparison()
    }

    pub(super) fn parse_comparison(&mut self) -> Option<Val> {
        let mut left = self.parse_concat()?;
        while let Some(
            t @ (Token::Eq | Token::NotEq | Token::Lt | Token::LtEq | Token::Gt | Token::GtEq),
        ) = self.peek()
        {
            let op = t.clone();
            self.pos += 1;
            let right = self.parse_concat()?;
            let ord = compare(&left, &right);
            let hit = match op {
                Token::Eq => ord == std::cmp::Ordering::Equal,
                Token::NotEq => ord != std::cmp::Ordering::Equal,
                Token::Lt => ord == std::cmp::Ordering::Less,
                Token::LtEq => ord != std::cmp::Ordering::Greater,
                Token::Gt => ord == std::cmp::Ordering::Greater,
                _ => ord != std::cmp::Ordering::Less,
            };
            left = Val::Bool(hit);
        }
        Some(left)
    }

    /// `&` joins texts; it binds looser than `+`/`-` and tighter than comparisons.
    pub(super) fn parse_concat(&mut self) -> Option<Val> {
        let mut left = self.parse_additive()?;
        while let Some(Token::Amp) = self.peek() {
            self.pos += 1;
            let right = self.parse_additive()?;
            left = Val::Text(format!("{}{}", text_of(&left), text_of(&right)));
        }
        Some(left)
    }

    pub(super) fn parse_additive(&mut self) -> Option<Val> {
        let mut left = self.parse_multiplicative()?;
        while let Some(tok) = self.peek() {
            let plus = match tok {
                Token::Plus => true,
                Token::Minus => false,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_multiplicative()?;
            let (a, b) = (self.num(left)?, self.num(right)?);
            left = Val::Num(if plus { a + b } else { a - b });
        }
        Some(left)
    }

    pub(super) fn parse_multiplicative(&mut self) -> Option<Val> {
        let mut left = self.parse_exponent()?;
        while let Some(tok) = self.peek() {
            let times = match tok {
                Token::Star => true,
                Token::Slash => false,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_exponent()?;
            let (a, b) = (self.num(left)?, self.num(right)?);
            if !times && b.abs() < 1e-12 {
                return self.excel_error("division by zero");
            }
            left = Val::Num(if times { a * b } else { a / b });
        }
        Some(left)
    }

    pub(super) fn parse_exponent(&mut self) -> Option<Val> {
        let mut left = self.parse_unary()?;
        while let Some(Token::Caret) = self.peek() {
            self.pos += 1;
            let right = self.parse_unary()?;
            let (a, b) = (self.num(left)?, self.num(right)?);
            left = Val::Num(a.powf(b));
        }
        Some(left)
    }

    pub(super) fn parse_unary(&mut self) -> Option<Val> {
        if let Some(Token::Minus) = self.peek() {
            self.pos += 1;
            let val = self.parse_unary()?;
            return Some(Val::Num(-self.num(val)?));
        }
        if let Some(Token::Plus) = self.peek() {
            self.pos += 1;
            return self.parse_unary();
        }
        self.parse_primary()
    }

    pub(super) fn parse_primary(&mut self) -> Option<Val> {
        let Some(tok) = self.next_token().cloned() else {
            self.note("incomplete formula");
            return None;
        };

        match tok {
            Token::Number(n) => Some(Val::Num(n)),
            Token::StringLit(s) => Some(Val::Text(s)),
            // `#REF!` (a deleted reference) and other error literals: the formula's error.
            Token::Error(kind) => self.excel_error_as(kind, &format!("{kind} in the formula")),
            Token::LParen => {
                let val = self.parse_expression()?;
                if let Some(Token::RParen) = self.next_token() {
                    Some(val)
                } else {
                    self.note("unbalanced parentheses");
                    None
                }
            }
            Token::Ident(name) => {
                // Check if function call e.g. SUM(...)
                if let Some(Token::LParen) = self.peek() {
                    self.pos += 1; // consume LParen
                    let name = name
                        .trim_start_matches("_XLFN.")
                        .trim_start_matches("_XLWS.")
                        .to_string();
                    if let Some(v) = self.special_function(&name) {
                        return v;
                    }
                    if let Some(v) = self.array_call_value(&name) {
                        return v;
                    }
                    let args = self.parse_function_args(&name)?;
                    self.evaluate_function(&name, args)
                } else if let Some(Token::Colon) = self.peek() {
                    // Range outside a function e.g. A1:B2 -> sum of the range
                    self.pos += 1;
                    if let Some(Token::Ident(end_name)) = self.next_token().cloned() {
                        return self
                            .range_values(&name, &end_name)
                            .map(|v| Val::Num(v.iter().sum()));
                    }
                    None
                } else if name == "TRUE" || name == "FALSE" {
                    Some(Val::Bool(name == "TRUE"))
                } else {
                    // Cell reference e.g. A1, $B$2, Ledger!D2, 'P&L'!B3
                    self.cell_value(&name)
                }
            }
            other => {
                self.note(format!("unexpected {other:?}"));
                None
            }
        }
    }

    pub(super) fn parse_function_args(&mut self, name: &str) -> Option<Vec<FnArg>> {
        let mut all_args = Vec::new();
        // `AND`/`OR` read the logicals of a range; the other aggregates skip them.
        let logicals = matches!(name, "AND" | "OR" | "XOR");

        if let Some(Token::RParen) = self.peek() {
            self.pos += 1;
            return Some(all_args);
        }

        loop {
            // An array inside the argument: SUM(SEQUENCE(3)), SUM(A1:A3*2)
            if let Some(numbers) = self.aggregate_array_arg(name) {
                all_args.push(FnArg::Range(numbers?));
                match self.next_token() {
                    Some(Token::Comma) => continue,
                    Some(Token::RParen) => break,
                    _ => return None,
                }
            }
            // A spill range: SUM(A1#)
            if let (Some(Token::Ident(id)), Some(Token::Hash)) =
                (self.peek().cloned(), self.tokens.get(self.pos + 1))
            {
                self.pos += 2;
                all_args.push(FnArg::Range(self.spill_numbers(&id, logicals)?));
                match self.next_token() {
                    Some(Token::Comma) => continue,
                    Some(Token::RParen) => break,
                    _ => return None,
                }
            }
            // A lone cell reference is a reference for the aggregates: `SUM(A1)` skips a
            // logical or text in A1 as `SUM(A1:A1)` does (`SUM(TRUE)` counts it).
            if let (Some(Token::Ident(id)), Some(Token::Comma | Token::RParen), true) = (
                self.peek().cloned(),
                self.tokens.get(self.pos + 1),
                REFERENCE_AGGREGATES.contains(&name),
            ) {
                if parse_cell_ref(split_sheet_prefix(&id).1).is_some() {
                    self.pos += 1;
                    all_args.push(FnArg::Range(self.range_values_of(&id, &id, logicals)?));
                    match self.next_token() {
                        Some(Token::Comma) => continue,
                        Some(Token::RParen) => break,
                        _ => return None,
                    }
                }
            }
            // Check for range like A1:B10, Ledger!D2:D3, Ledger!D:D
            if let Some(Token::Ident(ref id1)) = self.peek().cloned() {
                if self.tokens.get(self.pos + 1) == Some(&Token::Colon) {
                    if let Some(Token::Ident(ref id2)) = self.tokens.get(self.pos + 2).cloned() {
                        self.pos += 3; // consume id1, :, id2
                                       // An invalid or oversized range makes the formula uncomputable.
                        all_args.push(FnArg::Range(self.range_values_of(id1, id2, logicals)?));

                        match self.peek() {
                            Some(Token::Comma) => {
                                self.pos += 1;
                                continue;
                            }
                            Some(Token::RParen) => {
                                self.pos += 1;
                                break;
                            }
                            _ => return None,
                        }
                    }
                }
            }

            // Normal expression argument
            let val = self.parse_expression()?;
            all_args.push(FnArg::Scalar(val));

            match self.peek() {
                Some(Token::Comma) => {
                    self.pos += 1;
                    continue;
                }
                Some(Token::RParen) => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }

        Some(all_args)
    }
}

/// Aggregates whose cell-reference arguments count only numbers (and, for `AND`/`OR`,
/// logicals), as ranges do.
const REFERENCE_AGGREGATES: &[&str] = &[
    "SUM", "AVERAGE", "AVG", "COUNT", "MIN", "MAX", "PRODUCT", "AND", "OR", "XOR",
];

/// An evaluated function argument: the numbers of a range, or one value.
pub(super) enum FnArg {
    Range(Vec<f64>),
    Scalar(Val),
}

/// Excel's comparison: numbers before texts before logicals (`FALSE` < `TRUE`), texts
/// without regard to case, an empty cell equal to 0, to "" and to `FALSE`.
pub(super) fn compare(a: &Val, b: &Val) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Val::Bool(x), Val::Bool(y)) => x.cmp(y),
        (Val::Empty, Val::Bool(y)) => false.cmp(y),
        (Val::Bool(x), Val::Empty) => x.cmp(&false),
        (Val::Bool(_), _) => Ordering::Greater,
        (_, Val::Bool(_)) => Ordering::Less,
        (Val::Num(x), Val::Num(y)) => {
            if (x - y).abs() < 1e-9 {
                Ordering::Equal
            } else {
                x.partial_cmp(y).unwrap_or(Ordering::Equal)
            }
        }
        (Val::Empty, Val::Empty) => Ordering::Equal,
        (Val::Empty, Val::Num(y)) => compare(&Val::Num(0.0), &Val::Num(*y)),
        (Val::Num(x), Val::Empty) => compare(&Val::Num(*x), &Val::Num(0.0)),
        (Val::Empty, Val::Text(t)) => "".cmp(t.to_lowercase().as_str()),
        (Val::Text(t), Val::Empty) => t.to_lowercase().as_str().cmp(""),
        (Val::Text(x), Val::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Val::Num(_), Val::Text(_)) => Ordering::Less,
        (Val::Text(_), Val::Num(_)) => Ordering::Greater,
    }
}

/// A value as text (`&`, `LEFT`): numbers without trailing zeros, at most 15 significant
/// digits, as Excel's General format shows them.
pub(super) fn text_of(v: &Val) -> String {
    match v {
        Val::Num(n) => general(*n),
        Val::Text(t) => t.clone(),
        Val::Bool(b) => logical_text(*b).to_string(),
        Val::Empty => String::new(),
    }
}

/// `TRUE` or `FALSE`, as Excel shows a logical in every locale.
pub(crate) fn logical_text(b: bool) -> &'static str {
    if b {
        "TRUE"
    } else {
        "FALSE"
    }
}

pub(super) fn general(n: f64) -> String {
    if n.fract().abs() < 1e-9 && n.abs() < 1e15 {
        return format!("{:.0}", n);
    }
    let digits = (15 - n.abs().log10().floor() as i32 - 1).clamp(0, 15) as usize;
    let s = format!("{:.*}", digits, n);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn short(t: &str) -> String {
    t.chars().take(24).collect()
}
