//! Notes (legacy comments) and hyperlinks: the XML written, the round trip through
//! `read_notes`, replace, delete, and the gate accepting every batch.

use serde_json::json;

use crate::xlsx::notes::SheetNotes;
use crate::xlsx::test_support::{parts, run, small_book};
use crate::xlsx::Workbook;

fn notes_of(bytes: &[u8], sheet: &str) -> SheetNotes {
    let mut wb = Workbook::open(bytes.to_vec()).unwrap();
    let part = wb.sheet_part(sheet).unwrap();
    wb.read_notes(&part).unwrap()
}

fn text(bytes: &[u8], name: &str) -> String {
    String::from_utf8(
        parts(bytes)
            .remove(name)
            .unwrap_or_else(|| panic!("no part {name}")),
    )
    .unwrap()
}

fn has(bytes: &[u8], name: &str) -> bool {
    parts(bytes).contains_key(name)
}

fn add_note(input: &[u8], cell: &str, body: &str) -> Vec<u8> {
    run(input, json!([{ "op": "set_comment", "sheet": "Data", "cell": cell, "text": body, "author": "Kris" }])).0.bytes
}

#[test]
fn a_note_is_written_with_its_vml_shape_and_read_back() {
    let out = add_note(&small_book(), "B3", "Check this\nwith the bank");
    assert!(has(&out, "xl/comments1.xml"));
    assert!(has(&out, "xl/drawings/vmlDrawing1.vml"));
    let sheet = text(&out, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<legacyDrawing"), "{sheet}");
    let vml = text(&out, "xl/drawings/vmlDrawing1.vml");
    assert!(
        vml.contains("<x:Row>2</x:Row>") && vml.contains("<x:Column>1</x:Column>"),
        "{vml}"
    );
    let n = notes_of(&out, "Data");
    assert_eq!(n.comments.len(), 1);
    assert_eq!((n.comments[0].row, n.comments[0].col), (2, 1));
    assert_eq!(n.comments[0].author, "Kris");
    assert_eq!(n.comments[0].text, "Check this\nwith the bank");
}

#[test]
fn a_second_note_and_an_edit_share_the_parts() {
    let one = add_note(&small_book(), "B3", "first");
    let two = add_note(&one, "C4", "second");
    let edited = add_note(&two, "B3", "first, edited");
    let n = notes_of(&edited, "Data");
    assert_eq!(n.comments.len(), 2);
    assert_eq!(
        n.comments.iter().find(|c| c.row == 2).unwrap().text,
        "first, edited"
    );
    let vml = text(&edited, "xl/drawings/vmlDrawing1.vml");
    assert_eq!(
        vml.matches("ObjectType=\"Note\"").count(),
        2,
        "one shape per note"
    );
}

#[test]
fn deleting_the_last_note_removes_the_parts() {
    let out = add_note(&small_book(), "B3", "x");
    let gone = run(
        &out,
        json!([{ "op": "delete_comment", "sheet": "Data", "cell": "B3" }]),
    )
    .0
    .bytes;
    assert!(!has(&gone, "xl/comments1.xml"));
    assert!(!has(&gone, "xl/drawings/vmlDrawing1.vml"));
    assert!(!text(&gone, "xl/worksheets/sheet1.xml").contains("legacyDrawing"));
    assert!(notes_of(&gone, "Data").comments.is_empty());
}

#[test]
fn deleting_one_of_two_notes_keeps_the_other() {
    let out = add_note(&add_note(&small_book(), "B3", "a"), "C4", "b");
    let gone = run(
        &out,
        json!([{ "op": "delete_comment", "sheet": "Data", "cell": "B3" }]),
    )
    .0
    .bytes;
    let n = notes_of(&gone, "Data");
    assert_eq!(n.comments.len(), 1);
    assert_eq!((n.comments[0].row, n.comments[0].col), (3, 2));
    assert_eq!(
        text(&gone, "xl/drawings/vmlDrawing1.vml")
            .matches("ObjectType=\"Note\"")
            .count(),
        1
    );
}

#[test]
fn an_empty_note_or_a_missing_one_is_refused() {
    let book = small_book();
    let ops = |v: serde_json::Value| crate::xlsx::test_support::try_run(&book, v);
    assert!(
        ops(json!([{ "op": "set_comment", "sheet": "Data", "cell": "A1", "text": "  " }])).is_err()
    );
    assert!(ops(json!([{ "op": "delete_comment", "sheet": "Data", "cell": "A1" }])).is_err());
}

#[test]
fn a_note_follows_an_inserted_row() {
    let out = add_note(&small_book(), "B3", "moves");
    let moved = run(
        &out,
        json!([{ "op": "insert_rows", "sheet": "Data", "before": 2, "count": 2 }]),
    )
    .0
    .bytes;
    let n = notes_of(&moved, "Data");
    assert_eq!(n.comments[0].row, 4);
}

#[test]
fn an_external_link_gets_a_relationship_and_reads_back() {
    let out = run(&small_book(), json!([{ "op": "set_hyperlink", "sheet": "Data", "cell": "A2", "url": "https://ambadesk.com/docs?a=1&b=2", "tooltip": "Docs" }])).0.bytes;
    let rels = text(&out, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(
        rels.contains("TargetMode=\"External\"") && rels.contains("relationships/hyperlink"),
        "{rels}"
    );
    let sheet = text(&out, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains("<hyperlinks>") && sheet.contains("ref=\"A2\""),
        "{sheet}"
    );
    let n = notes_of(&out, "Data");
    assert_eq!(n.links.len(), 1);
    assert_eq!((n.links[0].row, n.links[0].col), (1, 0));
    assert_eq!(
        n.links[0].url.as_deref(),
        Some("https://ambadesk.com/docs?a=1&b=2")
    );
    assert_eq!(n.links[0].tooltip.as_deref(), Some("Docs"));
}

#[test]
fn an_internal_link_has_a_location_and_no_relationship() {
    let out = run(
        &small_book(),
        json!([{ "op": "set_hyperlink", "sheet": "Data", "cell": "A2", "location": "Summary!A1" }]),
    )
    .0
    .bytes;
    let n = notes_of(&out, "Data");
    assert_eq!(n.links[0].location.as_deref(), Some("Summary!A1"));
    assert_eq!(n.links[0].url, None);
    assert!(
        !has(&out, "xl/worksheets/_rels/sheet1.xml.rels")
            || !text(&out, "xl/worksheets/_rels/sheet1.xml.rels").contains("hyperlink")
    );
}

#[test]
fn editing_and_removing_a_link_leaves_no_stale_relationship() {
    let one = run(&small_book(), json!([{ "op": "set_hyperlink", "sheet": "Data", "cell": "A2", "url": "https://a.example" }])).0.bytes;
    let two = run(&one, json!([{ "op": "set_hyperlink", "sheet": "Data", "cell": "A2", "url": "https://b.example" }])).0.bytes;
    let n = notes_of(&two, "Data");
    assert_eq!(n.links.len(), 1);
    assert_eq!(n.links[0].url.as_deref(), Some("https://b.example"));
    assert!(!text(&two, "xl/worksheets/_rels/sheet1.xml.rels").contains("a.example"));
    let gone = run(
        &two,
        json!([{ "op": "delete_hyperlink", "sheet": "Data", "cell": "A2" }]),
    )
    .0
    .bytes;
    assert!(notes_of(&gone, "Data").links.is_empty());
    assert!(!text(&gone, "xl/worksheets/sheet1.xml").contains("<hyperlinks"));
    assert!(!text(&gone, "xl/worksheets/_rels/sheet1.xml.rels").contains("b.example"));
}

#[test]
fn a_link_without_address_is_refused() {
    let r = crate::xlsx::test_support::try_run(
        &small_book(),
        json!([{ "op": "set_hyperlink", "sheet": "Data", "cell": "A2" }]),
    );
    assert!(r.is_err());
}
