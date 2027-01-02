//! Functions that need cell positions or text, not just a flat list of numbers:
//! `SUMIF(S)`, `COUNTIF(S)`, `AVERAGEIF(S)`, `SUMPRODUCT` (in `arrays`) and `IFERROR`. A summary built
//! from a detail sheet (`=SUMIFS('Chi tiết'!C:C,'Chi tiết'!B:B,A2)`, then `=SUM(B2:B5)`)
//! otherwise has no cached value, and neither has every total over it.
//!
//! A cell that waits for a value (a formula not computed yet) makes the result unknown, as
//! in the rest of the evaluator: no partial sums are cached.

#[path = "evaluator_arrays.rs"]
mod arrays;

#[path = "evaluator_lookup.rs"]
mod lookup;

#[path = "evaluator_xlookup.rs"]
mod xlookup;

#[path = "evaluator_spill.rs"]
pub(crate) mod spill;

#[path = "evaluator_nested.rs"]
mod nested;

#[path = "evaluator_spill_fns.rs"]
mod spill_fns;

#[path = "evaluator_series.rs"]
mod series;

#[path = "evaluator_spill_shape.rs"]
mod spill_shape;

#[path = "evaluator_spill_wrap.rs"]
mod spill_wrap;

#[path = "evaluator_spill_lift.rs"]
mod spill_lift;

#[path = "evaluator_choice.rs"]
mod choice;

#[path = "evaluator_order.rs"]
mod order;

#[path = "evaluator_place.rs"]
mod place;

#[path = "evaluator_cash.rs"]
mod cash;

#[path = "evaluator_workdays.rs"]
mod workdays;

#[path = "evaluator_subtotal.rs"]
mod subtotal;

#[path = "evaluator_own_row.rs"]
pub(crate) mod own_row;

use super::dates::iso_text;
use super::index::{At, Sums, Wanted, MIN_ROWS};
use super::number_text::may_be_number;
use super::{
    parse_cell_ref, parse_col_ref, split_sheet_prefix, text_of, CellEntry, Parser, SheetGrid,
    Token, Val, MAX_EVAL_DEPTH, MAX_RANGE_CELLS,
};
use crate::evaluator::decimal::same_number;

/// From this many cells on a conditional sum is kept for the next formula that asks for it. In the tests
/// nearly every one is, so that small sheets try that, too.
const MANY_CELLS: usize = if cfg!(test) { 1 } else { 33 };

/// Characters of a text a cell can hold.
const MAX_TEXT: usize = 32_767;

/// A rectangular block on this sheet (`None`) or another (`Some(key)`), 1-based.
#[derive(Debug, Clone)]
struct Rect {
    target: Option<String>,
    r1: usize,
    c1: usize,
    rows: usize,
    cols: usize,
}

enum Arg {
    Range(Rect),
    Scalar(Val),
    /// An argument left empty (`VLOOKUP(a,b,2,)`, `XLOOKUP(a,b,c,,1)`).
    Omitted,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// How a criterion reads as a number.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Reading {
    /// Digits, a percentage, or no number at all.
    Plain,
    /// A date that begins with its year (`2025-01-31`): it compares with cells that have a number, and
    /// with texts that are such a date.
    Date,
    /// `1/2/2025`, `$5`: which number it is, if any, depends on the region.
    Regional,
}

#[derive(Debug)]
struct Criterion {
    op: Op,
    num: Option<f64>,
    reading: Reading,
    text: String,
    /// Without an operator: `""` finds empty texts, `"="` finds none.
    bare: bool,
    /// The criterion is TRUE or FALSE (typed, or after the operator: `">FALSE"`): it compares
    /// with logicals only, as in Excel.
    logical: Option<bool>,
    /// See [`SheetGrid::epoch`].
    epoch: i64,
}

impl Criterion {
    fn of(v: &Val, grid: &SheetGrid) -> Self {
        let number = |n: f64| Self {
            op: Op::Eq,
            num: Some(n),
            reading: Reading::Plain,
            text: String::new(),
            bare: true,
            logical: None,
            epoch: grid.epoch(),
        };
        let raw = match v {
            Val::Num(n) => return number(*n),
            // An empty cell counts as 0, not as the empty text.
            Val::Empty => return number(0.0),
            Val::Text(t) => t.as_str(),
            Val::Bool(b) => super::parser::logical_text(*b),
        };
        let (op, rest) = [
            ("<>", Op::Ne),
            (">=", Op::Ge),
            ("<=", Op::Le),
            (">", Op::Gt),
            ("<", Op::Lt),
            ("=", Op::Eq),
        ]
        .iter()
        .find_map(|(p, op)| raw.strip_prefix(p).map(|r| (*op, r)))
        .unwrap_or((Op::Eq, raw));
        let digits = grouped(rest.trim()).and_then(|n| number_of(&n));
        let (num, reading) = match digits.or_else(|| percent_of(rest)) {
            Some(n) => (Some(n), Reading::Plain),
            None => match grid.day_of(rest) {
                Some(day) => (Some(day), Reading::Date),
                None if may_be_number(rest) => (None, Reading::Regional),
                None => (None, Reading::Plain),
            },
        };
        let logical = match rest.trim().to_ascii_uppercase().as_str() {
            "TRUE" => Some(true),
            "FALSE" => Some(false),
            _ => None,
        };
        Self {
            op,
            num,
            reading,
            text: rest.to_lowercase(),
            bare: rest.len() == raw.len(),
            logical,
            epoch: grid.epoch(),
        }
    }

