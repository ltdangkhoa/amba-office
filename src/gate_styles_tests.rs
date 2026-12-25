//! Damaged results that [`verify_style_patch`] must refuse, each made from a good one.

use serde_json::json;

use super::verify_style_patch;
use crate::edit::{edit_styles_bytes, Styled};
use crate::gate::GateReport;
use crate::verifier::package::Package;
use crate::xlsx::ops::Op;
use crate::xlsx::style_patch::tests::{book, ops, styled, with_part, SHEET};

/// Bold on C4:D13 (row 13 is new), a merge of H2:I3 and one less of E20:F20.
fn batch() -> Vec<Op> {
    ops(json!([
        { "op": "set_format", "sheet": "Data", "range": "C4:D13", "style": { "bold": true } },
        { "op": "merge_cells", "sheet": "Data", "range": "H2:I3" },
        { "op": "unmerge_cells", "sheet": "Data", "range": "E20:F20" }
    ]))
}

fn made(input: &[u8], ops: &[Op]) -> Styled {
    edit_styles_bytes(input, ops).unwrap_or_else(|why| panic!("slow: {why}"))
}

/// The gate's report on `out` with the sheet `xml`.
fn verify(input: &[u8], out: &[u8], fast: &Styled, xml: &[u8], ops: &[Op]) -> GateReport {
    verify_style_patch(input, out, SHEET, &fast.patch.orig_xml, xml, ops)
}

/// The sheet of the good result, changed by `from` → `to`, is refused with `problem`.
fn refuses(problem: &str, from: &str, to: &str) {
    let (input, ops) = (book(), batch());
    let fast = made(&input, &ops);
    let good = String::from_utf8(fast.patch.xml.clone()).unwrap();
    assert!(good.contains(from), "{from} is not in {good}");
    let bad = good.replacen(from, to, 1);
    let out = with_part(&fast.edited.bytes, SHEET, |_| bad.clone());
    let g = verify(&input, &out, &fast, bad.as_bytes(), &ops);
    assert!(!g.ok, "accepted: {problem}");
    assert!(
        g.problems.iter().any(|p| p.contains(problem)),
        "{problem}: {:?}",
        g.problems
    );
}

