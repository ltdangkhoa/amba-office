use serde_json::json;

use super::verify_cell_patch;
use crate::verifier::package::Package;
use crate::xlsx::cell_patch::edit_cells_fast;
use crate::xlsx::cell_patch::tests::{long_book, Extra};
use crate::xlsx::ops::{parse_ops, Op};

const SHEET: &str = "xl/worksheets/sheet1.xml";

fn setup() -> (Vec<u8>, Vec<Op>, crate::xlsx::cell_patch::FastEdited) {
    let input = long_book(20, &Extra::default());
    let ops = parse_ops(&json!([{ "op": "set_cells", "sheet": "Data", "cells": [
        { "ref": "D5", "value": 10 }, { "ref": "B6", "value": "new" }
    ] }]))
    .unwrap();
    let fast = edit_cells_fast(&input, &ops).unwrap().unwrap();
    (input, ops, fast)
}

/// The fast output with its sheet replaced by `f(sheet)`.
fn tampered(out: &[u8], f: impl Fn(String) -> String) -> (Vec<u8>, Vec<u8>) {
    let mut p = Package::open(out.to_vec()).unwrap();
    let xml = f(p.read_str(SHEET).unwrap()).into_bytes();
    p.write(SHEET, xml.clone());
    (p.save().unwrap(), xml)
}

fn rejects(problem: &str, f: impl Fn(String) -> String) {
    let (input, ops, fast) = setup();
    let (out, xml) = tampered(&fast.bytes, f);
    let g = verify_cell_patch(
        &input,
        &out,
        SHEET,
        &fast.patch.orig_xml,
        &xml,
        &ops,
        &fast.patch.recalculated,
    );
    assert!(!g.ok, "accepted a corrupt splice ({problem})");
    assert!(
        g.problems.iter().any(|p| p.contains(problem)),
        "{problem}: {:?}",
        g.problems
    );
}

#[test]
fn the_splice_passes_and_reports_its_changed_cells() {
    let (input, ops, fast) = setup();
    let g = verify_cell_patch(
        &input,
        &fast.bytes,
        SHEET,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        &ops,
        &fast.patch.recalculated,
    );
    assert!(g.ok, "{:?}", g.problems);
    assert_eq!(g.changed_cells.len(), 2);
    assert_eq!(g.changed_cells[1].new_value.as_deref(), Some("new"));
    assert!(g
        .parts_changed
        .contains(&"xl/sharedStrings.xml".to_string()));
}

