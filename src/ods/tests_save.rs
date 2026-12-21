//! Edits saved back into `.ods` packages: round trips through the converter, what survives
//! byte for byte, refusals and the gate.

use std::io::Read as _;

use super::test_writer::{content, ods, package, sample_book, settings};
use crate::edit::{edit_ods_bytes, edit_ods_with};
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Value as V, Workbook};

fn ops(json: &str) -> Vec<Op> {
    serde_json::from_str(json).expect("ops")
}

fn view(bytes: &[u8]) -> Workbook {
    Workbook::from_bytes(super::convert(bytes).expect("converts").xlsx).expect("opens")
}

fn entry(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut out = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut out).ok()?;
    Some(out)
}

fn text(bytes: &[u8], name: &str) -> String {
    String::from_utf8(entry(bytes, name).expect("entry")).unwrap()
}

/// (value as text, formula) of a cell.
fn cell(wb: &Workbook, sheet: &str, row: u32, col: u32) -> (String, Option<String>) {
    let s = wb.sheet(sheet, Formulas::Cached).unwrap();
    match s.cell(row, col) {
        Some(c) => (s.display_text(&c), c.formula.map(|f| f.into_owned())),
        None => (String::new(), None),
    }
}

fn edit(input: &[u8], json: &str) -> Vec<u8> {
    match edit_ods_bytes(input, &ops(json)) {
        Ok(e) => e.bytes,
        Err(e) => panic!("{e}"),
    }
}

const MANIFEST_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>"#;

/// A book with things the converter does not read: a note, a picture frame, a chart object
/// with its own parts, a validation, a conditional format, a named range and settings.
fn rich_book() -> Vec<u8> {
    let tables = r#"<table:content-validations><table:content-validation table:name="val1" table:condition="of:cell-content-is-between(1;[$Data.A1])" table:base-cell-address="Data.B2"/></table:content-validations><table:table table:name="Data"><table:shapes><draw:frame draw:z-index="0" svg:width="5cm" svg:height="3cm" svg:x="1cm" svg:y="1cm"><draw:object xlink:href="./Object 1" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/></draw:frame></table:shapes><table:table-column table:number-columns-repeated="3"/><table:table-row><table:table-cell office:value-type="float" office:value="10"><text:p>10</text:p></table:table-cell><table:table-cell office:value-type="string"><office:annotation><dc:creator>An</dc:creator><text:p>a note</text:p></office:annotation><text:p>noted</text:p></table:table-cell><table:table-cell/></table:table-row><table:table-row><table:table-cell office:value-type="float" office:value="20"><text:p>20</text:p></table:table-cell><table:table-cell table:content-validation-name="val1" office:value-type="float" office:value="5"><text:p>5</text:p></table:table-cell><table:table-cell table:formula="of:=SUM([.A1:.A2])" office:value-type="float" office:value="30"><text:p>30</text:p></table:table-cell></table:table-row><table:table-row table:number-rows-repeated="1000"><table:table-cell table:number-columns-repeated="3"/></table:table-row><calcext:conditional-formats><calcext:conditional-format calcext:target-range-address="Data.A1:Data.A10"><calcext:condition calcext:apply-style-name="Good" calcext:value="&gt;5" calcext:base-cell-address="Data.A1"/></calcext:conditional-format></calcext:conditional-formats></table:table><table:table table:name="Other"><table:table-row><table:table-cell table:formula="of:=[$Data.A2]*2" office:value-type="float" office:value="40"><text:p>40</text:p></table:table-cell></table:table-row></table:table><table:named-expressions><table:named-range table:name="Block" table:base-cell-address="$Data.$A$1" table:cell-range-address="$Data.$A$1:.$A$2"/></table:named-expressions>"#;
    let body = content("", tables).replace(
        "xmlns:manifest=",
        r#"xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:calcext2="urn:x" xmlns:manifest="#,
    );
    let manifest = format!(
        r#"{MANIFEST_HEAD}<manifest:file-entry manifest:full-path="settings.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="Object 1/content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="Object 1/" manifest:media-type="application/vnd.oasis.opendocument.chart"/><manifest:file-entry manifest:full-path="Pictures/p.png" manifest:media-type="image/png"/></manifest:manifest>"#
    );
    package(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("META-INF/manifest.xml", &manifest),
        ("content.xml", &body),
        ("settings.xml", &settings("Data", &[])),
        ("Object 1/content.xml", "<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"><office:body><office:chart/></office:body></office:document-content>"),
        ("Pictures/p.png", "\u{89}PNG not really"),
    ])
}

