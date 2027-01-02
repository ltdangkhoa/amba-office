//! Dynamic arrays (F-spill): a formula whose result is an array (`=SEQUENCE(3)`,
//! `=A1:A5*2`, `=FILTER(…)`, `=SORT(…)`, `=UNIQUE(…)`, an `XLOOKUP` returning a row, `=A1#`)
//! spills from its anchor cell into the cells below and to the right.
//!
//! Such a formula is read by a second small parser (here) that works on whole arrays with
//! Excel's broadcasting; every function it does not know is handed to the scalar parser
//! (`SUM(A1:A3)` inside `=SEQUENCE(SUM(A1:A3))`). Only formulas where an array can reach
//! the top (see [`is_dynamic`]) take this path; everything else is evaluated as before.
//! The grid places the result (`SheetGrid::place_spill`) or answers `#SPILL!`. An Excel error
//! stays in its element (`=1/A1:A3`), so `IFERROR`/`IFNA`/`IF` (`evaluator_spill_wrap.rs`)
//! work element by element. One-value functions lift over arrays (`=ROUND(A1:A3,0)`,
//! `evaluator_spill_lift.rs`), and a comparison's elements are logicals that aggregates skip
//! (`SUM(A1:A3>1)` is 0, see [`Arr`]).

use super::super::{text_of, unread, CellEntry, Parser, SheetGrid, Token, Val};
use super::spill_lift::{lifts, ELEMENTWISE, IS_FNS};
use super::spill_shape::SHAPE_FNS;
use super::Rect;
use crate::a1::split_sheet_prefix;
use crate::a1::{parse_cell_ref, EXCEL_MAX_ROW};

/// Cells one array may hold.
pub(super) const MAX_ARRAY_CELLS: usize = 1_000_000;

#[path = "evaluator_spill_arr.rs"]
mod arr;
pub(crate) use arr::{Arr, Cell};

/// Functions whose result is an array.
pub(crate) const ARRAY_FNS: &[&str] = &[
    "SEQUENCE",
    "FILTER",
    "SORT",
    "SORTBY",
    "UNIQUE",
    "TRANSPOSE",
    "TAKE",
    "DROP",
    "CHOOSECOLS",
    "CHOOSEROWS",
    "VSTACK",
    "HSTACK",
    "TOCOL",
    "TOROW",
    "WRAPROWS",
    "WRAPCOLS",
    "EXPAND",
    "TEXTSPLIT",
];

/// Functions an array passes through element by element (`IFERROR(FILTER(…),"none")`).
pub(super) const PASS_FNS: &[&str] = &["IF", "IFERROR", "IFNA"];

pub(crate) fn base_name(n: &str) -> &str {
    n.trim_start_matches("_XLFN.").trim_start_matches("_XLWS.")
}

/// Cheap test before tokenizing: could this formula spill?
pub(crate) fn may_spill(raw: &str) -> bool {
    if raw.contains(':') || raw.contains('#') {
        return fills(raw);
    }
    let up = raw.to_ascii_uppercase();
    [
        "XLOOKUP",
        "SEQUENCE",
        "FILTER",
        "SORT",
        "UNIQUE",
        "TRANSPOSE",
        "TAKE",
        "DROP",
        "CHOOSECOLS",
        "CHOOSEROWS",
        "VSTACK",
        "HSTACK",
        "TOCOL",
        "TOROW",
        "WRAPROWS",
        "WRAPCOLS",
        "EXPAND",
        "TEXTSPLIT",
        "OFFSET",
        "INDIRECT",
    ]
    .iter()
    .any(|f| up.contains(f))
        && fills(raw)
}

fn fills(raw: &str) -> bool {
    let tokens = super::super::tokenize(raw).map(super::super::moving::as_ranges);
    tokens.is_ok_and(|t| is_dynamic(&t))
}

/// Whether an array can be the result of the formula: an array function, a range, `A1#`
/// or an `XLOOKUP`, reached without passing through a function that returns one value
/// (`SUM(A1:A3)` is a number); `IF`, `IFERROR`, `IFNA` and the lifted one-value functions
/// (`ROUND(A1:A3,0)`, see [`ELEMENTWISE`]) pass an array through.
pub(crate) fn is_dynamic(tokens: &[Token]) -> bool {
    dynamic(tokens, true)
}

