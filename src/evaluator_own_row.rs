//! Plain formulas over ranges. A formula stored without the marks of an array (`<f>` with no
//! `t="array"`) has one value: where one value is needed, a range stands for its cell in the row, or
//! the column, of the formula. `=$A$2:$A$10*2` in row 5 is `A5*2`; the range is whole where the function
//! takes ranges (`SUM(A2:A10)`) or calculates with arrays (`SUMPRODUCT`).
//!
//! In a function that makes one value of all it is given, `=SUM($A$2:$A$10*2)`, a spreadsheet takes the
//! own cell too, but files are stored so with the total of the whole range as the value, and nothing in
//! the file tells the two apart. There it counts as not certain.
//!
//! [`one_value`] writes that cell in place of the range. Where it is not certain which cells a
//! spreadsheet takes, the formula gets a part that is not read, and has no value.

use super::super::{
    col_idx_to_letters, parse_cell_ref, parse_col_ref, split_sheet_prefix, StoredForm, Token,
};
use super::series::is_series;
use super::spill::{base_name, is_array_formula, ARRAY_FNS};
use super::spill_lift::{ELEMENTWISE, IS_FNS};

/// What a plain formula takes from a range.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Takes {
    /// The cell in the formula's own row or column.
    One,
    /// All its cells.
    Whole,
    /// Not certain.
    Unsure,
}

/// Which formulas are left as they are in a place where it is not certain what a range is: there
/// it is not known that an array would change anything.
#[derive(Clone, Copy, PartialEq)]
enum Kept {
    /// None: the place is one of a function that is known.
    No,
    /// Those with a range that is all there is in the place: `FTEST(A1:A3)`.
    Alone,
    /// All: a function that is not known, among arrays (`SUMPRODUCT(N(A1:A3>2))`).
    All,
}

/// What is taken from a range in a place of a formula.
#[derive(Clone, Copy)]
struct Place {
    /// The range is an operand: `A1:A3*2`.
    operand: Takes,
    /// The range is all there is in the place: `SUM(A1:A3)`.
    alone: Takes,
    kept: Kept,
}

const ONE: Place = Place {
    operand: Takes::One,
    alone: Takes::One,
    kept: Kept::No,
};
const WHOLE: Place = Place {
    operand: Takes::Whole,
    alone: Takes::Whole,
    kept: Kept::No,
};
const UNSURE: Place = Place {
    operand: Takes::Unsure,
    alone: Takes::Unsure,
    kept: Kept::No,
};

/// The ranges of a function that is not known.
const UNKNOWN: Place = Place {
    kept: Kept::Alone,
    ..UNSURE
};
/// A place where a formula is left as it is.
const AS_IT_IS: Place = Place {
    kept: Kept::All,
    ..UNSURE
};

/// Aggregates: they take ranges, and one value of anything calculated from them.
const AGGREGATES: &[&str] = &[
    "SUM", "AVERAGE", "AVG", "COUNT", "MIN", "MAX", "PRODUCT", "AND", "OR", "XOR", "COUNTA",
    "MEDIAN", "STDEV", "STDEV.S", "STDEV.P", "VAR", "VAR.S", "VAR.P", "SUMSQ",
];

/// Statistics (`super::series`, and `FTEST`, which is not calculated here) that make one value of all they
/// are given.
const ONE_VALUE: &[&str] = &[
    "MODE",
    "MODE.SNGL",
    "AVERAGEA",
    "MINA",
    "MAXA",
    "STDEVP",
    "STDEVA",
    "STDEVPA",
    "VARP",
    "VARA",
    "VARPA",
    "GEOMEAN",
    "HARMEAN",
    "AVEDEV",
    "DEVSQ",
    "SKEW",
    "SKEW.P",
    "KURT",
    "FTEST",
    "F.TEST",
    "CORREL",
    "PEARSON",
    "RSQ",
    "SLOPE",
    "INTERCEPT",
    "SUMXMY2",
    "SUMX2MY2",
    "SUMX2PY2",
    "STEYX",
    "COVAR",
    "COVARIANCE.P",
    "COVARIANCE.S",
];

