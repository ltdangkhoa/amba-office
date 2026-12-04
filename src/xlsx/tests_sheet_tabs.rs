//! The sheet tab bar's ops (TASK-873) on a synthetic workbook: rename re-points formulas,
//! names, chart series, validation and conditional formats; delete turns references into
//! `#REF!`; duplicate copies values, styles and merges; move keeps print titles and the
//! active tab; hide and unhide; tab colours. Every result passes the gate.

use serde_json::json;

use super::sheet_tabs::ref_errors_if_deleted;
use super::test_support::*;

fn names(bytes: &[u8]) -> Vec<String> {
    model(bytes).sheets.iter().map(|s| s.name.clone()).collect()
}

fn workbook_xml(bytes: &[u8]) -> String {
    part_text(bytes, "xl/workbook.xml")
}

/// The `<sheet>` element of `name` in workbook.xml.
fn sheet_entry(bytes: &[u8], name: &str) -> String {
    let wb = workbook_xml(bytes);
    let at = wb
        .find(&format!("name=\"{name}\""))
        .unwrap_or_else(|| panic!("no {name}"));
    let start = wb[..at].rfind('<').unwrap();
    let end = at + wb[at..].find("/>").unwrap();
    wb[start..end].to_string()
}

fn attr(xml: &str, tag: &str, a: &str) -> Option<String> {
    let at = xml.find(&format!("<{tag} "))?;
    let rest = &xml[at..at + xml[at..].find('>')?];
    let k = rest.find(&format!(" {a}=\""))? + a.len() + 3;
    Some(rest[k..k + rest[k..].find('"')?].to_string())
}

#[test]
fn rename_rewrites_formulas_names_chart_series_validation_and_conditional_formats() {
    let input = tabs_book();
    let (out, gate) = run(
        &input,
        json!([{ "op": "rename_sheet", "from": "Sheet1", "to": "Doanh thu" }]),
    );
    assert!(gate.ok);
    let m = model(&out.bytes);
    assert_eq!(formula(&m, "Sheet2", "A1"), "'Doanh thu'!A1*2");
    assert_eq!(formula(&m, "Sheet2", "A2"), "SUM('Doanh thu'!A1:A3)");
    assert_eq!(m.defined_names["Total"], "'Doanh thu'!$A$1:$A$3");
    assert!(
        m.defined_names.contains_key("Doanh thu!_xlnm.Print_Titles"),
        "{:?}",
        m.defined_names
    );
    assert_eq!(
        m.sheet("Sheet2").unwrap().charts[0].series[0].2,
        "'Doanh thu'!$A$1:$A$3"
    );
    let s2 = part_text(&out.bytes, "xl/worksheets/sheet2.xml");
    assert!(s2.contains("'Doanh thu'!$A$1:$A$3"), "validation: {s2}");
    assert!(
        s2.contains("'Doanh thu'!$A$1&gt;0") || s2.contains("'Doanh thu'!$A$1>0"),
        "conditional format: {s2}"
    );
    assert!(!s2.contains("Sheet1!"), "{s2}");
    // Excel's rules: case-insensitive uniqueness and the forbidden characters.
    for bad in [
        "sheet2",
        "a/b",
        "x[1]",
        "'quoted",
        "a:b",
        "1234567890123456789012345678901x",
    ] {
        assert!(
            try_run(
                &input,
                json!([{ "op": "rename_sheet", "from": "Sheet1", "to": bad }])
            )
            .is_err(),
            "{bad}"
        );
    }
}

