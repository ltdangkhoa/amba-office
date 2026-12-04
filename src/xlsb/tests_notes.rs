//! Notes edited and moved in `.xlsb` files, saved back as `.xlsb` (BIN19).

use serde_json::json;

use super::records::{self, rt};
use super::save::entries;
use super::test_writer::*;
use super::tests_rich::{book_with, hlink_to, noted_book, ops, part, save, REL, S2};

const COMMENTS: &str = "xl/comments1.bin";
const VML: &str = "xl/drawings/vmlDrawing1.vml";
const LEGACY_DRAWING: u16 = 0x0227;

fn note_vml(cells: &[(u32, u32)]) -> String {
    let shapes: String = cells
        .iter()
        .enumerate()
        .map(|(i, c)| crate::xlsx::notes::shape_xml(1025 + i as u32, c.0, c.1))
        .collect();
    crate::xlsx::notes::new_vml(&shapes)
}

/// "Chi tiết" with notes on A2 ("Số liệu tạm") and B3 ("Kiểm tra"), a link on B2 and the
/// note boxes in a VML drawing named by a BrtLegacyDrawing.
fn vml_book() -> Vec<u8> {
    let mut s2 = sample_sheet2();
    s2.tail = vec![
        hlink_to(1, 1, "rId1"),
        rec(LEGACY_DRAWING, &B::new().wide("rId3").0),
    ];
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/hyperlink" Target="https://ambadesk.com/" TargetMode="External"/><Relationship Id="rId2" Type="{REL}/comments" Target="../comments1.bin"/><Relationship Id="rId3" Type="{REL}/vmlDrawing" Target="../drawings/vmlDrawing1.vml"/></Relationships>"#
    );
    let mut comments = comments_part("Kế toán", (1, 0), "Số liệu tạm");
    let second = [
        rec(
            super::notes::BEGIN_COMMENT,
            &B::new().u32(0).rfx(2, 2, 1, 1).raw(&[7; 16]).0,
        ),
        rec(
            super::notes::COMMENT_TEXT,
            &B::new().u8(0).wide("Kiểm tra").0,
        ),
        mark(0x027C),
    ]
    .concat();
    let at = comments.len() - 6; // before BrtEndCommentList and BrtEndComments
    comments.splice(at..at, second);
    book_with(
        s2,
        &[
            (
                "xl/worksheets/_rels/sheet2.bin.rels".into(),
                rels.into_bytes(),
            ),
            (COMMENTS.into(), comments),
            (VML.into(), note_vml(&[(1, 0), (2, 1)]).into_bytes()),
        ],
    )
}

/// The notes of each sheet of a `.xlsb`, read back through the converter.
fn notes_of(bytes: &[u8], sheet: &str) -> Vec<(u32, u32, String, String)> {
    let twin = super::convert(bytes).unwrap().xlsx;
    let mut wb = crate::xlsx::Workbook::open(twin).unwrap();
    let part = wb.sheet_part(sheet).unwrap();
    super::notes_out::keys(&wb.read_notes(&part).unwrap().comments)
}

fn note_blocks(data: &[u8]) -> Vec<Vec<u8>> {
    let recs = records::all(data).unwrap();
    let mut out = Vec::new();
    for (i, r) in recs.iter().enumerate() {
        if r.rt == super::notes::BEGIN_COMMENT {
            out.push(data[r.header.start..recs[i + 2].body.end].to_vec());
        }
    }
    out
}

#[test]
fn a_note_is_added_edited_and_deleted() {
    let book = vml_book();
    let before = note_blocks(&part(&book, COMMENTS));
    let out = save(
        &book,
        json!([
            { "op": "set_comment", "sheet": S2, "cell": "A2", "text": "Đã duyệt", "author": "Kế toán" },
            { "op": "delete_comment", "sheet": S2, "cell": "B3" },
            { "op": "set_comment", "sheet": S2, "cell": "C4", "text": "Mới", "author": "Thủ quỹ" },
        ]),
    );
    let notes = notes_of(&out, S2);
    assert_eq!(
        notes,
        vec![
            (1, 0, "Kế toán".into(), "Đã duyệt".into()),
            (3, 2, "Thủ quỹ".into(), "Mới".into()),
        ]
    );
    let after = note_blocks(&part(&out, COMMENTS));
    assert_eq!(after.len(), 2);
    assert!(!after.contains(&before[0]) && !after.contains(&before[1]));
    let vml = String::from_utf8(part(&out, VML)).unwrap();
    let cells: Vec<_> = super::notes_out::shapes(&vml)
        .into_iter()
        .filter_map(|s| s.2)
        .collect();
    assert_eq!(cells, vec![(1, 0), (3, 2)]);
    calamine_notes_open(&out);
}

