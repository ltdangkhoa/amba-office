//! `OFFSET` and `INDIRECT`: functions that give a reference, which is known only when their arguments
//! are. [`references`] writes that reference in place of the call, before the formula is read:
//! `SUM(OFFSET(A1,B1,0,3))` with 2 in B1 is `SUM(A3:A5)`. So every function takes it as it takes any
//! other reference, and a plain formula its own row of it.
//!
//! A call whose reference is not certain stays, and the part of the formula that needs it has no value:
//! a distance that is no whole number, a text that is neither a reference nor a defined name for cells, one in the
//! other style (`R1C1`), distances that are an array. A call with an error in an argument gives way to
//! that argument, which has the error.

use std::collections::HashSet;

use super::criteria::own_row::{argument, closed, is_one};
use super::criteria::spill::base_name;
use super::math_fns::is_clean;
use super::{
    col_idx_to_letters, parse_cell_ref, parse_col_ref, split_sheet_prefix, tokenize, Parser,
    SheetGrid, Token, Val,
};
use crate::a1::{EXCEL_MAX_COL, EXCEL_MAX_ROW};

/// The calls of one formula that are looked at. Each may stand in an argument of another.
const MAX_CALLS: usize = 64;

/// A block of cells. `prefix`: the sheet as it is written, with its `!`.
struct Block {
    prefix: String,
    row: i64,
    col: i64,
    rows: i64,
    cols: i64,
}

impl Block {
    /// The reference that `tokens` are, when they are one and nothing else.
    fn of(tokens: &[Token]) -> Option<Block> {
        let (first, last) = match tokens {
            [Token::Ident(a)] => (a, a),
            [Token::Ident(a), Token::Colon, Token::Ident(b)] => (a, b),
            _ => return None,
        };
        let a = split_sheet_prefix(first).1;
        let prefix = first[..first.len() - a.len()].to_string();
        let b = match split_sheet_prefix(last) {
            _ if tokens.len() == 1 => a,
            (None, b) => b,
            _ => return None,
        };
        let ((c1, r1), (c2, r2)) = match (parse_cell_ref(a), parse_cell_ref(b)) {
            (Some(a), Some(b)) => (a, b),
            (None, None) if tokens.len() == 3 => {
                ((parse_col_ref(a)?, 1), (parse_col_ref(b)?, EXCEL_MAX_ROW))
            }
            _ => return None,
        };
        Some(Block {
            prefix,
            row: r1.min(r2) as i64,
            col: c1.min(c2) as i64,
            rows: r1.abs_diff(r2) as i64 + 1,
            cols: c1.abs_diff(c2) as i64 + 1,
        })
    }

    /// As it is written in a formula; `None` when it is not on the sheet.
    fn tokens(&self) -> Option<Vec<Token>> {
        let on = |at: i64, count: i64, most: usize| {
            at >= 1 && count >= 1 && at + count - 1 <= most as i64
        };
        if !on(self.row, self.rows, EXCEL_MAX_ROW) || !on(self.col, self.cols, EXCEL_MAX_COL) {
            return None;
        }
        let whole = self.rows == EXCEL_MAX_ROW as i64;
        let corner = |row: i64, col: i64| {
            let col = col_idx_to_letters(col as usize);
            match whole {
                true => col,
                false => format!("{col}{row}"),
            }
        };
        let first = format!("{}{}", self.prefix, corner(self.row, self.col));
        if self.rows == 1 && self.cols == 1 {
            return Some(vec![Token::Ident(first)]);
        }
        let last = corner(self.row + self.rows - 1, self.col + self.cols - 1);
        Some(vec![Token::Ident(first), Token::Colon, Token::Ident(last)])
    }
}

/// Whether a call of one of the two begins with these tokens.
fn is_call(tokens: &[Token]) -> bool {
    matches!(tokens, [Token::Ident(name), Token::LParen, ..]
        if matches!(base_name(name), "OFFSET" | "INDIRECT"))
}

/// The arguments of the call that begins at `at`, and where it ends. `None` when it is not closed.
fn parts(tokens: &[Token], at: usize) -> Option<(Vec<&[Token]>, usize)> {
    let end = closed(tokens, at + 1).0;
    if tokens.get(end - 1) != Some(&Token::RParen) {
        return None;
    }
    let mut args = Vec::new();
    let mut from = at + 2;
    while from < end {
        let arg = argument(tokens, from);
        from += arg.len() + 1;
        args.push(arg);
    }
    Some((args, end))
}

/// The formula with a reference in place of each `OFFSET` and `INDIRECT` that is certain.
pub(super) fn references(
    mut tokens: Vec<Token>,
    at: Option<(usize, usize)>,
    grid: &mut SheetGrid,
    visited: &mut HashSet<(usize, usize)>,
) -> Vec<Token> {
    // From the last on: the calls in the arguments of one come before it.
    let mut before = tokens.len();
    for _ in 0..MAX_CALLS {
        let Some(i) = (0..before).rev().find(|i| is_call(&tokens[*i..])) else {
            break;
        };
        before = i;
        let Some((args, end)) = parts(&tokens, i) else {
            continue;
        };
        let name = match &tokens[i] {
            Token::Ident(name) => base_name(name).to_string(),
            _ => continue,
        };
        let mut reader = Reader { at, grid, visited };
        let Some(new) = reader.call(&name, &args) else {
            continue;
        };
        // An end of a range is a cell, without the sheet: `A1:OFFSET(A1,3,0)`.
        let ends = i > 0 && tokens[i - 1] == Token::Colon;
        let begins = tokens.get(end) == Some(&Token::Colon);
        if ends || begins {
            let [Token::Ident(cell)] = &new[..] else {
                continue;
            };
            if ends && split_sheet_prefix(cell).0.is_some() {
                continue;
            }
        }
        tokens.splice(i..end, new);
    }
    tokens
}

