//! The scalar formula parser: operators by precedence, primaries and function arguments
//! (split from `evaluator.rs`). Functions live in `evaluator_functions.rs` and its siblings.

use crate::evaluator::decimal::same_number;
use std::collections::HashSet;

use super::functions::empty_counts;
use super::number_text::may_be_number;
use super::own_row::is_not_calculated;
use super::refs::Take;
use super::stats::is_statistic;
use super::text_fns::wants_text;
use super::{numeric_text, parse_cell_ref, split_sheet_prefix, unread, SheetGrid, Token, Val};

pub(super) struct Parser<'a> {
    pub(super) tokens: &'a [Token],
    pub(super) pos: usize,
    /// What was left where two numbers of the formula cancelled, see [`Self::plus`]; and what the last
    /// `+` or `-` left.
    pub(super) leftovers: HashSet<u64>,
    pub(super) last_leftover: Option<f64>,

    /// The row and the column of the formula, from 1, where it stands in a cell.
    pub(super) at: Option<(usize, usize)>,
    pub(super) grid: &'a mut SheetGrid,
    pub(super) visited: &'a mut HashSet<(usize, usize)>,
    /// Set when a value is an Excel error the evaluator can tell (a division by zero, a text
    /// where a number is needed), for `IFERROR`.
    pub(super) error_value: bool,
    /// Which error (`#DIV/0!`, `#VALUE!`, `#N/A`) while `error_value` is set.
    pub(super) error_kind: Option<&'static str>,
    /// The error in `error_kind` is surely the one a spreadsheet shows here.
    pub(super) sure: bool,
    /// That error is the `#N/A` of a lookup that surely finds nothing, or the error of the value it looks
    /// for ([`super::miss`]), for the call of the lookup: no other error of it is sure.
    pub(super) missed: bool,
    /// The error in `error_kind` stands for a value a spreadsheet may well have, by a reason that can
    /// be named: `IFERROR` and the `IS` functions have no value over it.
    pub(super) gap: bool,
    /// The kinds of the errors that arrays of this formula have where `gap` was set: a function that
    /// answers for such an error has no value.
    pub(super) gap_elements: Vec<&'static str>,
    /// Something in the formula leaves room for another error than the spreadsheet's, or none:
    /// no error of it is sure.
    pub(super) doubt: bool,
    /// The first reason the formula has no value.
    pub(super) issue: Option<String>,
    /// Scratch sheets holding array arguments (see `evaluator_nested.rs`), dropped at the end.
    pub(super) scratch: Vec<String>,
}