    /// What an index is asked for the cells that may meet the criterion; `None` when it does not tell.
    fn wanted(&self) -> Option<Wanted<'_>> {
        if self.op != Op::Eq || self.reading != Reading::Plain {
            return None;
        }
        match (self.logical, self.num) {
            (Some(b), _) => Some(Wanted::Bool(b)),
            (None, Some(n)) => Some(Wanted::Number(n)),
            // Empty cells, an error, wildcards.
            (None, None) if self.text.is_empty() || self.text.starts_with('#') => None,
            (None, None) if self.text.contains(['*', '?', '~']) => None,
            (None, None) => Some(Wanted::Text(&self.text)),
        }
    }

    /// Whether it is known of every value if it meets the criterion: [`Self::meets`] is never `None`.
    fn is_certain(&self) -> bool {
        self.reading != Reading::Regional && !(self.text.is_empty() && self.num.is_none())
    }

    /// Whether an error value meets the criterion: it is the one that is named, or "is not" another.
    fn matches_error(&self, error: &str) -> bool {
        match self.op {
            Op::Eq => self.text.eq_ignore_ascii_case(error),
            Op::Ne => !self.text.eq_ignore_ascii_case(error),
            _ => false,
        }
    }

    /// Whether a cell meets the criterion; `None` when that depends on the region, or when it is not
    /// known: a text beside an order without a value (`">="`).
    fn meets(&self, v: &Val) -> Option<bool> {
        match (v, self.reading) {
            (Val::Num(_), Reading::Regional) => None,
            (Val::Text(t), _) if self.text.is_empty() && self.num.is_none() && !t.is_empty() => {
                match self.op {
                    Op::Eq | Op::Ne => Some(self.matches(v)),
                    _ => None,
                }
            }
            _ => Some(self.matches(v)),
        }
    }

    fn matches(&self, v: &Val) -> bool {
        let ord = |a: f64, b: f64| match self.op {
            Op::Eq => same_number(a, b),
            Op::Ne => !same_number(a, b),
            Op::Lt => a < b,
            Op::Le => a <= b,
            Op::Gt => a > b,
            Op::Ge => a >= b,
        };
        // A logical criterion (`TRUE`, `">FALSE"`) holds for logicals only, which compare
        // FALSE < TRUE; every other value differs from it and is neither above nor below.
        if let Some(want) = self.logical {
            let Val::Bool(b) = v else {
                return self.op == Op::Ne;
            };
            return match self.op {
                Op::Eq => *b == want,
                Op::Ne => *b != want,
                Op::Lt => !*b & want,
                Op::Le => *b <= want,
                Op::Gt => *b & !want,
                Op::Ge => *b >= want,
            };
        }
        match (v, self.num) {
            // A logical never meets a number or text criterion (it is only unequal).
            (Val::Bool(_), _) => self.op == Op::Ne,
            (Val::Num(n), Some(want)) => ord(*n, want),
            (Val::Num(_), None) => self.op == Op::Ne,
            (Val::Text(t), Some(want)) if self.reading == Reading::Date => iso_text(t)
                .map_or(self.op == Op::Ne, |day| {
                    ord((day - self.epoch) as f64, want)
                }),
            // Equality with a number criterion also holds for numeric text (`"111"` = 111),
            // as in Excel; the order operators compare numbers only and skip such text.
            (Val::Text(t), Some(want)) => match self.op {
                Op::Eq | Op::Ne => {
                    let same = super::numeric_text(t)
                        .filter(|n| n.is_finite() && t.bytes().any(|b| b.is_ascii_digit()))
                        .is_some_and(|n| same_number(n, want));
                    same == (self.op == Op::Eq)
                }
                _ => false,
            },
            (Val::Text(t), None) => {
                let t = t.to_lowercase();
                if self.text.is_empty() && !self.bare {
                    // `"="` finds empty cells and `"<>"` all others: an empty text is one of these.
                    return self.op == Op::Ne;
                }
                match self.op {
                    Op::Eq => wildcard(&self.text, &t),
                    Op::Ne => !wildcard(&self.text, &t),
                    // A text compares with a text criterion in collation order.
                    Op::Lt => t < self.text,
                    Op::Le => t <= self.text,
                    Op::Gt => t > self.text,
                    Op::Ge => t >= self.text,
                }
            }
            (Val::Empty, _) => match self.op {
                // An empty cell is never equal to the number 0 (`COUNTIF(A:A,0)`).
                Op::Eq => self.num.is_none() && self.text.is_empty(),
                Op::Ne => self.num.is_some() || !self.text.is_empty(),
                _ => false,
            },
        }
    }
}

/// A criterion's number: digits are required, so `"nan"` or `"inf"` stay text.
fn number_of(s: &str) -> Option<f64> {
    s.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && s.bytes().any(|b| b.is_ascii_digit()))
}

/// `s` without the commas that part its thousands (`1,234,567.8`). `None` when a comma stands elsewhere
/// (`1,5`): then it is a decimal one in some regions.
fn grouped(s: &str) -> Option<String> {
    let (whole, _) = s.split_once('.').unwrap_or((s, ""));
    let mut groups = whole.split(',').map(str::len);
    let first = groups.next().unwrap_or(0) - usize::from(whole.starts_with(['-', '+']));
    let commas = s.matches(',').count();
    let parted =
        (1..=3).contains(&first) && whole.matches(',').count() == commas && groups.all(|n| n == 3);
    (commas == 0 || parted).then(|| s.replace(',', ""))
}