#[test]
fn delete_turns_references_into_ref_errors_and_keeps_one_visible_sheet() {
    let input = tabs_book();
    assert_eq!(
        ref_errors_if_deleted(input.clone(), "Sheet1").unwrap(),
        4,
        "two formulas, the name and the chart series"
    );
    assert_eq!(ref_errors_if_deleted(input.clone(), "Sheet3").unwrap(), 0);
    let (out, _) = run(
        &input,
        json!([{ "op": "delete_sheet", "name": "Sheet1", "allow_ref_errors": true }]),
    );
    let m = model(&out.bytes);
    assert_eq!(names(&out.bytes), ["Sheet2", "Sheet3"]);
    assert_eq!(formula(&m, "Sheet2", "A1"), "#REF!*2");
    assert!(m.defined_names["Total"].contains("#REF!"));
    // Sheet3's print area followed its sheet down one position.
    assert!(
        m.defined_names.contains_key("Sheet3!_xlnm.Print_Area"),
        "{:?}",
        m.defined_names
    );
    // The last visible sheet cannot go, even with hidden sheets left.
    let (hidden, _) = run(
        &input,
        json!([
            { "op": "set_sheet_hidden", "name": "Sheet2", "hidden": true },
            { "op": "set_sheet_hidden", "name": "Sheet3", "hidden": true }
        ]),
    );
    let e = try_run(
        &hidden.bytes,
        json!([{ "op": "delete_sheet", "name": "Sheet1", "allow_ref_errors": true }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("only visible sheet"), "{e}");
}

#[test]
fn duplicate_copies_values_styles_and_merges_then_moves_after_the_source() {
    let input = tabs_book();
    let (out, _) = run(
        &input,
        json!([
            { "op": "copy_sheet", "from": "Sheet1", "name": "Sheet1 (2)" },
            { "op": "move_sheet", "name": "Sheet1 (2)", "to": 1 }
        ]),
    );
    assert_eq!(
        names(&out.bytes),
        ["Sheet1", "Sheet1 (2)", "Sheet2", "Sheet3"]
    );
    let m = model(&out.bytes);
    let (src, copy) = (m.sheet("Sheet1").unwrap(), m.sheet("Sheet1 (2)").unwrap());
    assert_eq!(copy.merges, src.merges);
    assert_eq!(value(&m, "Sheet1 (2)", "A3"), "30");
    assert_eq!(
        cell(&m, "Sheet1 (2)", "B1").unwrap().style,
        cell(&m, "Sheet1", "B1").unwrap().style
    );
    // Print titles: the copy has its own, the source keeps its own.
    assert!(m.defined_names.contains_key("Sheet1!_xlnm.Print_Titles"));
    assert!(
        m.defined_names
            .contains_key("Sheet1 (2)!_xlnm.Print_Titles"),
        "{:?}",
        m.defined_names
    );
}

#[test]
fn move_keeps_print_titles_print_areas_and_the_active_tab() {
    let input = tabs_book();
    assert_eq!(
        attr(&workbook_xml(&input), "workbookView", "activeTab").as_deref(),
        Some("1")
    );
    let (out, _) = run(
        &input,
        json!([{ "op": "move_sheet", "name": "Sheet1", "to": 2 }]),
    );
    assert_eq!(names(&out.bytes), ["Sheet2", "Sheet3", "Sheet1"]);
    let wb = workbook_xml(&out.bytes);
    // Sheet2 is still the active tab, now at position 0.
    assert_eq!(attr(&wb, "workbookView", "activeTab").as_deref(), Some("0"));
    let m = model(&out.bytes);
    assert_eq!(
        m.defined_names["Sheet1!_xlnm.Print_Titles"],
        model(&input).defined_names["Sheet1!_xlnm.Print_Titles"]
    );
    assert_eq!(
        m.defined_names["Sheet3!_xlnm.Print_Area"],
        model(&input).defined_names["Sheet3!_xlnm.Print_Area"]
    );
    assert_eq!(formula(&m, "Sheet2", "A1"), "Sheet1!A1*2");
    // docProps/app.xml lists the titles in the new order.
    let app = part_text(&out.bytes, "docProps/app.xml");
    let pos = |n: &str| app.find(&format!("<vt:lpstr>{n}</vt:lpstr>")).unwrap();
    assert!(
        pos("Sheet2") < pos("Sheet3") && pos("Sheet3") < pos("Sheet1"),
        "{app}"
    );
    // Moving back restores the original order; past the end means last.
    let (back, _) = run(
        &out.bytes,
        json!([{ "op": "move_sheet", "name": "Sheet1", "to": 0 }]),
    );
    assert_eq!(names(&back.bytes), ["Sheet1", "Sheet2", "Sheet3"]);
    let (last, _) = run(
        &input,
        json!([{ "op": "move_sheet", "name": "Sheet1", "to": 99 }]),
    );
    assert_eq!(names(&last.bytes), ["Sheet2", "Sheet3", "Sheet1"]);
}

#[test]
fn hide_and_unhide_never_write_very_hidden_and_keep_an_active_visible_tab() {
    let input = tabs_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "set_sheet_hidden", "name": "Sheet2", "hidden": true }]),
    );
    assert!(sheet_entry(&out.bytes, "Sheet2").contains("state=\"hidden\""));
    let wb = workbook_xml(&out.bytes);
    assert!(!wb.contains("veryHidden"));
    // The active tab moved to the next visible sheet, and so did tabSelected.
    assert_eq!(attr(&wb, "workbookView", "activeTab").as_deref(), Some("2"));
    assert!(!part_text(&out.bytes, "xl/worksheets/sheet2.xml").contains("tabSelected"));
    assert!(part_text(&out.bytes, "xl/worksheets/sheet3.xml").contains("tabSelected=\"1\""));
    let (shown, _) = run(
        &out.bytes,
        json!([{ "op": "set_sheet_hidden", "name": "Sheet2", "hidden": false }]),
    );
    assert!(!sheet_entry(&shown.bytes, "Sheet2").contains("state="));
    // Hiding every sheet is refused.
    let e = try_run(
        &input,
        json!([
            { "op": "set_sheet_hidden", "name": "Sheet1", "hidden": true },
            { "op": "set_sheet_hidden", "name": "Sheet2", "hidden": true },
            { "op": "set_sheet_hidden", "name": "Sheet3", "hidden": true }
        ]),
    )
    .err()
    .unwrap();
    assert!(e.contains("only visible sheet"), "{e}");
}

