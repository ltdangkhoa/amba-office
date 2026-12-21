//! Structured references read as cell references for the recalculation and for the values
//! the viewer computes: `[@Qty]`, `[[#This Row],[Qty]]` and `Table1[[#This Row],Qty]` become
//! the cell of that column in the formula's row; `Table1[Qty]`, `[Qty]`,
//! `Table1[[#Data],[A]:[B]]` and `Table1[]` the column's (or table's) data rows;
//! `#Headers`, `#Totals`, `#All` and the pairs `#Headers,#Data` / `#Data,#Totals` their rows.
//! Unqualified forms belong to the table holding the formula's cell; table and column names
//! match without regard to case, with `'` escapes (`'[`, `']`, `'#`, `''`) in column names.
//! Ranges come from the table parts as they are when the formulas are evaluated, so a table
//! grown by `add_table_row` or `expand_table` is read at its new size. Forms it cannot place
//! (an unknown column, `[@Qty]` outside the data rows, a table without a totals row asked
//! for `#Totals`) are left as they are, so the formula keeps its cached value as before.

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

    /// A table as the viewer reads it ([`super::view::LayoutTable`]) on `sheet`.
    pub fn from_layout(sheet: &str, t: &super::view::LayoutTable) -> Self {
        let r = &t.range;
        Self {
            sheet: sheet.to_string(),
            names: vec![t.name.clone()],
            range: [r.first_row, r.first_col, r.last_row, r.last_col],
            header_rows: t.header_rows.min(1),
            totals_rows: t.totals_rows.min(1),
            columns: t.columns.iter().map(|c| c.to_lowercase()).collect(),
        }
    }

    fn data_rows(&self) -> Option<(u32, u32)> {
        let first = self.range[0] + self.header_rows;
        let last = self.range[2].checked_sub(self.totals_rows)?;
        (first <= last).then_some((first, last))
    }

    pub(super) fn contains(&self, row: u32, col: u32) -> bool {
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

/// The row areas a bracket group names: `#Headers`, `#Data`, `#Totals`, `#All`, `#This Row`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Areas {
    headers: bool,
    data: bool,
    totals: bool,
    all: bool,
    this_row: bool,
}

/// What a bracket group selects: its row areas and its column names (lower-cased; one, two
/// for a `:` span, none for the whole width). `None` for a form this does not place.
fn read_group(group: &str) -> Option<(Areas, Vec<String>)> {
    let chars: Vec<char> = group.chars().collect();
    let inner: String = chars.get(1..chars.len().checked_sub(1)?)?.iter().collect();
    let mut inner = inner.trim().to_string();
    let mut areas = Areas::default();
    if let Some(rest) = inner.strip_prefix('@') {
        areas.this_row = true;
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
        // `'#` escapes a column name starting with `#`; a bare `#` starts a special item.
        if let Some(special) = item.strip_prefix('#') {
            let flag = match special.trim().to_lowercase().as_str() {
                "this row" => &mut areas.this_row,
                "data" => &mut areas.data,
                "headers" => &mut areas.headers,
                "totals" => &mut areas.totals,
                "all" => &mut areas.all,
                _ => return None,
            };
            *flag = true;
        } else {
            cols.push(unescape(&item).to_lowercase());
        }
    }
    // A span joins exactly two columns; more items than that is a form not placed here.
    if cols.len() > 2 || (cols.len() == 2) != (spans == 1) || spans > 1 {
        return None;
    }
    Some((areas, cols))
}

/// The rows (first, last; 0-based) `areas` of `table` select from `row`. Excel allows
/// `#This Row` alone, `#All` alone, and `#Headers`/`#Data`/`#Totals` alone or as the
/// adjacent pairs `#Headers,#Data` and `#Data,#Totals`.
fn area_rows(table: &TableRefs, areas: Areas, row: u32) -> Option<(u32, u32)> {
    let [top, _, bottom, _] = table.range;
    let header = (table.header_rows > 0).then_some(top);
    let totals = (table.totals_rows > 0).then_some(bottom);
    let data = table.data_rows();
    let Areas {
        headers,
        data: d,
        totals: t,
        all,
        this_row,
    } = areas;
    let single = |x: Option<u32>| x.map(|r| (r, r));
    match (this_row, all, headers, d, t) {
        (true, false, false, false, false) => {
            let (d0, d1) = data?;
            (d0..=d1).contains(&row).then_some((row, row))
        }
        (false, true, false, false, false) => Some((top, bottom)),
        (false, false, false, _, false) => data,
        (false, false, true, false, false) => single(header),
        (false, false, false, false, true) => single(totals),
        (false, false, true, true, false) => Some((header?, data?.1)),
        (false, false, false, true, true) => Some((data?.0, totals?)),
        _ => None,
    }
}

fn quote_sheet(name: &str) -> String {
    format!("'{}'!", name.replace('\'', "''"))
}

