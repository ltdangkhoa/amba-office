//! Comments (legacy + VML note, threaded), hyperlinks, one-row conditional formats and
//! validations move with their row when a range is sorted; multi-row ones stay. Every
//! output passes the gate (the Office verifier).

use std::io::{Cursor, Read, Write};

use rust_xlsxwriter::{ConditionalFormatFormula, DataValidation, Format, Note, Workbook as Writer};
use serde_json::json;

use crate::xlsx::test_support::{model, part_text, parts, run, value};

const SHEET_XML: &str = "xl/worksheets/sheet1.xml";
const THREADED: &str = "xl/threadedComments/threadedComment1.xml";

/// BCTC: header A1:C1, C2:C5 = 30, 10, 40, 20; a note on B2, a link on A3, a one-row CF on
/// A4:C4 (`=$C4>35`), a CF on A2:A5, a CF on E2 (outside), a list validation on B5.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("BCTC").unwrap();
    for (c, h) in ["Mã", "Tên", "Số"].iter().enumerate() {
        s.write_string(0, c as u16, *h).unwrap();
    }
    for (i, (code, name, n)) in [
        ("111", "Tiền", 30.0),
        ("112", "Gửi", 10.0),
        ("131", "Thu", 40.0),
        ("133", "Thuế", 20.0),
    ]
    .iter()
    .enumerate()
    {
        let r = i as u32 + 1;
        s.write_string(r, 0, *code).unwrap();
        s.write_string(r, 1, *name).unwrap();
        s.write_number(r, 2, *n).unwrap();
    }
    s.insert_note(1, 1, &Note::new("ghi chú 30").set_author("AMBA"))
        .unwrap();
    s.write_url(2, 0, "https://example.com/112").unwrap();
    let bold = Format::new().set_bold();
    s.add_conditional_format(
        3,
        0,
        3,
        2,
        &ConditionalFormatFormula::new()
            .set_rule("=$C4>35")
            .set_format(&bold),
    )
    .unwrap();
    s.add_conditional_format(
        1,
        0,
        4,
        0,
        &ConditionalFormatFormula::new()
            .set_rule("=$C2>0")
            .set_format(&bold),
    )
    .unwrap();
    s.add_conditional_format(
        1,
        4,
        1,
        4,
        &ConditionalFormatFormula::new()
            .set_rule("=TRUE")
            .set_format(&bold),
    )
    .unwrap();
    s.add_data_validation(
        4,
        1,
        4,
        1,
        &DataValidation::new()
            .allow_list_strings(&["Thuế", "Phí"])
            .unwrap(),
    )
    .unwrap();
    wb.save_to_buffer().unwrap()
}