/// The start tag of the bold cell `at` in the good result.
fn tag(at: &str) -> String {
    let fast = made(&book(), &batch());
    let x = String::from_utf8(fast.patch.xml).unwrap();
    let i = x.find(&format!(r#"<c r="{at}""#)).unwrap();
    x[i..].split_inclusive('>').next().unwrap().to_string()
}

#[test]
fn the_good_result_passes() {
    let (input, ops) = (book(), batch());
    let fast = made(&input, &ops);
    let g = verify(&input, &fast.edited.bytes, &fast, &fast.patch.xml, &ops);
    assert!(g.ok, "{:?}", g.problems);
    // Two new cells in row 13 and one in row 14: they had no format before.
    assert!(!g.changed_cells.is_empty());
}

#[test]
fn damaged_cells_are_refused() {
    refuses("C5 changed more than its format", "<v>50</v>", "<v>51</v>");
    refuses("E5 changed", "<f>SUM(C5:D5)</f>", "<f>SUM(C5:D6)</f>");
    refuses("row 2 changed", "<v>20</v>", "<v>21</v>");
    refuses("A5 changed", r#"<c r="A5" s="1">"#, r#"<c r="A5" s="2">"#);
    refuses(
        "row 3 changed",
        r#"<c r="C3" s="2">"#,
        r#"<c r="C3" s="1">"#,
    );
    refuses("B5 was removed", r#"<c r="B5" t="s"><v>5</v></c>"#, "");
    refuses("H5 was removed", r#"<c r="H5" t="e"><v>#N/A</v></c>"#, "");
    refuses(
        "G4 was added",
        r#"<c r="F4"><f t="shared" si="0"/><v>56</v></c>"#,
        r#"<c r="F4"><f t="shared" si="0"/><v>56</v></c><c r="G4" s="3"/>"#,
    );
    let c13 = tag("C13");
    refuses(
        "C13 was added with content",
        &c13,
        &c13.replace("/>", "><v>1</v></c>"),
    );
    refuses("a formatted cell is not in the sheet", &c13, "");
    refuses("is not in the styles", &c13, r#"<c r="C13" s="99"/>"#);
    refuses(
        "C13 was added with content",
        &c13,
        &c13.replace("/>", r#" t="s"/>"#),
    );
}

#[test]
fn damaged_rows_are_refused() {
    refuses(
        "row 14 changed",
        r#"<row r="14" ht="30""#,
        r#"<row r="14" ht="31""#,
    );
    refuses("the tag of row 9 changed", r#"ht="24""#, r#"ht="25""#);
    refuses(
        "row 13 was added",
        r#"<row r="13">"#,
        r#"<row r="13" ht="40">"#,
    );
    refuses(
        "row 21 was removed",
        r#"<row r="21"><c r="A21" s="4"/><c r="B21" s="4"/><c r="C21" s="4"/></row>"#,
        "",
    );
    refuses(
        "row 22 was added",
        r#"<row r="24">"#,
        r#"<row r="22"></row><row r="24">"#,
    );
    refuses(
        "row 2 changed",
        r#"<row r="2" spans="1:12">"#,
        r#"<row r="2" spans="1:3">"#,
    );
}

#[test]
fn damage_around_the_rows_is_refused() {
    refuses("<dimension>", r#"ref="A1:L24""#, r#"ref="A1:L25""#);
    refuses("the sheet head changed", r#"width="14""#, r#"width="15""#);
    refuses(
        "outside its merges",
        "<formula>50</formula>",
        "<formula>51</formula>",
    );
    refuses(
        "the merged ranges are not",
        r#"<mergeCell ref="H2:I3"/>"#,
        "",
    );
    refuses(
        "the merged ranges are not",
        r#"ref="A20:C21""#,
        r#"ref="A20:C22""#,
    );
    refuses(
        "the count",
        r#"<mergeCells count="2">"#,
        r#"<mergeCells count="3">"#,
    );
}

/// The element has a fixed place among the others after the rows.
#[test]
fn merges_in_the_wrong_place_are_refused() {
    let (input, ops) = (book(), batch());
    let fast = made(&input, &ops);
    let good = String::from_utf8(fast.patch.xml.clone()).unwrap();
    let a = good.find("<mergeCells").unwrap();
    let b = good.find("</mergeCells>").unwrap() + 13;
    let bad = format!("{}{}", &good[..a], &good[b..])
        .replace("<pageMargins", &format!("{}<pageMargins", &good[a..b]));
    let out = with_part(&fast.edited.bytes, SHEET, |_| bad.clone());
    let g = verify(&input, &out, &fast, bad.as_bytes(), &ops);
    assert!(g.problems[0].contains("wrong place"), "{:?}", g.problems);
}

#[test]
fn other_parts_may_not_change() {
    let (input, ops) = (book(), batch());
    let fast = made(&input, &ops);
    let bytes = &fast.edited.bytes;
    let refused = |out: &[u8], problem: &str| {
        let g = verify(&input, out, &fast, &fast.patch.xml, &ops);
        assert!(!g.ok, "accepted: {problem}");
        assert!(g.problems[0].contains(problem), "{:?}", g.problems);
    };
    // An existing format, font or fill changed in place.
    for (from, to) in [
        (r#"<xf numFmtId="3""#, r#"<xf numFmtId="4""#),
        (r#"<sz val="11"/>"#, r#"<sz val="12"/>"#),
        ("FFFFFF00", "FFFFFF01"),
        ("<b/></font></dxf>", "<i/></font></dxf>"),
    ] {
        refused(
            &with_part(bytes, "xl/styles.xml", |s| s.replacen(from, to, 1)),
            "styles",
        );
    }
    let other = "xl/worksheets/sheet2.xml";
    refused(
        &with_part(bytes, other, |s| s.replace("21", "22")),
        "sheet2",
    );
    refused(
        &with_part(bytes, "xl/sharedStrings.xml", |s| {
            s.replace("</sst>", "<si><t>x</t></si></sst>")
        }),
        "sharedStrings",
    );
    refused(
        &with_part(bytes, "xl/workbook.xml", |s| s.replace("Other", "Othar")),
        "workbook",
    );
    let mut p = Package::open(bytes.clone()).unwrap();
    p.remove("xl/calcChain.xml");
    refused(&p.save().unwrap(), "calcChain");
}

/// The gate goes by the ops: a good result of others is refused.
#[test]
fn the_ops_say_what_may_change() {
    let input = book();
    let wide = styled("C4:D6", json!({ "bold": true }));
    let fast = made(&input, &wide);
    for (ops, problem) in [
        (styled("C4:D5", json!({ "bold": true })), "row 6 changed"),
        (styled("C4:C6", json!({ "bold": true })), "D4 changed"),
        (batch(), "merged ranges"),
        (styled("C:D", json!({ "bold": true })), "whole rows"),
    ] {
        let g = verify(&input, &fast.edited.bytes, &fast, &fast.patch.xml, &ops);
        assert!(!g.ok && g.problems[0].contains(problem), "{:?}", g.problems);
    }
}
