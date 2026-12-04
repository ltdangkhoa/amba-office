use std::io::Write;

use super::*;
use crate::xlsx::size_patch::patch_sheet_sizes;

const PART: &str = "xl/worksheets/sheet1.xml";
const SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="2" width="12" customWidth="1"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2" s="3" customFormat="1"><c r="A2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c></row></sheetData></worksheet>"#;

fn package(sheet: &[u8]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    w.start_file("[Content_Types].xml", o).unwrap();
    w.write_all(b"<Types/>").unwrap();
    w.start_file(PART, o).unwrap();
    w.write_all(sheet).unwrap();
    w.start_file("xl/styles.xml", o).unwrap();
    w.write_all(b"<styleSheet/>").unwrap();
    w.finish().unwrap().into_inner()
}

/// A package with `PART` replaced and the other entries copied raw.
fn repackaged(orig: &[u8], sheet: &[u8]) -> Vec<u8> {
    let mut a = ZipArchive::new(Cursor::new(orig)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..a.len() {
        let f = a.by_index_raw(i).unwrap();
        if f.name().unwrap() == PART {
            drop(f);
            let o = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            w.start_file(PART, o).unwrap();
            w.write_all(sheet).unwrap();
        } else {
            w.raw_copy_file(f).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn a_spliced_resize_passes() {
    let orig = package(SHEET.as_bytes());
    let cols = [(1, 30.0), (5, 0.0)];
    let rows = [(1, Some(25.0)), (2, Some(0.0))];
    let p = patch_sheet_sizes(SHEET.as_bytes(), &cols, &rows)
        .unwrap()
        .unwrap();
    let out = repackaged(&orig, &p.xml);
    let r = verify_size_patch(&orig, &out, PART, SHEET.as_bytes(), &p.xml, &cols, &rows);
    assert!(r.ok, "{:?}", r.problems);
    assert_eq!(
        (r.parts_total, r.parts_identical, r.parts_changed.as_slice()),
        (3, 2, [PART.to_string()].as_slice())
    );
}

#[test]
fn anything_else_is_refused() {
    let orig = package(SHEET.as_bytes());
    let cols = [(1, 30.0)];
    let p = patch_sheet_sizes(SHEET.as_bytes(), &cols, &[])
        .unwrap()
        .unwrap();
    let check = |xml: &str, cols: &[(u32, f64)], rows: &[(u32, Option<f64>)]| {
        let out = repackaged(&orig, xml.as_bytes());
        verify_size_patch(
            &orig,
            &out,
            PART,
            SHEET.as_bytes(),
            xml.as_bytes(),
            cols,
            rows,
        )
    };
    let patched = std::str::from_utf8(&p.xml).unwrap();
    // A cell value changed alongside.
    let r = check(&patched.replace("<v>3</v>", "<v>4</v>"), &cols, &[]);
    assert!(
        !r.ok && r.problems[0].contains("cells changed"),
        "{:?}",
        r.problems
    );
    // A column not declared.
    let r = check(
        &patched.replace(
            r#"<col min="1" max="1" width="12""#,
            r#"<col min="1" max="1" width="13""#,
        ),
        &cols,
        &[],
    );
    assert!(
        !r.ok && r.problems[0].contains("column 1 changed"),
        "{:?}",
        r.problems
    );
    // The wrong width.
    let r = check(patched, &[(1, 31.0)], &[]);
    assert!(!r.ok, "{:?}", r.problems);
    // A row tag losing its style.
    let r = check(
        &SHEET.replace(
            r#"<row r="2" s="3" customFormat="1">"#,
            r#"<row r="2" ht="25" customHeight="1">"#,
        ),
        &[],
        &[(1, Some(25.0))],
    );
    assert!(
        !r.ok && r.problems[0].contains("more than its height"),
        "{:?}",
        r.problems
    );
    // A head element changed.
    let r = check(
        &patched.replace(r#"defaultRowHeight="15""#, r#"defaultRowHeight="16""#),
        &cols,
        &[],
    );
    assert!(!r.ok && r.problems[0].contains("head"), "{:?}", r.problems);
    // Another entry changed.
    let mut other = package(SHEET.as_bytes());
    let out = {
        let mut a = ZipArchive::new(Cursor::new(other.as_slice())).unwrap();
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for i in 0..a.len() {
            let mut f = a.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            let mut b = Vec::new();
            f.read_to_end(&mut b).unwrap();
            w.start_file(name.as_str(), o).unwrap();
            w.write_all(if name == PART { &p.xml } else { &b }).unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    other.clear();
    let r = verify_size_patch(&orig, &out, PART, SHEET.as_bytes(), &p.xml, &cols, &[]);
    assert!(
        !r.ok && r.problems[0].starts_with("package:"),
        "{:?}",
        r.problems
    );
}