/// The cells `group` of `table` selects from cell (`row`, `col`) of `sheet`, as A1 text.
/// With `abs`, as absolute references (`$B$2:$B$5`; `$B5` for a this-row form).
fn place(table: &TableRefs, group: &str, sheet: &str, row: u32, abs: bool) -> Option<String> {
    let (areas, cols) = read_group(group)?;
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
    let (r0, r1) = area_rows(table, areas, row)?;
    let col_at = |i: usize| table.range[1] + i as u32;
    let prefix = if table.sheet.eq_ignore_ascii_case(sheet) {
        String::new()
    } else if abs {
        format!("{}!", crate::verifier::refs::quote_sheet(&table.sheet))
    } else {
        quote_sheet(&table.sheet)
    };
    let name = |r: u32, c: u32| {
        let n = cell_name(r, c);
        if !abs {
            return n;
        }
        let k = n.find(|ch: char| ch.is_ascii_digit()).unwrap_or(n.len());
        let row_mark = if areas.this_row { "" } else { "$" };
        format!("${}{row_mark}{}", &n[..k], &n[k..])
    };
    let a = name(r0, col_at(c0));
    let b = name(r1, col_at(c1));
    Some(if a == b {
        format!("{prefix}{a}")
    } else {
        format!("{prefix}{a}:{b}")
    })
}

/// `formula` of cell (`row`, `col`) on `sheet` with the structured references it can place
/// written as cell references (see the module docs). Text without `[` comes back as is.
pub fn resolve(formula: &str, sheet: &str, row: u32, col: u32, tables: &[TableRefs]) -> String {
    resolve_with(formula, sheet, row, col, tables, false)
}

/// [`resolve`] writing absolute references (`$B$2:$B$5`, a this-row form `$B5`), as Excel's
/// Convert to Range does.
pub fn resolve_absolute(
    formula: &str,
    sheet: &str,
    row: u32,
    col: u32,
    tables: &[TableRefs],
) -> String {
    resolve_with(formula, sheet, row, col, tables, true)
}

fn resolve_with(
    formula: &str,
    sheet: &str,
    row: u32,
    col: u32,
    tables: &[TableRefs],
    abs: bool,
) -> String {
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
                match table.and_then(|t| place(t, &group, sheet, row, abs)) {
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
                .and_then(|t| place(t, &group, sheet, row, abs))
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
        // An unknown column: left as is.
        assert_eq!(at("[@Nope]+1", 2), "[@Nope]+1");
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

    #[test]
    fn row_areas_become_their_rows() {
        let t = [sales()];
        let at = |f: &str| resolve(f, "Ledger", 9, 9, &t);
        // Header row 1 (0), data rows 2..=4, totals row 5.
        assert_eq!(at("Sales[#Totals]"), "A5:D5");
        assert_eq!(at("Sales[[#Totals],[Qty]]"), "B5");
        assert_eq!(at("SUM(Sales[[#All],[Qty]])"), "SUM(B1:B5)");
        assert_eq!(at("Sales[#All]"), "A1:D5");
        assert_eq!(at("Sales[[#Headers],[Product]]"), "A1");
        assert_eq!(at("Sales[[#Headers],[#Data],[Qty]]"), "B1:B4");
        assert_eq!(at("Sales[[#Data],[#Totals],[Qty]]"), "B2:B5");
        assert_eq!(at("Sales[[#Data],[Qty]]"), "B2:B4");
        // Pairs Excel refuses stay as they are.
        assert_eq!(
            at("Sales[[#Headers],[#Totals]]"),
            "Sales[[#Headers],[#Totals]]"
        );
        // No totals row: `#Totals` is not placed.
        let mut bare = sales();
        bare.totals_rows = 0;
        assert_eq!(
            resolve("Sales[#Totals]", "Ledger", 9, 9, &[bare]),
            "Sales[#Totals]"
        );
    }

    #[test]
    fn vietnamese_and_escaped_column_names() {
        // `Bảng` on S!B2:E8: header 2, data 3..=7, totals 8.
        let t = [TableRefs {
            sheet: "S".into(),
            names: vec!["Bảng".into()],
            range: [1, 1, 7, 4],
            header_rows: 1,
            totals_rows: 1,
            columns: vec!["số".into(), "giá trị".into(), "a[1]".into(), "#mã".into()],
        }];
        let at = |f: &str, row: u32, col: u32| resolve(f, "S", row, col, &t);
        assert_eq!(at("SUBTOTAL(109,[Giá trị])", 7, 2), "SUBTOTAL(109,C3:C7)");
        assert_eq!(
            at("SUBTOTAL(109,bảng[GIÁ TRỊ])", 7, 2),
            "SUBTOTAL(109,C3:C7)"
        );
        assert_eq!(at("[@Số]*2", 3, 2), "B4*2");
        assert_eq!(at("[[#This Row],Số]*2", 3, 2), "B4*2");
        assert_eq!(at("Bảng[@[Giá trị]]", 4, 2), "C5");
        assert_eq!(at("Bảng[[#This Row],[Giá trị]]", 4, 2), "C5");
        assert_eq!(at("[@[a'[1']]]+[@['#mã]]", 2, 4), "D3+E3");
        assert_eq!(at("SUM(Bảng[[#Data],[Số]])", 0, 0), "SUM(B3:B7)");
    }
}