impl<'a> Parser<'a> {
    /// Reads `tokens` from the first on, for a formula in the cell `at`.
    pub(super) fn new(
        tokens: &'a [Token],
        at: Option<(usize, usize)>,
        grid: &'a mut SheetGrid,
        visited: &'a mut HashSet<(usize, usize)>,
    ) -> Self {
        Parser {
            tokens,
            pos: 0,
            leftovers: HashSet::new(),
            last_leftover: None,
            at,
            grid,
            visited,
            error_value: false,
            error_kind: None,
            sure: false,
            missed: false,
            gap: false,
            gap_elements: Vec::new(),
            doubt: !super::is_plain(tokens),
            issue: None,
            scratch: Vec::new(),
        }
    }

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
        self.sure = false;
        self.gap = false;
        self.note(why);
        None
    }

    /// [`Self::excel_error_as`] where a spreadsheet may well have a value, and this evaluator has none.
    pub(super) fn gap_error<T>(&mut self, kind: &'static str, why: &str) -> Option<T> {
        self.excel_error_as::<T>(kind, why);
        self.gap = true;
        None
    }

    /// The error of an array's element. The array does not tell why it is there: `#VALUE!` and `#NUM!` may
    /// stand for something this crate does not read, any other is an error for a spreadsheet as well.
    pub(super) fn element_error<T>(&mut self, kind: &'static str, why: &str) -> Option<T> {
        self.excel_error_as::<T>(kind, why);
        self.gap = may_be_gap(kind);
        None
    }

    /// `#VALUE!` for a text where a number or a date is needed. A spreadsheet reads more texts as one
    /// than [`numeric_text`] does: `€5`, `1/2/2025`, `10:30`.
    pub(super) fn text_error<T>(&mut self, text: &str, why: &str) -> Option<T> {
        if may_be_number(text) {
            self.gap_error("#VALUE!", why)
        } else {
            self.excel_error(why)
        }
    }

    /// [`Self::excel_error_as`] where a spreadsheet gives the same error for certain.
    pub(super) fn sure_error<T>(&mut self, kind: &'static str, why: &str) -> Option<T> {
        self.excel_error_as::<T>(kind, why);
        self.sure = true;
        None
    }

    /// `a` divided by `b`; anything over 0 is an error. A divisor that only counts as 0 here may be
    /// another number for a spreadsheet.
    pub(super) fn no_division<T>(&mut self, a: f64, b: f64) -> Option<T> {
        // A leftover is 0 for a spreadsheet in some places and not in others.
        if b == 0.0 && a.is_finite() {
            self.sure_error("#DIV/0!", "division by zero")
        } else {
            self.gap_error("#DIV/0!", "division by zero")
        }
    }

    /// `a + b`. What is left where the two cancel but for the error of binary fractions is remembered.
    pub(super) fn plus(&mut self, a: f64, b: f64) -> f64 {
        let sum = a + b;
        self.last_leftover = None;
        if sum != 0.0 && same_number(a, -b) {
            self.leftovers.insert(sum.to_bits());
            self.last_leftover = Some(sum);
        }
        sum
    }

    /// `n`, or 0 for such a leftover: what it counts as in a comparison, a condition and a division.
    pub(super) fn settled(&self, n: f64) -> f64 {
        match self.leftovers.contains(&n.to_bits()) {
            true => 0.0,
            false => n,
        }
    }

    /// The result of the formula. Spreadsheets make 0 of a leftover where `+` or `-` is the last step
    /// of all (`=0.3-0.1-0.2`), and keep it in parentheses and in the arguments of a function.
    pub(super) fn result(&self, v: Val) -> Val {
        let (mut depth, mut sums, mut after_operand) = (0, false, false);
        for t in self.tokens {
            match t {
                Token::LParen => depth += 1,
                Token::RParen => depth -= 1,
                Token::Plus | Token::Minus => sums |= depth == 0 && after_operand,
                _ => {}
            }
            after_operand = matches!(
                t,
                Token::Number(_) | Token::Ident(_) | Token::RParen | Token::Percent | Token::Hash
            );
        }
        match v {
            Val::Num(n) if sums && self.last_leftover == Some(n) => Val::Num(0.0),
            v => v,
        }
    }

    /// [`compare`], with a leftover for 0.
    pub(super) fn compare(&self, a: &Val, b: &Val) -> std::cmp::Ordering {
        let settled = |v: &Val| match v {
            Val::Num(n) => Val::Num(self.settled(*n)),
            v => v.clone(),
        };
        match self.leftovers.is_empty() {
            true => compare(a, b),
            false => compare(&settled(a), &settled(b)),
        }
    }

    /// `a / b`.
    pub(super) fn quotient(&mut self, a: f64, b: f64) -> Option<f64> {
        if self.settled(b) == 0.0 {
            return self.no_division(a, b);
        }
        let n = a / b;
        if n.is_infinite() && a.is_finite() {
            return self.excel_error_as("#NUM!", "a number too large");
        }
        Some(n)
    }

    /// `a` to the power of `b`. A spreadsheet knows roots of negative numbers that are no number here.
    pub(super) fn power(&mut self, a: f64, b: f64) -> Option<f64> {
        let n = a.powf(b);
        if n.is_finite() {
            Some(n)
        } else if a == 0.0 {
            self.excel_error("division by zero")
        } else if n.is_nan() {
            self.gap_error("#NUM!", "a root of a negative number")
        } else {
            self.excel_error_as("#NUM!", "a number too large")
        }
    }

    /// The right operand of an arithmetic operator. Its error is not sure after a text on the left,
    /// which may be an error first.
    fn right_of(&mut self, left: &Val, right: Option<Val>) -> Option<Val> {
        if right.is_none() && matches!(left, Val::Text(_)) {
            self.sure = false;
        }
        right
    }

    /// A referenced cell whose value is an Excel error: the formula gets the same error.
    pub(super) fn takes_error(&mut self, kind: Option<&'static str>, sure: bool) {
        if let Some(k) = kind {
            self.error_value = true;
            self.error_kind = Some(k);
            self.sure = sure;
            self.gap = false;
        }
    }

    pub(super) fn num(&mut self, v: Val) -> Option<f64> {
        match v {
            Val::Num(n) => Some(n),
            Val::Bool(b) => Some(f64::from(u8::from(b))),
            Val::Empty => Some(0.0),
            Val::Text(t) => match numeric_text(&t).or_else(|| self.grid.day_of(&t)) {
                Some(n) => Some(n),
                None => {
                    let why = format!("text \"{}\" where a number is needed", short(&t));
                    self.text_error(&t, &why)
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
            // Two numbers that only count as equal here may differ for a spreadsheet.
            let number = |v: &Val| match v {
                Val::Num(n) => Some(*n),
                Val::Empty => Some(0.0),
                _ => None,
            };
            if let (Some(a), Some(b)) = (number(&left), number(&right)) {
                self.doubt |= a != b && (a - b).abs() < 1e-9;
            }
            let ord = self.compare(&left, &right);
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
            let right = self.parse_multiplicative();
            let right = self.right_of(&left, right)?;
            let (a, b) = (self.num(left)?, self.num(right)?);
            left = Val::Num(self.plus(a, if plus { b } else { -b }));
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
            let right = self.parse_exponent();
            let right = self.right_of(&left, right)?;
            let (a, b) = (self.num(left)?, self.num(right)?);
            left = Val::Num(if times { a * b } else { self.quotient(a, b)? });
        }
        Some(left)
    }

    pub(super) fn parse_exponent(&mut self) -> Option<Val> {
        let mut left = self.parse_percent()?;
        while let Some(Token::Caret) = self.peek() {
            self.pos += 1;
            let right = self.parse_percent();
            let right = self.right_of(&left, right)?;
            let (a, b) = (self.num(left)?, self.num(right)?);
            left = Val::Num(self.power(a, b)?);
        }
        Some(left)
    }

    /// `%` after an operand binds tighter than `^` and looser than a sign: `-A1%`, `2^A1%`.
    pub(super) fn parse_percent(&mut self) -> Option<Val> {
        let mut left = self.parse_unary()?;
        while let Some(Token::Percent) = self.peek() {
            self.pos += 1;
            left = Val::Num(self.num(left)? / 100.0);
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
            Token::Error(kind) => self.sure_error(kind, &format!("{kind} in the formula")),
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
                    let v = self.call(&name);
                    let missed = std::mem::take(&mut self.missed);
                    if v.is_some() || !(missed || PASSES_ERRORS.contains(&name.as_str())) {
                        self.sure = false;
                    }
                    v
                } else if let Some(Token::Colon) = self.peek() {
                    self.note("a range where one value is needed");
                    None
                } else if name == "TRUE" || name == "FALSE" {
                    Some(Val::Bool(name == "TRUE"))
                } else {
                    // Cell reference e.g. A1, $B$2, Ledger!D2, 'P&L'!B3
                    self.cell_value(&name)
                }
            }
            Token::Unread(sign) => {
                self.note(unread(sign));
                None
            }
            other => {
                self.note(format!("unexpected {other:?}"));
                None
            }
        }
    }

    /// A function after its name and `(`.
    fn call(&mut self, name: &str) -> Option<Val> {
        if let Some(v) = self.special_function(name) {
            return v;
        }
        if let Some(v) = self.array_call_value(name) {
            return v;
        }
        // The reason is the function, not the array in it.
        if is_not_calculated(name) {
            self.note(format!("unsupported function {name}"));
        }
        let args = self.parse_function_args(name)?;
        self.evaluate_function(name, args)
    }

    pub(super) fn parse_function_args(&mut self, name: &str) -> Option<Vec<FnArg>> {
        let mut args = Vec::new();
        if self.read_function_args(name, &mut args).is_none() {
            // A text before the argument without a value may be an error first.
            let text = |(i, a): (usize, &FnArg)| {
                matches!(a, FnArg::Scalar(Val::Text(_))) && !wants_text(name, i)
            };
            self.doubt |= args.iter().enumerate().any(text);
            let word = |a: &FnArg| matches!(a, FnArg::Scalar(Val::Text(t)) if numeric_text(t).is_none() && !may_be_number(t));
            if self.error_value && ADDS_NUMBERS.contains(&name) && args.iter().any(word) {
                // `SUM("x",A5)` over an `#N/A`.
                return self.excel_error("a text where a number is needed");
            }
            return None;
        }
        Some(args)
    }

    /// How a lookup is part of the argument that begins at `from` and came out empty: `None` when it is
    /// not, `Some(true)` when it is all of it. The empty cell it finds is a value then, which counts as
    /// FALSE for `AND`; an empty cell that is referred to, also by `INDEX`, is left out.
    pub(super) fn found_empty(&self, from: usize) -> Option<bool> {
        let finds = |t: &Token| matches!(t, Token::Ident(f) if FINDS_VALUES.iter().any(|v| f.eq_ignore_ascii_case(v)));
        let at = self.tokens[from..self.pos].iter().position(finds)?;
        Some(at == 0)
    }

    /// Reads the arguments through `)` into `all_args`; `None` when one has no value.
    fn read_function_args(&mut self, name: &str, all_args: &mut Vec<FnArg>) -> Option<()> {
        // `AND`/`OR` read the logicals of a range; the other aggregates skip them.
        let logicals = matches!(name, "AND" | "OR" | "XOR");
        let take = Take {
            logicals,
            skip_errors: name == "COUNT",
        };

        if let Some(Token::RParen) = self.peek() {
            self.pos += 1;
            return Some(());
        }

        loop {
            if matches!(self.peek(), Some(Token::Comma | Token::RParen))
                && empty_counts(name, all_args.len())
            {
                all_args.push(FnArg::Scalar(Val::Empty));
                match self.next_token() {
                    Some(Token::Comma) => continue,
                    _ => break,
                }
            }
            // An array inside the argument: SUM(SEQUENCE(3)), SUM(A1:A3*2)
            if let Some(numbers) = self.aggregate_array_arg(name) {
                self.doubt = true;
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
                    all_args.push(FnArg::Range(self.range_values_of(&id, &id, take)?));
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
                        all_args.push(
                            if one_cell(id1, id2) && !REFERENCE_AGGREGATES.contains(&name) {
                                FnArg::Scalar(self.cell_value(id1)?)
                            } else {
                                // An invalid or oversized range makes the formula uncomputable.
                                FnArg::Range(self.range_values_of(id1, id2, take)?)
                            },
                        );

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
            let from = self.pos;
            let mut val = match name {
                // An error is no number.
                "COUNT" => match self.value_or_error()? {
                    Some(v) => v,
                    None => match self.next_token() {
                        Some(Token::Comma) => continue,
                        Some(Token::RParen) => break,
                        _ => return None,
                    },
                },
                _ => self.parse_expression()?,
            };
            if val == Val::Empty && REFERENCE_AGGREGATES.contains(&name) && name != "SUM" {
                match self.found_empty(from) {
                    None => {}
                    Some(true) if logicals => val = Val::Num(0.0),
                    Some(_) => {
                        self.note(format!("{name} of an empty cell that a lookup finds"));
                        return None;
                    }
                }
            }
            if is_statistic(name) && !matches!(val, Val::Num(_)) {
                // `MEDIAN(IF(A1>0,B1))`: a cell that a function gives is left out when it is no number,
                // a value counts. Which of the two it is, is not known here.
                if self.tokens[from..self.pos].contains(&Token::LParen) {
                    return self.unknown(&format!("{name}: a value that is no number"));
                }
            }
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

        Some(())
    }
}

/// Whether the range from `start` to `end` is one cell: `A1:A1`, `Ledger!$B$2:B2`.
fn one_cell(start: &str, end: &str) -> bool {
    let cell = parse_cell_ref(split_sheet_prefix(start).1);
    let (sheet, end) = split_sheet_prefix(end);
    sheet.is_none() && cell.is_some() && cell == parse_cell_ref(end)
}

/// Whether an error whose cause is not known may come from a gap of this crate.
pub(super) fn may_be_gap(kind: &str) -> bool {
    matches!(kind, "#VALUE!" | "#NUM!")
}

/// Functions with an error in an argument that surely have that error. An error is not sure any more
/// behind every other function: many count it, skip it or answer for it, and one that is not known
/// here may do so.
const PASSES_ERRORS: &[&str] = &[
    "SUM",
    "AVERAGE",
    "MIN",
    "MAX",
    "PRODUCT",
    "ABS",
    "INT",
    "SQRT",
    "POWER",
    "MOD",
    "ROUND",
    "ROUNDUP",
    "ROUNDDOWN",
    "IF",
    "IFS",
    "SWITCH",
    "CHOOSE",
    "NA",
    "SUBSTITUTE",
    "TEXT",
    "REPLACE",
    "SEARCH",
    "FIND",
    "PROPER",
    "CONCATENATE",
    "REPT",
    "CLEAN",
    "CHAR",
    "CODE",
    "UNICHAR",
    "UNICODE",
    "MEDIAN",
    "STDEV",
    "STDEV.S",
    "STDEV.P",
    "VAR",
    "VAR.S",
    "VAR.P",
    "SUMSQ",
    "LARGE",
    "SMALL",
    "PERCENTILE",
    "PERCENTILE.INC",
    "PERCENTILE.EXC",
    "QUARTILE",
    "QUARTILE.INC",
    "QUARTILE.EXC",
    "TRIMMEAN",
    "PERCENTRANK",
    "PERCENTRANK.INC",
    "PERCENTRANK.EXC",
    "RANK",
    "RANK.EQ",
    "RANK.AVG",
    "CEILING",
    "CEILING.MATH",
    "FLOOR",
    "FLOOR.MATH",
    "MROUND",
    "TRUNC",
    "SIGN",
    "EXP",
    "LN",
    "LOG",
    "LOG10",
    "ISEVEN",
    "ISODD",
    "QUOTIENT",
    "EVEN",
    "ODD",
    "PMT",
    "PV",
    "FV",
    "NPER",
    "SLN",
    "IPMT",
    "PPMT",
    "TIME",
    "HOUR",
    "MINUTE",
    "SECOND",
    "DAYS360",
    "NPV",
    "IRR",
    "ISOWEEKNUM",
    "YEARFRAC",
    "WORKDAY",
    "WORKDAY.INTL",
    "NETWORKDAYS",
    "NETWORKDAYS.INTL",
    "GEOMEAN",
    "HARMEAN",
    "AVEDEV",
    "DEVSQ",
    "MODE",
    "MODE.SNGL",
    "SKEW",
    "SKEW.P",
    "KURT",
    "STDEVP",
    "VARP",
    "AVERAGEA",
    "MINA",
    "MAXA",
    "STDEVA",
    "STDEVPA",
    "VARA",
    "VARPA",
    "SIN",
    "COS",
    "TAN",
    "ASIN",
    "ACOS",
    "ATAN",
    "ATAN2",
    "SINH",
    "COSH",
    "TANH",
    "DEGREES",
    "RADIANS",
    "FACT",
    "COMBIN",
    "PERMUT",
    "BASE",
    "DECIMAL",
    "ROMAN",
    "ARABIC",
    "SYD",
    "DB",
    "DDB",
    "RATE",
    "RRI",
    "PDURATION",
    "FIXED",
    "NUMBERVALUE",
    "ADDRESS",
    "DATEVALUE",
    "TIMEVALUE",
    "GCD",
    "LCM",
    "DEC2BIN",
    "DEC2OCT",
    "DEC2HEX",
    "BIN2DEC",
    "OCT2DEC",
    "HEX2DEC",
    "EFFECT",
    "NOMINAL",
    "CUMIPMT",
    "CUMPRINC",
    "T",
];

/// Aggregates for which a word typed as an argument is a `#VALUE!`.
const ADDS_NUMBERS: &[&str] = &[
    "SUM", "AVERAGE", "MIN", "MAX", "PRODUCT", "MEDIAN", "STDEV", "STDEV.S", "STDEV.P", "VAR",
    "VAR.S", "VAR.P", "SUMSQ",
];

/// Aggregates whose cell-reference arguments count only numbers (and, for `AND`/`OR`,
/// logicals), as ranges do.
const REFERENCE_AGGREGATES: &[&str] = &[
    "SUM", "AVERAGE", "AVG", "COUNT", "MIN", "MAX", "PRODUCT", "AND", "OR", "XOR", "MEDIAN",
    "STDEV", "STDEV.S", "STDEV.P", "VAR", "VAR.S", "VAR.P", "SUMSQ",
];

/// Functions that give the value of the cell they find; others, such as `INDEX`, give the cell.
const FINDS_VALUES: &[&str] = &["VLOOKUP", "HLOOKUP", "LOOKUP"];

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
            if same_number(*x, *y) {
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
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{:.0}", n + 0.0);
    }
    if n.abs() < 1e-9 {
        return super::format_formula_result(n);
    }
    let digits = (15 - n.abs().log10().floor() as i32 - 1).max(0) as usize;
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