#[test]
fn a_note_that_did_not_change_keeps_its_bytes() {
    let book = vml_book();
    let before = note_blocks(&part(&book, COMMENTS));
    let out = save(
        &book,
        json!([{ "op": "set_comment", "sheet": S2, "cell": "A2", "text": "Khác", "author": "Kế toán" }]),
    );
    let after = note_blocks(&part(&out, COMMENTS));
    assert_eq!(after[1], before[1]);
    assert_ne!(after[0], before[0]);
    assert_eq!(part(&out, VML), part(&book, VML));
}

#[test]
fn a_first_note_brings_its_parts() {
    let book = noted_book();
    let out = save(
        &book,
        json!([{ "op": "set_comment", "sheet": "Doanh thu", "cell": "D2", "text": "Ghi chú", "author": "AMBA" }]),
    );
    assert_eq!(
        notes_of(&out, "Doanh thu"),
        vec![(1, 3, "AMBA".into(), "Ghi chú".into())]
    );
    let names: Vec<String> = entries(&out).unwrap().into_iter().map(|e| e.0).collect();
    for n in [
        "xl/comments2.bin",
        "xl/drawings/vmlDrawing1.vml",
        "xl/worksheets/_rels/sheet1.bin.rels",
    ] {
        assert!(names.iter().any(|e| e == n), "{n} in {names:?}");
    }
    let sheet = part(&out, "xl/worksheets/sheet1.bin");
    assert!(records::all(&sheet)
        .unwrap()
        .iter()
        .any(|r| r.rt == LEGACY_DRAWING && r.depth == 1));
    let types = String::from_utf8(part(&out, "[Content_Types].xml")).unwrap();
    assert!(types.contains("/xl/comments2.bin") && types.contains("Extension=\"vml\""));
    // The note on "Chi tiết" did not change.
    assert_eq!(part(&out, COMMENTS), part(&book, COMMENTS));
    calamine_notes_open(&out);
}

fn calamine_notes_open(bytes: &[u8]) {
    use calamine::Reader;
    let mut wb = calamine::Xlsb::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    for name in wb.sheet_names() {
        wb.worksheet_range(&name).unwrap();
    }
}

/// Saves `v` on `book` with `tamper` applied to the output before the gate.
fn tampered(book: &[u8], v: serde_json::Value, tamper: impl Fn(&mut Vec<(String, Vec<u8>)>)) {
    let r = crate::edit::edit_xlsb_with(
        book,
        &ops(v),
        |_| Ok(()),
        |bytes| {
            let mut parts = entries(bytes).unwrap();
            tamper(&mut parts);
            *bytes = zip_parts(&parts);
        },
    );
    assert_eq!(r.err().unwrap().code, "gate_bin_rejected");
}

fn edit_a2() -> serde_json::Value {
    json!([{ "op": "set_comment", "sheet": S2, "cell": "A2", "text": "Đã duyệt", "author": "Kế toán" }])
}

#[test]
fn the_gate_rejects_a_wrong_note_text() {
    tampered(&vml_book(), edit_a2(), |parts| {
        let p = parts.iter_mut().find(|p| p.0 == COMMENTS).unwrap();
        let text = records::all(&p.1)
            .unwrap()
            .into_iter()
            .find(|r| r.rt == super::notes::COMMENT_TEXT)
            .unwrap();
        p.1[text.body.start + 5] ^= 1;
    });
}

#[test]
fn the_gate_rejects_a_drawing_changed_outside_its_notes() {
    tampered(&vml_book(), edit_a2(), |parts| {
        let p = parts.iter_mut().find(|p| p.0 == VML).unwrap();
        let text = String::from_utf8(p.1.clone()).unwrap();
        p.1 = text
            .replace("coordsize=\"21600,21600\"", "coordsize=\"1,1\"")
            .into_bytes();
    });
}

#[test]
fn the_gate_rejects_a_foreign_relationship() {
    tampered(&noted_book(), edit_a2(), |parts| {
        let p = parts
            .iter_mut()
            .find(|p| p.0 == "xl/worksheets/_rels/sheet2.bin.rels")
            .unwrap();
        let text = String::from_utf8(p.1.clone()).unwrap();
        let extra = format!(
            r#"<Relationship Id="rId9" Type="{REL}/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#
        );
        p.1 = text.replace("</Relationships>", &extra).into_bytes();
    });
}

