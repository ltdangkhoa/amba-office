//! Structured references (`Table1[Qty]`, `Table1[[#This Row],[Qty]]`, `[@Qty]`) in formula
//! text. When columns of a table are deleted, Excel turns every structured
//! reference that names one of them into `#REF!`; when the whole table goes, every reference
//! to the table does. Other references are left byte for byte.

use crate::verifier::refs::REF_ERR;

/// What a deletion removed from one table.
pub struct DeadColumns<'a> {
    /// The table's names (`displayName` and `name`), compared ignoring case.
    pub table: &'a [String],
    /// Deleted column names, lower-cased.
    pub columns: &'a [String],
    /// The whole table is gone.
    pub whole: bool,
}

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '\\')
}

/// Index just past the bracket group that starts at `chars[i] == '['` (an apostrophe escapes
/// the next character inside a column name).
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

/// The column names a bracket group (outer brackets included) refers to, lower-cased.
pub fn group_columns(group: &str) -> Vec<String> {
    let chars: Vec<char> = group.chars().collect();
    if chars.len() < 2 {
        return vec![];
    }
    let inner = &chars[1..chars.len() - 1];
    let name = |s: &str| -> Option<String> {
        let s = s.trim();
        let s = s.strip_prefix('@').unwrap_or(s).trim();
        (!s.is_empty() && !s.starts_with('#')).then(|| unescape(s).to_lowercase())
    };
    if !inner.contains(&'[') {
        return name(&inner.iter().collect::<String>())
            .into_iter()
            .collect();
    }
    // Items are `[...]` groups or, as some writers emit (`[[#This Row],Qty]`, the 2007 form
    // of `[@Qty]`), bare names, separated by `,` or `:`.
    let mut out = vec![];
    let mut i = 0;
    while i < inner.len() {
        match inner[i] {
            '[' => {
                let end = group_end(inner, i);
                let item: String = inner[i + 1..end.saturating_sub(1).max(i + 1)]
                    .iter()
                    .collect();
                out.extend(name(&item));
                i = end;
            }
            ',' | ':' => i += 1,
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
                out.extend(name(&item));
            }
        }
    }
    out
}

/// `formula` with every structured reference to a deleted column (or to a deleted table) of
/// `dead` turned into `#REF!`. `bare` also checks unqualified references (`[@Qty]`), which
/// only formulas inside the table itself use.
pub fn kill_dead_columns(formula: &str, dead: &DeadColumns, bare: bool) -> String {
    if !formula.contains('[') {
        return formula.to_string();
    }
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len());
    let is_table = |n: &str| dead.table.iter().any(|t| t.eq_ignore_ascii_case(n));
    let hits = |group: &str| {
        dead.whole || {
            let cols = group_columns(group);
            cols.iter().any(|c| dead.columns.contains(c))
        }
    };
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
                if is_table(&name) && hits(&group) {
                    out.push_str(REF_ERR);
                } else {
                    out.push_str(&name);
                    out.push_str(&group);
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
            if bare && !external && hits(&group) {
                out.push_str(REF_ERR);
            } else {
                out.push_str(&group);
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

    fn dead<'a>(t: &'a [String], c: &'a [String]) -> DeadColumns<'a> {
        DeadColumns {
            table: t,
            columns: c,
            whole: false,
        }
    }

    #[test]
    fn group_columns_reads_every_form() {
        assert_eq!(group_columns("[Qty]"), vec!["qty"]);
        assert_eq!(group_columns("[@Qty]"), vec!["qty"]);
        assert_eq!(group_columns("[#Totals]"), Vec::<String>::new());
        assert_eq!(group_columns("[]"), Vec::<String>::new());
        assert_eq!(
            group_columns("[[#This Row],[Unit price]]"),
            vec!["unit price"]
        );
        assert_eq!(group_columns("[[#Data],[A]:[B]]"), vec!["a", "b"]);
        assert_eq!(group_columns("[@[Đơn giá]]"), vec!["đơn giá"]);
        assert_eq!(group_columns("[Col']x]"), vec!["col]x"]);
        // The 2007 form of `[@Qty]` some writers emit (rust_xlsxwriter): a bare name item.
        assert_eq!(group_columns("[[#This Row],Qty]"), vec!["qty"]);
        assert_eq!(
            group_columns("[[#This Row], Unit price ]"),
            vec!["unit price"]
        );
        assert_eq!(group_columns("[[#Data],A:[B]]"), vec!["a", "b"]);
        assert_eq!(group_columns("[[#This Row],[Qty]]"), vec!["qty"]);
    }

    #[test]
    fn deleted_columns_become_ref_errors_like_excel() {
        let t = vec!["SalesTbl".to_string()];
        let c = vec!["qty".to_string()];
        let d = dead(&t, &c);
        assert_eq!(
            kill_dead_columns("SUM(SalesTbl[Qty])+SUM(SalesTbl[Amount])", &d, false),
            "SUM(#REF!)+SUM(SalesTbl[Amount])"
        );
        assert_eq!(
            kill_dead_columns(
                "salestbl[[#This Row],[QTY]]*SalesTbl[[#This Row],[Unit price]]",
                &d,
                false
            ),
            "#REF!*SalesTbl[[#This Row],[Unit price]]"
        );
        assert_eq!(
            kill_dead_columns("SUM(Other[Qty])&\"SalesTbl[Qty]\"", &d, false),
            "SUM(Other[Qty])&\"SalesTbl[Qty]\""
        );
        assert_eq!(kill_dead_columns("[@Qty]*2", &d, false), "[@Qty]*2");
        assert_eq!(kill_dead_columns("[@Qty]*2", &d, true), "#REF!*2");
        assert_eq!(kill_dead_columns("[1]Sheet1!A1", &d, true), "[1]Sheet1!A1");
        // The 2007 `[#This Row],` form, unqualified (inside the table) and qualified.
        assert_eq!(
            kill_dead_columns("[[#This Row],Qty]*[[#This Row],[Unit price]]", &d, true),
            "#REF!*[[#This Row],[Unit price]]"
        );
        assert_eq!(
            kill_dead_columns("[[#This Row],Qty]*2", &d, false),
            "[[#This Row],Qty]*2"
        );
        assert_eq!(
            kill_dead_columns("SalesTbl[[#This Row],Qty]*2", &d, false),
            "#REF!*2"
        );
        assert_eq!(
            kill_dead_columns("[[#This Row],Amount]*2", &d, true),
            "[[#This Row],Amount]*2"
        );
        assert_eq!(
            kill_dead_columns("SUBTOTAL(109,SalesTbl[Qty])", &d, false),
            "SUBTOTAL(109,#REF!)"
        );
        let all = DeadColumns {
            table: &t,
            columns: &[],
            whole: true,
        };
        assert_eq!(
            kill_dead_columns("COUNTA(SalesTbl[])+'My Sheet'!A1", &all, false),
            "COUNTA(#REF!)+'My Sheet'!A1"
        );
    }
}