/// Functions that make one value of their first argument when the last is one: `LARGE(A1:A9,2)`.
const ONE_OF_FIRST: &[&str] = &[
    "LARGE",
    "SMALL",
    "PERCENTILE",
    "PERCENTILE.INC",
    "PERCENTILE.EXC",
    "QUARTILE",
    "QUARTILE.INC",
    "QUARTILE.EXC",
    "TRIMMEAN",
    "ZTEST",
    "Z.TEST",
];

/// Whether a function is known here, but not calculated.
pub(crate) fn is_not_calculated(name: &str) -> bool {
    matches!(name, "FTEST" | "F.TEST" | "ZTEST" | "Z.TEST")
}

/// Functions that give one value whatever ranges they are given, beside [`AGGREGATES`] and those of
/// single values.
const GIVES_ONE: &[&str] = &[
    "IFERROR",
    "IFNA",
    "SUBTOTAL",
    "SUMPRODUCT",
    "SUMIF",
    "SUMIFS",
    "COUNTIF",
    "COUNTIFS",
    "AVERAGEIF",
    "AVERAGEIFS",
    "MAXIFS",
    "MINIFS",
    "COUNTBLANK",
    "ROWS",
    "COLUMNS",
    // Of one cell, or their own: a range is not certain there.
    "ROW",
    "COLUMN",
    "MATCH",
    "XMATCH",
    "VLOOKUP",
    "HLOOKUP",
    "TODAY",
    "NOW",
];

/// Functions of single values that are not in [`ELEMENTWISE`].
const OF_VALUES: &[&str] = &["DATE", "DATEDIF", "DAYS", "CONCATENATE"];

/// An open parenthesis.
struct Frame<'a> {
    /// The function; `None` for a group.
    name: Option<&'a str>,
    /// What the place it stands in takes.
    outer: Place,
    /// It is all there is in that place.
    alone: bool,
    /// The argument that is being read, from 0.
    arg: usize,
    /// One of [`ONE_OF_FIRST`], or `AGGREGATE` with a function that takes arrays, whose last argument
    /// is one value for certain.
    single_last: bool,
    /// For `AGGREGATE`: whether ranges come after its options, and not one array and a place. `None` when it
    /// is not certain which function it is.
    ranges: Option<bool>,
    /// An `IF` whose test is certainly one value: its answer is one of the others as it is.
    one_test: bool,
}