#[test]
fn threaded_comments_still_refuse_note_edits() {
    let _ = rt::HLINK;
    let mut parts = entries(&noted_book()).unwrap();
    parts.push(("xl/persons/person.xml".into(), b"<personList/>".to_vec()));
    let e = crate::edit::edit_xlsb_bytes(&zip_parts(&parts), &ops(edit_a2()))
        .err()
        .unwrap();
    assert_eq!(e.code, "xlsb_edit_unsupported", "{}", e.reason);
}

fn vml_cells(bytes: &[u8]) -> Vec<(u32, u32)> {
    let text = String::from_utf8(part(bytes, VML)).unwrap();
    super::notes_out::shapes(&text)
        .into_iter()
        .filter_map(|s| s.2)
        .collect()
}

#[test]
fn notes_follow_an_inserted_row() {
    let book = vml_book();
    let out = save(
        &book,
        json!([{ "op": "insert_rows", "sheet": S2, "before": 1, "count": 2 }]),
    );
    let cells: Vec<_> = notes_of(&out, S2).iter().map(|n| (n.0, n.1)).collect();
    assert_eq!(cells, vec![(3, 0), (4, 1)]);
    assert_eq!(vml_cells(&out), vec![(3, 0), (4, 1)]);
    let vml = String::from_utf8(part(&out, VML)).unwrap();
    // shape_xml anchors the box of A2 on rows 0..4; it moved down by two.
    assert!(
        vml.contains("<x:Anchor>1, 15, 2, 2, 3, 15, 6, 16</x:Anchor>"),
        "{vml}"
    );
    // Only the anchors changed: the text and ids keep their bytes.
    let (a, b) = (
        note_blocks(&part(&book, COMMENTS)),
        note_blocks(&part(&out, COMMENTS)),
    );
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.len(), y.len());
        assert_eq!(x[x.len() - 40..], y[y.len() - 40..]);
    }
    calamine_notes_open(&out);
}

#[test]
fn a_note_goes_with_its_deleted_row_or_column() {
    let book = vml_book();
    let out = save(
        &book,
        json!([{ "op": "delete_rows", "sheet": S2, "from": 3, "count": 1, "allow_ref_errors": true }]),
    );
    assert_eq!(
        notes_of(&out, S2),
        vec![(1, 0, "Kế toán".into(), "Số liệu tạm".into())]
    );
    assert_eq!(vml_cells(&out), vec![(1, 0)]);
    assert_eq!(
        note_blocks(&part(&out, COMMENTS)),
        note_blocks(&part(&book, COMMENTS))[..1]
    );
    let out = save(
        &book,
        json!([{ "op": "delete_cols", "sheet": S2, "from": "A", "count": 1, "allow_ref_errors": true }]),
    );
    let cells: Vec<_> = notes_of(&out, S2).iter().map(|n| (n.0, n.1)).collect();
    assert_eq!(cells, vec![(2, 0)]);
    assert_eq!(vml_cells(&out), vec![(2, 0)]);
}

#[test]
fn a_row_edit_and_a_note_edit_in_one_batch() {
    let out = save(
        &vml_book(),
        json!([
            { "op": "insert_rows", "sheet": S2, "before": 1, "count": 1 },
            { "op": "set_comment", "sheet": S2, "cell": "D9", "text": "Sau", "author": "AMBA" },
        ]),
    );
    let cells: Vec<_> = notes_of(&out, S2).iter().map(|n| (n.0, n.1)).collect();
    assert_eq!(cells, vec![(2, 0), (3, 1), (8, 3)]);
}

#[test]
fn the_gate_rejects_a_note_box_left_behind() {
    tampered(
        &vml_book(),
        json!([{ "op": "insert_rows", "sheet": S2, "before": 1, "count": 1 }]),
        |parts| {
            let p = parts.iter_mut().find(|p| p.0 == VML).unwrap();
            p.1 = note_vml(&[(1, 0), (2, 1)]).into_bytes();
        },
    );
}

#[test]
fn a_drawing_with_controls_still_refuses_row_edits() {
    let mut parts = entries(&vml_book()).unwrap();
    let p = parts.iter_mut().find(|p| p.0 == VML).unwrap();
    let text = String::from_utf8(p.1.clone()).unwrap();
    let button = r##"<v:shape id="_x0000_s2000" type="#_x0000_t201"><x:ClientData ObjectType="Button"/></v:shape></xml>"##;
    p.1 = text.replace("</xml>", button).into_bytes();
    let op = json!([{ "op": "insert_rows", "sheet": S2, "before": 1, "count": 1 }]);
    let e = crate::edit::edit_xlsb_bytes(&zip_parts(&parts), &ops(op))
        .err()
        .unwrap();
    assert_eq!(e.code, "xlsb_structure_unsupported", "{}", e.reason);
}