/// Like [`is_dynamic`] with `XLOOKUP` only inside a wrapper call: a formula whose one-cell
/// result is still stored as a dynamic array (`=IFERROR(FILTER(…),"none")` showing "none",
/// `=IFERROR(XLOOKUP(…),"")`); a bare `=XLOOKUP(…)` stays a plain formula.
pub(crate) fn is_array_formula(tokens: &[Token]) -> bool {
    dynamic(tokens, false)
}

/// Whether a formula is one call of `XLOOKUP` and nothing else.
pub(crate) fn is_lone_xlookup(tokens: &[Token]) -> bool {
    let [Token::Ident(name), Token::LParen, rest @ ..] = tokens else {
        return false;
    };
    let mut depth = 1usize;
    let end = rest.iter().position(|t| {
        match t {
            Token::LParen => depth += 1,
            Token::RParen => depth -= 1,
            _ => {}
        }
        depth == 0
    });
    base_name(name) == "XLOOKUP" && end == rest.len().checked_sub(1)
}

fn dynamic(tokens: &[Token], bare_xlookup: bool) -> bool {
    // Frames an array passes through: a parenthesis (1) or a call (2); 0 stops it.
    let mut stack: Vec<u8> = Vec::new();
    let open = |stack: &[u8]| stack.iter().all(|t| *t > 0);
    for (i, t) in tokens.iter().enumerate() {
        match t {
            Token::Ident(name) if tokens.get(i + 1) == Some(&Token::LParen) => {
                let n = base_name(name);
                let wrapped = stack.contains(&2);
                let array = ARRAY_FNS.contains(&n) || (n == "XLOOKUP" && (bare_xlookup || wrapped));
                if array && open(&stack) {
                    return true;
                }
                let pass = array || PASS_FNS.contains(&n) || lifts(n);
                stack.push(if pass { 2 } else { 0 });
            }
            Token::LParen if i == 0 || !matches!(tokens[i - 1], Token::Ident(_)) => {
                stack.push(1);
            }
            Token::LParen => {}
            Token::RParen => {
                stack.pop();
            }
            Token::Hash if open(&stack) => return true,
            Token::Ident(_)
                if tokens.get(i + 1) == Some(&Token::Colon)
                    && matches!(tokens.get(i + 2), Some(Token::Ident(_)))
                    && open(&stack) =>
            {
                return true
            }
            _ => {}
        }
    }
    false
}

impl SheetGrid {
    /// Fills the range an array result spills into, below and right of its anchor. `false`
    /// (nothing written) when the range leaves the sheet or a cell of it is not empty.
    pub(crate) fn place_spill(&mut self, row: usize, col: usize, arr: &Arr) -> bool {
        if row + arr.rows - 1 > EXCEL_MAX_ROW || col + arr.cols - 1 > 16384 {
            return false;
        }
        let at = |i: usize, j: usize| (row + i, col + j);
        let blocked = (0..arr.rows)
            .flat_map(|i| (0..arr.cols).map(move |j| (i, j)))
            .any(|(i, j)| {
                (i, j) != (0, 0)
                    && !matches!(self.cells.get(&at(i, j)), None | Some(CellEntry::Empty))
            });
        if blocked {
            return false;
        }
        for i in 0..arr.rows {
            for j in 0..arr.cols {
                if (i, j) == (0, 0) {
                    continue;
                }
                let (r, c) = at(i, j);
                match arr.cell(i, j) {
                    Err(e) => self.set_unsure_error(r, c, e),
                    Ok(Val::Text(t)) => self.set_text(r, c, t),
                    Ok(Val::Num(n)) => self.set_number(r, c, n),
                    Ok(Val::Bool(b)) => self.set_bool(r, c, b),
                    Ok(Val::Empty) => self.set_number(r, c, 0.0),
                }
            }
        }
        self.index.cells_filled();
        self.spills.insert((row, col), (arr.rows, arr.cols));
        true
    }
}

