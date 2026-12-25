//! The filter gate catches what a filter change may not do.

use std::io::{Cursor, Read, Write};

use super::verify_filter_patch;
use crate::xlsx::filter_patch::edit_filter_spliced;
use crate::xlsx::ops::Op;

const SHEET: &str = "xl/worksheets/sheet1.xml";

fn book(sheet: &str) -> Vec<u8> {
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let pkg = "http://schemas.openxmlformats.org/package/2006/relationships";
    let parts = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#.to_string()),
        ("_rels/.rels", format!(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{pkg}"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#)),
        ("xl/workbook.xml", format!(r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{main}" xmlns:r="{rel}"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", format!(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{pkg}"><Relationship Id="rId1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#)),
        ("docProps/app.xml", "<Properties/>".to_string()),
        (SHEET, sheet.to_string()),
    ];
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, b) in parts {
        z.start_file(
            n,
            crate::zip_write::options(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        z.write_all(b.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn sheet() -> String {
    let mut x = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>K</t></is></c></row>"#,
    );
    for r in 2..=6 {
        let v = if r % 2 == 0 { "a" } else { "b" };
        x.push_str(&format!(
            r#"<row r="{r}"><c r="A{r}" t="inlineStr"><is><t>{v}</t></is></c></row>"#
        ));
    }
    x.push_str(r#"</sheetData><autoFilter ref="A1:A6"/></worksheet>"#);
    x
}

/// Every entry of `zip`, `f` applied to each (name, inflated bytes), zipped again.
fn rezip(zip: &[u8], f: impl Fn(&str, Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let mut a = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut names = vec![];
    for i in 0..a.len() {
        names.push(a.by_index(i).unwrap().name().unwrap().to_string());
    }
    for n in names {
        let mut b = vec![];
        a.by_name(&n).unwrap().read_to_end(&mut b).unwrap();
        let b = f(&n, b);
        z.start_file(
            n.as_str(),
            crate::zip_write::options(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        z.write_all(&b).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn replace(zip: &[u8], part: &'static str, from: &'static str, to: &'static str) -> Vec<u8> {
    rezip(zip, move |n, b| {
        if n != part {
            return b;
        }
        let s = String::from_utf8(b).unwrap();
        assert!(s.contains(from), "{from} not in {n}: {s}");
        s.replacen(from, to, 1).into_bytes()
    })
}

#[test]
fn the_gate_passes_the_splice_and_catches_tampering() {
    let orig = book(&sheet());
    let set = crate::xlsx::auto_filter::FilterColumn {
        col: 0,
        values: vec!["a".into()],
        ..Default::default()
    };
    let ops = [Op::SetAutoFilter {
        sheet: "S".into(),
        table: None,
        range: Some("A1:A6".into()),
        set: vec![set],
        clear: vec![],
        hide: vec![3, 5],
        show: vec![],
    }];
    let done = edit_filter_spliced(&orig, &ops).unwrap().unwrap();
    let ok = verify_filter_patch(&orig, &done.bytes, &ops, &done.patch);
    assert!(ok.ok, "{:?}", ok.problems);
    assert_eq!(done.patch.hidden, vec![2, 4]);
    // The re-zipped output, untouched, still passes (only raw bytes of other parts count).
    let same = rezip(&done.bytes, |_, b| b);
    let orig_same = rezip(&orig, |_, b| b);
    let r = verify_filter_patch(&orig_same, &same, &ops, &done.patch);
    assert!(r.ok, "{:?}", r.problems);

    let caught = |label: &str, out: Vec<u8>| {
        let r = verify_filter_patch(&orig_same, &out, &ops, &done.patch);
        assert!(!r.ok, "{label}: not caught");
    };
    caught(
        "another part",
        replace(
            &same,
            "docProps/app.xml",
            "<Properties/>",
            "<Properties></Properties>",
        ),
    );
    caught(
        "a row not asked hidden",
        replace(&same, SHEET, r#"<row r="2">"#, r#"<row r="2" hidden="1">"#),
    );
    caught(
        "a row asked hidden shown",
        replace(&same, SHEET, r#"<row r="3" hidden="1">"#, r#"<row r="3">"#),
    );
    caught(
        "a row attribute",
        replace(
            &same,
            SHEET,
            r#"<row r="4">"#,
            r#"<row r="4" ht="30" customHeight="1">"#,
        ),
    );
    caught("a cell", replace(&same, SHEET, "<t>b</t>", "<t>c</t>"));
    caught(
        "the filter value",
        replace(&same, SHEET, r#"<filter val="a"/>"#, r#"<filter val="b"/>"#),
    );
    // The parser reads over these: only the check of characters sees them.
    caught(
        "a character XML cannot hold in the filter",
        replace(
            &same,
            SHEET,
            r#"<filter val="a"/>"#,
            "<filter val=\"a\u{1}\"/>",
        ),
    );
    caught(
        "its number",
        replace(
            &same,
            SHEET,
            r#"<filter val="a"/>"#,
            r#"<filter val="a&#1;"/>"#,
        ),
    );
    caught(
        "one in the workbook part",
        replace(
            &same,
            "xl/workbook.xml",
            r#" hidden="1""#,
            " hidden=\"1\u{1}\"",
        ),
    );
    caught(
        "the filter range",
        replace(&same, SHEET, r#"ref="A1:A6""#, r#"ref="A1:A5""#),
    );
    caught(
        "the filter name",
        replace(&same, "xl/workbook.xml", "$A$1:$A$6", "$A$1:$A$5"),
    );
    caught(
        "the filter name not hidden",
        replace(&same, "xl/workbook.xml", r#" hidden="1""#, ""),
    );
    caught(
        "the workbook beyond the name",
        replace(&same, "xl/workbook.xml", r#"name="S""#, r#"name="S2""#),
    );
    caught(
        "a row added",
        replace(
            &same,
            SHEET,
            "</sheetData>",
            r#"<row r="9" hidden="1"/></sheetData>"#,
        ),
    );
    // One the sheet had already, in a cell, may stay there.
    let had = |zip: &[u8]| replace(zip, SHEET, "<t>b</t>", "<t>b\u{1}</t>");
    let r = verify_filter_patch(&had(&orig_same), &had(&same), &ops, &done.patch);
    assert!(r.ok, "{:?}", r.problems);
    caught("one in a cell that had none", had(&same));
    // A wrong descriptor.
    let mut wrong = done.patch.clone();
    wrong.hidden = vec![2];
    let r = verify_filter_patch(&orig_same, &same, &ops, &wrong);
    assert!(!r.ok, "a wrong descriptor: not caught");
}