/// `bytes` with a threaded comment on C2 added (part, sheet relationship, content type).
fn with_threaded(bytes: &[u8]) -> Vec<u8> {
    let mut zin = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for i in 0..zin.len() {
        let mut e = zin.by_index(i).unwrap();
        let name = e.name().unwrap().to_string();
        let mut data = Vec::new();
        e.read_to_end(&mut data).unwrap();
        let mut text = String::from_utf8(data.clone()).unwrap_or_default();
        if name == "[Content_Types].xml" {
            text = text.replace("</Types>", r#"<Override PartName="/xl/threadedComments/threadedComment1.xml" ContentType="application/vnd.ms-excel.threadedcomments+xml"/></Types>"#);
            data = text.into_bytes();
        } else if name == "xl/worksheets/_rels/sheet1.xml.rels" {
            text = text.replace("</Relationships>", r#"<Relationship Id="rId90" Type="http://schemas.microsoft.com/office/2017/10/relationships/threadedComment" Target="../threadedComments/threadedComment1.xml"/></Relationships>"#);
            data = text.into_bytes();
        }
        out.start_file(name, opts).unwrap();
        out.write_all(&data).unwrap();
    }
    out.start_file(THREADED, opts).unwrap();
    out.write_all(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments"><threadedComment ref="C2" dT="2026-11-18T08:00:00.00" personId="{00000000-0000-0000-0000-000000000001}" id="{00000000-0000-0000-0000-000000000002}"><text>xem lại số 30</text></threadedComment></ThreadedComments>"#.as_bytes())
        .unwrap();
    out.finish().unwrap().into_inner()
}

#[test]
fn comments_links_and_one_row_formats_move_with_their_row() {
    let input = with_threaded(&book());
    let (out, gate) = run(
        &input,
        json!([{ "op": "sort_range", "sheet": "BCTC", "range": "A1:C5", "key": "C", "header": true }]),
    );
    assert!(gate.ok);
    let m = model(&out.bytes);
    // 10 (row 3) → 2, 20 (row 5) → 3, 30 (row 2) → 4, 40 (row 4) → 5.
    let names: Vec<String> = (2..=5)
        .map(|r| value(&m, "BCTC", &format!("B{r}")))
        .collect();
    assert_eq!(names, ["Gửi", "Thuế", "Tiền", "Thu"]);

    // The note of "Tiền" (B2) is now on B4, in the comments part and its VML shape.
    let p = parts(&out.bytes);
    let comments = p
        .keys()
        .find(|k| k.starts_with("xl/comments"))
        .expect("comments part")
        .clone();
    let c = part_text(&out.bytes, &comments);
    assert!(c.contains(r#"<comment ref="B4""#), "{c}");
    let vml_name = p
        .keys()
        .find(|k| k.ends_with(".vml"))
        .expect("vml part")
        .clone();
    let vml = part_text(&out.bytes, &vml_name);
    assert!(vml.contains("<x:Row>3</x:Row>"), "{vml}");
    assert!(vml.contains("<x:Column>1</x:Column>"), "{vml}");
    let cm = &m.sheet("BCTC").unwrap().comments;
    assert!(
        cm.len() == 1 && cm[0].starts_with("B4: ") && cm[0].ends_with("ghi chú 30"),
        "{cm:?}"
    );
    // The threaded comment of C2 is on C4.
    let t = part_text(&out.bytes, THREADED);
    assert!(t.contains(r#"<threadedComment ref="C4""#), "{t}");

    let xml = part_text(&out.bytes, SHEET_XML);
    // The link of "Gửi" (A3) is on A2, still pointing at its relationship.
    assert!(
        xml.contains(r#"<hyperlink ref="A2" r:id="rId1"/>"#),
        "{xml}"
    );
    let rels = part_text(&out.bytes, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(rels.contains("https://example.com/112"), "{rels}");
    // The one-row CF of "Thu" (row 4) is on row 5 and its formula follows; the CF over
    // A2:A5 and the one outside the sorted columns stay.
    assert!(
        xml.contains(r#"<conditionalFormatting sqref="A5:C5">"#),
        "{xml}"
    );
    assert!(xml.contains("<formula>$C5&gt;35</formula>"), "{xml}");
    assert!(
        xml.contains(r#"<conditionalFormatting sqref="A2:A5">"#),
        "{xml}"
    );
    assert!(xml.contains("<formula>$C2&gt;0</formula>"), "{xml}");
    assert!(
        xml.contains(r#"<conditionalFormatting sqref="E2">"#),
        "{xml}"
    );
    // The validation of "Thuế" (B5) is on B3.
    assert!(xml.contains(r#"sqref="B3""#), "{xml}");
    assert!(!xml.contains(r#"sqref="B5""#), "{xml}");
}

#[test]
fn a_sorted_range_leaves_the_objects_alone() {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("BCTC").unwrap();
    for r in 0..4u32 {
        s.write_number(r, 0, f64::from(r)).unwrap();
    }
    s.insert_note(2, 0, &Note::new("n")).unwrap();
    let input = wb.save_to_buffer().unwrap();
    let (out, _) = run(
        &input,
        json!([{ "op": "sort_range", "sheet": "BCTC", "range": "A1:A4", "key": "A" }]),
    );
    assert_eq!(
        model(&out.bytes).sheet("BCTC").unwrap().comments,
        model(&input).sheet("BCTC").unwrap().comments
    );
}