#[test]
fn tab_colours_are_set_and_cleared() {
    let input = tabs_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "set_tab_color", "name": "Sheet3", "color": "#1a7f37" }]),
    );
    let s3 = part_text(&out.bytes, "xl/worksheets/sheet3.xml");
    assert!(
        s3.contains("<sheetPr><tabColor rgb=\"FF1A7F37\"/>")
            || s3.contains("<tabColor rgb=\"FF1A7F37\"/>"),
        "{s3}"
    );
    assert!(
        s3.find("<sheetPr").unwrap() < s3.find("<dimension").unwrap(),
        "sheetPr comes first"
    );
    let (cleared, _) = run(
        &out.bytes,
        json!([{ "op": "set_tab_color", "name": "Sheet3", "color": null }]),
    );
    assert!(!part_text(&cleared.bytes, "xl/worksheets/sheet3.xml").contains("tabColor"));
    assert!(try_run(
        &input,
        json!([{ "op": "set_tab_color", "name": "Sheet3", "color": "red" }])
    )
    .is_err());
}

#[test]
fn rename_to_and_from_a_vietnamese_name_with_a_space_and_an_apostrophe_passes_the_gate() {
    // Sheet2's data validation list and conditional format point at the renamed sheet; the
    // verifier model rebuilds those entries after the rename and must match the file exactly.
    let input = tabs_book();
    // Excel refuses a leading or trailing apostrophe, so it sits inside the name here.
    let name = "Tháng 1 'QT' Hà Nội";
    let (first, gate) = run(
        &input,
        json!([{ "op": "rename_sheet", "from": "Sheet1", "to": name }]),
    );
    assert!(gate.ok, "{gate:?}");
    let quoted = "'Tháng 1 ''QT'' Hà Nội'";
    let m = model(&first.bytes);
    assert_eq!(formula(&m, "Sheet2", "A1"), format!("{quoted}!A1*2"));
    let s2 = part_text(&first.bytes, "xl/worksheets/sheet2.xml");
    assert!(
        s2.contains(&format!("{quoted}!$A$1:$A$3")),
        "validation: {s2}"
    );
    assert!(
        s2.contains(&format!("{quoted}!$A$1&gt;0")) || s2.contains(&format!("{quoted}!$A$1>0")),
        "conditional format: {s2}"
    );
    // And back out of it: the entries holding the quoted name are read and rewritten again.
    let (second, gate) = run(
        &first.bytes,
        json!([{ "op": "rename_sheet", "from": name, "to": "Quý 1" }]),
    );
    assert!(gate.ok, "{gate:?}");
    let s2 = part_text(&second.bytes, "xl/worksheets/sheet2.xml");
    assert!(
        s2.contains("'Quý 1'!$A$1:$A$3") && !s2.contains("Tháng"),
        "{s2}"
    );
}
