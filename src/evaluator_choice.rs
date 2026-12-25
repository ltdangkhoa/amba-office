//! Functions that choose one of their arguments, `IFS`, `SWITCH` and `CHOOSE`: only what is needed for
//! the choice and what is chosen is evaluated, so an error elsewhere does not matter. And `TEXTJOIN`.
//!
//! What is chosen is one value here; a range as a choice (`SUM(CHOOSE(2,A1:A3,B1:B3))`) has none.

use super::super::text_fns::forms_differ;
use super::super::{text_of, Token, Val};
use super::{Arg, Parser, MAX_TEXT};
use crate::evaluator::decimal::same_number;

/// Whether two texts, two numbers or two logicals are the same for `SWITCH`; `None` when that is not
/// certain.
fn same(a: &Val, b: &Val) -> Option<bool> {
    match (a, b) {
        // An empty cell equals 0 and "" for `=`; whether it does here is not known.
        (Val::Empty, _) | (_, Val::Empty) => None,
        (Val::Num(x), Val::Num(y)) if x == y => Some(true),
        (Val::Num(x), Val::Num(y)) => (!same_number(*x, *y)).then_some(false),
        (Val::Text(x), Val::Text(y)) if x.to_lowercase() == y.to_lowercase() => Some(true),
        (Val::Text(x), Val::Text(y)) => (!forms_differ(x, y)).then_some(false),
        (Val::Bool(x), Val::Bool(y)) => Some(x == y),
        _ => Some(false),
    }
}

impl Parser<'_> {
    /// How many arguments the call has whose `(` was just read; 0 when it does not end.
    fn count_args(&self) -> usize {
        let (mut depth, mut commas) = (0usize, 0usize);
        for t in &self.tokens[self.pos..] {
            match t {
                Token::LParen => depth += 1,
                Token::RParen if depth == 0 => {
                    let empty = self.peek() == Some(&Token::RParen);
                    return if empty { 0 } else { commas + 1 };
                }
                Token::RParen => depth -= 1,
                Token::Comma if depth == 0 => commas += 1,
                _ => {}
            }
        }
        0
    }

    /// Past an argument and what ends it.
    fn pass_arg(&mut self) {
        self.skip_arg();
        self.pos += 1;
    }

    /// An argument that is evaluated, and what ends it.
    fn take_arg(&mut self, name: &str) -> Option<Val> {
        if matches!(self.peek(), Some(Token::Comma | Token::RParen)) {
            return self.unknown(&format!("{name}: an argument is empty"));
        }
        let v = self.parse_expression()?;
        match self.next_token() {
            Some(Token::Comma | Token::RParen) => Some(v),
            _ => self.unknown(&format!("{name}: arguments not understood")),
        }
    }

    /// `IFS`, `SWITCH` or `CHOOSE` after its `(`, through its `)`.
    pub(super) fn choice(&mut self, name: &str) -> Option<Val> {
        let n = self.count_args();
        let fits = match name {
            "IFS" => n >= 2 && n.is_multiple_of(2),
            "SWITCH" => n >= 3,
            _ => n >= 2,
        };
        if !fits {
            return self.unknown(&format!("{name}: wrong number of arguments"));
        }
        let (value, read) = match name {
            "IFS" => self.ifs(n)?,
            "SWITCH" => self.switch(n)?,
            _ => self.choose(n)?,
        };
        for _ in read..n {
            self.pass_arg();
        }
        Some(value)
    }

    /// The first value whose test is TRUE, and how many arguments were read.
    fn ifs(&mut self, n: usize) -> Option<(Val, usize)> {
        for i in (0..n).step_by(2) {
            match self.take_arg("IFS")? {
                Val::Bool(true) => return Some((self.take_arg("IFS")?, i + 2)),
                Val::Bool(false) => self.pass_arg(),
                // A test has to be a logical; what a number is taken for is not documented.
                Val::Text(t) if !["TRUE", "FALSE"].contains(&t.to_uppercase().as_str()) => {
                    return self.excel_error("IFS: a test is a text")
                }
                _ => return self.unknown("IFS: a test is neither TRUE nor FALSE"),
            }
        }
        self.sure_error("#N/A", "IFS: no test is TRUE")
    }

    fn switch(&mut self, n: usize) -> Option<(Val, usize)> {
        let want = self.take_arg("SWITCH")?;
        let mut read = 1;
        while read + 1 < n {
            let v = self.take_arg("SWITCH")?;
            match same(&want, &v) {
                Some(true) => return Some((self.take_arg("SWITCH")?, read + 2)),
                Some(false) => self.pass_arg(),
                None => return self.unknown("SWITCH: two values that may be the same"),
            }
            read += 2;
        }
        if read < n {
            return Some((self.take_arg("SWITCH")?, n));
        }
        self.sure_error("#N/A", "SWITCH: no value is the same")
    }

    fn choose(&mut self, n: usize) -> Option<(Val, usize)> {
        let index = self.take_arg("CHOOSE")?;
        let index = self.num(index)?.trunc();
        if index < 1.0 || index >= n as f64 {
            return self.sure_error("#VALUE!", "CHOOSE: no such value");
        }
        for _ in 1..index as usize {
            self.pass_arg();
        }
        Some((self.take_arg("CHOOSE")?, index as usize + 1))
    }

    /// `TEXTJOIN(delimiter, ignore_empty, text1, …)`: a range row by row.
    pub(super) fn text_join(&mut self, args: &[Arg]) -> Option<Val> {
        if args.len() < 3 {
            return self.unknown("TEXTJOIN: wrong number of arguments");
        }
        let between = text_of(&self.arg_value(&args[0])?);
        // Left empty it is TRUE.
        let ignore = match &args[1] {
            Arg::Omitted => true,
            a => match self.arg_value(a)? {
                Val::Bool(b) => b,
                Val::Num(n) => n != 0.0,
                _ => return self.unknown("TEXTJOIN: ignore_empty is no logical"),
            },
        };
        let mut out = String::new();
        let mut units = 0usize;
        let wide = between.encode_utf16().count();
        let mut first = true;
        let mut add = |p: &mut Self, v: &Val, out: &mut String| {
            let text = text_of(v);
            if ignore && text.is_empty() {
                return Some(());
            }
            if !std::mem::take(&mut first) {
                out.push_str(&between);
                units += wide;
            }
            units += text.encode_utf16().count();
            out.push_str(&text);
            if units > MAX_TEXT {
                return p.excel_error("TEXTJOIN: a text longer than a cell holds");
            }
            Some(())
        };
        for a in &args[2..] {
            match a {
                Arg::Scalar(v) => add(self, v, &mut out)?,
                Arg::Omitted => return self.unknown("TEXTJOIN: an argument is empty"),
                Arg::Range(rect) => {
                    // The empty rows below the used ones count too, unless they are left out.
                    let rows = match ignore || (wide == 0) {
                        true => self.live_rows(rect),
                        false => rect.rows,
                    };
                    for r in 0..rows {
                        for c in 0..rect.cols {
                            let v = self.cell_in(rect, r, c)?;
                            add(self, &v, &mut out)?;
                        }
                    }
                }
            }
        }
        Some(Val::Text(out))
    }
}

#[cfg(test)]
#[path = "evaluator_choice_tests.rs"]
mod tests;