impl Parser<'_> {
    /// The whole formula as an array.
    pub(crate) fn parse_array_formula(&mut self) -> Option<Arr> {
        self.a_cmp()
    }

    /// Applies `f` to the elements of two arrays as Excel does: a single row or column
    /// stretches to the other's size, places past the shorter of two sizes are `#N/A`, an
    /// error element stays an error, and an Excel error `f` meets becomes that element.
    pub(super) fn broadcast(
        &mut self,
        a: &Arr,
        b: &Arr,
        mut f: impl FnMut(&mut Self, &Val, &Val) -> Option<Val>,
    ) -> Option<Arr> {
        self.zip_cells(&[a, b], |p, c| match (&c[0], &c[1]) {
            (Err(e), _) | (_, Err(e)) => Some(Err(e)),
            (Ok(x), Ok(y)) => p.catch(|p| f(p, x, y)),
        })
    }

    /// Combines arrays element by element over their stretched shape (see
    /// [`Arr::stretched`]). `f` gets the elements and answers the new one; `None` from it
    /// leaves the formula without a value.
    pub(super) fn zip_cells(
        &mut self,
        arrs: &[&Arr],
        mut f: impl FnMut(&mut Self, &[Cell]) -> Option<Cell>,
    ) -> Option<Arr> {
        let rows = arrs.iter().map(|a| a.rows).max().unwrap_or(1);
        let cols = arrs.iter().map(|a| a.cols).max().unwrap_or(1);
        if rows.saturating_mul(cols) > MAX_ARRAY_CELLS {
            self.note("array too large");
            return None;
        }
        let mut cells = Vec::with_capacity(rows * cols);
        let mut args = Vec::with_capacity(arrs.len());
        for i in 0..rows {
            for j in 0..cols {
                args.clear();
                args.extend(arrs.iter().map(|a| a.stretched(i, j)));
                cells.push(f(self, &args)?);
            }
        }
        Some(Arr::from_cells(rows, cols, cells))
    }

    /// Runs `f` with the error state cleared: its value, or the Excel error it met (`None`
    /// when it has no value for another reason).
    pub(super) fn catch<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<Result<T, &'static str>> {
        let saved = (self.error_value, self.error_kind, self.sure, self.gap);
        self.error_value = false;
        self.error_kind = None;
        self.gap = false;
        let out = match f(self) {
            Some(v) => Some(Ok(v)),
            None if self.error_value => {
                let kind = self.error_kind.unwrap_or("#VALUE!");
                if self.gap && !self.gap_elements.contains(&kind) {
                    self.gap_elements.push(kind);
                }
                Some(Err(kind))
            }
            None => None,
        };
        (self.error_value, self.error_kind, self.sure, self.gap) = saved;
        out
    }

    pub(super) fn a_cmp(&mut self) -> Option<Arr> {
        let mut left = self.a_concat()?;
        while let Some(
            t @ (Token::Eq | Token::NotEq | Token::Lt | Token::LtEq | Token::Gt | Token::GtEq),
        ) = self.peek()
        {
            let op = t.clone();
            self.pos += 1;
            let right = self.a_concat()?;
            left = self.broadcast(&left, &right, |p, a, b| {
                let ord = p.compare(a, b);
                let hit = match op {
                    Token::Eq => ord.is_eq(),
                    Token::NotEq => ord.is_ne(),
                    Token::Lt => ord.is_lt(),
                    Token::LtEq => ord.is_le(),
                    Token::Gt => ord.is_gt(),
                    _ => ord.is_ge(),
                };
                Some(Val::Bool(hit))
            })?;
        }
        Some(left)
    }

    fn a_concat(&mut self) -> Option<Arr> {
        let mut left = self.a_additive()?;
        while let Some(Token::Amp) = self.peek() {
            self.pos += 1;
            let right = self.a_additive()?;
            left = self.broadcast(&left, &right, |_, a, b| {
                Some(Val::Text(format!("{}{}", text_of(a), text_of(b))))
            })?;
        }
        Some(left)
    }

    fn a_additive(&mut self) -> Option<Arr> {
        let mut left = self.a_mult()?;
        while let Some(t @ (Token::Plus | Token::Minus)) = self.peek() {
            let plus = *t == Token::Plus;
            self.pos += 1;
            let right = self.a_mult()?;
            left = self.broadcast(&left, &right, |p, a, b| {
                let (x, y) = (p.num(a.clone())?, p.num(b.clone())?);
                Some(Val::Num(p.plus(x, if plus { y } else { -y })))
            })?;
        }
        Some(left)
    }

    fn a_mult(&mut self) -> Option<Arr> {
        let mut left = self.a_pow()?;
        while let Some(t @ (Token::Star | Token::Slash)) = self.peek() {
            let times = *t == Token::Star;
            self.pos += 1;
            let right = self.a_pow()?;
            left = self.broadcast(&left, &right, |p, a, b| {
                let (x, y) = (p.num(a.clone())?, p.num(b.clone())?);
                match times {
                    true => Some(Val::Num(x * y)),
                    false => p.quotient(x, y).map(Val::Num),
                }
            })?;
        }
        Some(left)
    }

    fn a_pow(&mut self) -> Option<Arr> {
        let mut left = self.a_percent()?;
        while let Some(Token::Caret) = self.peek() {
            self.pos += 1;
            let right = self.a_percent()?;
            left = self.broadcast(&left, &right, |p, a, b| {
                let (x, y) = (p.num(a.clone())?, p.num(b.clone())?);
                p.power(x, y).map(Val::Num)
            })?;
        }
        Some(left)
    }

    fn a_percent(&mut self) -> Option<Arr> {
        let mut left = self.a_unary()?;
        while let Some(Token::Percent) = self.peek() {
            self.pos += 1;
            left = self.broadcast(&left, &Arr::scalar(Val::Num(100.0)), |p, a, b| {
                Some(Val::Num(p.num(a.clone())? / p.num(b.clone())?))
            })?;
        }
        Some(left)
    }

    fn a_unary(&mut self) -> Option<Arr> {
        match self.peek() {
            Some(Token::Minus) => {
                self.pos += 1;
                let a = self.a_unary()?;
                self.broadcast(&a, &Arr::scalar(Val::Num(-1.0)), |p, a, b| {
                    Some(Val::Num(p.num(a.clone())? * p.num(b.clone())?))
                })
            }
            Some(Token::Plus) => {
                self.pos += 1;
                self.a_unary()
            }
            _ => self.a_primary(),
        }
    }

    /// A value, range or call; an Excel error it meets (`#DIV/0!`, a `FILTER` with no match)
    /// is a one-element error array, so that `IFERROR` can catch it.
    fn a_primary(&mut self) -> Option<Arr> {
        let start = self.pos;
        match self.catch(Self::a_operand)? {
            Ok(a) => Some(a),
            Err(e) => {
                // A call may stop inside its arguments: go on after its `)`.
                let open = match self.tokens.get(start) {
                    Some(Token::LParen) => Some(start),
                    Some(Token::Ident(_)) if self.tokens.get(start + 1) == Some(&Token::LParen) => {
                        Some(start + 1)
                    }
                    _ => None,
                };
                if let Some(open) = open {
                    let mut depth = 0usize;
                    for (k, t) in self.tokens.iter().enumerate().skip(open) {
                        match t {
                            Token::LParen => depth += 1,
                            Token::RParen => {
                                depth -= 1;
                                if depth == 0 {
                                    self.pos = k + 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Some(Arr::error(e))
            }
        }
    }

    fn a_operand(&mut self) -> Option<Arr> {
        let Some(tok) = self.next_token().cloned() else {
            self.note("incomplete formula");
            return None;
        };
        match tok {
            Token::Number(n) => Some(Arr::scalar(Val::Num(n))),
            Token::StringLit(s) => Some(Arr::scalar(Val::Text(s))),
            Token::LParen => {
                let a = self.a_cmp()?;
                if self.next_token() == Some(&Token::RParen) {
                    Some(a)
                } else {
                    self.note("unbalanced parentheses");
                    None
                }
            }
            Token::Ident(name) => match self.peek() {
                Some(Token::LParen) => {
                    self.pos += 1;
                    self.a_call(&name)
                }
                Some(Token::Colon) => {
                    self.pos += 1;
                    let Some(Token::Ident(end)) = self.next_token().cloned() else {
                        self.note("incomplete range");
                        return None;
                    };
                    let rect = self.settled_rect(&name, &end)?;
                    self.rect_array(&rect)
                }
                Some(Token::Hash) => {
                    self.pos += 1;
                    let rect = self.spill_rect(&name)?;
                    self.rect_array(&rect)
                }
                _ if name == "TRUE" || name == "FALSE" => Some(Arr::logical(name == "TRUE")),
                _ => self.cell_value(&name).map(Arr::scalar),
            },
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

    /// The values of a block. A whole-column block stops at the used rows.
    pub(super) fn rect_array(&mut self, rect: &Rect) -> Option<Arr> {
        let mut rows = rect.rows;
        if rect.r1 + rows > EXCEL_MAX_ROW {
            rows = self.live_rows(rect).max(1);
        }
        if rows.saturating_mul(rect.cols) > MAX_ARRAY_CELLS {
            self.note("range too large");
            return None;
        }
        let mut cells = Vec::with_capacity(rows * rect.cols);
        for i in 0..rows {
            for j in 0..rect.cols {
                cells.push(self.catch(|p| p.cell_at(rect, i, j).ok())?);
            }
        }
        Some(Arr::from_cells(rows, rect.cols, cells))
    }

    /// The range an anchor cell spilled into, for `A1#` and `Sheet2!A1#` (the anchor is
    /// computed first).
    pub(super) fn spill_rect(&mut self, ident: &str) -> Option<Rect> {
        let (sheet, cell) = split_sheet_prefix(ident);
        let Ok(target) = self.target_sheet(sheet) else {
            self.note(format!("unknown sheet in {ident}"));
            return None;
        };
        let Some((col, row)) = parse_cell_ref(cell) else {
            self.note(format!("unknown name {ident}"));
            return None;
        };
        // An anchor showing an error (`=1/A1:A3`, 0 in A1) still spilled its other values.
        let anchor = self.catch(|p| p.cell_value(ident))?;
        let (rows, cols) = match &target {
            None => match self.grid.spills.get(&(row, col)) {
                Some(&dims) => dims,
                None if matches!(self.grid.get(row, col), Some(CellEntry::Formula { .. })) => {
                    (1, 1)
                }
                None => return self.no_spill(ident),
            },
            Some(key) => match self
                .grid
                .external
                .get(key)
                .map(|e| e.spills.get(&(row, col)))
            {
                Some(Some(&dims)) => dims,
                // A value of the other sheet that is no spill is not an array.
                _ if anchor != Ok(Val::Empty) => (1, 1),
                _ => return self.no_spill(ident),
            },
        };
        Some(Rect {
            target,
            r1: row,
            c1: col,
            rows,
            cols,
        })
    }

    fn no_spill<T>(&mut self, ident: &str) -> Option<T> {
        self.excel_error_as("#REF!", &format!("{ident} holds no spilled array"))
    }

    /// The numbers of a spill range, as `SUM(A1#)` (or, with `logicals`, `AND(A1#)`) reads
    /// them.
    pub(crate) fn spill_numbers(&mut self, ident: &str, logicals: bool) -> Option<Vec<f64>> {
        let rect = self.spill_rect(ident)?;
        let arr = self.rect_array(&rect)?;
        self.arr_numbers(&arr, false, logicals)
    }

    /// The numbers of an array, as an aggregate reads them: texts, empty places and, unless
    /// `logicals` (`AND`, `OR`), `TRUE`/`FALSE` are skipped, as Excel skips them in arrays
    /// (`SUM(A1:A3>1)` is 0). An error element is the result's error, unless `skip_errors`
    /// (`COUNT`).
    pub(crate) fn arr_numbers(
        &mut self,
        arr: &Arr,
        skip_errors: bool,
        logicals: bool,
    ) -> Option<Vec<f64>> {
        if let (Some(e), false) = (arr.first_err(), skip_errors) {
            return self.element_error(e, "an element of the array is an error");
        }
        Some(
            (0..arr.rows)
                .flat_map(|i| (0..arr.cols).map(move |j| (i, j)))
                .filter_map(|(i, j)| match arr.cell(i, j) {
                    Ok(Val::Num(n)) => Some(n),
                    Ok(Val::Bool(b)) if logicals => Some(f64::from(u8::from(b))),
                    _ => None,
                })
                .collect(),
        )
    }

    /// A function call after its `(`.
    pub(super) fn a_call(&mut self, name: &str) -> Option<Arr> {
        let name = base_name(name).to_string();
        match name.as_str() {
            "SEQUENCE" | "FILTER" | "SORT" | "SORTBY" | "UNIQUE" | "TRANSPOSE" => {
                let args = self.a_args()?;
                self.array_function(&name, args)
            }
            n if SHAPE_FNS.contains(&n) => {
                let args = self.a_args()?;
                self.shape_function(&name, &args)
            }
            "XLOOKUP" => {
                let Some(args) = self.criteria_args() else {
                    self.note("XLOOKUP: arguments not understood");
                    return None;
                };
                let hit = self.xlookup_hit(&name, &args);
                // An array does not tell why an element is an error: only where the call is all there
                // is, that it surely finds nothing is kept for the formula.
                self.missed &= is_lone_xlookup(self.tokens);
                match hit? {
                    super::xlookup::XHit::Value(v) => Some(Arr::scalar(v)),
                    super::xlookup::XHit::Line { ret, vertical, i } => {
                        let (rows, cols, at) = if vertical {
                            (1, ret.cols, (i, 0))
                        } else {
                            (ret.rows, 1, (0, i))
                        };
                        let mut cells = Vec::with_capacity(rows * cols);
                        for k in 0..rows * cols {
                            let (dr, dc) = if vertical { (at.0, k) } else { (k, at.1) };
                            cells.push(self.catch(|p| p.cell_at(&ret, dr, dc).ok())?);
                        }
                        Some(Arr::from_cells(rows, cols, cells))
                    }
                }
            }
            "IF" => {
                let args = self.a_args()?;
                self.a_if(args)
            }
            "IFERROR" | "IFNA" => {
                let args = self.a_args()?;
                self.a_iferror(name == "IFNA", args)
            }
            n if ELEMENTWISE.contains(&n) => {
                let args = self.a_args()?;
                self.lift(&name, args)
            }
            "ROW" | "COLUMN" => self.places(&name),
            n if IS_FNS.contains(&n) => {
                let args = self.a_args()?;
                self.lift_is(&name, args)
            }
            _ => self.scalar_call(),
        }
    }

    /// The call whose name and `(` were just read, evaluated by the scalar parser.
    fn scalar_call(&mut self) -> Option<Arr> {
        let start = self.pos.checked_sub(2)?;
        let mut depth = 1usize;
        let mut end = self.pos;
        while let Some(t) = self.tokens.get(end) {
            match t {
                Token::LParen => depth += 1,
                Token::RParen => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            end += 1;
        }
        if depth != 0 {
            self.note("unbalanced parentheses");
            return None;
        }
        let all = self.tokens;
        let call = &all[start..=end];
        self.tokens = call;
        self.pos = 0;
        let v = self.parse_expression();
        let read = self.pos == call.len();
        self.tokens = all;
        self.pos = end + 1;
        if !read {
            self.note("could not read the whole formula");
            return None;
        }
        v.map(Arr::scalar)
    }

    /// Arguments as arrays (`None` for an empty one), through the closing `)`.
    fn a_args(&mut self) -> Option<Vec<Option<Arr>>> {
        let mut out = Vec::new();
        if self.peek() == Some(&Token::RParen) {
            self.pos += 1;
            return Some(out);
        }
        loop {
            if matches!(self.peek(), Some(Token::Comma | Token::RParen)) {
                out.push(None);
            } else {
                out.push(Some(self.a_cmp()?));
            }
            match self.next_token() {
                Some(Token::Comma) => {}
                Some(Token::RParen) => return Some(out),
                _ => {
                    self.note("arguments not understood");
                    return None;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "evaluator_spill_tests.rs"]
mod tests;