/// `50%`, `-12.5 %`. A comma in it is a decimal one or parts thousands, by region: not read.
fn percent_of(s: &str) -> Option<f64> {
    let digits = s.trim().strip_suffix('%')?.trim_end();
    let plain = |b: u8| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+');
    // The hundredth of the number as written: 12.3 divided by 100 is not always 0.123.
    match digits.bytes().all(plain) {
        true => number_of(&format!("{digits}e-2")),
        false => None,
    }
}

/// Excel wildcards: `*` any run, `?` one character, `~` escapes.
fn wildcard(pattern: &str, text: &str) -> bool {
    fn go(p: &[char], t: &[char]) -> bool {
        match p.first() {
            None => t.is_empty(),
            Some('*') => (0..=t.len()).any(|i| go(&p[1..], &t[i..])),
            Some('?') => !t.is_empty() && go(&p[1..], &t[1..]),
            Some('~') if p.len() > 1 => t.first() == Some(&p[1]) && go(&p[2..], &t[1..]),
            Some(c) => t.first() == Some(c) && go(&p[1..], &t[1..]),
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    go(&p, &t)
}

use series::is_series;

impl Parser<'_> {
    /// The value of a function this module handles, after its name and `(`; `None` when
    /// `name` is not one of them (the caller evaluates it as before).
    pub(super) fn special_function(&mut self, name: &str) -> Option<Option<Val>> {
        let result = match name {
            "IF" => Some(self.lazy_if()),
            "IFERROR" => self.iferror(false),
            "IFNA" => self.iferror(true),
            n if spill_lift::IS_FNS.contains(&n) => Some(self.is_function(n)),
            "SUMPRODUCT" => Some(self.sumproduct().map(Val::Num)),
            "INDEX" | "MATCH" | "VLOOKUP" | "HLOOKUP" => {
                let Some(args) = self.args_of(name) else {
                    self.note(format!("{name}: arguments not understood"));
                    return Some(None);
                };
                Some(self.lookup(name, &args))
            }
            "XLOOKUP" | "XMATCH" => {
                // The call is the whole formula when it starts at the first token and its
                // `)` is the last: only then may a result of several cells keep its first.
                let start = self.pos.saturating_sub(2);
                let Some(args) = self.criteria_args() else {
                    self.note(format!("{name}: arguments not understood"));
                    return Some(None);
                };
                let whole = start == 0 && self.pos == self.tokens.len();
                Some(self.xlookup(name, &args, whole))
            }
            "SUMIF" | "SUMIFS" | "COUNTIF" | "COUNTIFS" | "AVERAGEIF" | "AVERAGEIFS" | "MAXIFS"
            | "MINIFS" | "COUNTA" | "COUNTBLANK" => {
                let args = self.args_of(name);
                let Some(args) = args else {
                    self.note(format!("{name}: arguments not understood"));
                    return Some(None);
                };
                Some(
                    match name {
                        "COUNTA" | "COUNTBLANK" => self.count_filled(name, &args),
                        _ => self.conditional(name, &args),
                    }
                    .map(Val::Num),
                )
            }
            "IFS" | "SWITCH" | "CHOOSE" => Some(self.choice(name)),
            "TEXTJOIN" => {
                let Some(args) = self.criteria_args() else {
                    self.note("TEXTJOIN: arguments not understood");
                    return Some(None);
                };
                Some(self.text_join(&args))
            }
            "LARGE" | "SMALL" | "PERCENTILE" | "PERCENTILE.INC" | "PERCENTILE.EXC" | "QUARTILE"
            | "QUARTILE.INC" | "QUARTILE.EXC" | "RANK" | "RANK.EQ" | "RANK.AVG" | "TRIMMEAN"
            | "PERCENTRANK" | "PERCENTRANK.INC" | "PERCENTRANK.EXC" => {
                let Some(args) = self.criteria_args() else {
                    self.note(format!("{name}: arguments not understood"));
                    return Some(None);
                };
                Some(self.order(name, &args))
            }
            "NPV" | "IRR" | "WORKDAY" | "WORKDAY.INTL" | "NETWORKDAYS" | "NETWORKDAYS.INTL" => {
                let Some(args) = self.criteria_args() else {
                    self.note(format!("{name}: arguments not understood"));
                    return Some(None);
                };
                Some(match name {
                    "NPV" => self.npv(&args),
                    "IRR" => self.irr(&args),
                    _ => self.workdays(name, &args),
                })
            }
            n if is_series(n)
                || matches!(
                    n,
                    "FORECAST" | "FORECAST.LINEAR" | "TREND" | "XNPV" | "XIRR" | "MIRR"
                ) =>
            {
                let Some(args) = self.criteria_args() else {
                    self.note(format!("{name}: arguments not understood"));
                    return Some(None);
                };
                Some(self.series(name, &args))
            }
            "LOOKUP" => {
                let Some(args) = self.criteria_args() else {
                    self.note("LOOKUP: arguments not understood");
                    return Some(None);
                };
                Some(self.lookup_in_line(&args))
            }
            // Where it is certain, the reference stands in its place (`super::moving`).
            "OFFSET" | "INDIRECT" => {
                Some(self.unknown(&format!("{name}: which cells it reads is not certain")))
            }
            "ROW" | "COLUMN" => Some(self.place(name)),
            "ROWS" | "COLUMNS" => Some(self.rows_cols(name)),
            "CONCAT" => {
                let Some(args) = self.criteria_args() else {
                    self.note("CONCAT: arguments not understood");
                    return Some(None);
                };
                Some(self.concat(&args))
            }
            "SUBTOTAL" => match self.criteria_args() {
                Some(args) => Some(self.subtotal(&args)),
                None => {
                    self.note("SUBTOTAL: arguments not understood");
                    return Some(None);
                }
            },
            "AGGREGATE" => {
                let Some(args) = self.criteria_args() else {
                    self.note("AGGREGATE: arguments not understood");
                    return Some(None);
                };
                Some(self.aggregate(&args))
            }
            _ => return None,
        };
        // A malformed argument list leaves the formula without a value.
        Some(result.flatten())
    }

    /// `CONCAT`: its arguments as one text, a range row by row. An empty cell adds nothing.
    fn concat(&mut self, args: &[Arg]) -> Option<Val> {
        let mut out = String::new();
        for a in args {
            match a {
                Arg::Scalar(v) => out.push_str(&text_of(v)),
                Arg::Omitted => {}
                Arg::Range(rect) => {
                    for r in 0..self.live_rows(rect) {
                        for c in 0..rect.cols {
                            let v = self.cell_at(rect, r, c).ok()?;
                            out.push_str(&text_of(&v));
                        }
                    }
                }
            }
            if out.chars().count() > MAX_TEXT {
                self.note("CONCAT: a text longer than a cell holds");
                return None;
            }
        }
        Some(Val::Text(out))
    }

    /// `IFERROR(value, fallback)`: the fallback when the value is an error the evaluator
    /// can tell (a division by zero); unknown when the value is merely not computable here, also
    /// behind an error that stands for a gap of this evaluator ([`Parser::gap`]).
    /// `IFNA` (`only_na`) catches `#N/A` only; any other error travels on.
    fn iferror(&mut self, only_na: bool) -> Option<Option<Val>> {
        let start = self.pos;
        self.error_value = false;
        self.error_kind = None;
        let issue = self.issue.take();
        let first = self.parse_expression();
        let errored = self.error_value;
        let kind = self.error_kind;
        let gap = errored && self.gap;
        let caught = errored && !gap && (!only_na || kind == Some("#N/A"));
        self.error_value = false;
        self.error_kind = None;
        if caught {
            // The error is caught: it is not why the formula has no value.
            self.issue = issue;
        } else if self.issue.is_none() {
            self.issue = issue;
        }
        if first.is_none() {
            self.pos = start;
            self.skip_arg();
        }
        if self.next_token() != Some(&Token::Comma) {
            return Some(None);
        }
        let fallback = self.parse_expression();
        if self.next_token() != Some(&Token::RParen) {
            return Some(None);
        }
        Some(match first {
            Some(v) => Some(v),
            None if caught => fallback,
            None => {
                if errored {
                    self.error_value = true;
                    self.error_kind = kind;
                    self.gap = gap;
                }
                None
            }
        })
    }

    /// The value of an argument, `Some(None)` when it surely is an error: the error is not the
    /// formula's then. `None` without a value.
    pub(super) fn value_or_error(&mut self) -> Option<Option<Val>> {
        let start = self.pos;
        let issue = self.issue.take();
        let mut gap = false;
        let value = self.catch(|p| {
            let v = p.parse_expression();
            gap = v.is_none() && p.error_value && p.gap;
            v
        });
        match value {
            Some(Ok(v)) => {
                self.issue = issue.or(self.issue.take());
                Some(Some(v))
            }
            Some(Err(_)) if !gap => {
                self.issue = issue;
                self.pos = start;
                self.skip_arg();
                Some(None)
            }
            _ => {
                self.issue = issue.or(self.issue.take());
                None
            }
        }
    }

    /// Advances past one argument (to the next top-level `,` or the closing `)`).
    pub(super) fn skip_arg(&mut self) {
        let mut depth = 0usize;
        while let Some(t) = self.peek() {
            match t {
                Token::LParen => depth += 1,
                Token::RParen if depth == 0 => return,
                Token::RParen => depth -= 1,
                Token::Comma if depth == 0 => return,
                _ => {}
            }
            self.pos += 1;
        }
    }

    /// Arguments as ranges (kept as positions) or scalars (number or text), through `)`.
    fn criteria_args(&mut self) -> Option<Vec<Arg>> {
        self.args_of("")
    }

    /// [`Self::criteria_args`] for `name`.
    fn args_of(&mut self, name: &str) -> Option<Vec<Arg>> {
        let mut args = Vec::new();
        loop {
            let arg = match (
                self.tokens.get(self.pos),
                self.tokens.get(self.pos + 1),
                self.tokens.get(self.pos + 2),
            ) {
                // `A1:A3*2`, `(A1:A3=x)*(B1:B3=y)`, `SORT(…)`: an array made first.
                _ if self.arg_is_array() => Arg::Range(self.array_arg_rect()?),
                (Some(Token::Ident(a)), Some(Token::Colon), Some(Token::Ident(b))) => {
                    let (a, b) = (a.clone(), b.clone());
                    self.pos += 3;
                    Arg::Range(match name {
                        // Its size is all that counts.
                        "ROWS" => self.rect(&a, &b)?,
                        _ => self.settled_rect(&a, &b)?,
                    })
                }
                (Some(Token::Ident(a)), Some(Token::Hash), _) => {
                    let a = a.clone();
                    self.pos += 2;
                    Arg::Range(self.spill_rect(&a)?)
                }
                (Some(Token::Ident(a)), Some(Token::Comma | Token::RParen), _)
                    if parse_cell_ref(split_sheet_prefix(a).1).is_some() =>
                {
                    let a = a.clone();
                    self.pos += 1;
                    Arg::Range(match name {
                        "ROWS" => self.rect(&a, &a)?,
                        _ => self.settled_rect(&a, &a)?,
                    })
                }
                (Some(Token::StringLit(s)), Some(Token::Comma | Token::RParen), _) => {
                    let s = s.clone();
                    self.pos += 1;
                    Arg::Scalar(Val::Text(s))
                }
                (Some(Token::Comma | Token::RParen), _, _) => Arg::Omitted,
                _ => {
                    let from = self.pos;
                    let v = match name {
                        // It counts an error as it counts any value.
                        "COUNTA" => match self.value_or_error()? {
                            Some(v) => v,
                            None => Val::Bool(false),
                        },
                        "VLOOKUP" | "HLOOKUP" | "MATCH" if args.is_empty() => {
                            let v = self.parse_expression();
                            self.looked_for(v)?
                        }
                        _ => self.parse_expression()?,
                    };
                    if v == Val::Empty && name == "COUNTA" && self.found_empty(from).is_some() {
                        self.note("COUNTA of an empty cell that a lookup finds");
                        return None;
                    }
                    Arg::Scalar(v)
                }
            };
            args.push(arg);
            match self.next_token() {
                Some(Token::Comma) => continue,
                Some(Token::RParen) => return Some(args),
                _ => return None,
            }
        }
    }

    /// [`Self::rect`] of cells whose values are read: `None` as well where an array without a value here
    /// may fill one of them.
    fn settled_rect(&mut self, a: &str, b: &str) -> Option<Rect> {
        let rect = self.rect(a, b)?;
        let last = (rect.r1 + rect.rows - 1, rect.c1 + rect.cols - 1);
        self.is_settled(&rect.target, (rect.r1, rect.c1, last.0, last.1))
            .then_some(rect)
    }

    fn rect(&self, a: &str, b: &str) -> Option<Rect> {
        let (s1, a) = split_sheet_prefix(a);
        let (s2, b) = split_sheet_prefix(b);
        let sheet = match (s1, s2) {
            (Some(x), Some(y)) if super::sheet_key(&x) != super::sheet_key(&y) => return None,
            (None, Some(_)) => return None,
            (x, y) => x.or(y),
        };
        let target = self.target_sheet(sheet).ok()?;
        let ((c1, r1), (c2, r2)) = match (parse_cell_ref(a), parse_cell_ref(b)) {
            (Some(s), Some(e)) => (s, e),
            _ => (
                (parse_col_ref(a)?, 1),
                (parse_col_ref(b)?, super::EXCEL_MAX_ROW),
            ),
        };
        Some(Rect {
            target,
            r1: r1.min(r2),
            c1: c1.min(c2),
            rows: r1.abs_diff(r2) + 1,
            cols: c1.abs_diff(c2) + 1,
        })
    }

    fn used_rows(&self, target: &Option<String>) -> usize {
        match target {
            None => self.grid.max_row,
            Some(k) => self.grid.external.get(k).map_or(0, |e| e.max_row),
        }
    }

    /// The cell at an offset of a block; `Err` while it waits for a value.
    fn cell_at(&mut self, rect: &Rect, dr: usize, dc: usize) -> Result<Val, ()> {
        let (r, c) = (rect.r1 + dr, rect.c1 + dc);
        if !self.grid.spend() {
            return Err(());
        }
        match &rect.target {
            None => {
                if self.visited.contains(&(r, c)) {
                    self.grid.circular = true;
                    return Ok(Val::Empty);
                }
                match self.grid.get(r, c).cloned() {
                    None | Some(CellEntry::Empty) => Ok(Val::Empty),
                    Some(CellEntry::Number(n)) => Ok(Val::Num(n)),
                    Some(CellEntry::Text(t)) => Ok(Val::Text(t)),
                    Some(CellEntry::Bool(b)) => Ok(Val::Bool(b)),
                    Some(CellEntry::Formula { .. }) => {
                        match self.grid.evaluate_value(r, c, self.visited) {
                            Some(v) => Ok(v),
                            None => {
                                let error = self.grid.errors.get(&(r, c)).copied();
                                let sure = self.grid.sure_errors.contains(&(r, c));
                                self.takes_error(error, sure);
                                self.gap = self.grid.gap_errors.contains(&(r, c));
                                let at = format!("{}{r}", crate::a1::col_idx_to_letters(c));
                                let why = self.grid.issues.get(&(r, c)).cloned();
                                self.note(match why {
                                    Some(i) if i.starts_with("needs ") => i,
                                    Some(i) => format!("needs {at} ({i})"),
                                    None => format!("needs {at}"),
                                });
                                Err(())
                            }
                        }
                    }
                }
            }
            Some(key) => {
                let ext = self.grid.external.get(key).ok_or(())?;
                if let Some(e) = ext.errors.get(&(r, c)).copied() {
                    let sure = ext.sure_errors.contains(&(r, c));
                    let gap = ext.gap_errors.contains(&(r, c));
                    self.takes_error(Some(e), sure);
                    self.gap = gap;
                    return Err(());
                }
                if ext.pending.contains(&(r, c)) {
                    self.note(format!(
                        "needs a cell of another sheet at {}{r}",
                        crate::a1::col_idx_to_letters(c)
                    ));
                    return Err(());
                }
                if let Some(b) = ext.bools.get(&(r, c)) {
                    return Ok(Val::Bool(*b));
                }
                Ok(match (ext.texts.get(&(r, c)), ext.values.get(&(r, c))) {
                    (Some(t), _) => Val::Text(t.clone()),
                    (None, Some(n)) => Val::Num(*n),
                    (None, None) => Val::Empty,
                })
            }
        }
    }

    /// The cell at an offset of a block, or the error value it surely has, which is then not the
    /// formula's error; `None` while it waits for a value.
    fn cell_or_error(
        &mut self,
        rect: &Rect,
        dr: usize,
        dc: usize,
    ) -> Option<Result<Val, &'static str>> {
        let saved = (
            self.error_value,
            self.error_kind,
            self.sure,
            self.gap,
            self.issue.clone(),
        );
        if let Ok(v) = self.cell_at(rect, dr, dc) {
            return Some(Ok(v));
        }
        let at = (rect.r1 + dr, rect.c1 + dc);
        let (errors, sure) = match &rect.target {
            None => (&self.grid.errors, &self.grid.sure_errors),
            Some(k) => {
                let ext = self.grid.external.get(k)?;
                (&ext.errors, &ext.sure_errors)
            }
        };
        let error = errors.get(&at).copied().filter(|_| sure.contains(&at))?;
        (
            self.error_value,
            self.error_kind,
            self.sure,
            self.gap,
            self.issue,
        ) = saved;
        Some(Err(error))
    }

    /// Whether the cells of `rect` may be looked up in an index ([`super::index`]). Not those of an
    /// array, which are gone with the formula, nor where the formula is too deep to read others.
    fn may_index(&self, rect: &Rect) -> bool {
        !Self::is_scratch(rect) && self.visited.len() < MAX_EVAL_DEPTH
    }

    /// Rows of a block that can hold anything (whole columns stop at the used range).
    fn live_rows(&self, rect: &Rect) -> usize {
        rect.rows
            .min(self.used_rows(&rect.target).saturating_sub(rect.r1 - 1))
    }

    fn conditional(&mut self, name: &str, args: &[Arg]) -> Option<f64> {
        let range = |a: &Arg| match a {
            Arg::Range(r) => Some(r.clone()),
            Arg::Scalar(_) | Arg::Omitted => None,
        };
        let scalar = |a: &Arg, p: &mut Self| -> Option<Val> {
            match a {
                Arg::Scalar(v) => Some(v.clone()),
                Arg::Range(r) if r.rows == 1 && r.cols == 1 => p.cell_at(r, 0, 0).ok(),
                Arg::Range(_) | Arg::Omitted => None,
            }
        };
        // (value block, [(criteria block, criterion)])
        let (values, pairs): (Option<Rect>, Vec<(Rect, Criterion)>) = match name {
            "SUMIF" | "AVERAGEIF" | "COUNTIF" => {
                if !(2..=3).contains(&args.len()) || (name == "COUNTIF" && args.len() != 2) {
                    return None;
                }
                let crit_range = range(&args[0])?;
                let crit = Criterion::of(&scalar(&args[1], self)?, self.grid);
                let values = match args.get(2) {
                    Some(a) => Some(range(a)?),
                    None if name == "COUNTIF" => None,
                    None => Some(crit_range.clone()),
                };
                (values, vec![(crit_range, crit)])
            }
            _ => {
                let (values, rest) = if name == "COUNTIFS" {
                    (None, args)
                } else {
                    (Some(range(args.first()?)?), &args[1..])
                };
                if rest.is_empty() || rest.len() % 2 != 0 {
                    return None;
                }
                let mut pairs = Vec::new();
                for pair in rest.chunks(2) {
                    let r = range(&pair[0])?;
                    let c = Criterion::of(&scalar(&pair[1], self)?, self.grid);
                    pairs.push((r, c));
                }
                (values, pairs)
            }
        };
        let shape = &pairs[0].0;
        if pairs
            .iter()
            .any(|(r, _)| r.rows != shape.rows || r.cols != shape.cols)
        {
            return None;
        }
        // The values are as many cells as the criteria have, whatever the block given is.
        if let Some(v) = &values {
            let last = (v.r1 + shape.rows - 1, v.c1 + shape.cols - 1);
            if !self.is_settled(&v.target, (v.r1, v.c1, last.0, last.1)) {
                return None;
            }
        }
        let rows = pairs
            .iter()
            .map(|(r, _)| self.live_rows(r))
            .max()
            .unwrap_or(0);
        // Empty cells meet all criteria (`""`): then a value beside any of them counts, and so do the
        // empty rows below the last cell that is used.
        let empty = pairs.iter().all(|(_, c)| c.matches(&Val::Empty));
        let rows = match &values {
            Some(v) if empty => {
                let reach = self.used_rows(&v.target).saturating_sub(v.r1 - 1);
                rows.max(reach.min(shape.rows))
            }
            _ => rows,
        };
        if rows.saturating_mul(shape.cols) > MAX_RANGE_CELLS {
            return None;
        }
        let (sum, count, extreme) = self.known_sums(name, &pairs, &values, rows)?;
        match name {
            "COUNTIF" | "COUNTIFS" if empty => {
                Some((count + (shape.rows - rows) * shape.cols) as f64)
            }
            "COUNTIF" | "COUNTIFS" => Some(count as f64),
            "AVERAGEIF" | "AVERAGEIFS" if count == 0 => self.excel_error("division by zero"),
            "AVERAGEIF" | "AVERAGEIFS" => Some(sum / count as f64),
            "MAXIFS" | "MINIFS" => Some(extreme.unwrap_or(0.0)),
            _ => Some(sum),
        }
    }

    /// [`Self::sums`], by the indexes where they tell which rows to go through.
    fn known_sums(
        &mut self,
        name: &str,
        pairs: &[(Rect, Criterion)],
        values: &Option<Rect>,
        rows: usize,
    ) -> Option<Sums> {
        if rows <= MIN_ROWS || !pairs.iter().all(|(r, _)| self.may_index(r)) {
            return self.sums(name, pairs, values, rows, (vec![], 0));
        }
        let fills = self.grid.index.fills();
        let (test, rest) = self.cells_to_test(pairs, rows);
        // Few cells are read again sooner than their sum is found.
        let many = test.len() + rows * pairs[0].0.cols - rest >= MANY_CELLS;
        let asked = many.then(|| format!("{name} {rows} {values:?} {pairs:?}"));
        if let Some(sums) = asked.as_ref().and_then(|a| self.grid.index.sums(a)) {
            return self.grid.spend().then_some(sums);
        }
        let sums = self.sums(name, pairs, values, rows, (test, rest))?;
        // With a result, every cell it read has a value or an error now, which stays. Only a formula in a
        // circle reads a cell as empty that has a value for others.
        if let Some(asked) = asked.filter(|_| !self.grid.circular) {
            self.grid.index.keep_sums(asked, sums, fills);
        }
        Some(sums)
    }

    /// The cells in the first `rows` rows of the criteria blocks that are to be tested, in the order of
    /// the scan: those listed, as rows and columns from 0, and then every one from the place on that is
    /// given, counted row by row. No other cell meets all criteria.
    fn cells_to_test(&mut self, pairs: &[(Rect, Criterion)], rows: usize) -> (Vec<At>, usize) {
        let mut best = None;
        for (i, (r, c)) in pairs.iter().enumerate() {
            // A cell may be left out for a later criterion only when those before it, which the scan
            // reads first, cannot leave the formula without a value.
            if !c.is_certain() {
                break;
            }
            let (start, want) = ((r.r1, r.c1), c.wanted());
            let size = (rows, r.cols);
            let like = self
                .grid
                .cells_like(&r.target, start, size, want.as_ref(), i);
            let Some((clean, found)) = like else {
                break;
            };
            let whole = clean == rows * r.cols;
            if let Some(cells) = found.filter(|_| whole || i == 0) {
                if best
                    .as_ref()
                    .is_none_or(|(b, _): &(Vec<At>, usize)| cells.len() < b.len())
                {
                    best = Some((cells, clean));
                }
            }
            if !whole {
                break;
            }
        }
        best.unwrap_or_default()
    }

    /// Goes through the first `rows` rows of the blocks, as [`Self::cells_to_test`] tells: the sum of the
    /// values beside the cells that meet all criteria, how many there are, and the largest or smallest.
    fn sums(
        &mut self,
        name: &str,
        pairs: &[(Rect, Criterion)],
        values: &Option<Rect>,
        rows: usize,
        (test, rest): (Vec<At>, usize),
    ) -> Option<Sums> {
        let (mut sum, mut count) = (0.0, 0usize);
        let mut extreme: Option<f64> = None;
        let cols = pairs[0].0.cols;
        let listed = test.iter().map(|at| (at.0 as usize, at.1 as usize));
        for (dr, dc) in listed.chain((rest..rows * cols).map(|i| (i / cols, i % cols))) {
            let mut hit = true;
            for (r, c) in pairs {
                let met = match self.cell_or_error(r, dr, dc)? {
                    Ok(v) => c.meets(&v),
                    Err(e) => Some(c.matches_error(e)),
                };
                match met {
                    Some(true) => {}
                    Some(false) => {
                        hit = false;
                        break;
                    }
                    None => {
                        self.note(format!(
                            "{name}: what the criterion \"{}\" finds is not certain",
                            c.text.trim()
                        ));
                        return None;
                    }
                }
            }
            if !hit {
                continue;
            }
            match values {
                None => count += 1,
                Some(v) => {
                    if let Val::Num(n) = self.cell_at(v, dr, dc).ok()? {
                        sum += n;
                        count += 1;
                        extreme = Some(match (extreme, name) {
                            (Some(e), "MAXIFS") => e.max(n),
                            (Some(e), "MINIFS") => e.min(n),
                            _ => n,
                        });
                    }
                }
            }
        }
        Some((sum, count, extreme))
    }

    /// `COUNTA` (cells that are not empty) and `COUNTBLANK` (empty cells) over ranges.
    fn count_filled(&mut self, name: &str, args: &[Arg]) -> Option<f64> {
        let mut filled = 0usize;
        let mut blank = 0usize;
        for a in args {
            match a {
                Arg::Scalar(Val::Empty) => blank += 1,
                Arg::Scalar(_) => filled += 1,
                Arg::Omitted => return None,
                Arg::Range(rect) => {
                    let rows = self.live_rows(rect);
                    if rows.saturating_mul(rect.cols) > MAX_RANGE_CELLS {
                        return None;
                    }
                    for dr in 0..rows {
                        for dc in 0..rect.cols {
                            match self.cell_or_error(rect, dr, dc)? {
                                Ok(Val::Empty) => blank += 1,
                                _ => filled += 1,
                            }
                        }
                    }
                    // Rows below the used range are empty.
                    blank += (rect.rows - rows) * rect.cols;
                }
            }
        }
        Some(if name == "COUNTA" { filled } else { blank } as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{evaluate_formula, evaluate_workbook, SheetGrid};

    fn detail() -> SheetGrid {
        let mut g = SheetGrid::named("Chi tiết");
        for (r, (month, region, amount)) in [
            ("2025-07", "Hà Nội", 382.0),
            ("2025-08", "Hà Nội", 362.0),
            ("2025-07", "Cần Thơ", 894.0),
            ("2025-04", "Cần Thơ", 785.0),
        ]
        .iter()
        .enumerate()
        {
            g.set_text(r + 2, 1, month.to_string());
            g.set_text(r + 2, 2, region.to_string());
            g.set_number(r + 2, 3, *amount);
        }
        g.set_text(1, 1, "Tháng".into());
        g.set_text(1, 2, "Khu vực".into());
        g.set_text(1, 3, "Doanh thu".into());
        g
    }

    #[test]
    fn conditional_sums_on_the_same_sheet() {
        let mut g = detail();
        assert_eq!(
            evaluate_formula("=SUMIF(B:B,\"Hà Nội\",C:C)", &mut g),
            Some(744.0)
        );
        assert_eq!(
            evaluate_formula("=SUMIF(B2:B5,\"hà nội\",C2:C5)", &mut g),
            Some(744.0),
            "case-insensitive"
        );
        assert_eq!(
            evaluate_formula("=SUMIFS(C:C,B:B,\"Cần Thơ\",A:A,\">=2025-07\")", &mut g),
            Some(894.0),
            "text criteria compare as text"
        );
        assert_eq!(
            evaluate_formula("=SUMIFS(C2:C5,B2:B5,\"Cần Thơ\",A2:A5,\"2025-07\")", &mut g),
            Some(894.0)
        );
        assert_eq!(
            evaluate_formula("=COUNTIF(B2:B5,\"C*\")", &mut g),
            Some(2.0),
            "wildcard"
        );
        assert_eq!(
            evaluate_formula("=COUNTIFS(B2:B5,\"Hà Nội\",C2:C5,\">370\")", &mut g),
            Some(1.0)
        );
        assert_eq!(
            evaluate_formula("=SUMIF(C2:C5,\">500\")", &mut g),
            Some(1679.0)
        );
        assert_eq!(
            evaluate_formula("=AVERAGEIF(B2:B5,\"Hà Nội\",C2:C5)", &mut g),
            Some(372.0)
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT(C2:C3,C2:C3)", &mut g),
            Some(382.0 * 382.0 + 362.0 * 362.0)
        );
        assert_eq!(
            evaluate_formula("=SUMIF(B2:B5,\"Đà Nẵng\",C2:C5)", &mut g),
            Some(0.0)
        );
    }

    #[test]
    fn a_summary_sheet_over_a_detail_sheet_gets_values() {
        let mut summary = SheetGrid::named("Tổng hợp Q3");
        summary.set_text(2, 1, "Hà Nội".into());
        summary.set_text(3, 1, "Cần Thơ".into());
        summary.set_formula(
            2,
            2,
            "=SUMIFS('Chi tiết'!C:C,'Chi tiết'!B:B,A2,'Chi tiết'!A:A,\"2025-0*\")".into(),
            None,
        );
        summary.set_formula(
            3,
            2,
            "=SUMIFS('Chi tiết'!C:C,'Chi tiết'!B:B,A3)".into(),
            None,
        );
        summary.set_formula(4, 2, "=SUM(B2:B3)".into(), None);
        summary.set_formula(5, 2, "=IFERROR(B4/0,0)".into(), None);
        summary.set_formula(6, 2, "=IFERROR(B4/2,0)".into(), None);
        summary.set_formula(7, 2, "=IFERROR(NOSUCH(B4),0)".into(), None);
        let mut sheets = vec![summary, detail()];
        evaluate_workbook(&mut sheets);
        let v = |r: usize| match sheets[0].get(r, 2) {
            Some(super::CellEntry::Formula { cached_result, .. }) => *cached_result,
            _ => None,
        };
        assert_eq!(v(2), Some(744.0));
        assert_eq!(v(3), Some(1679.0));
        assert_eq!(
            v(4),
            Some(2423.0),
            "the total over SUMIFS cells is computed too"
        );
        assert_eq!(v(5), Some(0.0), "IFERROR of a division by zero");
        assert_eq!(v(6), Some(1211.5));
        assert_eq!(
            v(7),
            None,
            "an unknown function is not an error the evaluator can tell"
        );
    }
}

#[cfg(test)]
#[path = "evaluator_criteria_tests.rs"]
mod criteria_tests;
