//! `SUMPRODUCT` over array expressions: element-wise arithmetic and comparisons of blocks,
//! as in `=SUMPRODUCT(('Dữ liệu'!$B$2:$B$25=$A5)*(('Dữ liệu'!$A$2:$A$25="2025-04")+…)*'Dữ liệu'!$C$2:$C$25)`.
//! Without it, such a conditional sum had no cached value.
//!
//! A block keeps the cells of its used rows; the rows below them are empty, so they share
//! one value (`tail`) that is computed once instead of per row (whole columns stay cheap).
//!
//! A one-value function over a range applies to each cell, as Excel does inside
//! `SUMPRODUCT`: `(MID('05_HoaDonRa'!$D$2:$D$61,4,7)=$A2)*'05_HoaDonRa'!$H$2:$H$61`.

use super::super::{FnArg, Parser, Token, Val};
use super::spill_lift::{ELEMENTWISE, IS_FNS};
use super::{Rect, MAX_RANGE_CELLS};
use std::cmp::Ordering;

/// Functions whose value stays one number when an argument is a range.
const AGGREGATES: &[&str] = &[
    "SUM",
    "COUNT",
    "AVERAGE",
    "MIN",
    "MAX",
    "SUMIF",
    "SUMIFS",
    "COUNTIF",
    "COUNTIFS",
    "AVERAGEIF",
    "AVERAGEIFS",
    "COUNTA",
    "COUNTBLANK",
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
    "NPV",
    "IRR",
    "WORKDAY",
    "WORKDAY.INTL",
    "NETWORKDAYS",
    "NETWORKDAYS.INTL",
];

/// Functions that take a range and give one value (`super::lookup`).
const LOOKUPS: &[&str] = &[
    "INDEX",
    "MATCH",
    "VLOOKUP",
    "HLOOKUP",
    "XLOOKUP",
    "XMATCH",
    "LOOKUP",
    "SUMPRODUCT",
];

#[derive(Clone)]
enum Arr {
    One(Val),
    Block {
        rows: usize,
        cols: usize,
        vals: Vec<Val>,
        tail: Val,
    },
}

impl Arr {
    fn shape(&self) -> Option<(usize, usize)> {
        match self {
            Arr::One(_) => None,
            Arr::Block { rows, cols, .. } => Some((*rows, *cols)),
        }
    }

    fn known(&self) -> usize {
        match self {
            Arr::One(_) => 0,
            Arr::Block { vals, .. } => vals.len(),
        }
    }

    fn at(&self, i: usize) -> &Val {
        match self {
            Arr::One(v) => v,
            Arr::Block { vals, tail, .. } => vals.get(i).unwrap_or(tail),
        }
    }

    fn tail(&self) -> &Val {
        match self {
            Arr::One(v) | Arr::Block { tail: v, .. } => v,
        }
    }
}

/// An array of the dynamic-array parser, without errors, as one of this.
fn block_of(arr: &super::spill::Arr) -> Arr {
    let cells = (0..arr.rows).flat_map(|i| (0..arr.cols).map(move |j| (i, j)));
    Arr::Block {
        rows: arr.rows,
        cols: arr.cols,
        vals: cells.map(|(i, j)| arr.get(i, j).clone()).collect(),
        tail: Val::Empty,
    }
}

