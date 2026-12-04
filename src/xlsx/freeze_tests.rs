//! Frozen panes: the XML written, a change, unfreezing, a split pane, and the viewer
//! reading back what was written.

use crate::verifier::package::Package;
use rust_xlsxwriter::Workbook as Writer;
use serde_json::json;

use crate::xlsx::test_support::{part_text, run};
use crate::xlsx::view::ViewWorkbook;

const SHEET: &str = "xl/worksheets/sheet1.xml";

fn book(freeze: Option<(u32, u16)>) -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Sổ").unwrap();
    s.write_string(0, 0, "Loại").unwrap();
    s.write_number(1, 1, 5.0).unwrap();
    if let Some((r, c)) = freeze {
        s.set_freeze_panes(r, c).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

/// A sheet whose view has a split (not frozen) pane.
fn split_book() -> Vec<u8> {
    let mut pkg = Package::open(book(None)).unwrap();
    let xml = pkg.read_str(SHEET).unwrap();
    let with = xml;
    let at = with
        .find("</sheetView>")
        .map(|i| (i, true))
        .unwrap_or_else(|| {
            let i = with.find("<sheetView").unwrap();
            (with[i..].find("/>").unwrap() + i, false)
        });
    let split = r#"<pane xSplit="2400" ySplit="1200" topLeftCell="C5" activePane="bottomRight" state="split"/><selection pane="bottomRight" activeCell="C5" sqref="C5"/>"#;
    let out = if at.1 {
        format!("{}{}{}", &with[..at.0], split, &with[at.0..])
    } else {
        let tag_end = at.0;
        format!(
            "{}>{}</sheetView>{}",
            &with[..tag_end],
            split,
            &with[tag_end + 2..]
        )
    };
    pkg.write(SHEET, out.into_bytes());
    pkg.save().unwrap()
}

fn freeze(input: &[u8], rows: u32, cols: u32) -> Vec<u8> {
    run(
        input,
        json!([{ "op": "set_freeze", "sheet": "Sổ", "rows": rows, "cols": cols }]),
    )
    .0
    .bytes
}

type Split = (u32, u32, Option<(u32, u32)>);

fn frozen_of(bytes: &[u8]) -> Option<Split> {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let sheet = wb.sheet("Sổ").unwrap();
    let f = sheet.frozen()?;
    Some((f.rows, f.cols, f.top_left))
}

#[test]
fn freezing_writes_the_excel_pane() {
    let out = freeze(&book(None), 2, 2);
    let xml = part_text(&out, SHEET);
    assert!(
        xml.contains(r#"<pane xSplit="2" ySplit="2" topLeftCell="C3" activePane="bottomRight" state="frozen"/>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<selection pane="topRight"/>"#), "{xml}");
    assert!(xml.contains(r#"<selection pane="bottomLeft"/>"#), "{xml}");
    assert!(
        xml.contains(r#"<selection pane="bottomRight" activeCell="C3" sqref="C3"/>"#),
        "{xml}"
    );
    assert_eq!(frozen_of(&out), Some((2, 2, Some((2, 2)))));
}

#[test]
fn only_rows_or_only_columns() {
    let rows = part_text(&freeze(&book(None), 1, 0), SHEET);
    assert!(
        rows.contains(
            r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"#
        ),
        "{rows}"
    );
    assert!(!rows.contains("xSplit"), "{rows}");
    let cols = part_text(&freeze(&book(None), 0, 1), SHEET);
    assert!(
        cols.contains(
            r#"<pane xSplit="1" topLeftCell="B1" activePane="topRight" state="frozen"/>"#
        ),
        "{cols}"
    );
    assert!(!cols.contains("ySplit"), "{cols}");
}

#[test]
fn changing_the_freeze_replaces_the_pane() {
    let first = freeze(&book(Some((1, 1))), 3, 0);
    let xml = part_text(&first, SHEET);
    assert_eq!(xml.matches("<pane ").count(), 1, "{xml}");
    assert!(
        xml.contains(r#"ySplit="3""#) && !xml.contains("xSplit"),
        "{xml}"
    );
    assert_eq!(frozen_of(&first), Some((3, 0, Some((3, 0)))));
    // Freezing into a sheet whose view has a pane already leaves one selection per pane.
    assert_eq!(xml.matches("<selection ").count(), 1, "{xml}");
}

#[test]
fn unfreezing_removes_the_pane_and_its_selections() {
    let frozen = freeze(&book(None), 2, 1);
    assert!(frozen_of(&frozen).is_some());
    let out = freeze(&frozen, 0, 0);
    let xml = part_text(&out, SHEET);
    assert!(!xml.contains("<pane"), "{xml}");
    assert!(!xml.contains("pane=\""), "{xml}");
    assert!(xml.contains("<sheetView"), "{xml}");
    assert_eq!(frozen_of(&out), None);
}

#[test]
fn unfreezing_an_unfrozen_sheet_changes_nothing() {
    let input = book(None);
    let out = freeze(&input, 0, 0);
    assert_eq!(part_text(&out, SHEET), part_text(&input, SHEET));
}

#[test]
fn a_split_pane_is_not_a_freeze() {
    let input = split_book();
    assert_eq!(frozen_of(&input), None);
    // Unfreezing leaves the split as it is.
    let same = freeze(&input, 0, 0);
    assert!(part_text(&same, SHEET).contains(r#"state="split""#));
    // Freezing replaces it.
    let out = freeze(&input, 1, 1);
    let xml = part_text(&out, SHEET);
    assert!(!xml.contains(r#"state="split""#), "{xml}");
    assert!(xml.contains(r#"state="frozen""#), "{xml}");
    assert_eq!(frozen_of(&out), Some((1, 1, Some((1, 1)))));
}

#[test]
fn a_sheet_without_a_view_gets_one() {
    let mut pkg = Package::open(book(None)).unwrap();
    let xml = pkg.read_str(SHEET).unwrap();
    let a = xml.find("<sheetViews>").unwrap();
    let b = xml.find("</sheetViews>").unwrap() + "</sheetViews>".len();
    pkg.write(SHEET, format!("{}{}", &xml[..a], &xml[b..]).into_bytes());
    let out = freeze(&pkg.save().unwrap(), 1, 1);
    let xml = part_text(&out, SHEET);
    assert!(
        xml.find("<sheetViews>").unwrap() < xml.find("<sheetData").unwrap(),
        "{xml}"
    );
    assert_eq!(frozen_of(&out), Some((1, 1, Some((1, 1)))));
}
