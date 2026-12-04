use super::*;

const SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:C3"/><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="3" width="12" style="4" customWidth="1"/><col min="4" max="16384" width="9" style="2"/></cols><sheetData><row r="1" spans="1:3" s="5" customFormat="1"><c r="A1" t="inlineStr"><is><t>a &lt;row r="2"&gt;</t></is></c></row><row r="2" ht="20" customHeight="1"><c r="B2"><v>2</v></c></row><row r="3" spans="1:3"><c r="C3" s="1"/></row></sheetData><rowBreaks count="0"/></worksheet>"#;

fn text(b: &[u8]) -> &str {
    std::str::from_utf8(b).unwrap()
}

#[test]
fn widths_split_the_span_and_keep_its_style() {
    let p = patch_sheet_sizes(SHEET.as_bytes(), &[(1, 30.5), (4, 0.0)], &[])
        .unwrap()
        .unwrap();
    let cols = text(p.cols_xml.as_deref().unwrap());
    assert_eq!(
        cols,
        r#"<cols><col min="1" max="1" width="12" style="4" customWidth="1"/><col min="2" max="2" width="30.5" style="4" customWidth="1"/><col min="3" max="3" width="12" style="4" customWidth="1"/><col min="4" max="4" width="9" style="2"/><col min="5" max="5" width="0" style="2" customWidth="1" hidden="1"/><col min="6" max="16384" width="9" style="2"/></cols>"#
    );
    // Only <cols> changed.
    let i = SHEET.find("<cols>").unwrap();
    let out = text(&p.xml);
    assert_eq!(&out[..i], &SHEET[..i]);
    assert!(out.ends_with(&SHEET[SHEET.find("</cols>").unwrap() + 7..]));
    assert!(p.row_tags.is_empty());
}

#[test]
fn a_sheet_without_cols_gets_them_before_sheet_data() {
    let src = SHEET.replace(
        &SHEET[SHEET.find("<cols>").unwrap()..SHEET.find("</cols>").unwrap() + 7],
        "",
    );
    let p = patch_sheet_sizes(src.as_bytes(), &[(0, 20.0)], &[])
        .unwrap()
        .unwrap();
    assert!(text(&p.xml).contains(r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="20" customWidth="1"/></cols><sheetData>"#));
}

#[test]
fn row_heights_patch_only_the_row_tags() {
    let p = patch_sheet_sizes(
        SHEET.as_bytes(),
        &[],
        &[(0, Some(33.0)), (1, None), (2, Some(0.0))],
    )
    .unwrap()
    .unwrap();
    let out = text(&p.xml);
    assert!(
        out.contains(
            r#"<row r="1" spans="1:3" s="5" customFormat="1" ht="33" customHeight="1"><c r="A1""#
        ),
        "{out}"
    );
    assert!(out.contains(r#"<row r="2"><c r="B2">"#), "{out}");
    assert!(
        out.contains(r#"<row r="3" spans="1:3" hidden="1" customHeight="1"><c r="C3""#),
        "{out}"
    );
    // Text that looks like a row tag is never touched.
    assert!(out.contains("a &lt;row r=\"2\"&gt;"));
    assert_eq!(
        p.row_tags.iter().map(|t| t.0).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    // Shown again after hiding: the hidden flag goes.
    let again = patch_sheet_sizes(&p.xml, &[], &[(2, Some(18.0))])
        .unwrap()
        .unwrap();
    assert!(
        text(&again.xml).contains(r#"<row r="3" spans="1:3" customHeight="1" ht="18">"#),
        "{}",
        text(&again.xml)
    );
}

#[test]
fn shapes_left_to_the_engine() {
    // No <row> for the row: the engine inserts one.
    assert!(patch_sheet_sizes(SHEET.as_bytes(), &[], &[(9, Some(30.0))])
        .unwrap()
        .is_none());
    // Automatic height on a row with nothing else: the engine drops the row.
    let bare = SHEET.replace(
        r#"<row r="2" ht="20" customHeight="1"><c r="B2"><v>2</v></c></row>"#,
        r#"<row r="2" ht="20" customHeight="1"/>"#,
    );
    assert!(patch_sheet_sizes(bare.as_bytes(), &[], &[(1, None)])
        .unwrap()
        .is_none());
    // Prefixed namespace.
    let prefixed = SHEET
        .replace("<worksheet ", "<x:worksheet ")
        .replace("</worksheet>", "</x:worksheet>");
    assert!(patch_sheet_sizes(prefixed.as_bytes(), &[(0, 9.0)], &[])
        .unwrap()
        .is_none());
    // Out of range.
    assert!(patch_sheet_sizes(SHEET.as_bytes(), &[(0, 300.0)], &[]).is_err());
}