impl Parser<'_> {
    /// `SUMPRODUCT(…)` after its `(`: the sum of the element-wise products of its arguments.
    pub(super) fn sumproduct(&mut self) -> Option<f64> {
        let mut args = Vec::new();
        loop {
            args.push(self.arr_comparison()?);
            match self.next_token() {
                Some(Token::Comma) => continue,
                Some(Token::RParen) => break,
                _ => return None,
            }
        }
        let shape = args.iter().find_map(Arr::shape).unwrap_or((1, 1));
        if args.iter().any(|a| a.shape().is_some_and(|s| s != shape)) {
            self.note("SUMPRODUCT: arrays of different sizes");
            return None;
        }
        // Each argument is multiplied as a number; a text, a logical (`SUMPRODUCT(A1:A3>1)`,
        // `NOT(…)`, a TRUE cell) or an empty element counts as 0, as in Excel; `--(…)` or
        // `(…)*1` turns logicals into numbers.
        let product = |at: &dyn Fn(&Arr) -> &Val| {
            args.iter()
                .map(|a| if let Val::Num(n) = at(a) { *n } else { 0.0 })
                .product::<f64>()
        };
        let total = shape.0 * shape.1;
        let known = args.iter().map(Arr::known).max().unwrap_or(0).min(total);
        let mut sum: f64 = (0..known).map(|i| product(&|a: &Arr| a.at(i))).sum();
        if known < total {
            sum += (total - known) as f64 * product(&|a: &Arr| a.tail());
        }
        Some(sum)
    }

    fn arr_comparison(&mut self) -> Option<Arr> {
        let mut left = self.arr_additive()?;
        while let Some(
            t @ (Token::Eq | Token::NotEq | Token::Lt | Token::LtEq | Token::Gt | Token::GtEq),
        ) = self.peek()
        {
            let op = t.clone();
            self.pos += 1;
            let right = self.arr_additive()?;
            left = self.zip(left, right, &mut |p, a, b| {
                let ord = p.compare(a, b);
                let hit = match op {
                    Token::Eq => ord == Ordering::Equal,
                    Token::NotEq => ord != Ordering::Equal,
                    Token::Lt => ord == Ordering::Less,
                    Token::LtEq => ord != Ordering::Greater,
                    Token::Gt => ord == Ordering::Greater,
                    _ => ord != Ordering::Less,
                };
                Some(Val::Bool(hit))
            })?;
        }
        Some(left)
    }

    fn arr_additive(&mut self) -> Option<Arr> {
        let mut left = self.arr_multiplicative()?;
        while let Some(op @ (Token::Plus | Token::Minus)) = self.peek().cloned() {
            self.pos += 1;
            let right = self.arr_multiplicative()?;
            left = self.zip(left, right, &mut |p, a, b| {
                let (a, b) = (p.num(a.clone())?, p.num(b.clone())?);
                Some(Val::Num(p.plus(a, if op == Token::Plus { b } else { -b })))
            })?;
        }
        Some(left)
    }

    fn arr_multiplicative(&mut self) -> Option<Arr> {
        let mut left = self.arr_exponent()?;
        while let Some(op @ (Token::Star | Token::Slash)) = self.peek().cloned() {
            self.pos += 1;
            let right = self.arr_exponent()?;
            left = self.zip(left, right, &mut |p, a, b| {
                let (a, b) = (p.num(a.clone())?, p.num(b.clone())?);
                match op {
                    Token::Star => Some(Val::Num(a * b)),
                    _ => p.quotient(a, b).map(Val::Num),
                }
            })?;
        }
        Some(left)
    }

    fn arr_exponent(&mut self) -> Option<Arr> {
        let mut left = self.arr_percent()?;
        while let Some(Token::Caret) = self.peek() {
            self.pos += 1;
            let right = self.arr_percent()?;
            left = self.zip(left, right, &mut |p, a, b| {
                let (a, b) = (p.num(a.clone())?, p.num(b.clone())?);
                p.power(a, b).map(Val::Num)
            })?;
        }
        Some(left)
    }

    fn arr_percent(&mut self) -> Option<Arr> {
        let mut left = self.arr_unary()?;
        while let Some(Token::Percent) = self.peek() {
            self.pos += 1;
            left = self.zip(left, Arr::One(Val::Num(100.0)), &mut |p, a, b| {
                Some(Val::Num(p.num(a.clone())? / p.num(b.clone())?))
            })?;
        }
        Some(left)
    }

    fn arr_unary(&mut self) -> Option<Arr> {
        match self.peek() {
            Some(Token::Minus) => {
                self.pos += 1;
                let v = self.arr_unary()?;
                self.zip(Arr::One(Val::Num(0.0)), v, &mut |p, _, b| {
                    Some(Val::Num(-p.num(b.clone())?))
                })
            }
            Some(Token::Plus) => {
                self.pos += 1;
                self.arr_unary()
            }
            _ => self.arr_primary(),
        }
    }

    fn arr_primary(&mut self) -> Option<Arr> {
        match (
            self.peek().cloned(),
            self.tokens.get(self.pos + 1),
            self.tokens.get(self.pos + 2),
        ) {
            (Some(Token::LParen), _, _) => {
                self.pos += 1;
                let v = self.arr_comparison()?;
                if self.next_token() != Some(&Token::RParen) {
                    self.note("unbalanced parentheses");
                    return None;
                }
                Some(v)
            }
            (Some(Token::Ident(a)), Some(Token::Colon), Some(Token::Ident(b))) => {
                let b = b.clone();
                self.pos += 3;
                let Some(rect) = self.settled_rect(&a, &b) else {
                    self.note("SUMPRODUCT: range not understood");
                    return None;
                };
                self.block(&rect)
            }
            (Some(Token::Ident(name)), Some(Token::LParen), _)
                if matches!(name.as_str(), "ROW" | "COLUMN") =>
            {
                self.pos += 2;
                let lines = self.places(&name)?;
                Some(match lines.rows * lines.cols {
                    1 => Arr::One(lines.get(0, 0).clone()),
                    _ => block_of(&lines),
                })
            }
            (Some(Token::Ident(name)), Some(Token::LParen), _)
                if IS_FNS.contains(&name.trim_start_matches("_XLFN."))
                    && self.call_takes_a_range() =>
            {
                self.pos += 2;
                self.is_block(name.trim_start_matches("_XLFN."))
            }
            (Some(Token::Ident(name)), Some(Token::LParen), _)
                if ELEMENTWISE.contains(&name.trim_start_matches("_XLFN."))
                    && self.call_takes_a_range() =>
            {
                self.pos += 2;
                self.elementwise(name.trim_start_matches("_XLFN."))
            }
            (Some(Token::Ident(name)), Some(Token::LParen), _)
                if !AGGREGATES.contains(&name.trim_start_matches("_XLFN."))
                    && !LOOKUPS.contains(&name.trim_start_matches("_XLFN."))
                    && self.call_takes_a_range() =>
            {
                // `MONTH(A2:A9)` is an array per cell; it is not evaluated here.
                self.note(format!(
                    "SUMPRODUCT: {name} over a range is not computable here"
                ));
                None
            }
            _ => self.parse_primary().map(Arr::One),
        }
    }

    /// An `IS*` test after its `(`: its argument is made by the dynamic-array parser, which
    /// keeps an error element in place for the test to see (`--ISERROR(A1:A9/B1:B9)`).
    fn is_block(&mut self, name: &str) -> Option<Arr> {
        let arg = self.a_cmp()?;
        if self.next_token() != Some(&Token::RParen) {
            return None;
        }
        let tested = self.lift_is(name, vec![Some(arg)])?;
        Some(block_of(&tested))
    }

    /// A one-value function after its `(`, applied to each element of its array arguments.
    fn elementwise(&mut self, name: &str) -> Option<Arr> {
        let mut args = Vec::new();
        loop {
            args.push(self.arr_comparison()?);
            match self.next_token() {
                Some(Token::Comma) => continue,
                Some(Token::RParen) => break,
                _ => return None,
            }
        }
        let shape = args.iter().find_map(Arr::shape);
        if args
            .iter()
            .any(|a| a.shape().is_some_and(|s| Some(s) != shape))
        {
            self.note("SUMPRODUCT: arrays of different sizes");
            return None;
        }
        let apply = |p: &mut Self, at: &dyn Fn(&Arr) -> Val| {
            let scalars = args.iter().map(|a| FnArg::Scalar(at(a))).collect();
            p.evaluate_function(name, scalars)
        };
        let Some((rows, cols)) = shape else {
            return apply(self, &|a: &Arr| a.at(0).clone()).map(Arr::One);
        };
        let known = args.iter().map(Arr::known).max().unwrap_or(0);
        let mut vals = Vec::with_capacity(known);
        for i in 0..known {
            vals.push(apply(self, &|a: &Arr| a.at(i).clone())?);
        }
        let tail = if known < rows * cols {
            apply(self, &|a: &Arr| a.tail().clone())?
        } else {
            Val::Empty
        };
        Some(Arr::Block {
            rows,
            cols,
            vals,
            tail,
        })
    }

    /// Whether the function call at the cursor has a range among its own tokens.
    fn call_takes_a_range(&self) -> bool {
        let mut depth = 0usize;
        for t in &self.tokens[self.pos + 1..] {
            match t {
                Token::LParen => depth += 1,
                Token::RParen if depth <= 1 => return false,
                Token::RParen => depth -= 1,
                Token::Colon => return true,
                _ => {}
            }
        }
        false
    }

    /// The cells of a block, row by row, through its used rows.
    fn block(&mut self, rect: &Rect) -> Option<Arr> {
        let rows = self.live_rows(rect);
        if rows.saturating_mul(rect.cols) > MAX_RANGE_CELLS {
            self.note("SUMPRODUCT: range too large");
            return None;
        }
        let mut vals = Vec::with_capacity(rows * rect.cols);
        for dr in 0..rows {
            for dc in 0..rect.cols {
                vals.push(self.cell_at(rect, dr, dc).ok()?);
            }
        }
        Some(Arr::Block {
            rows: rect.rows,
            cols: rect.cols,
            vals,
            tail: Val::Empty,
        })
    }

    /// Applies `f` element by element; a single value pairs with every element of a block.
    fn zip(
        &mut self,
        a: Arr,
        b: Arr,
        f: &mut dyn FnMut(&mut Self, &Val, &Val) -> Option<Val>,
    ) -> Option<Arr> {
        let shape = match (a.shape(), b.shape()) {
            (Some(x), Some(y)) if x != y => {
                self.note("SUMPRODUCT: arrays of different sizes");
                return None;
            }
            (x, y) => x.or(y),
        };
        let Some((rows, cols)) = shape else {
            return f(self, a.at(0), b.at(0)).map(Arr::One);
        };
        let known = a.known().max(b.known());
        let mut vals = Vec::with_capacity(known);
        for i in 0..known {
            vals.push(f(self, a.at(i), b.at(i))?);
        }
        // Rows past every used row exist only below a block's used range.
        let tail = if known < rows * cols {
            f(self, a.tail(), b.tail())?
        } else {
            Val::Empty
        };
        Some(Arr::Block {
            rows,
            cols,
            vals,
            tail,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{evaluate_formula, evaluate_workbook, CellEntry, SheetGrid};

    /// Month, region and amount rows under a header (anonymised from an eval sales memo).
    fn data() -> SheetGrid {
        let mut g = SheetGrid::named("Du lieu");
        let rows = [
            ("2025-04", "Hà Nội", 120.0),
            ("2025-05", "Hà Nội", 80.0),
            ("2025-07", "Hà Nội", 50.0),
            ("2025-04", "Cần Thơ", 300.0),
            ("2025-07", "Cần Thơ", 40.0),
        ];
        for (i, (month, region, amount)) in rows.iter().enumerate() {
            g.set_text(i + 2, 1, month.to_string());
            g.set_text(i + 2, 2, region.to_string());
            g.set_number(i + 2, 3, *amount);
        }
        g
    }

    #[test]
    fn sumproduct_with_boolean_conditions_on_another_sheet_gets_a_value() {
        let mut memo = SheetGrid::named("Memo");
        memo.set_text(5, 1, "Hà Nội".into());
        memo.set_text(6, 1, "Cần Thơ".into());
        let f = |r: usize| {
            format!("=SUMPRODUCT(('Du lieu'!$B$2:$B$25=$A{r})*(('Du lieu'!$A$2:$A$25=\"2025-04\")+('Du lieu'!$A$2:$A$25=\"2025-07\"))*'Du lieu'!$C$2:$C$25)")
        };
        memo.set_formula(5, 2, f(5), None);
        memo.set_formula(6, 2, f(6), None);
        memo.set_formula(7, 2, "=B5+B6".into(), None);
        let mut sheets = vec![memo, data()];
        evaluate_workbook(&mut sheets);
        let v = |r: usize| match sheets[0].get(r, 2) {
            Some(CellEntry::Formula { cached_result, .. }) => *cached_result,
            _ => None,
        };
        assert_eq!(v(5), Some(170.0));
        assert_eq!(v(6), Some(340.0));
        assert_eq!(v(7), Some(510.0), "the total over them is computed too");
    }

    #[test]
    fn sumproduct_arrays_on_the_same_sheet() {
        let mut g = data();
        assert_eq!(
            evaluate_formula("=SUMPRODUCT((B:B=\"hà nội\")*C:C)", &mut g),
            Some(250.0),
            "whole columns, case-insensitive"
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT(--(B2:B6=\"Cần Thơ\"),C2:C6)", &mut g),
            Some(340.0)
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT((C2:C6>60)*(C2:C6<200))", &mut g),
            Some(2.0)
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT(C2:C3,C2:C3)", &mut g),
            Some(120.0 * 120.0 + 80.0 * 80.0),
            "plain ranges as before"
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT((B2:B10<>\"x\")*1)", &mut g),
            Some(9.0),
            "empty rows below the data count too"
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT(C2:C6/2)", &mut g),
            Some(295.0)
        );
    }

    #[test]
    fn one_value_functions_apply_per_cell() {
        let mut g = data();
        assert_eq!(
            evaluate_formula("=SUMPRODUCT((LEN(B2:B6)>6)*C2:C6)", &mut g),
            Some(340.0),
            "LEN per cell: only \"Cần Thơ\" (7 characters) is longer than 6"
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT((MID(A2:A6,6,2)=\"07\")*C2:C6)", &mut g),
            Some(90.0)
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT(--(LEFT(A2:A10,4)=\"2025\"))", &mut g),
            Some(5.0),
            "empty rows below the data give \"\""
        );
    }

    #[test]
    fn sumproduct_arrays_it_cannot_compute_stay_without_a_value() {
        let mut g = data();
        assert_eq!(
            evaluate_formula("=SUMPRODUCT((B2:B6=\"Hà Nội\")*C2:C5)", &mut g),
            None,
            "different sizes"
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT((ISEVEN(B2:B6))*C2:C6)", &mut g),
            None,
            "a function per cell it does not know"
        );
        assert_eq!(
            evaluate_formula("=SUMPRODUCT(B2:B6*C2:C6)", &mut g),
            None,
            "text times a number"
        );
        assert_eq!(
            evaluate_formula("=IFERROR(SUMPRODUCT(C2:C6/(B2:B6=\"x\")),-1)", &mut g),
            Some(-1.0),
            "a division by zero is an error IFERROR catches"
        );
    }
}
