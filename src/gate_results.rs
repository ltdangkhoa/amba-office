//! Whether two versions of a worksheet part differ only in the results saved with their formulas.
//!
//! An edit writes the new results of the formulas that read it, often on many sheets. The gate does not
//! compare those results, so a sheet with no other difference has nothing to compare. This looks at the
//! bytes and says no in any doubt: the cells are read and compared then.

use std::collections::HashSet;

/// Whether `a` and `b` are the same but for the `t` and the `v` of cells with a formula.
pub(super) fn only_results_differ(a: &str, b: &str) -> bool {
    // A comment or a CDATA section may hold what looks like a cell.
    if a.contains("<!") || b.contains("<!") {
        return false;
    }
    let (a, b) = (content(a), content(b));
    let mut masters = HashSet::new();
    let (mut a, mut b) = (a.split("<c "), b.split("<c "));
    // What stands before the first cell.
    if a.next() != b.next() {
        return false;
    }
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) => {
                if let Some((si, true)) = shared(x) {
                    masters.insert(si);
                }
                if x != y {
                    let (Some(p), Some(q)) = (without_result(x), without_result(y)) else {
                        return false;
                    };
                    // The formula of a shared one is known only with the one that holds its text.
                    if p != q || shared(x).is_some_and(|(si, _)| !masters.contains(si)) {
                        return false;
                    }
                }
            }
            _ => return false,
        }
    }
}

/// The part without its XML declaration, which is written in several ways.
fn content(part: &str) -> &str {
    match part.strip_prefix("<?xml ").and_then(|p| p.split_once("?>")) {
        Some((_, rest)) => rest.trim_start(),
        None => part,
    }
}

/// The group of the shared formula in `cell`, and whether its text stands here.
fn shared(cell: &str) -> Option<(&str, bool)> {
    let (_, f) = cell.split_once("<f ")?;
    let (head, rest) = f.split_once('>')?;
    if !head.contains("t=\"shared\"") {
        return None;
    }
    let si = head.split_once("si=\"").map_or("", |(_, s)| s);
    let si = si.split_once('"').map_or("", |(s, _)| s);
    Some((si, !head.ends_with('/') && !rest.starts_with('<')))
}

/// A cell with a formula (what follows its `<c `) in pieces, without its `t` and its `v`; `None` when it
/// has no formula or is written in another way than expected.
fn without_result(cell: &str) -> Option<[&str; 4]> {
    let (head, rest) = cell.split_once('>')?;
    let (body, after) = rest.split_once("</c>")?;
    if head.ends_with('/')
        || head.contains('\'')
        || !(body.starts_with("<f>") || body.starts_with("<f "))
    {
        return None;
    }
    let (before, behind) = match head.split_once(" t=\"") {
        Some((before, t)) => (before, t.split_once('"')?.1),
        None => (head, ""),
    };
    let formula = match body.split_once("<v>") {
        Some((f, v)) => {
            // Nothing may follow the value.
            let text = v.strip_suffix("</v>")?;
            if text.contains('<') {
                return None;
            }
            f
        }
        None => body.strip_suffix("<v/>").unwrap_or(body),
    };
    Some([before, behind, formula, after])
}

#[cfg(test)]
mod tests {
    use super::only_results_differ;

    fn sheet(cells: &str) -> String {
        format!("<worksheet><sheetData><row r=\"1\">{cells}</row></sheetData></worksheet>")
    }

    fn same(a: &str, b: &str) -> bool {
        only_results_differ(&sheet(a), &sheet(b))
    }

    #[test]
    fn another_result_of_a_formula_is_no_difference() {
        let number = "<c r=\"A1\" s=\"2\"><f>B1</f><v>1</v></c>";
        for other in [
            "<c r=\"A1\" s=\"2\"><f>B1</f><v>2</v></c>",
            "<c r=\"A1\" s=\"2\" t=\"str\"><f>B1</f><v>text</v></c>",
            "<c r=\"A1\" s=\"2\" t=\"e\"><f>B1</f><v>#N/A</v></c>",
            "<c r=\"A1\" s=\"2\"><f>B1</f></c>",
            "<c r=\"A1\" s=\"2\"><f>B1</f><v/></c>",
        ] {
            assert!(same(number, other), "{other}");
            assert!(same(other, number), "{other}");
        }
    }

    #[test]
    fn the_declaration_is_no_difference() {
        let cell = "<c r=\"A1\"><f>B1</f><v>1</v></c>";
        let a = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{}",
            sheet(cell)
        );
        let b = a.replace("?>\n", " standalone=\"yes\"?>\r\n");
        assert!(only_results_differ(&a, &b));
        assert!(!only_results_differ(&a, &b.replace("B1", "B2")));
    }

    #[test]
    fn any_other_difference_is_one() {
        let cell = "<c r=\"A1\" s=\"2\"><f>B1</f><v>1</v></c><c r=\"B1\"><v>5</v></c>";
        for (from, to) in [
            ("r=\"A1\"", "r=\"A2\""),
            ("s=\"2\"", "s=\"3\""),
            ("<f>B1</f>", "<f>B2</f>"),
            ("<f>B1</f>", ""),
            ("<v>5</v>", "<v>6</v>"),
            ("<v>1</v>", "<v>1</v><is><t>x</t></is>"),
            ("<c r=\"B1\"><v>5</v></c>", ""),
            ("<c r=\"B1\">", "<c r=\"B1\" t=\"s\">"),
        ] {
            let other = cell.replace(from, to);
            assert_ne!(cell, other);
            assert!(!same(cell, &other), "{other}");
            assert!(!same(&other, cell), "{other}");
        }
        let (a, b) = (
            sheet(cell),
            sheet(cell).replace("r=\"1\"", "r=\"1\" hidden=\"1\""),
        );
        assert!(!only_results_differ(&a, &b));
        let after = |s: &str| sheet(cell).replace("</sheetData>", &format!("</sheetData>{s}"));
        assert!(!only_results_differ(&after("<mergeCells/>"), &after("")));
    }

    #[test]
    fn a_shared_formula_needs_the_one_with_its_text() {
        let first = "<c r=\"A1\"><f t=\"shared\" ref=\"A1:A2\" si=\"0\">B1</f><v>1</v></c>";
        let next = |v: u8| format!("<c r=\"A2\"><f t=\"shared\" si=\"0\"/><v>{v}</v></c>");
        assert!(same(
            &format!("{first}{}", next(1)),
            &format!("{first}{}", next(2))
        ));
        assert!(!same(&next(1), &next(2)));
    }

    #[test]
    fn what_a_comment_holds_is_not_read() {
        let a = "<!-- <c r=\"A1\"><f>B1</f><v>1</v></c> -->";
        assert!(!same(a, &a.replace("<v>1", "<v>2")));
    }
}