#[test]
fn cell_edits_round_trip() {
    let out = edit(
        &sample_book(),
        r#"[{"op":"set_cells","sheet":"Sổ","cells":[{"cell":"A1","value":"mới  thôi"},{"cell":"B1","value":4.25},{"cell":"C3","formula":"A2*3"},{"cell":"A4","value":true}]}]"#,
    );
    let wb = view(&out);
    assert_eq!(cell(&wb, "Sổ", 0, 0).0, "mới  thôi");
    assert_eq!(cell(&wb, "Sổ", 0, 1).0, "4.25");
    assert_eq!(cell(&wb, "Sổ", 2, 2), ("9".into(), Some("A2*3".into())));
    assert_eq!(cell(&wb, "Sổ", 3, 0).0, "TRUE");
    assert_eq!(cell(&wb, "Sổ", 1, 1), ("6".into(), Some("A2*2".into())));
    assert_eq!(cell(&wb, "Data", 0, 0).0, "7");
    let c = text(&out, "content.xml");
    assert!(c.contains(r#"table:formula="of:=[.A2]*3""#), "{c}");
    // The untouched sheet's bytes are as they were.
    let data = r#"<table:table table:name="Data"><table:table-row><table:table-cell office:value-type="float" office:value="7"/></table:table-row></table:table>"#;
    assert!(c.contains(data));
}

#[test]
fn a_dependent_formula_gets_its_new_result() {
    let out = edit(
        &sample_book(),
        r#"[{"op":"set_cells","sheet":"Sổ","cells":[{"cell":"A2","value":10}]}]"#,
    );
    let wb = view(&out);
    assert_eq!(cell(&wb, "Sổ", 1, 1), ("20".into(), Some("A2*2".into())));
}

#[test]
fn a_no_op_save_keeps_every_part() {
    let input = rich_book();
    let e = edit_ods_bytes(&input, &[]).unwrap();
    for name in [
        "mimetype",
        "META-INF/manifest.xml",
        "content.xml",
        "settings.xml",
        "Object 1/content.xml",
        "Pictures/p.png",
    ] {
        assert_eq!(entry(&e.bytes, name), entry(&input, name), "{name}");
    }
    assert_eq!(e.report.cells_written, 0);
}

#[test]
fn unknown_content_survives_an_edit() {
    let input = rich_book();
    let e = edit_ods_bytes(
        &input,
        &ops(r#"[{"op":"set_cells","sheet":"Data","cells":[{"cell":"C1","value":"x"}]}]"#),
    )
    .unwrap();
    let (a, b) = (text(&input, "content.xml"), text(&e.bytes, "content.xml"));
    for kept in [
        "<office:annotation><dc:creator>An</dc:creator><text:p>a note</text:p></office:annotation>",
        "<table:shapes><draw:frame",
        "<table:content-validations><table:content-validation table:name=\"val1\"",
        "<calcext:conditional-formats>",
        "<table:named-range table:name=\"Block\"",
        "table:content-validation-name=\"val1\"",
    ] {
        assert!(a.contains(kept) && b.contains(kept), "{kept}");
    }
    for name in [
        "Object 1/content.xml",
        "Pictures/p.png",
        "settings.xml",
        "META-INF/manifest.xml",
        "styles.xml",
    ] {
        assert_eq!(entry(&e.bytes, name), entry(&input, name), "{name}");
    }
    assert_eq!(
        e.check.changes.first().map(String::as_str),
        Some("rewrote content.xml")
    );
    // mimetype first and stored.
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&e.bytes)).unwrap();
    let first = zip.by_index_raw(0).unwrap();
    assert_eq!(first.name().unwrap(), "mimetype");
    assert_eq!(first.compression(), zip::CompressionMethod::Stored);
}

#[test]
fn a_repeated_row_is_split_only_where_the_edit_lands() {
    let rows = r#"<table:table-row table:number-rows-repeated="100000"><table:table-cell table:number-columns-repeated="4"/></table:table-row>"#;
    let input = ods(&content(
        "",
        &format!(
            r#"<table:table table:name="S"><table:table-column table:number-columns-repeated="4"/>{rows}</table:table>"#
        ),
    ));
    let out = edit(
        &input,
        r#"[{"op":"set_cells","sheet":"S","cells":[{"cell":"B500","value":1}]}]"#,
    );
    let c = text(&out, "content.xml");
    assert!(
        c.contains(r#"<table:table-row table:number-rows-repeated="499">"#),
        "{c}"
    );
    assert!(
        c.contains(r#"<table:table-row table:number-rows-repeated="99500">"#),
        "{c}"
    );
    assert!(c.contains(r#"<table:table-cell/><table:table-cell office:value-type="float" office:value="1" calcext:value-type="float"><text:p>1</text:p></table:table-cell><table:table-cell table:number-columns-repeated="2"/>"#), "{c}");
    assert_eq!(cell(&view(&out), "S", 499, 1).0, "1");
}

#[test]
fn row_inserts_move_formulas_names_validations_and_formats() {
    let input = rich_book();
    let e = edit_ods_bytes(
        &input,
        &ops(r#"[{"op":"insert_rows","sheet":"Data","before":2,"count":2}]"#),
    )
    .unwrap();
    let wb = view(&e.bytes);
    assert_eq!(
        cell(&wb, "Data", 3, 2),
        ("30".into(), Some("SUM(A1:A4)".into()))
    );
    assert_eq!(
        cell(&wb, "Other", 0, 0),
        ("40".into(), Some("Data!A4*2".into()))
    );
    let c = text(&e.bytes, "content.xml");
    assert!(
        c.contains(r#"table:cell-range-address="Data.$A$1:Data.$A$4""#),
        "{c}"
    );
    assert!(c.contains(r#"table:base-cell-address="Data.B4""#), "{c}");
    assert!(
        c.contains(r#"calcext:target-range-address="Data.A1:Data.A12""#),
        "{c}"
    );
    assert!(c.contains("of:cell-content-is-between(1;[$Data.A1])"));
    assert_eq!(e.report.structure_steps, 1);
}

#[test]
fn row_and_column_deletes_turn_lost_references_into_ref_errors() {
    let input = rich_book();
    let out = edit(
        &input,
        r#"[{"op":"delete_rows","sheet":"Data","from":2,"count":1,"allow_ref_errors":true}]"#,
    );
    let wb = view(&out);
    assert_eq!(cell(&wb, "Other", 0, 0).1.as_deref(), Some("#REF!*2"));
    let out = edit(
        &input,
        r#"[{"op":"delete_rows","sheet":"Data","from":1,"count":1,"allow_ref_errors":true}]"#,
    );
    let wb = view(&out);
    assert_eq!(cell(&wb, "Data", 0, 2).1.as_deref(), Some("SUM(A1:A1)"));
    assert_eq!(cell(&wb, "Other", 0, 0).1.as_deref(), Some("Data!A1*2"));
    let out = edit(
        &input,
        r#"[{"op":"delete_cols","sheet":"Data","from":"A","count":1,"allow_ref_errors":true}]"#,
    );
    let wb = view(&out);
    assert_eq!(cell(&wb, "Data", 1, 1).1.as_deref(), Some("SUM(#REF!)"));
    assert_eq!(cell(&wb, "Data", 0, 0).0, "noted");
}

#[test]
fn column_inserts_shift_cells_and_references() {
    let out = edit(
        &sample_book(),
        r#"[{"op":"insert_cols","sheet":"Sổ","before":"A","count":2}]"#,
    );
    let wb = view(&out);
    assert_eq!(cell(&wb, "Sổ", 0, 2).0, "xin chào");
    assert_eq!(cell(&wb, "Sổ", 1, 3), ("6".into(), Some("C2*2".into())));
}

#[test]
fn sheets_are_added_renamed_moved_and_deleted() {
    let input = rich_book();
    let out = edit(
        &input,
        r#"[{"op":"add_sheet","name":"New"},{"op":"set_cells","sheet":"New","cells":[{"cell":"A1","formula":"Data!A1+1"}]},{"op":"rename_sheet","from":"Data","to":"Dữ liệu"},{"op":"move_sheet","name":"New","to":0}]"#,
    );
    let wb = view(&out);
    assert_eq!(wb.sheet_names(), ["New", "Dữ liệu", "Other"]);
    assert_eq!(
        cell(&wb, "New", 0, 0),
        ("11".into(), Some("'Dữ liệu'!A1+1".into()))
    );
    assert_eq!(
        cell(&wb, "Other", 0, 0).1.as_deref(),
        Some("'Dữ liệu'!A2*2")
    );
    let s = text(&out, "settings.xml");
    assert!(s.contains(">Dữ liệu</config:config-item>"), "{s}");
    let out = edit(&input, r#"[{"op":"delete_sheet","name":"Other"}]"#);
    assert_eq!(view(&out).sheet_names(), ["Data"]);
}

#[test]
fn formats_become_automatic_styles_and_are_reused() {
    let out = edit(
        &sample_book(),
        r##"[{"op":"set_format","sheet":"Sổ","range":"A1:B1","style":{"bold":true,"fill":"FFFF00","num_format":"#,##0.00"}},{"op":"set_format","sheet":"Data","range":"A1","style":{"bold":true,"fill":"FFFF00","num_format":"#,##0.00"}}]"##,
    );
    let c = text(&out, "content.xml");
    assert_eq!(c.matches(r#"style:family="table-cell""#).count(), 1, "{c}");
    assert_eq!(c.matches("<number:number-style").count(), 1, "{c}");
    let wb = view(&out);
    assert_eq!(cell(&wb, "Data", 0, 0).0, "7.00");
}

#[test]
fn sizes_visibility_and_panes() {
    let input = rich_book();
    let out = edit(
        &input,
        r#"[{"op":"set_col_width","sheet":"Data","cols":{"B":20}},{"op":"set_row_height","sheet":"Data","rows":{"2":30,"3":0}},{"op":"set_freeze","sheet":"Data","rows":1,"cols":1},{"op":"set_sheet_hidden","name":"Other","hidden":true}]"#,
    );
    let s = text(&out, "settings.xml");
    assert!(s.contains(r#"<config:config-item config:name="VerticalSplitPosition" config:type="int">1</config:config-item>"#), "{s}");
    let c = text(&out, "content.xml");
    assert!(c.contains(r#"style:column-width=""#));
    assert!(c.contains(r#"table:visibility="collapse""#));
    assert!(c.contains(r#"table:display="false""#));
}

#[test]
fn merges_are_written_and_removed() {
    let out = edit(
        &sample_book(),
        r#"[{"op":"merge_cells","sheet":"Sổ","range":"A3:B4"}]"#,
    );
    let c = text(&out, "content.xml");
    assert!(
        c.contains(r#"table:number-columns-spanned="2" table:number-rows-spanned="2""#),
        "{c}"
    );
    assert_eq!(c.matches("<table:covered-table-cell").count(), 3, "{c}");
    let back = edit(
        &out,
        r#"[{"op":"unmerge_cells","sheet":"Sổ","range":"A3:B4"}]"#,
    );
    let c = text(&back, "content.xml");
    assert!(!c.contains("spanned"), "{c}");
}

#[test]
fn what_cannot_be_saved_is_refused_before_writing() {
    let input = sample_book();
    let e = edit_ods_bytes(
        &input,
        &ops(r#"[{"op":"set_tab_color","name":"Data","color":"FF0000"}]"#),
    )
    .err()
    .unwrap();
    assert_eq!(e.code, "ods_edit_unsupported");
    let e = edit_ods_bytes(&input, &ops(r#"[{"op":"set_cells","sheet":"Data","cells":[{"cell":"B1","formula":"TEXTJOIN(\",\",TRUE,A1:A2)"}]}]"#)).err().unwrap();
    assert_eq!(e.code, "ods_formula_unsupported", "{e}");
    let locked = package(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        (
            "META-INF/manifest.xml",
            &super::test_writer::encrypted_manifest(),
        ),
        ("content.xml", "x"),
    ]);
    let e = edit_ods_bytes(&locked, &[]).err().unwrap();
    assert_eq!(e.code, "ods_encrypted");
    let e = edit_ods_bytes(&input, &ops(r#"[{"op":"set_cells","sheet":"Data","cells":[{"cell":"A1","value":1}],"style":{"num_format":"0.0#"}}]"#)).err().unwrap();
    assert_eq!(e.code, "ods_style_unsupported", "{e}");
}

/// Rewrites one entry of a package (deflated), keeping the others.
fn replace_entry(
    bytes: &[u8],
    name: &str,
    body: Option<&[u8]>,
    mimetype_deflated: bool,
) -> Vec<u8> {
    use std::io::Write as _;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let n = f.name().unwrap().to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        let method = if n == "mimetype" && !mimetype_deflated {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        };
        let data = if n == name {
            match body {
                Some(b) => b.to_vec(),
                None => continue,
            }
        } else {
            data
        };
        w.start_file(n, crate::zip_write::options(method)).unwrap();
        w.write_all(&data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

type Tamper = Box<dyn Fn(&mut Vec<u8>)>;

#[test]
fn the_gate_rejects_damaged_output() {
    let input = rich_book();
    let json = r#"[{"op":"set_cells","sheet":"Data","cells":[{"cell":"C1","value":"x"}]}]"#;
    let tampers: Vec<(&str, Tamper)> = vec![
        (
            "mimetype deflated",
            Box::new(|b: &mut Vec<u8>| *b = replace_entry(b, "", None, true)),
        ),
        (
            "picture dropped",
            Box::new(|b: &mut Vec<u8>| *b = replace_entry(b, "Pictures/p.png", None, false)),
        ),
        (
            "chart changed",
            Box::new(|b: &mut Vec<u8>| {
                *b = replace_entry(b, "Object 1/content.xml", Some(b"<x/>"), false)
            }),
        ),
        (
            "cell changed",
            Box::new(|b: &mut Vec<u8>| {
                let c = String::from_utf8(entry(b, "content.xml").unwrap()).unwrap();
                let c = c.replace(r#"office:value="20""#, r#"office:value="21""#);
                *b = replace_entry(b, "content.xml", Some(c.as_bytes()), false);
            }),
        ),
        (
            "note dropped",
            Box::new(|b: &mut Vec<u8>| {
                let c = String::from_utf8(entry(b, "content.xml").unwrap()).unwrap();
                let c = c.replace("<office:annotation><dc:creator>An</dc:creator><text:p>a note</text:p></office:annotation>", "");
                *b = replace_entry(b, "content.xml", Some(c.as_bytes()), false);
            }),
        ),
        (
            "ill-formed",
            Box::new(|b: &mut Vec<u8>| {
                let c = String::from_utf8(entry(b, "content.xml").unwrap()).unwrap();
                let c = c.replace("</office:document-content>", "");
                *b = replace_entry(b, "content.xml", Some(c.as_bytes()), false);
            }),
        ),
    ];
    for (what, t) in tampers {
        let e = edit_ods_with(&input, &ops(json), |_| Ok(()), |b| t(b)).err();
        assert_eq!(e.map(|e| e.code), Some("gate_ods_rejected"), "{what}");
    }
}

#[test]
fn the_saved_file_opens_in_the_viewer() {
    let out = edit(
        &rich_book(),
        r#"[{"op":"set_cells","sheet":"Data","cells":[{"cell":"A1","value":99}]}]"#,
    );
    let xlsx = super::to_xlsx(&out).unwrap();
    let vw = crate::xlsx::view::ViewWorkbook::from_bytes(xlsx).expect("view opens");
    assert_eq!(vw.sheet_names()[0], "Data");
    assert_eq!(cell(&view(&out), "Data", 1, 2).0, "119");
    let _ = V::Empty;
}

#[test]
fn dates_and_clears() {
    let out = edit(
        &sample_book(),
        r#"[{"op":"set_cells","sheet":"Sổ","cells":[{"cell":"D1","date":"2024-03-05"},{"cell":"A1","value":null}]}]"#,
    );
    let wb = view(&out);
    assert_eq!(cell(&wb, "Sổ", 0, 0).0, "");
    let s = wb.sheet("Sổ", Formulas::Cached).unwrap();
    let d = s.cell(0, 3).expect("date cell");
    assert!(
        matches!(d.value, V::Number(n) if (n - 45356.0).abs() < 1e-9),
        "{:?}",
        d.value
    );
}

#[test]
fn merges_move_with_inserted_rows() {
    let merged = edit(
        &sample_book(),
        r#"[{"op":"merge_cells","sheet":"Sổ","range":"A3:B4"}]"#,
    );
    let out = edit(
        &merged,
        r#"[{"op":"insert_rows","sheet":"Sổ","before":1,"count":2}]"#,
    );
    let wb = view(&out);
    let m: Vec<_> = wb
        .sheet("Sổ", Formulas::Cached)
        .unwrap()
        .merges()
        .iter()
        .map(|m| (m.first_row, m.first_col, m.last_row, m.last_col))
        .collect();
    assert_eq!(m, [(4, 0, 5, 1)]);
}
