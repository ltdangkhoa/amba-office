//! Structured references read as cell references for the recalculation: `[@Qty]`,
//! `[[#This Row],[Qty]]` and `Table1[[#This Row],Qty]` become the cell of that column in the
//! formula's row; `Table1[Qty]`, `[Qty]`, `Table1[[#Data],[A]:[B]]` and `Table1[]` the
//! column's (or table's) data rows. The evaluator then computes calculated columns and the
//! formulas that sum a table. Forms it cannot place (`#All`, `#Headers`, `#Totals`, an
//! unknown column, `[@Qty]` outside the data rows) are left as they are, so the formula
//! keeps its cached value as before.

use super::cell_name;

/// A table as the recalculation places its references.
#[derive(Clone, Debug, PartialEq)]
pub struct TableRefs {
    /// The sheet the table is on.
    pub sheet: String,
    /// `displayName` and `name`.
    pub names: Vec<String>,
    /// First row, first column, last row, last column, 0-based.
    pub range: [u32; 4],
    /// Header rows (0 or 1).
    pub header_rows: u32,
    /// Totals rows (0 or 1).
    pub totals_rows: u32,
    /// Column names, lower-cased.
    pub columns: Vec<String>,
}

impl TableRefs {
    /// A table part's root element read as [`TableRefs`] on `sheet`.
    pub fn parse(sheet: &str, t: &crate::verifier::xml::El) -> Option<Self> {
        let (a, b) = super::parse_range(t.get("ref")?).ok()?;
        let count = |k: &str, d: u32| {
            t.get(k)
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(d)
                .min(1)
        };
        let columns = t
            .child("tableColumns")
            .map(|c| {
                c.els()
                    .filter(|e| e.local() == "tableColumn")
                    .map(|e| e.get("name").unwrap_or_default().to_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            sheet: sheet.to_string(),
            names: ["displayName", "name"]
                .iter()
                .filter_map(|k| t.get(k).map(String::from))
                .collect(),
            range: [a.row, a.col, b.row, b.col],
            header_rows: count("headerRowCount", 1),
            totals_rows: count("totalsRowCount", 0),
            columns,
        })
    }

    fn data_rows(&self) -> Option<(u32, u32)> {
        let first = self.range[0] + self.header_rows;
        let last = self.range[2].checked_sub(self.totals_rows)?;
        (first <= last).then_some((first, last))
    }

    fn contains(&self, row: u32, col: u32) -> bool {
        (self.range[0]..=self.range[2]).contains(&row)
            && (self.range[1]..=self.range[3]).contains(&col)
    }
}

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '\\')
}

