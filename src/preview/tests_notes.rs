//! `Document::sheet_notes`: notes, threads and hyperlinks in render-ts `SpreadsheetSheetNotes`
//! shape, checked against the edit side's readers.

use serde_json::{json, Value};

use super::*;
use crate::xlsx::notes::LinkTarget;
use crate::xlsx::Workbook;

/// "Sổ 1" with a note turned thread (a reply, resolved), a plain note and two links;
/// "Plain" with nothing.
fn book() -> Vec<u8> {
    let mut w = rust_xlsxwriter::Workbook::new();
    let ws = w.add_worksheet().set_name("Sổ 1").unwrap();
    for r in 0..6u32 {
        ws.write_number(r, 0, f64::from(r)).unwrap();
    }
    w.add_worksheet()
        .set_name("Plain")
        .unwrap()
        .write_string(0, 0, "x")
        .unwrap();
    let mut wb = Workbook::open(w.save_to_buffer().unwrap()).unwrap();
    let part = wb.sheet_part("Sổ 1").unwrap();
    wb.set_comment(&part, 1, 1, "Kiểm tra số", "Lan").unwrap();
    wb.reply_comment(
        &part,
        1,
        1,
        "Đã sửa",
        "Minh",
        Some("2026-12-01T10:00:00.00"),
    )
    .unwrap();
    wb.resolve_comment(&part, 1, 1, true).unwrap();
    wb.set_comment(&part, 3, 0, "Chỉ ghi chú", "An").unwrap();
    wb.set_hyperlink(
        &part,
        2,
        2,
        &LinkTarget::Url("https://example.com/a".into()),
        Some("Mở"),
    )
    .unwrap();
    wb.set_hyperlink(&part, 4, 0, &LinkTarget::Location("Plain!A1".into()), None)
        .unwrap();
    wb.save().unwrap()
}

#[test]
fn sheet_notes_lists_notes_threads_and_links_in_the_grid_shape() {
    let bytes = book();
    let mut doc = Document::open(&bytes, Some("notes.xlsx"), &Limits::default()).unwrap();
    let v: Value = serde_json::from_str(&doc.sheet_notes(0).unwrap()).unwrap();

    let mut comments = v["comments"].as_array().unwrap().clone();
    comments.sort_by_key(|c| c["row"].as_u64());
    assert_eq!(comments.len(), 2, "{v}");
    let first = &comments[0];
    assert_eq!(first["place"], "'Sổ 1'!B2");
    assert_eq!(
        (first["row"].clone(), first["col"].clone()),
        (json!(1), json!(1))
    );
    assert_eq!(first["author"], "Lan");
    assert_eq!(first["text"], "Kiểm tra số");
    assert_eq!(first["done"], true);
    assert_eq!(first["byAgent"], false);
    assert_eq!(first["replies"].as_array().unwrap().len(), 1);
    assert_eq!(first["replies"][0]["author"], "Minh");
    assert_eq!(first["replies"][0]["text"], "Đã sửa");
    assert_eq!(first["replies"][0]["at"], "2026-12-01T10:00:00.00");
    assert_eq!(first["replies"][0]["byAgent"], false);
    let second = &comments[1];
    assert_eq!(second["place"], "'Sổ 1'!A4");
    assert_eq!(second["author"], "An");
    assert_eq!(second["text"], "Chỉ ghi chú");
    assert_eq!(second["at"], Value::Null);
    assert_eq!(second["done"], false);
    assert_eq!(second["replies"], json!([]));

    let mut links = v["links"].as_array().unwrap().clone();
    links.sort_by_key(|l| l["row"].as_u64());
    assert_eq!(
        Value::Array(links),
        json!([
            {"row": 2, "col": 2, "lastRow": 2, "lastCol": 2, "url": "https://example.com/a",
             "location": null, "tooltip": "Mở"},
            {"row": 4, "col": 0, "lastRow": 4, "lastCol": 0, "url": null,
             "location": "Plain!A1", "tooltip": null},
        ])
    );

    // The edit side reads the same notes and links.
    let mut wb = Workbook::open(bytes.clone()).unwrap();
    let part = wb.sheet_part("Sổ 1").unwrap();
    let legacy = wb.read_notes(&part).unwrap();
    for c in &legacy.comments {
        let ours = comments
            .iter()
            .find(|x| {
                (x["row"].as_u64(), x["col"].as_u64()) == (Some(c.row.into()), Some(c.col.into()))
            })
            .unwrap();
        assert_eq!(
            (ours["author"].as_str(), ours["text"].as_str()),
            (Some(c.author.as_str()), Some(c.text.as_str()))
        );
    }
    assert_eq!(legacy.links.len(), 2);
    let threads = wb.read_threads(&part).unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].entries.len(), 2);

    // A sheet without notes; past the last sheet.
    assert_eq!(doc.sheet_notes(1).unwrap(), r#"{"comments":[],"links":[]}"#);
    assert!(matches!(doc.sheet_notes(2), Err(Error::OutOfRange)));
    // The grid keeps the whole read: the layout is exact now.
    assert!(doc.sheet_layout(0).unwrap().complete);
}

#[test]
fn sheet_notes_refuses_a_document() {
    let docx = super::synth::docx(1, None);
    let mut doc = Document::open(&docx, Some("a.docx"), &Limits::default()).unwrap();
    assert!(matches!(doc.sheet_notes(0), Err(Error::Unsupported(_))));
}
