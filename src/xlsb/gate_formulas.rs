//! The `.xlsb` save gate's independent reader ([`super::verify_save`], point 5): calamine
//! reads the edited cells and formulas as the twin has them.

use super::*;
use crate::gate_bin::calamine_number;

/// Formula text compared loosely: no `=`, spaces or `$`, upper case, and cell references
/// left out. calamine (0.26) reads the relative flags of a BIFF12 area as part of its
/// column, so only the functions, operators and constants are compared; the values it reads
/// are compared exactly. Sheet names (quoted or not) drop out with the references, and
/// calamine's `#InvalidWorkSheet!` prefix for a deleted sheet's `#REF!` drops out too, and
/// so does the sheet in front of a 3D `#REF!` (one reader writes `Data!#REF!`, the other
/// a bare `#REF!`).
pub(super) fn loose(f: &str) -> String {
    let text: String = f
        .trim_start_matches('=')
        .replace("#InvalidWorkSheet!", "")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '$' && *c != '\'')
        .flat_map(char::to_uppercase)
        .collect();
    let text = bare_ref_errors(&text);
    let is_ref = |t: &str| {
        let letters = t.chars().take_while(char::is_ascii_alphabetic).count();
        (1..=3).contains(&letters)
            && t.len() > letters
            && t[letters..].chars().all(|c| c.is_ascii_digit())
    };
    let mut out = String::new();
    let mut token = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
            token.push(c);
            continue;
        }
        if !is_ref(&token) {
            out.push_str(&token);
        }
        token.clear();
        if c != ' ' {
            out.push(c);
        }
    }
    out
}

/// `Sheet!#REF!` as `#REF!`: the sheet name runs back from the `!` to the previous
/// operator, comma or parenthesis (spaces and quotes are already gone).
pub(super) fn bare_ref_errors(text: &str) -> String {
    const ERR: &str = "!#REF!";
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(ERR) {
        let head = &rest[..at];
        let start = head
            .char_indices()
            .rev()
            .find(|&(_, c)| "+-*/^&=<>(),;:{}%".contains(c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        out.push_str(&head[..start]);
        out.push_str("#REF!");
        rest = &rest[at + ERR.len()..];
    }
    out.push_str(rest);
    out
}

pub(super) fn calamine_check(
    original: &[u8],
    edited_xlsx: &[u8],
    out: &[u8],
    scope: &EditScope,
    r: &mut BinReport,
) {
    let Ok(mut book) = Xlsb::new(Cursor::new(out.to_vec())) else {
        if Xlsb::new(Cursor::new(original.to_vec())).is_ok() {
            r.fail("calamine cannot open the output");
        }
        return;
    };
    let Ok(twin) = Workbook::from_bytes(edited_xlsx.to_vec()) else {
        return;
    };
    if super::super::save::is_structural(scope) {
        if book.sheet_names() != twin.sheet_names() {
            r.fail("calamine: the sheets differ in name or order");
        }
        for name in twin.sheet_names() {
            let (Ok(sheet), Ok(fs)) = (
                twin.sheet(&name, Formulas::Cached),
                book.worksheet_formula(&name),
            ) else {
                continue;
            };
            for c in sheet.cells() {
                let Some(f) = &c.formula else {
                    continue;
                };
                // calamine leaves shared and array formula members (`ptgExp`) empty.
                let theirs = fs.get_value((c.row, c.col)).cloned().unwrap_or_default();
                if !theirs.is_empty() && loose(&theirs) != loose(f) {
                    let at = crate::xls::a1(c.row, c.col);
                    r.fail(format!("calamine: {name}!{at} formula reads `{theirs}`"));
                }
            }
        }
    }
    for (name, cells) in &scope.cells {
        let (Ok(range), Ok(sheet)) = (
            book.worksheet_range(name),
            twin.sheet(name, Formulas::Cached),
        ) else {
            r.fail(format!("calamine cannot read sheet {name}"));
            continue;
        };
        let formulas = book.worksheet_formula(name).ok();
        for &(row, col) in cells {
            let Some(cell) = sheet.cell(row, col) else {
                continue;
            };
            let got = range.get_value((row, col));
            let same = match (&cell.value, got) {
                (Value::Number(v), Some(d)) => calamine_number(d) == Some(*v),
                (Value::DateTime(t), Some(d)) => calamine_number(d) == Some(t.serial),
                (Value::Text(s), Some(d)) => d.get_string() == Some(*s),
                (Value::Bool(b), Some(Data::Bool(x))) => b == x,
                (Value::Empty, None | Some(Data::Empty)) => true,
                (Value::Empty, Some(Data::String(s))) => s.is_empty(),
                (Value::Error(_), Some(Data::Error(_))) => true,
                _ => false,
            };
            let at = crate::xls::a1(row, col);
            if !same {
                r.fail(format!("calamine: {name}!{at} reads {got:?}"));
            }
            if let (Some(f), Some(fs)) = (&cell.formula, &formulas) {
                let theirs = fs.get_value((row, col)).cloned().unwrap_or_default();
                if !theirs.is_empty() && loose(&theirs) != loose(f) {
                    r.fail(format!("calamine: {name}!{at} formula reads {theirs}"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn loose_formulas_drop_references_and_keep_the_rest() {
        assert_eq!(
            super::super::loose("=SUM(A1:A1)"),
            super::super::loose("SUM($USM$1:$USM$1)")
        );
        assert_eq!(super::super::loose("=A1*2"), "*2");
        assert_ne!(
            super::super::loose("SUM(A1)"),
            super::super::loose("AVERAGE(A1)")
        );
    }

    #[test]
    fn a_sheet_qualified_ref_error_reads_as_a_bare_one() {
        assert_eq!(
            super::super::loose("'Chi tiết'!#REF!+1"),
            super::super::loose("=#REF!+1")
        );
        assert_eq!(
            super::super::loose("SUM(Data!#REF!,B2)"),
            super::super::loose("SUM(#REF!,B2)")
        );
        assert_eq!(
            super::super::loose("A1+#REF!"),
            super::super::loose("A1+Sheet2!#REF!")
        );
        // Only the sheet in front of `#REF!` drops; other differences still count.
        assert_ne!(
            super::super::loose("Data!#REF!+1"),
            super::super::loose("#REF!+2")
        );
        assert_ne!(
            super::super::loose("Data!#REF!"),
            super::super::loose("#N/A")
        );
    }
}