/// Index just past the bracket group starting at `chars[i] == '['`.
fn group_end(chars: &[char], mut i: usize) -> usize {
    let mut depth = 0i32;
    while i < chars.len() {
        match chars[i] {
            '\'' => i += 1,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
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

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\'' {
            if let Some(n) = it.next() {
                out.push(n);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// What a bracket group selects: this row or the data rows, and its column names
/// (lower-cased; one, two for a `:` span, none for the whole width). `None` for a form this
/// does not place.
fn read_group(group: &str) -> Option<(bool, Vec<String>)> {
    let chars: Vec<char> = group.chars().collect();
    let inner: String = chars.get(1..chars.len().checked_sub(1)?)?.iter().collect();
    let mut inner = inner.trim().to_string();
    let mut this_row = false;
    if let Some(rest) = inner.strip_prefix('@') {
        this_row = true;
        inner = rest.trim().to_string();
    }
    let inner: Vec<char> = inner.chars().collect();
    let mut items: Vec<String> = vec![];
    let mut spans = 0;
    let mut i = 0;
    if !inner.contains(&'[') {
        let s: String = inner.iter().collect();
        if !s.trim().is_empty() {
            items.push(s.trim().to_string());
        }
    } else {
        while i < inner.len() {
            match inner[i] {
                '[' => {
                    let end = group_end(&inner, i);
                    items.push(
                        inner[i + 1..end.saturating_sub(1).max(i + 1)]
                            .iter()
                            .collect::<String>()
                            .trim()
                            .to_string(),
                    );
                    i = end;
                }
                ',' => i += 1,
                ':' => {
                    spans += 1;
                    i += 1;
                }
                c if c.is_whitespace() => i += 1,
                _ => {
                    let start = i;
                    while i < inner.len() && !matches!(inner[i], ',' | ':' | '[') {
                        if inner[i] == '\'' {
                            i += 1;
                        }
                        i += 1;
                    }
                    let item: String = inner[start..i.min(inner.len())].iter().collect();
                    items.push(item.trim().to_string());
                }
            }
        }
    }
    let mut cols = vec![];
    for item in items {
        if let Some(special) = item.strip_prefix('#') {
            match special.to_lowercase().as_str() {
                "this row" => this_row = true,
                "data" => {}
                _ => return None,
            }
        } else {
            cols.push(unescape(&item).to_lowercase());
        }
    }
    // A span joins exactly two columns; more items than that is a form not placed here.
    if cols.len() > 2 || (cols.len() == 2) != (spans == 1) || spans > 1 {
        return None;
    }
    Some((this_row, cols))
}

fn quote_sheet(name: &str) -> String {
    format!("'{}'!", name.replace('\'', "''"))
}

/// The cells `group` of `table` selects from cell (`row`, `col`) of `sheet`, as A1 text.
fn place(table: &TableRefs, group: &str, sheet: &str, row: u32) -> Option<String> {
    let (this_row, cols) = read_group(group)?;
    let index = |c: &String| table.columns.iter().position(|x| x == c);
    let (c0, c1) = match cols.as_slice() {
        [] => (0, table.columns.len().checked_sub(1)?),
        [a] => (index(a)?, index(a)?),
        [a, b] => {
            let (a, b) = (index(a)?, index(b)?);
            (a.min(b), a.max(b))
        }
        _ => return None,
    };
    let (d0, d1) = table.data_rows()?;
    let (r0, r1) = if this_row {
        if !(d0..=d1).contains(&row) {
            return None;
        }
        (row, row)
    } else {
        (d0, d1)
    };
    let col_at = |i: usize| table.range[1] + i as u32;
    let prefix = if table.sheet.eq_ignore_ascii_case(sheet) {
        String::new()
    } else {
        quote_sheet(&table.sheet)
    };
    let a = cell_name(r0, col_at(c0));
    let b = cell_name(r1, col_at(c1));
    Some(if a == b {
        format!("{prefix}{a}")
    } else {
        format!("{prefix}{a}:{b}")
    })
}

/// `formula` of cell (`row`, `col`) on `sheet` with the structured references it can place
/// written as cell references (see the module docs). Text without `[` comes back as is.
pub fn resolve(formula: &str, sheet: &str, row: u32, col: u32, tables: &[TableRefs]) -> String {
    if !formula.contains('[') || tables.is_empty() {
        return formula.to_string();
    }
    let here = tables
        .iter()
        .find(|t| t.sheet.eq_ignore_ascii_case(sheet) && t.contains(row, col));
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' || c == '\'' {
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == c {
                    if chars.get(i + 1) == Some(&c) {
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
        let prev_ident = i > 0 && ident_char(chars[i - 1]);
        if (c.is_alphabetic() || c == '_' || c == '\\') && !prev_ident {
            let start = i;
            while i < chars.len() && ident_char(chars[i]) {
                i += 1;
            }
            let name: String = chars[start..i].iter().collect();
            if chars.get(i) == Some(&'[') {
                let end = group_end(&chars, i);
                let group: String = chars[i..end].iter().collect();
                let table = tables
                    .iter()
                    .find(|t| t.names.iter().any(|n| n.eq_ignore_ascii_case(&name)));
                match table.and_then(|t| place(t, &group, sheet, row)) {
                    Some(a1) => out.push_str(&a1),
                    None => {
                        out.push_str(&name);
                        out.push_str(&group);
                    }
                }
                i = end;
            } else {
                out.push_str(&name);
            }
            continue;
        }
        if c == '[' {
            let end = group_end(&chars, i);
            let group: String = chars[i..end].iter().collect();
            let after = chars.get(end);
            // `[1]Sheet1!A1` is an external book index, not a column.
            let external = after.is_some_and(|a| ident_char(*a) || *a == '!' || *a == '\'');
            match here
                .filter(|_| !external)
                .and_then(|t| place(t, &group, sheet, row))
            {
                Some(a1) => out.push_str(&a1),
                None => out.push_str(&group),
            }
            i = end;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Sales` on Ledger A1:D5: header row 1, data rows 2..=4, totals row 5.
    fn sales() -> TableRefs {
        TableRefs {
            sheet: "Ledger".into(),
            names: vec!["Sales".into(), "Table1".into()],
            range: [0, 0, 4, 3],
            header_rows: 1,
            totals_rows: 1,
            columns: vec![
                "product".into(),
                "qty".into(),
                "unit price".into(),
                "amount".into(),
            ],
        }
    }

    #[test]
    fn this_row_references_become_the_same_row_cell() {
        let t = [sales()];
        let at = |f: &str, row: u32| resolve(f, "Ledger", row, 3, &t);
        assert_eq!(at("[@Qty]*[@[Unit price]]", 2), "B3*C3");
        assert_eq!(
            at("[[#This Row],Qty]*[[#This Row],[Unit price]]", 1),
            "B2*C2"
        );
        assert_eq!(at("Sales[[#This Row],[QTY]]*2", 3), "B4*2");
        assert_eq!(at("#REF!*[[#This Row],[Unit price]]", 1), "#REF!*C2");
        // Outside the data rows (the totals row): left as is.
        assert_eq!(at("[@Qty]", 4), "[@Qty]");
        // An unknown column, `#Totals`, `#All`, `#Headers`: left as is.
        assert_eq!(at("[@Nope]+Sales[#Totals]", 2), "[@Nope]+Sales[#Totals]");
        assert_eq!(
            at("SUM(Sales[[#All],[Qty]])", 2),
            "SUM(Sales[[#All],[Qty]])"
        );
        // Text and external books are not references.
        assert_eq!(at("\"[@Qty]\"&[1]Sheet1!A1", 2), "\"[@Qty]\"&[1]Sheet1!A1");
    }

    #[test]
    fn column_references_become_the_data_rows() {
        let t = [sales()];
        assert_eq!(
            resolve("SUBTOTAL(109,[Qty])", "Ledger", 4, 1, &t),
            "SUBTOTAL(109,B2:B4)"
        );
        assert_eq!(
            resolve(
                "SUM(Sales[Qty])+SUM(Sales[[#Data],[Qty]:[Unit price]])",
                "Ledger",
                9,
                9,
                &t
            ),
            "SUM(B2:B4)+SUM(B2:C4)"
        );
        assert_eq!(
            resolve("COUNTA(Sales[])", "Ledger", 9, 9, &t),
            "COUNTA(A2:D4)"
        );
        // From another sheet: with the table's sheet.
        assert_eq!(
            resolve("SUM(Sales[Qty])", "Sum'mary", 0, 0, &t),
            "SUM('Ledger'!B2:B4)"
        );
        // An unqualified group outside every table stays.
        assert_eq!(resolve("[@Qty]", "Ledger", 9, 9, &t), "[@Qty]");
    }
}