/// A recalculated formula may get the mark of a kept value or lose it, and no other attribute; a
/// formula that was not recalculated gets none.
#[test]
fn only_the_mark_of_a_kept_value_may_change_on_a_formula() {
    let formula = "<f>SUM(C5:G5)</f>";
    let marked = r#"<f ca="1">SUM(C5:G5)</f>"#;
    let (input, ops, fast) = setup();
    let ok = |orig: &[u8], input: &[u8], out: &[u8], xml: &[u8]| {
        let recalculated = &fast.patch.recalculated;
        let g = verify_cell_patch(input, out, SHEET, orig, xml, &ops, recalculated);
        assert!(g.ok, "{:?}", g.problems);
    };
    let (out, xml) = tampered(&fast.bytes, |x| {
        assert!(x.contains(formula));
        x.replacen(formula, marked, 1)
    });
    ok(&fast.patch.orig_xml, &input, &out, &xml);
    let (before, orig) = tampered(&input, |x| x.replacen(formula, marked, 1));
    ok(&orig, &before, &fast.bytes, &fast.patch.xml);

    for other in [r#"ca="2""#, r#"bx="1""#, r#"ca="1" aca="1""#] {
        let other = format!("<f {other}>SUM(C5:G5)</f>");
        rejects("H5", |x| x.replacen(formula, &other, 1));
    }
    rejects("H9 changed", |x| {
        let plain = "<f>SUM(C9:G9)</f>";
        assert!(x.contains(plain));
        x.replacen(plain, r#"<f ca="1">SUM(C9:G9)</f>"#, 1)
    });
}

#[test]
fn corrupt_splices_are_refused() {
    // Another cell changed.
    rejects("C3 changed", |x| {
        x.replacen(r#"<c r="C3" s="2"><v>"#, r#"<c r="C3" s="2"><v>9"#, 1)
    });
    // The written value is not the one asked.
    rejects("D5 does not hold", |x| {
        x.replacen(
            r#"<c r="D5" s="2"><v>10</v>"#,
            r#"<c r="D5" s="2"><v>11</v>"#,
            1,
        )
    });
    // A recalculated formula lost its formula.
    rejects("H5", |x| {
        x.replacen("<f>SUM(C5:G5)</f>", "<f>SUM(C5:F5)</f>", 1)
    });
    // A row went away.
    rejects("row 9 was removed", |x| {
        let a = x.find(r#"<row r="9">"#).unwrap();
        let b = a + x[a..].find("</row>").unwrap() + 6;
        format!("{}{}", &x[..a], &x[b..])
    });
    // Broken XML in a written cell.
    rejects("D5", |x| {
        x.replacen(
            r#"<c r="D5" s="2"><v>10</v></c>"#,
            r#"<c r="D5" s="2"><v>10</c>"#,
            1,
        )
    });
    // The head changed.
    rejects("head", |x| {
        x.replacen(r#"defaultRowHeight="15""#, r#"defaultRowHeight="16""#, 1)
    });
    // A format index past the styles.
    rejects("format 99", |x| {
        x.replacen(r#"<c r="D5" s="2">"#, r#"<c r="D5" s="99">"#, 1)
    });
}

#[test]
fn other_parts_may_only_grow_as_declared() {
    let (input, ops, fast) = setup();
    let mut p = Package::open(fast.bytes.clone()).unwrap();
    let s = p.read_str("xl/styles.xml").unwrap();
    p.write(
        "xl/styles.xml",
        s.replace(r#"formatCode="dd/mm/yyyy""#, r#"formatCode="yyyy""#)
            .into_bytes(),
    );
    let out = p.save().unwrap();
    let g = verify_cell_patch(
        &input,
        &out,
        SHEET,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        &ops,
        &fast.patch.recalculated,
    );
    assert!(
        g.problems.iter().any(|p| p.contains("styles.xml changed")),
        "{:?}",
        g.problems
    );
}

#[test]
fn a_row_moved_out_of_order_is_refused() {
    // Row 5 (with the written cell) moved after row 12.
    rejects("rows not readable", |x| {
        let a = x.find(r#"<row r="5">"#).unwrap();
        let b = a + x[a..].find("</row>").unwrap() + 6;
        let row = x[a..b].to_string();
        let rest = format!("{}{}", &x[..a], &x[b..]);
        let at = rest.find(r#"<row r="13">"#).unwrap();
        format!("{}{row}{}", &rest[..at], &rest[at..])
    });
}

#[test]
fn a_written_cell_left_unchanged_is_still_checked() {
    let input = long_book(20, &Extra::default());
    let xml = crate::xlsx::test_support::part_text(&input, SHEET);
    let a = xml.find(r#"<c r="C9" s="2"><v>"#).unwrap() + r#"<c r="C9" s="2"><v>"#.len();
    let old: f64 = xml[a..a + xml[a..].find('<').unwrap()].parse().unwrap();
    let ops = parse_ops(&json!([{ "op": "set_cells", "sheet": "Data", "cells": [
        { "ref": "C9", "value": old }, { "ref": "D15", "value": 3 }
    ] }]))
    .unwrap();
    let fast = edit_cells_fast(&input, &ops).unwrap().unwrap();
    let g = verify_cell_patch(
        &input,
        &fast.bytes,
        SHEET,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        &ops,
        &fast.patch.recalculated,
    );
    assert!(g.ok, "{:?}", g.problems);
    // The same value asked differently is refused, though the cell lies outside the window.
    let ops2 = parse_ops(&json!([{ "op": "set_cells", "sheet": "Data", "cells": [
        { "ref": "C9", "value": old + 1.0 }, { "ref": "D15", "value": 3 }
    ] }]))
    .unwrap();
    let g = verify_cell_patch(
        &input,
        &fast.bytes,
        SHEET,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        &ops2,
        &fast.patch.recalculated,
    );
    assert!(
        g.problems.iter().any(|p| p.contains("C9")),
        "{:?}",
        g.problems
    );
}

/// The byte scan of shared strings finds what the parser finds: rich runs, phonetic runs,
/// escapes, empty items, white space between items.
#[test]
fn shared_string_items_by_bytes_match_the_parser() {
    let sst = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="5" uniqueCount="5">
  <si><t>plain</t></si>
  <si><r><rPr><b/></rPr><t xml:space="preserve">rich </t></r><r><t>run</t></r></si>
  <si><t>a &amp; b &lt;c&gt;</t><rPh sb="0" eb="1"><t>ph</t></rPh></si>
  <si/>
  <si><t>việt</t></si>
</sst>"#
        .as_bytes()
        .to_vec();
    let items = super::si_items(&sst).expect("found by bytes");
    let parsed = super::sst_texts(&Some(sst.clone()));
    assert_eq!(items.len(), parsed.len());
    for (r, want) in items.iter().zip(&parsed) {
        let si = super::parse(&sst[r.clone()], "si").unwrap();
        assert_eq!(&super::si_text(&si), want);
    }
    // A comment, a prefixed root or an extension list: the parser decides.
    for odd in [
        String::from_utf8(sst.clone())
            .unwrap()
            .replace("<si/>", "<!-- x --><si/>"),
        String::from_utf8(sst.clone())
            .unwrap()
            .replace("</sst>", "<extLst/></sst>"),
        String::from_utf8(sst.clone())
            .unwrap()
            .replace("<sst ", "<x:sst xmlns:x=\"u\" ")
            .replace("</sst>", "</x:sst>"),
    ] {
        assert!(super::si_items(odd.as_bytes()).is_none(), "{odd}");
    }
}

/// Appended items are seen from the bytes; anything else falls to the parsed comparison.
#[test]
fn shared_strings_appended_by_bytes() {
    let old =
        br#"<sst xmlns="m" count="2" uniqueCount="2"><si><t>a</t></si><si><t>b</t></si></sst>"#;
    let new = br#"<sst xmlns="m" count="3" uniqueCount="3"><si><t>a</t></si><si><t>b</t></si><si><t>c</t></si></sst>"#;
    assert!(super::sst_appended_bytes(old, new));
    let changed = br#"<sst xmlns="m" count="3" uniqueCount="3"><si><t>A</t></si><si><t>b</t></si><si><t>c</t></si></sst>"#;
    assert!(!super::sst_appended_bytes(old, changed));
    let other_ns = br#"<sst xmlns="n" count="3" uniqueCount="3"><si><t>a</t></si><si><t>b</t></si><si><t>c</t></si></sst>"#;
    assert!(!super::sst_appended_bytes(old, other_ns));
}

/// A shared string changed in place is refused, whatever path saw it.
#[test]
fn a_shared_string_changed_in_place_is_refused() {
    let (input, ops, fast) = setup();
    let mut p = Package::open(fast.bytes.clone()).unwrap();
    let sst = p.read_str("xl/sharedStrings.xml").unwrap();
    let at = sst.find("<t>").expect("a text") + 3;
    let mut bad = sst.clone();
    bad.insert(at, 'Z');
    p.write("xl/sharedStrings.xml", bad.into_bytes());
    let out = p.save().unwrap();
    let g = verify_cell_patch(
        &input,
        &out,
        SHEET,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        &ops,
        &fast.patch.recalculated,
    );
    assert!(!g.ok, "accepted a changed shared string");
}

#[test]
fn a_written_error_value_is_that_error_and_no_text() {
    let input = long_book(20, &Extra::default());
    let cells = json!([{ "ref": "J5", "value": "#N/A", "error": true },
        { "ref": "J6", "value": "#N/A" }]);
    let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }]);
    let ops = parse_ops(&ops).unwrap();
    let fast = edit_cells_fast(&input, &ops).unwrap().unwrap();
    let check = |f: &dyn Fn(String) -> String| {
        let (out, xml) = tampered(&fast.bytes, f);
        let (orig, edited) = (&fast.patch.orig_xml, &fast.patch.recalculated);
        verify_cell_patch(&input, &out, SHEET, orig, &xml, &ops, edited).ok
    };
    assert!(check(&|x| x));
    let error = r#"<c r="J5" t="e"><v>#N/A</v></c>"#;
    assert!(String::from_utf8_lossy(&fast.patch.xml).contains(error));
    // Another error, its text, no value.
    for other in [
        r#"<c r="J5" t="e"><v>#REF!</v></c>"#,
        r#"<c r="J5" t="str"><v>#N/A</v></c>"#,
        r#"<c r="J5" t="inlineStr"><is><t>#N/A</t></is></c>"#,
        r#"<c r="J5"/>"#,
    ] {
        assert!(!check(&|x| x.replace(error, other)), "{other}");
    }
    // The text beside it is no error.
    assert!(!check(&|x| {
        let at = x.find(r#"<c r="J6""#).unwrap();
        let end = at + x[at..].find("</c>").unwrap() + 4;
        format!("{}{}{}", &x[..at], error.replace("J5", "J6"), &x[end..])
    }));
}