impl Frame<'_> {
    fn place(&self) -> Place {
        let Some(name) = self.name else {
            return self.outer;
        };
        let place = self.place_in(name);
        match self.outer.kept {
            Kept::All => Place {
                kept: Kept::All,
                ..place
            },
            _ => place,
        }
    }

    /// Whether the function makes one value of an array in the argument that is being read.
    fn makes_one(&self) -> bool {
        let Some(name) = self.name else {
            return false;
        };
        AGGREGATES.contains(&name)
            || ONE_VALUE.contains(&name)
            || (ONE_OF_FIRST.contains(&name) && self.arg == 0 && self.single_last)
            || matches!(
                (name, self.arg),
                (
                    "SUMPRODUCT" | "COUNTBLANK" | "ROWS" | "COLUMNS" | "CONCAT",
                    _
                ) | ("SUBTOTAL", 1..)
                    | (
                        "MATCH" | "VLOOKUP" | "HLOOKUP" | "XMATCH" | "XLOOKUP" | "LOOKUP",
                        1
                    )
                    | ("NETWORKDAYS" | "WORKDAY", 2)
                    | ("NETWORKDAYS.INTL" | "WORKDAY.INTL", 3)
                    | ("TEXTJOIN", 0 | 2..)
                    | ("NPV", 1..)
                    | ("IRR" | "MIRR", 0)
                    | ("XNPV", 1 | 2)
                    | ("XIRR", 0 | 1)
                    | ("FORECAST" | "FORECAST.LINEAR", 1 | 2)
            )
    }

    fn place_in(&self, name: &str) -> Place {
        let outer = if self.alone {
            self.outer.alone
        } else {
            self.outer.operand
        };
        // Inside `SUMPRODUCT` every function calculates with arrays, but for `IF` and its like.
        let arrays = self.outer.operand == Takes::Whole;
        let value = match self.outer.operand {
            Takes::One => ONE,
            Takes::Whole => WHOLE,
            Takes::Unsure => UNSURE,
        };
        // A range; of anything calculated, what `operand` says.
        let range = |operand| Place {
            operand: if arrays { Takes::Whole } else { operand },
            alone: Takes::Whole,
            kept: Kept::No,
        };
        let unknown = if arrays { AS_IT_IS } else { UNKNOWN };
        let lookup = range(Takes::Unsure);
        match (name, self.arg) {
            ("SUMPRODUCT", _) | ("INDEX", 0) | ("LOOKUP", 1 | 2) => WHOLE,
            (n, _) if ARRAY_FNS.contains(&n) => WHOLE,
            (n, _) if AGGREGATES.contains(&n) || is_series(n) => lookup,
            ("FORECAST" | "FORECAST.LINEAR", 1 | 2) | ("TREND", 0 | 1) => lookup,
            ("PERCENTRANK" | "PERCENTRANK.INC" | "PERCENTRANK.EXC", 0) => lookup,
            ("PERCENTRANK" | "PERCENTRANK.INC" | "PERCENTRANK.EXC" | "TREND", _) => value,
            ("XNPV", 1 | 2) | ("XIRR", 0 | 1) | ("MIRR", 0) => lookup,
            ("FORECAST" | "FORECAST.LINEAR" | "XNPV" | "XIRR" | "MIRR", _) => value,
            // `AGGREGATE(14,6,B2:B9/(A2:A9="x"),1)` calculates with arrays, as `SUMPRODUCT` does.
            ("AGGREGATE", 2) if self.single_last => WHOLE,
            ("AGGREGATE", 2) => lookup,
            ("AGGREGATE", 3..) => match self.ranges {
                Some(true) => lookup,
                Some(false) => value,
                None => unknown,
            },
            ("AGGREGATE", _) => value,
            ("SUBTOTAL", 1..) => lookup,
            ("COUNTBLANK" | "ROWS" | "COLUMNS" | "CONCAT", _) => lookup,
            ("SUMIF" | "AVERAGEIF", 0 | 2) | ("COUNTIF", 0) => lookup,
            ("COUNTIFS", n) if n % 2 == 0 => lookup,
            ("SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS", n) if n == 0 || n % 2 == 1 => lookup,
            ("MATCH" | "VLOOKUP" | "HLOOKUP" | "XMATCH", 1) | ("XLOOKUP", 1 | 2) => lookup,
            ("NETWORKDAYS", 2) => lookup,
            ("WORKDAY", 2) | ("WORKDAY.INTL" | "NETWORKDAYS.INTL", 3) => lookup,
            ("NPV", 1..) | ("IRR", 0) => lookup,
            ("NPV" | "IRR", _) => value,
            // Not calculated here.
            ("ZTEST" | "Z.TEST", _) => unknown,
            (n, k) if ONE_OF_FIRST.contains(&n) => match k {
                0 => lookup,
                _ => value,
            },
            ("RANK" | "RANK.EQ" | "RANK.AVG", 1) | ("TEXTJOIN", 2..) => lookup,
            ("RANK" | "RANK.EQ" | "RANK.AVG" | "TEXTJOIN", _) => value,
            (
                "SUBTOTAL" | "INDEX" | "LOOKUP" | "SUMIF" | "AVERAGEIF" | "COUNTIF" | "COUNTIFS"
                | "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" | "MATCH" | "VLOOKUP" | "HLOOKUP"
                | "XMATCH" | "XLOOKUP",
                _,
            ) => value,
            // Among arrays the numbers of all its rows or columns.
            ("ROW" | "COLUMN", _) if arrays => WHOLE,
            // The number of a range is the one of its first cell.
            ("N", _) => unknown,
            (n, _) if ELEMENTWISE.contains(&n) || IS_FNS.contains(&n) || OF_VALUES.contains(&n) => {
                value
            }
            // A range that is the answer goes on to the function around it as a range.
            ("IF", 1..) if self.one_test && outer == Takes::Whole => Place {
                operand: Takes::Unsure,
                alone: Takes::Whole,
                kept: Kept::No,
            },
            ("IF" | "IFERROR" | "IFNA", _) => match self.outer.operand {
                Takes::One => ONE,
                _ => UNSURE,
            },
            _ => unknown,
        }
    }
}

