//! A1 references and a small formula tokenizer for reference rewriting.
//!
//! Covers what in-place edits need: shifting references when rows/columns are inserted,
//! renaming sheets, and translating relative references (shared formulas).
//! Strings, structured references (`Table[Col]`), function names (`LOG10(`) and
//! defined names are left untouched.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRef {
    pub col: u32, // 0-based
    pub row: u32, // 0-based
    pub abs_col: bool,
    pub abs_row: bool,
}

pub fn col_to_letters(mut col: u32) -> String {
    let mut s = Vec::new();
    col += 1;
    while col > 0 {
        let r = ((col - 1) % 26) as u8;
        s.push(b'A' + r);
        col = (col - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

pub fn letters_to_col(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 3 {
        return None;
    }
    let mut n: u32 = 0;
    for b in s.bytes() {
        if !b.is_ascii_uppercase() {
            return None;
        }
        n = n * 26 + (b - b'A' + 1) as u32;
    }
    if n == 0 || n > 16384 {
        return None;
    }
    Some(n - 1)
}

pub fn parse_cell(s: &str) -> Option<CellRef> {
    let b = s.as_bytes();
    let mut i = 0;
    let abs_col = b.first() == Some(&b'$');
    if abs_col {
        i += 1;
    }
    let cs = i;
    while i < b.len() && b[i].is_ascii_alphabetic() {
        i += 1;
    }
    let col = letters_to_col(&s[cs..i].to_ascii_uppercase())?;
    let abs_row = b.get(i) == Some(&b'$');
    if abs_row {
        i += 1;
    }
    let rs = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i != b.len() || rs == i {
        return None;
    }
    let row: u32 = s[rs..i].parse().ok()?;
    if row == 0 || row > 1_048_576 {
        return None;
    }
    Some(CellRef {
        col,
        row: row - 1,
        abs_col,
        abs_row,
    })
}

pub fn fmt_cell(c: &CellRef) -> String {
    format!(
        "{}{}{}{}",
        if c.abs_col { "$" } else { "" },
        col_to_letters(c.col),
        if c.abs_row { "$" } else { "" },
        c.row + 1
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Col,
}

/// Structural edit applied to references on one sheet.
#[derive(Clone, Debug)]
pub enum RefEdit {
    /// Insert `n` rows/cols before 0-based index `at` on `sheet`.
    Insert {
        sheet: String,
        axis: Axis,
        at: u32,
        n: u32,
    },
    /// Rename a sheet everywhere.
    Rename { from: String, to: String },
    /// Translate relative refs by (drow, dcol) — used to expand shared formulas.
    Translate { drow: i64, dcol: i64 },
    /// Delete `n` rows/cols starting at 0-based index `at` on `sheet`. References entirely
    /// inside the deleted band become `#REF!`; ranges that cross it shrink (Excel semantics).
    Delete {
        sheet: String,
        axis: Axis,
        at: u32,
        n: u32,
    },
    /// Delete a sheet: every reference qualified with its name becomes `#REF!`.
    DeleteSheet { name: String },
    /// Grow every multi-row (multi-col) area on `sheet` that ends exactly at 0-based `last`
    /// on the axis by `n` — rows/cols appended right after a block (`append_rows`,
    /// like an Excel table growing). Nothing moves; single cells and areas that start at
    /// `last` (one row/col high) are unchanged.
    Extend {
        sheet: String,
        axis: Axis,
        last: u32,
        n: u32,
    },
    /// Cut and paste (Excel's move): the cells of `sheet` in `area` (0-based first row, first
    /// col, last row, last col) land on `to_sheet` shifted by (`drow`, `dcol`). A reference
    /// wholly inside the area follows it; one wholly inside the destination (and not the
    /// source) becomes `#REF!`; anything that only partly overlaps stays as it is.
    /// `absolute_only` limits that to references with `$` on both row and column (formulas
    /// anchored to their range: conditional formats, validations; see [`RefEdit::anchored`]).
    Move {
        sheet: String,
        area: [u32; 4],
        to_sheet: String,
        drow: i64,
        dcol: i64,
        absolute_only: bool,
    },
    /// Excel's Insert or Delete Cells with a shift: [`RefEdit::Insert`] (`delete: false`) or
    /// [`RefEdit::Delete`] (`delete: true`) of `n` rows (`axis: Row`, shift down or up) or
    /// columns (`axis: Col`, shift right or left) at `at` on `sheet`, limited to `band`, the
    /// first and last 0-based index on the other axis. A reference whose span on the other
    /// axis lies inside the band follows the row/column rule; any other reference stays as it
    /// is (Excel keeps a range the shift only partly moves).
    ShiftCells {
        sheet: String,
        axis: Axis,
        at: u32,
        n: u32,
        band: [u32; 2],
        delete: bool,
    },
}

impl RefEdit {
    /// The whole-row/column edit a [`RefEdit::ShiftCells`] applies inside its band.
    pub fn line(&self) -> Option<RefEdit> {
        match self {
            RefEdit::ShiftCells {
                sheet,
                axis,
                at,
                n,
                delete,
                ..
            } => Some(if *delete {
                RefEdit::Delete {
                    sheet: sheet.clone(),
                    axis: *axis,
                    at: *at,
                    n: *n,
                }
            } else {
                RefEdit::Insert {
                    sheet: sheet.clone(),
                    axis: *axis,
                    at: *at,
                    n: *n,
                }
            }),
            _ => None,
        }
    }

    /// For a [`RefEdit::ShiftCells`]: whether 0-based cell (`row`, `col`) is in its band.
    /// Always true for the other edits.
    pub fn in_band(&self, row: u32, col: u32) -> bool {
        match self {
            RefEdit::ShiftCells { axis, band, .. } => {
                let v = if *axis == Axis::Row { col } else { row };
                band[0] <= v && v <= band[1]
            }
            _ => true,
        }
    }

    /// The sheet whose own cells move (insert/delete), if any.
    pub fn edited_sheet(&self) -> Option<&str> {
        match self {
            RefEdit::Insert { sheet, .. }
            | RefEdit::Delete { sheet, .. }
            | RefEdit::Extend { sheet, .. }
            | RefEdit::ShiftCells { sheet, .. } => Some(sheet),
            _ => None,
        }
    }

    /// The edit for formulas whose relative references are anchored to a range (conditional
    /// formats, validations, table columns): a move follows only their absolute references.
    pub fn anchored(&self) -> RefEdit {
        match self {
            RefEdit::Move {
                sheet,
                area,
                to_sheet,
                drow,
                dcol,
                ..
            } => RefEdit::Move {
                sheet: sheet.clone(),
                area: *area,
                to_sheet: to_sheet.clone(),
                drow: *drow,
                dcol: *dcol,
                absolute_only: true,
            },
            e => e.clone(),
        }
    }
}

mod move_cells;
pub mod move_objects;

pub const REF_ERR: &str = "#REF!";

/// New index of a row/col after deleting `n` at `at`; `None` when it was deleted.
pub fn delete_index(i: u32, at: u32, n: u32) -> Option<u32> {
    if i < at {
        Some(i)
    } else if i >= at + n {
        Some(i - n)
    } else {
        None
    }
}

/// Position of an area endpoint (`B7`, `C`, `7`) on `axis`; `None` when it has none there.
fn axis_pos(p: &str, axis: Axis) -> Option<u32> {
    if let Some(c) = parse_cell(p) {
        return Some(if axis == Axis::Row { c.row } else { c.col });
    }
    match axis {
        Axis::Col => parse_col_only(p).map(|x| x.1),
        Axis::Row => parse_row_only(p).map(|x| x.1),
    }
}

/// The endpoint with its position on `axis` replaced by `v` (`$` kept).
fn axis_set(p: &str, axis: Axis, v: u32) -> String {
    if let Some(mut c) = parse_cell(p) {
        if axis == Axis::Row {
            c.row = v;
        } else {
            c.col = v;
        }
        return fmt_cell(&c);
    }
    let abs = p.starts_with('$');
    match axis {
        Axis::Col if parse_col_only(p).is_some() => {
            format!("{}{}", if abs { "$" } else { "" }, col_to_letters(v))
        }
        Axis::Row if parse_row_only(p).is_some() => {
            format!("{}{}", if abs { "$" } else { "" }, v + 1)
        }
        _ => p.to_string(),
    }
}

/// One area after [`RefEdit::Extend`] on its sheet.
fn extend_area(area: &str, axis: Axis, last: u32, n: u32) -> String {
    let parts: Vec<&str> = area.split(':').collect();
    let [a, b] = parts.as_slice() else {
        return area.to_string();
    };
    match (axis_pos(a, axis), axis_pos(b, axis)) {
        (Some(pa), Some(pb)) if pa.max(pb) == last && pa != pb => {
            if pb > pa {
                format!("{a}:{}", axis_set(b, axis, last + n))
            } else {
                format!("{}:{b}", axis_set(a, axis, last + n))
            }
        }
        _ => area.to_string(),
    }
}

/// One area (`A1`, `$B$2:$F$9`, `A:C`, `3:5`) after a row/col deletion on its sheet.
fn delete_area(area: &str, axis: Axis, at: u32, n: u32) -> String {
    let parts: Vec<&str> = area.split(':').collect();
    // (value on the axis, setter) per endpoint; endpoints not on this axis stay unchanged.
    let pos = |p: &str| axis_pos(p, axis);
    let set = |p: &str, v: u32| axis_set(p, axis, v);
    match parts.as_slice() {
        [one] => match pos(one) {
            Some(v) => match delete_index(v, at, n) {
                Some(nv) => set(one, nv),
                None => REF_ERR.to_string(),
            },
            None => one.to_string(),
        },
        [a, b] => match (pos(a), pos(b)) {
            (Some(lo), Some(hi)) => {
                let (lo, hi, swap) = if lo <= hi {
                    (lo, hi, false)
                } else {
                    (hi, lo, true)
                };
                if lo >= at && hi < at + n {
                    return REF_ERR.to_string();
                }
                let nlo = if lo >= at + n { lo - n } else { lo.min(at) };
                let nhi = if hi >= at + n {
                    hi - n
                } else if hi >= at {
                    at - 1
                } else {
                    hi
                };
                let (na, nb) = if swap { (nhi, nlo) } else { (nlo, nhi) };
                format!("{}:{}", set(a, na), set(b, nb))
            }
            _ => area.to_string(),
        },
        _ => area.to_string(),
    }
}

/// The (low, high) span of an area (`B7`, `A1:C9`, `C:E`, `3:5`) on `axis`; `None` when an
/// endpoint has no position there (a whole column on the row axis, a whole row on the column
/// axis) or the text is no area.
pub fn area_span(area: &str, axis: Axis) -> Option<(u32, u32)> {
    let parts: Vec<&str> = area.split(':').collect();
    let pos: Option<Vec<u32>> = match parts.as_slice() {
        [_] | [_, _] => parts.iter().map(|p| axis_pos(p, axis)).collect(),
        _ => None,
    };
    let pos = pos?;
    let (lo, hi) = (*pos.iter().min()?, *pos.iter().max()?);
    Some((lo, hi))
}

fn shift_cell(c: &mut CellRef, axis: Axis, at: u32, n: u32) {
    match axis {
        Axis::Row if c.row >= at => c.row += n,
        Axis::Col if c.col >= at => c.col += n,
        _ => {}
    }
}

/// Apply a structural edit to a range/cell token like `A1`, `$B$2:$F$9`, `A:A`, `3:3`.
/// `on_sheet` tells whether this token refers to the edited sheet.
pub fn edit_area(area: &str, edit: &RefEdit, on_sheet: bool) -> String {
    if let RefEdit::ShiftCells { axis, band, .. } = edit {
        let other = if *axis == Axis::Row {
            Axis::Col
        } else {
            Axis::Row
        };
        return match (on_sheet, area_span(area, other), edit.line()) {
            (true, Some((lo, hi)), Some(line)) if band[0] <= lo && hi <= band[1] => {
                edit_area(area, &line, true)
            }
            _ => area.to_string(),
        };
    }
    if let RefEdit::Delete { axis, at, n, .. } = edit {
        return if on_sheet {
            delete_area(area, *axis, *at, *n)
        } else {
            area.to_string()
        };
    }
    if let RefEdit::Extend { axis, last, n, .. } = edit {
        return if on_sheet {
            extend_area(area, *axis, *last, *n)
        } else {
            area.to_string()
        };
    }
    let parts: Vec<&str> = area.split(':').collect();
    let mut out = Vec::with_capacity(parts.len());
    for p in &parts {
        if let Some(mut c) = parse_cell(p) {
            match edit {
                RefEdit::Insert { axis, at, n, .. } if on_sheet => {
                    shift_cell(&mut c, *axis, *at, *n)
                }
                RefEdit::Translate { drow, dcol } => {
                    if !c.abs_row {
                        c.row = (c.row as i64 + drow).max(0) as u32;
                    }
                    if !c.abs_col {
                        c.col = (c.col as i64 + dcol).max(0) as u32;
                    }
                }
                _ => {}
            }
            out.push(fmt_cell(&c));
        } else if let Some((abs, col)) = parse_col_only(p) {
            let mut col = col;
            if let RefEdit::Insert {
                axis: Axis::Col,
                at,
                n,
                ..
            } = edit
            {
                if on_sheet && col >= *at {
                    col += n;
                }
            }
            out.push(format!(
                "{}{}",
                if abs { "$" } else { "" },
                col_to_letters(col)
            ));
        } else if let Some((abs, row)) = parse_row_only(p) {
            let mut row = row;
            if let RefEdit::Insert {
                axis: Axis::Row,
                at,
                n,
                ..
            } = edit
            {
                if on_sheet && row >= *at {
                    row += n;
                }
            }
            out.push(format!("{}{}", if abs { "$" } else { "" }, row + 1));
        } else {
            out.push(p.to_string());
        }
    }
    out.join(":")
}

fn parse_col_only(s: &str) -> Option<(bool, u32)> {
    let (abs, rest) = s.strip_prefix('$').map(|r| (true, r)).unwrap_or((false, s));
    Some((abs, letters_to_col(rest)?))
}
fn parse_row_only(s: &str) -> Option<(bool, u32)> {
    let (abs, rest) = s.strip_prefix('$').map(|r| (true, r)).unwrap_or((false, s));
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let r: u32 = rest.parse().ok()?;
    if r == 0 {
        return None;
    }
    Some((abs, r - 1))
}

/// Space-separated list of areas (`sqref`), always on the given sheet.
/// Areas a deletion removed entirely are dropped (the result may be empty).
pub fn edit_sqref(sqref: &str, edit: &RefEdit, on_sheet: bool) -> String {
    sqref
        .split_whitespace()
        .map(|a| edit_area(a, edit, on_sheet))
        .filter(|a| a != REF_ERR)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A conditional-format or validation formula on sheet `ctx` after `edit`. Its relative
/// references are written for the first cell of `sqref` (the range it is anchored to).
/// When a row/column deletion removes that cell, the formula is first moved to the cell that
/// becomes the new first cell, as Excel keeps the rule's meaning for the cells that remain;
/// otherwise its references follow the edit like any formula's ([`RefEdit::anchored`]).
pub fn edit_anchored_formula(formula: &str, sqref: &str, edit: &RefEdit, ctx: &str) -> String {
    let anchored = edit.anchored();
    let deletion = match edit {
        RefEdit::Delete { sheet, axis, at, n }
        | RefEdit::ShiftCells {
            sheet,
            axis,
            at,
            n,
            delete: true,
            ..
        } => Some((sheet, axis, at, n)),
        _ => None,
    };
    if let Some((sheet, axis, at, n)) = deletion {
        if sheet == ctx {
            if let Some((drow, dcol)) = deleted_anchor_shift(sqref, edit, *axis, *at, *n) {
                let moved = edit_formula(formula, &RefEdit::Translate { drow, dcol }, Some(ctx));
                return edit_formula(&moved, &anchored, Some(ctx));
            }
        }
    }
    edit_formula(formula, &anchored, Some(ctx))
}

/// (drow, dcol) from the first cell of `sqref` to the original position of the cell that
/// is the first one after the deletion; `None` when the first cell survives or nothing does.
fn deleted_anchor_shift(
    sqref: &str,
    edit: &RefEdit,
    axis: Axis,
    at: u32,
    n: u32,
) -> Option<(i64, i64)> {
    let first = |sq: &str| {
        sq.split_whitespace()
            .next()
            .and_then(|a| parse_cell(a.split(':').next()?))
    };
    let a = first(sqref)?;
    let pos = if axis == Axis::Row { a.row } else { a.col };
    if delete_index(pos, at, n).is_some() || !edit.in_band(a.row, a.col) {
        return None;
    }
    let b = first(&edit_sqref(sqref, edit, true))?;
    // Back to the position before the deletion: everything at or after `at` moved by -n (in
    // the band, for a shift of cells).
    let moved = edit.in_band(b.row, b.col);
    let orig = |v: u32, on: bool| if on && moved && v >= at { v + n } else { v };
    let (r0, c0) = (
        orig(b.row, axis == Axis::Row),
        orig(b.col, axis == Axis::Col),
    );
    Some((r0 as i64 - a.row as i64, c0 as i64 - a.col as i64))
}

pub fn quote_sheet(name: &str) -> String {
    let simple = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        && !name.chars().next().unwrap().is_ascii_digit()
        && parse_cell(name).is_none();
    if simple {
        name.to_string()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

/// Rewrite every reference in a formula (with or without leading `=`).
/// `ctx_sheet` is the sheet the formula lives on (None for defined names / charts, where
/// unqualified refs do not exist in practice).
pub fn edit_formula(formula: &str, edit: &RefEdit, ctx_sheet: Option<&str>) -> String {
    edit_formula_at(formula, edit, ctx_sheet, ctx_sheet)
}

/// [`edit_formula`] for a formula that a [`RefEdit::Move`] carries from sheet `from` to sheet
/// `home`: its references follow the move, and a reference that stays behind on another sheet
/// than `home` is qualified with its sheet.
pub fn move_formula(formula: &str, edit: &RefEdit, from: &str, home: &str) -> String {
    edit_formula_at(formula, edit, Some(from), Some(home))
}

fn edit_formula_at(
    formula: &str,
    edit: &RefEdit,
    ctx_sheet: Option<&str>,
    home: Option<&str>,
) -> String {
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // String literal
        if c == '"' {
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == '"' {
                    if i + 1 < chars.len() && chars[i + 1] == '"' {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            out.extend(&chars[start..i]);
            continue;
        }
        // Structured reference / external book index: copy bracket group verbatim
        if c == '[' {
            let start = i;
            i = after_brackets(&chars, i);
            out.extend(&chars[start..i]);
            continue;
        }
        // Quoted sheet name: 'Sheet Name'!REF
        if c == '\'' {
            let start = i;
            i += 1;
            let mut name = String::new();
            while i < chars.len() {
                if chars[i] == '\'' {
                    if i + 1 < chars.len() && chars[i + 1] == '\'' {
                        name.push('\'');
                        i += 2;
                        continue;
                    }
                    break;
                }
                name.push(chars[i]);
                i += 1;
            }
            i += 1; // closing quote
            if i < chars.len() && chars[i] == '!' {
                i += 1;
                let (area, next) = take_area(&chars, i);
                i = next;
                emit_qualified(&mut out, &name, &area, edit);
            } else {
                out.extend(&chars[start..i.min(chars.len())]);
            }
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' || c.is_ascii_digit() {
            // identifier-ish token
            let prev_ok = i == 0
                || !(chars[i - 1].is_alphanumeric() || chars[i - 1] == '_' || chars[i - 1] == '.');
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '$' | '.' | ':'))
            {
                i += 1;
            }
            let tok: String = chars[start..i].iter().collect();
            if !prev_ok {
                out.push_str(&tok);
                continue;
            }
            // Sheet-qualified unquoted: Sheet1!A1
            if i < chars.len() && chars[i] == '!' && !tok.contains(':') {
                i += 1;
                let (area, next) = take_area(&chars, i);
                i = next;
                emit_qualified(&mut out, &tok, &area, edit);
                continue;
            }
            // Function call
            if i < chars.len() && chars[i] == '(' {
                out.push_str(&tok);
                continue;
            }
            if is_area(&tok) && matches!(edit, RefEdit::Move { .. }) {
                out.push_str(&move_cells::unqualified(&tok, edit, ctx_sheet, home));
            } else if is_area(&tok) {
                let on = match (edit.edited_sheet(), ctx_sheet) {
                    (Some(sheet), Some(ctx)) => ctx == sheet,
                    _ => false,
                };
                out.push_str(&edit_area(&tok, edit, on));
            } else {
                out.push_str(&tok);
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Behind the bracket group that starts at `i` (`[Qty]`, `[[#This Row],[Low '[]]`, `[1]`), or the end
/// of the formula. In it an apostrophe stands before a bracket that belongs to a name.
fn after_brackets(chars: &[char], mut i: usize) -> usize {
    let mut depth = 0usize;
    while i < chars.len() {
        match chars[i] {
            '\'' => i += 1,
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

/// What stands behind `Sheet!`: an area, or a name of that sheet (`VAT_RATE`).
fn take_area(chars: &[char], mut i: usize) -> (String, usize) {
    let start = i;
    while i < chars.len()
        && (chars[i].is_alphanumeric()
            || matches!(chars[i], '$' | ':' | '#' | '!' | '_' | '.' | '\\' | '?'))
    {
        i += 1;
    }
    (chars[start..i].iter().collect(), i)
}

fn emit_qualified(out: &mut String, sheet: &str, area: &str, edit: &RefEdit) {
    if matches!(edit, RefEdit::Move { .. }) {
        out.push_str(&move_cells::qualified(sheet, area, edit));
        return;
    }
    let (name, on) = match edit {
        RefEdit::Rename { from, to } if sheet == from => (to.clone(), false),
        RefEdit::DeleteSheet { name } if name == sheet => {
            out.push_str(REF_ERR);
            return;
        }
        RefEdit::Insert { sheet: s, .. }
        | RefEdit::Delete { sheet: s, .. }
        | RefEdit::Extend { sheet: s, .. }
        | RefEdit::ShiftCells { sheet: s, .. } => (sheet.to_string(), s == sheet),
        _ => (sheet.to_string(), false),
    };
    // One word that is no cell is a name of the sheet, also when it reads like a column (`VAT`).
    let edited = if area.contains(':') || parse_cell(area).is_some() {
        edit_area(area, edit, on)
    } else {
        area.to_string()
    };
    if edited == REF_ERR {
        out.push_str(REF_ERR);
        return;
    }
    out.push_str(&quote_sheet(&name));
    out.push('!');
    out.push_str(&edited);
}

fn is_area(tok: &str) -> bool {
    let parts: Vec<&str> = tok.split(':').collect();
    if parts.len() > 2 || parts.iter().any(|p| p.is_empty()) {
        return false;
    }
    let all_cells = parts.iter().all(|p| parse_cell(p).is_some());
    let all_cols = parts.len() == 2 && parts.iter().all(|p| parse_col_only(p).is_some());
    let all_rows = parts.len() == 2 && parts.iter().all(|p| parse_row_only(p).is_some());
    all_cells || all_cols || all_rows
}

/// Light syntax check used by the verifier: balanced parens/quotes and no `#REF!`.
pub fn formula_looks_valid(f: &str) -> Result<(), String> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut in_sheet = false;
    let chars: Vec<char> = f.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' && !in_str && !in_sheet {
            i = after_brackets(&chars, i);
            continue;
        }
        match chars[i] {
            '"' if !in_sheet => in_str = !in_str,
            '\'' if !in_str => in_sheet = !in_sheet,
            '(' if !in_str && !in_sheet => depth += 1,
            ')' if !in_str && !in_sheet => {
                depth -= 1;
                if depth < 0 {
                    return Err("unbalanced )".into());
                }
            }
            _ => {}
        }
        i += 1;
    }
    if depth != 0 || in_str || in_sheet {
        return Err("unbalanced parens or quotes".into());
    }
    if f.contains("#REF!") {
        return Err("#REF!".into());
    }
    Ok(())
}

/// Sheet names a formula references explicitly.
pub fn referenced_sheets(formula: &str) -> Vec<String> {
    let mut names = Vec::new();
    let chars: Vec<char> = formula.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            i = after_brackets(&chars, i);
            continue;
        }
        if chars[i] == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += 1;
            }
            i += 1;
            continue;
        }
        if chars[i] == '\'' {
            let mut n = String::new();
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if i + 1 < chars.len() && chars[i + 1] == '\'' {
                        n.push('\'');
                        i += 2;
                        continue;
                    }
                    break;
                }
                n.push(chars[i]);
                i += 1;
            }
            i += 1;
            if i < chars.len() && chars[i] == '!' {
                names.push(n);
            }
            continue;
        }
        if chars[i].is_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.')) {
                i += 1;
            }
            if i < chars.len()
                && chars[i] == '!'
                && (start == 0 || !chars[start - 1].is_alphanumeric())
            {
                names.push(chars[start..i].iter().collect());
            }
            continue;
        }
        i += 1;
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ins_col(sheet: &str, at: &str) -> RefEdit {
        RefEdit::Insert {
            sheet: sheet.into(),
            axis: Axis::Col,
            at: letters_to_col(at).unwrap(),
            n: 1,
        }
    }
    #[test]
    fn shifts_columns_on_same_sheet() {
        let e = ins_col("Media Plan", "P");
        assert_eq!(
            edit_formula("SUM(D4:O4)", &e, Some("Media Plan")),
            "SUM(D4:O4)"
        );
        assert_eq!(
            edit_formula("SUM(D4:P4)", &e, Some("Media Plan")),
            "SUM(D4:Q4)"
        );
        assert_eq!(edit_formula("P12/2", &e, Some("Media Plan")), "Q12/2");
        assert_eq!(edit_formula("P12/2", &e, Some("Other")), "P12/2");
        assert_eq!(
            edit_formula(
                "SUMIF('Media Plan'!$A$4:$A$11,\"P4\",'Media Plan'!$P$4:$P$11)",
                &e,
                Some("Summary")
            ),
            "SUMIF('Media Plan'!$A$4:$A$11,\"P4\",'Media Plan'!$Q$4:$Q$11)"
        );
        assert_eq!(
            edit_formula("LOG10(P1)+Table1[Total]", &e, Some("Media Plan")),
            "LOG10(Q1)+Table1[Total]"
        );
    }
    #[test]
    fn renames_sheets() {
        let e = RefEdit::Rename {
            from: "P&L".into(),
            to: "Income Statement".into(),
        };
        assert_eq!(
            edit_formula("='P&L'!B9*2", &e, Some("Cash Flow")),
            "='Income Statement'!B9*2"
        );
        let e = RefEdit::Rename {
            from: "Data".into(),
            to: "Raw Data".into(),
        };
        assert_eq!(
            edit_formula("Data!A1+Data2!A1", &e, None),
            "'Raw Data'!A1+Data2!A1"
        );
    }
    /// `Inputs!VAT_RATE` is a name of the sheet, not column VAT.
    #[test]
    fn a_name_of_a_sheet_stays_when_columns_move() {
        let formula = "Inputs!VAT_RATE*A1+'Inputs'!VAT+Inputs!A.B1+Inputs!A2+SUM(Inputs!B:C)";
        assert_eq!(
            edit_formula(formula, &ins_col("Inputs", "A"), Some("S")),
            "Inputs!VAT_RATE*A1+Inputs!VAT+Inputs!A.B1+Inputs!B2+SUM(Inputs!C:D)"
        );
        let delete = RefEdit::Delete {
            sheet: "Inputs".into(),
            axis: Axis::Col,
            at: 0,
            n: 1,
        };
        assert_eq!(
            edit_formula("Inputs!VAT_RATE+Inputs!B2", &delete, Some("S")),
            "Inputs!VAT_RATE+Inputs!A2"
        );
        let gone = RefEdit::DeleteSheet {
            name: "Inputs".into(),
        };
        assert_eq!(
            edit_formula("Inputs!VAT_RATE*2", &gone, Some("S")),
            "#REF!*2"
        );
    }

    /// An apostrophe stands before a bracket that belongs to the name of a column.
    #[test]
    fn a_bracket_in_a_column_name_ends_no_group() {
        let row = RefEdit::Insert {
            sheet: "S".into(),
            axis: Axis::Row,
            at: 0,
            n: 1,
        };
        for (before, after) in [
            ("SUM(Sales[Low '[])+B5", "SUM(Sales[Low '[])+B6"),
            ("SUM(Sales[x'] A5])+B5", "SUM(Sales[x'] A5])+B6"),
            (
                "SUM(Sales[[#Data],[a'[ A5 ']]])+B5",
                "SUM(Sales[[#Data],[a'[ A5 ']]])+B6",
            ),
            ("SUM(Sales[It''s])+B5", "SUM(Sales[It''s])+B6"),
        ] {
            assert_eq!(edit_formula(before, &row, Some("S")), after);
            assert_eq!(formula_looks_valid(before), Ok(()), "{before}");
        }
        assert_eq!(
            referenced_sheets("SUM(Sales[Low '[])+Inputs!B5"),
            ["Inputs"]
        );
    }

    #[test]
    fn translate_relative() {
        let e = RefEdit::Translate { drow: 2, dcol: 1 };
        assert_eq!(edit_formula("A1+$B$1+C$3", &e, None), "B3+$B$1+D$3");
    }
}

#[cfg(test)]
mod array_suffix_tests {
    use super::*;
    #[test]
    fn array_range_suffix_follows_inserts() {
        let e = RefEdit::Insert {
            sheet: "Analysis".into(),
            axis: Axis::Row,
            at: 0,
            n: 2,
        };
        assert_eq!(
            edit_formula(
                "SUMIF(Ledger!B2:B201,A4:A7,Ledger!F2:F201){array,B4:B7}",
                &e,
                Some("Analysis")
            ),
            "SUMIF(Ledger!B2:B201,A6:A9,Ledger!F2:F201){array,B6:B9}"
        );
        assert_eq!(
            edit_formula("SalesTbl[[#This Row],[Qty]]*2", &e, Some("Analysis")),
            "SalesTbl[[#This Row],[Qty]]*2"
        );
    }
}

#[cfg(test)]
mod delete_tests {
    use super::*;
    fn del(axis: Axis, at: u32, n: u32) -> RefEdit {
        RefEdit::Delete {
            sheet: "S".into(),
            axis,
            at,
            n,
        }
    }
    #[test]
    fn deleting_rows_shrinks_and_breaks_references() {
        let e = del(Axis::Row, 2, 2); // rows 3..4
        assert_eq!(edit_formula("SUM(A1:A10)", &e, Some("S")), "SUM(A1:A8)");
        assert_eq!(edit_formula("A3+A5+A2", &e, Some("S")), "#REF!+A3+A2");
        assert_eq!(edit_formula("SUM(A3:A4)", &e, Some("S")), "SUM(#REF!)");
        assert_eq!(edit_formula("SUM(A4:A9)", &e, Some("S")), "SUM(A3:A7)");
        assert_eq!(
            edit_formula("S!B6+'Other'!B6", &e, Some("X")),
            "S!B4+Other!B6"
        );
        assert_eq!(edit_formula("A5", &e, Some("Other")), "A5");
        assert_eq!(edit_formula("SUM(B:B)", &e, Some("S")), "SUM(B:B)");
        assert_eq!(edit_sqref("A1:C10 A3:B4 E3", &e, true), "A1:C8");
    }
    #[test]
    fn deleting_columns_and_sheets() {
        let e = del(Axis::Col, 1, 1); // column B
        assert_eq!(
            edit_formula("SUM(A1:D1)+C2", &e, Some("S")),
            "SUM(A1:C1)+B2"
        );
        assert_eq!(
            edit_formula("SUM(B:B)+SUM(A:C)", &e, Some("S")),
            "SUM(#REF!)+SUM(A:B)"
        );
        let d = RefEdit::DeleteSheet {
            name: "Data".into(),
        };
        assert_eq!(
            edit_formula("Data!A1+'Data 2'!A1", &d, Some("S")),
            "#REF!+'Data 2'!A1"
        );
    }
}

#[cfg(test)]
mod extend_tests {
    use super::*;
    #[test]
    fn extending_grows_areas_that_end_at_the_last_row() {
        let e = RefEdit::Extend {
            sheet: "S".into(),
            axis: Axis::Row,
            last: 20,
            n: 2,
        }; // row 21
        assert_eq!(edit_formula("SUM(D2:D21)", &e, Some("S")), "SUM(D2:D23)");
        assert_eq!(
            edit_formula("SUM($D$2:$D$21)+D21+SUM(A21:E21)", &e, Some("S")),
            "SUM($D$2:$D$23)+D21+SUM(A21:E21)"
        );
        assert_eq!(
            edit_formula("SUM(D2:D20)+SUM(D21:D2)", &e, Some("S")),
            "SUM(D2:D20)+SUM(D23:D2)"
        );
        assert_eq!(
            edit_formula("SUM('S'!D2:D21)+SUM(T!D2:D21)", &e, Some("X")),
            "SUM(S!D2:D23)+SUM(T!D2:D21)"
        );
        assert_eq!(
            edit_formula("SUM(D2:D21)", &e, Some("Other")),
            "SUM(D2:D21)"
        );
        assert_eq!(
            edit_formula("SUM(D:D)+SUM(2:21)", &e, Some("S")),
            "SUM(D:D)+SUM(2:23)"
        );
        assert_eq!(
            edit_sqref("A1:E21 F21 B5:B21", &e, true),
            "A1:E23 F21 B5:B23"
        );
    }
}

#[cfg(test)]
mod anchored_tests {
    use super::*;
    #[test]
    fn anchored_formulas_follow_the_first_cell_of_their_range() {
        let del = |axis, at| RefEdit::Delete {
            sheet: "S".into(),
            axis,
            at,
            n: 1,
        };
        let ins = RefEdit::Insert {
            sheet: "S".into(),
            axis: Axis::Row,
            at: 2,
            n: 1,
        };
        // Rows inserted above: the range and its formula move together.
        assert_eq!(
            edit_anchored_formula("B4=\"V\"", "B4:G31", &ins, "S"),
            "B5=\"V\""
        );
        // The first row or column is deleted: the next one becomes the first, the formula
        // keeps its relative references; an absolute one into the deleted band still breaks.
        assert_eq!(
            edit_anchored_formula("B4=\"V\"", "B4:G31", &del(Axis::Row, 3), "S"),
            "B4=\"V\""
        );
        assert_eq!(
            edit_anchored_formula("C4>0", "B4:G31", &del(Axis::Col, 1), "S"),
            "C4>0"
        );
        assert_eq!(
            edit_anchored_formula("B4>$A$4", "B4:G31", &del(Axis::Row, 3), "S"),
            "B4>#REF!"
        );
        assert!(
            edit_anchored_formula("$B4>0", "B4:G31", &del(Axis::Col, 1), "S").contains("#REF!")
        );
        // A deletion below the first row is an ordinary edit.
        assert_eq!(
            edit_anchored_formula("B4+B9", "B4:G31", &del(Axis::Row, 5), "S"),
            "B4+B8"
        );
        // A list on another sheet follows that sheet's edits; other sheets' edits leave it.
        let other = RefEdit::Insert {
            sheet: "Danh mục".into(),
            axis: Axis::Row,
            at: 4,
            n: 1,
        };
        assert_eq!(
            edit_anchored_formula("'Danh mục'!$A$2:$A$9", "B9:B14", &other, "S"),
            "'Danh mục'!$A$2:$A$10"
        );
        assert_eq!(
            edit_anchored_formula("$A$2:$A$9", "B9:B14", &other, "S"),
            "$A$2:$A$9"
        );
    }
}