/// The formula as if each of these calls that may give several cells were a range: for how it is stored.
pub(super) fn as_ranges(mut tokens: Vec<Token>) -> Vec<Token> {
    let mut before = tokens.len();
    while let Some(i) = (0..before).rev().find(|i| is_call(&tokens[*i..])) {
        before = i;
        let Some((args, end)) = parts(&tokens, i) else {
            continue;
        };
        let is_offset = matches!(&tokens[i], Token::Ident(n) if base_name(n) == "OFFSET");
        let one = |a: &&[Token]| matches!(a, [Token::Number(n)] if *n == 1.0);
        let several = match is_offset {
            true => match &args[3.min(args.len())..] {
                [] => args.first().is_some_and(|a| a.contains(&Token::Colon)),
                sizes => !(sizes.len() == 2 && sizes.iter().all(one)),
            },
            false => args.first().is_some_and(|a| {
                let range = |t: &Token| matches!(t, Token::StringLit(s) if s.contains(':'));
                a.iter().any(range)
            }),
        };
        let beside =
            (i > 0 && tokens[i - 1] == Token::Colon) || tokens.get(end) == Some(&Token::Colon);
        if several && !beside {
            let cell = |c: &str| Token::Ident(c.to_string());
            tokens.splice(i..end, [cell("A1"), Token::Colon, cell("A2")]);
        }
    }
    tokens
}

/// What an argument is.
enum Read {
    Value(Val),
    Omitted,
    Error,
}

struct Reader<'a> {
    at: Option<(usize, usize)>,
    grid: &'a mut SheetGrid,
    visited: &'a mut HashSet<(usize, usize)>,
}

impl Reader<'_> {
    fn call(&mut self, name: &str, args: &[&[Token]]) -> Option<Vec<Token>> {
        match name {
            "OFFSET" => self.offset(args),
            _ => self.indirect(args),
        }
    }

    fn read(&mut self, arg: &[Token]) -> Option<Read> {
        if arg.is_empty() {
            return Some(Read::Omitted);
        }
        // An array of distances gives several references.
        if !is_one(arg)
            && arg
                .iter()
                .any(|t| matches!(t, Token::Colon | Token::Hash | Token::Unread(_)))
        {
            return None;
        }
        let mut parser = Parser::new(arg, self.at, self.grid, self.visited);
        let value = parser.parse_expression();
        let whole = parser.pos == arg.len();
        let error = parser.error_value;
        parser.drop_scratch();
        match value {
            Some(v) if whole => Some(Read::Value(v)),
            None if error => Some(Read::Error),
            _ => None,
        }
    }

    /// A call with an error in this argument.
    fn error_of(arg: &[Token]) -> Vec<Token> {
        [&[Token::LParen], arg, &[Token::RParen]].concat()
    }

    /// `OFFSET(reference, rows, cols, [height], [width])`.
    fn offset(&mut self, args: &[&[Token]]) -> Option<Vec<Token>> {
        if !(3..=5).contains(&args.len()) {
            return None;
        }
        let base = Block::of(args[0])?;
        let mut numbers = [0, 0, base.rows, base.cols];
        for (number, arg) in numbers.iter_mut().zip(&args[1..]) {
            *number = match self.read(arg)? {
                Read::Omitted => continue,
                Read::Error => return Some(Self::error_of(arg)),
                Read::Value(Val::Empty) => 0,
                Read::Value(Val::Num(n)) if n.fract() == 0.0 && n.abs() < 1e9 => n as i64,
                // A part of a cell is cut off; of a number below 0 which way is not certain.
                Read::Value(Val::Num(n)) if is_clean(n) && (0.0..1e9).contains(&n) => n as i64,
                Read::Value(_) => return None,
            };
        }
        let [down, right, rows, cols] = numbers;
        // A negative size goes up, or to the left.
        let span = |at: i64, count: i64| match count {
            ..=-1 => (at + count + 1, -count),
            _ => (at, count),
        };
        let (row, rows) = span(base.row + down, rows);
        let (col, cols) = span(base.col + right, cols);
        let block = Block {
            prefix: base.prefix,
            row,
            col,
            rows,
            cols,
        };
        Some(block.tokens().unwrap_or(vec![Token::Error("#REF!")]))
    }

    /// `INDIRECT(text, [a1])`.
    fn indirect(&mut self, args: &[&[Token]]) -> Option<Vec<Token>> {
        let (text, style) = match args {
            [text] => (text, None),
            [text, style] => (text, Some(style)),
            _ => return None,
        };
        let text = match self.read(text)? {
            Read::Value(Val::Text(t)) if !t.is_empty() => t,
            Read::Value(Val::Text(_) | Val::Empty) => return Some(vec![Token::Error("#REF!")]),
            Read::Error => return Some(Self::error_of(args[0])),
            _ => return None,
        };
        if let Some(style) = style {
            match self.read(style)? {
                Read::Value(Val::Bool(true)) => {}
                Read::Value(Val::Num(n)) if n != 0.0 => {}
                _ => return None,
            }
        }
        if text.trim() != text {
            return None;
        }
        if let Some(block) = Block::of(&tokenize(&text).ok()?) {
            return block.tokens();
        }
        let sheet = self.grid.name.as_deref().unwrap_or("");
        let cells = self.grid.names.as_ref()?.cells_of(&text, sheet)?;
        Block::of(&tokenize(cells).ok()?)?.tokens()
    }
}

#[cfg(test)]
#[path = "evaluator_moving_tests.rs"]
mod tests;