/// Whether `tokens[start..end]`, with the parentheses around it, is a whole argument or formula.
fn alone(tokens: &[Token], mut start: usize, mut end: usize) -> bool {
    loop {
        let before = start.checked_sub(1).map(|k| &tokens[k]);
        let after = tokens.get(end);
        let group = before == Some(&Token::LParen) && !is_call(tokens, start - 1);
        if group && after == Some(&Token::RParen) {
            (start, end) = (start - 1, end + 1);
            continue;
        }
        return !group
            && matches!(before, None | Some(Token::LParen | Token::Comma))
            && matches!(after, None | Some(Token::RParen | Token::Comma));
    }
}

/// Whether the parenthesis at `open` belongs to a function.
fn is_call(tokens: &[Token], open: usize) -> bool {
    open > 0 && matches!(tokens[open - 1], Token::Ident(_))
}

/// Behind the parenthesis that closes the one at `open`, and whether a comma separates parts of it.
pub(crate) fn closed(tokens: &[Token], open: usize) -> (usize, bool) {
    let (mut depth, mut comma) = (0usize, false);
    for (i, t) in tokens.iter().enumerate().skip(open) {
        match t {
            Token::LParen => depth += 1,
            Token::RParen => {
                depth -= 1;
                if depth == 0 {
                    return (i + 1, comma);
                }
            }
            Token::Comma if depth == 1 => comma = true,
            _ => {}
        }
    }
    (tokens.len(), comma)
}

/// The argument that begins at `from`.
pub(crate) fn argument(tokens: &[Token], from: usize) -> &[Token] {
    let mut depth = 0usize;
    let ends = |t: &Token| {
        match t {
            Token::Comma if depth == 0 => return true,
            Token::LParen => depth += 1,
            Token::RParen if depth == 0 => return true,
            Token::RParen => depth -= 1,
            _ => {}
        }
        false
    };
    let len = tokens[from..].iter().position(ends);
    &tokens[from..from + len.unwrap_or(0)]
}

/// Whether a part of a formula is one value for certain: its ranges are all given to functions that
/// make one of them.
pub(crate) fn is_one(part: &[Token]) -> bool {
    let ident = |i: usize| matches!(part.get(i), Some(Token::Ident(_)));
    // `ROWS($1:3)`: rows are counted.
    let counted = |colon: usize| {
        colon >= 3
            && part[colon - 2] == Token::LParen
            && matches!(&part[colon - 3], Token::Ident(n) if n == "ROWS")
    };
    let known = |(i, t): (usize, &Token)| match t {
        Token::Ident(name) if part.get(i + 1) == Some(&Token::LParen) => {
            let n = base_name(name);
            [ELEMENTWISE, IS_FNS, OF_VALUES, AGGREGATES, GIVES_ONE]
                .iter()
                .any(|list| list.contains(&n))
        }
        Token::Ident(name) => {
            let at = split_sheet_prefix(name).1;
            let corner =
                part.get(i + 1) == Some(&Token::Colon) || (i > 0 && part[i - 1] == Token::Colon);
            let row = at
                .strip_prefix('$')
                .is_some_and(|r| r.parse::<u32>().is_ok());
            parse_cell_ref(at).is_some()
                || (corner && (row || parse_col_ref(at).is_some()))
                || at.eq_ignore_ascii_case("TRUE")
                || at.eq_ignore_ascii_case("FALSE")
        }
        Token::Colon => counted(i) || (i > 0 && ident(i - 1) && ident(i + 1)),
        Token::Hash | Token::Unread(_) => false,
        _ => true,
    };
    !part.is_empty() && part.iter().enumerate().all(known) && single_places(part).is_empty()
}

/// Whether the last of the arguments of a function, up to its `)`, is one value for certain.
fn ends_with_one(arguments: &[Token]) -> bool {
    let mut depth = 0usize;
    let last = arguments.iter().rposition(|t| {
        match t {
            Token::RParen => depth += 1,
            // Text that is no whole formula may open more than it closes.
            Token::LParen => depth = depth.saturating_sub(1),
            Token::Comma => return depth == 1,
            _ => {}
        }
        false
    });
    last.is_some_and(|comma| is_one(argument(arguments, comma + 1)))
}

/// Whether the first argument of `AGGREGATE` is one of its functions that take arrays, `LARGE` to
/// `QUARTILE.EXC`.
fn takes_arrays(arguments: &[Token]) -> bool {
    matches!(arguments, [Token::Number(n), Token::Comma, ..] if (14.0..=19.0).contains(n))
}

/// A range, a spill range or an array function that a plain formula does not take whole.
struct Single {
    /// The first token, and how many.
    start: usize,
    len: usize,
    takes: Takes,
    /// It is not known that the formula has another value as an array: see [`Kept`].
    kept: bool,
    /// A function around it makes one value of an array.
    one: bool,
}

/// The ranges, spill ranges and array functions of a formula that a plain formula does not take
/// whole.
fn single_places(tokens: &[Token]) -> Vec<Single> {
    let mut out = Vec::new();
    let mut open: Vec<Frame> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let place = open.last().map_or(ONE, Frame::place);
        let takes = |start: usize, end: usize| {
            if alone(tokens, start, end) {
                place.alone
            } else {
                place.operand
            }
        };
        // `end`: behind the operand that begins with these tokens.
        let single = |len: usize, end: usize, takes: Takes| Single {
            start: i,
            len,
            takes,
            kept: match place.kept {
                Kept::No => false,
                Kept::Alone => alone(tokens, i, end),
                Kept::All => true,
            },
            one: open.iter().any(Frame::makes_one),
        };
        match (&tokens[i], tokens.get(i + 1), tokens.get(i + 2)) {
            (Token::Ident(name), Some(Token::LParen), _) => {
                let name = base_name(name);
                let end = closed(tokens, i + 1).0;
                let whole = alone(tokens, i, end);
                if ARRAY_FNS.contains(&name) && takes(i, end) != Takes::Whole {
                    // At the top the array is the result, which is one value or none.
                    let on_top = |f: &Frame| {
                        f.alone && matches!(f.name, None | Some("IF" | "IFERROR" | "IFNA"))
                    };
                    if !whole || !open.iter().all(on_top) {
                        out.push(single(0, end, Takes::Unsure));
                    }
                }
                open.push(Frame {
                    name: Some(name),
                    outer: place,
                    alone: whole,
                    arg: 0,
                    // Neither is looked at for a function that may stand in such an argument itself:
                    // the time would double with each function in another.
                    single_last: (ONE_OF_FIRST.contains(&name)
                        || (name == "AGGREGATE" && takes_arrays(&tokens[i + 2..end])))
                        && ends_with_one(&tokens[i + 2..end]),
                    ranges: match &tokens[i + 2..end] {
                        [Token::Number(n), Token::Comma, ..] if name == "AGGREGATE" => {
                            Some((1.0..14.0).contains(n))
                        }
                        _ => None,
                    },
                    one_test: name == "IF"
                        && whole
                        && place.alone == Takes::Whole
                        && is_one(argument(tokens, i + 2)),
                });
                i += 2;
                continue;
            }
            (Token::LParen, ..) => {
                let (end, union) = closed(tokens, i);
                let whole = alone(tokens, i, end);
                open.push(Frame {
                    name: None,
                    outer: match union {
                        // The end of a range that a function gives: `A1:INDEX(B:B,3)`.
                        _ if is_call(tokens, i) => AS_IT_IS,
                        // Several ranges together, `(A1:A3,C1:C3)`, for a function.
                        true if whole => AS_IT_IS,
                        true => UNSURE,
                        false => place,
                    },
                    alone: whole,
                    arg: 0,
                    single_last: false,
                    ranges: None,
                    one_test: false,
                });
            }
            (Token::RParen, ..) => {
                open.pop();
            }
            (Token::Comma, ..) => {
                if let Some(f) = open.last_mut() {
                    f.arg += 1;
                }
            }
            (Token::Ident(_), Some(Token::Colon), Some(Token::Ident(_))) => {
                let more = matches!(tokens.get(i + 3), Some(Token::LParen | Token::Colon));
                let takes = match takes(i, i + 3) {
                    _ if more => Takes::Unsure,
                    t => t,
                };
                if takes != Takes::Whole {
                    let mut end = i + 3;
                    if tokens.get(end) == Some(&Token::LParen) {
                        end = closed(tokens, end).0;
                    }
                    // Such a range may be given to any function as it is.
                    let kept = more && end > i + 3 && !open.is_empty() && alone(tokens, i, end);
                    let s = single(3, end, takes);
                    out.push(Single {
                        kept: kept || s.kept,
                        ..s
                    });
                }
                i += 3;
                continue;
            }
            (Token::Ident(_), Some(Token::Hash), _) => {
                if takes(i, i + 2) != Takes::Whole {
                    out.push(single(2, i + 2, Takes::Unsure));
                }
                i += 2;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The cell of the range `start`:`end` that a formula in `at`, a row and a column from 1, takes;
/// `None` when it stands beside no cell of the range, or the range is a block.
fn own_cell(start: &str, end: &str, at: (usize, usize)) -> Option<String> {
    let (_, a) = split_sheet_prefix(start);
    let (other, b) = split_sheet_prefix(end);
    if other.is_some() {
        return None;
    }
    let sheet = &start[..start.len() - a.len()];
    let (row, col) = at;
    let (row, col) = match (parse_cell_ref(a), parse_cell_ref(b)) {
        (Some((c1, r1)), Some((c2, r2))) if (c1, r1) == (c2, r2) => (r1, c1),
        (Some((c1, r1)), Some((c2, r2))) if c1 == c2 => {
            (r1.min(r2)..=r1.max(r2)).contains(&row).then_some(())?;
            (row, c1)
        }
        (Some((c1, r1)), Some((c2, r2))) if r1 == r2 => {
            (c1.min(c2)..=c1.max(c2)).contains(&col).then_some(())?;
            (r1, col)
        }
        (None, None) => {
            let c = parse_col_ref(a)?;
            (parse_col_ref(b)? == c).then_some(())?;
            (row, c)
        }
        _ => return None,
    };
    Some(format!("{sheet}{}{row}", col_idx_to_letters(col)))
}

/// The formula with the cell a plain formula in `at` takes in place of each range where one value is
/// needed.
pub(crate) fn one_value(tokens: Vec<Token>, at: (usize, usize)) -> Vec<Token> {
    let places = single_places(&tokens);
    if places.is_empty() {
        return tokens;
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut from = 0;
    for Single {
        start, len, takes, ..
    } in places
    {
        out.extend_from_slice(&tokens[from..start]);
        let cell = match (&tokens[start], tokens.get(start + 2)) {
            (Token::Ident(a), Some(Token::Ident(b))) if takes == Takes::One => own_cell(a, b, at),
            _ => None,
        };
        out.push(cell.map_or(Token::Unread(':'), Token::Ident));
        from = start + len;
    }
    out.extend_from_slice(&tokens[from..]);
    out
}

/// Whether [`one_value`] is sure of every range, and the formula is no array function, whose several
/// values a plain formula does not show.
pub(crate) fn is_certain(tokens: Vec<Token>, at: (usize, usize)) -> bool {
    let array_function = tokens.windows(2).any(|t| match t {
        [Token::Ident(name), Token::LParen] => ARRAY_FNS.contains(&base_name(name)),
        _ => false,
    });
    let own = Token::Unread(':');
    let before = tokens.iter().filter(|t| **t == own).count();
    let one = one_value(tokens, at);
    one.iter().filter(|t| **t == own).count() == before
        && !(array_function && is_array_formula(&one))
}

/// Whether a formula has another value stored as an array than stored plain, or may have.
pub(crate) fn is_other_as_array(tokens: &[Token]) -> bool {
    !single_places(tokens).is_empty()
}

/// How a new formula has to be stored to have the value it has here, over arrays.
pub(crate) fn stored_form(tokens: &[Token]) -> StoredForm {
    let array = |w: &[Token]| matches!(w, [Token::Ident(name), Token::LParen] if ARRAY_FNS.contains(&base_name(name)));
    if tokens.windows(2).any(array) {
        return StoredForm::Array;
    }
    let places = single_places(tokens);
    if places.iter().all(|p| p.kept) {
        StoredForm::Plain
    } else if places.iter().all(|p| p.one) {
        // Also those that alone would leave the formula plain: as an array, a function that is not
        // known here may have a result for each cell of them.
        StoredForm::Array
    } else {
        StoredForm::Several
    }
}

#[cfg(test)]
#[path = "evaluator_own_row_tests.rs"]
mod tests;
