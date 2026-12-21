//! The `.ods` gate's scope (sheets proven by their bytes), the cell splice on the twin, and
//! chart ranges moved with rows and columns.

use std::io::{Read as _, Write as _};

use super::test_writer::{content, package};
use crate::edit::{edit_ods_bytes, edit_ods_tampered, edit_ods_with, EditedOds};
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Workbook};

fn ops(json: &str) -> Vec<Op> {
    serde_json::from_str(json).expect("ops")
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

/// `bytes` with entry `name` replaced by `f(old)`.
fn with_entry(bytes: &[u8], name: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut f2 = zip.by_index(i).unwrap();
        let n = f2.name().unwrap().to_string();
        let mut data = Vec::new();
        f2.read_to_end(&mut data).unwrap();
        let method = if n == "mimetype" {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        };
        if n == name {
            data = f(String::from_utf8(data).unwrap()).into_bytes();
        }
        w.start_file(n, crate::zip_write::options(method)).unwrap();
        w.write_all(&data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="settings.xml" manifest:media-type="text/xml"/></manifest:manifest>"#;

/// Two sheets: `Edit` (numbers, text, a formula) and `Other` (a styled number, a formula
/// on `Other`, text), an automatic cell style, and settings with a frozen pane on `Other`.
fn two_sheets() -> Vec<u8> {
    let styles = r#"<style:style style:name="ce1" style:family="table-cell"><style:text-properties fo:font-weight="bold"/></style:style>"#;
    let tables = r#"<table:table table:name="Edit"><table:table-column table:number-columns-repeated="3"/><table:table-row><table:table-cell office:value-type="float" office:value="1"><text:p>1</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>một</text:p></table:table-cell><table:table-cell table:formula="of:=[.A1]*2" office:value-type="float" office:value="2"><text:p>2</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="float" office:value="3"><text:p>3</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>hai</text:p></table:table-cell><table:table-cell table:formula="of:=[.A2]*2" office:value-type="float" office:value="6"><text:p>6</text:p></table:table-cell></table:table-row></table:table><table:table table:name="Other"><table:table-row><table:table-cell table:style-name="ce1" office:value-type="float" office:value="7"><text:p>7</text:p></table:table-cell><table:table-cell table:formula="of:=[.A1]+1" office:value-type="float" office:value="8"><text:p>8</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>ba</text:p></table:table-cell></table:table-row></table:table>"#;
    package(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("META-INF/manifest.xml", MANIFEST),
        ("content.xml", &content(styles, tables)),
        (
            "settings.xml",
            &super::test_writer::settings("Edit", &[("Other", 0, 1)]),
        ),
    ])
}

fn cell(e: &EditedOds, sheet: &str, row: u32, col: u32) -> String {
    let wb = Workbook::from_bytes(super::convert(&e.bytes).unwrap().xlsx).unwrap();
    let s = wb.sheet(sheet, Formulas::Cached).unwrap();
    s.cell(row, col)
        .map(|c| s.display_text(&c))
        .unwrap_or_default()
}

#[test]
fn an_edit_on_one_sheet_proves_the_others_by_their_bytes() {
    for json in [
        r#"[{"op":"set_cells","sheet":"Edit","cells":[{"cell":"A1","value":5}]}]"#,
        r#"[{"op":"set_cells","sheet":"Edit","cells":[{"cell":"B2","value":"mới"}]}]"#,
        r#"[{"op":"set_cells","sheet":"Edit","cells":[{"cell":"D1","formula":"A1+A2"}]}]"#,
    ] {
        let e = edit_ods_bytes(&two_sheets(), &ops(json)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(e.check.proven, vec!["Other".to_string()], "{json}");
        // The engine with a hook reaches the same proof through the full OOXML gate.
        let h = edit_ods_with(&two_sheets(), &ops(json), |_| Ok(()), |_| {}).unwrap();
        assert_eq!(h.check.proven, vec!["Other".to_string()], "{json}");
    }
    let e = edit_ods_bytes(
        &two_sheets(),
        &ops(r#"[{"op":"set_cells","sheet":"Edit","cells":[{"cell":"A1","value":5}]}]"#),
    )
    .unwrap();
    assert_eq!(cell(&e, "Edit", 0, 2), "10");
    assert_eq!(cell(&e, "Other", 0, 1), "8");
}

#[test]
fn the_cell_splice_and_the_engine_save_the_same_file() {
    for json in [
        r#"[{"op":"set_cells","sheet":"Edit","cells":[{"cell":"A2","value":10}]}]"#,
        r#"[{"op":"set_cells","sheet":"Edit","cells":[{"cell":"B1","value":"chữ mới"},{"cell":"A3","value":true}]}]"#,
        r#"[{"op":"set_cells","sheet":"Other","cells":[{"cell":"A1","value":9}]}]"#,
        r#"[{"op":"set_cells","sheet":"Edit","cells":[{"cell":"C2","formula":"A1+A2"}]}]"#,
    ] {
        let fast = edit_ods_bytes(&two_sheets(), &ops(json)).unwrap_or_else(|e| panic!("{e}"));
        let engine = edit_ods_with(&two_sheets(), &ops(json), |_| Ok(()), |_| {})
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            text(&fast.bytes, "content.xml"),
            text(&engine.bytes, "content.xml"),
            "{json}"
        );
        assert_eq!(fast.report, engine.report, "{json}");
        let cells = |e: &EditedOds| -> Vec<String> {
            e.gate
                .changed_cells
                .iter()
                .map(|c| format!("{c:?}"))
                .collect()
        };
        assert_eq!(cells(&fast), cells(&engine), "{json}");
    }
}

/// Edits `Edit!A1` and changes the saved package with `f`; the `.ods` gate must refuse it.
fn refused(what: &str, f: impl Fn(&[u8]) -> Vec<u8>) {
    for json in [
        r#"[{"op":"set_cells","sheet":"Edit","cells":[{"cell":"A1","value":5}]}]"#,
        r#"[{"op":"set_cells","sheet":"Edit","cells":[{"cell":"B1","value":"x"}]}]"#,
    ] {
        let r = edit_ods_tampered(&two_sheets(), &ops(json), |b| *b = f(b));
        match r {
            Ok(_) => panic!("{what}: accepted"),
            Err(e) => assert_eq!(e.code, "gate_ods_rejected", "{what}: {e}"),
        }
    }
}

#[test]
fn a_sheet_left_out_is_still_checked_when_its_bytes_change() {
    refused("a value of the sheet left out", |b| {
        with_entry(b, "content.xml", |c| {
            c.replace(
                r#"office:value="7"><text:p>7</text:p>"#,
                r#"office:value="70"><text:p>70</text:p>"#,
            )
        })
    });
    refused("a formula of the sheet left out", |b| {
        with_entry(b, "content.xml", |c| {
            c.replace("of:=[.A1]+1", "of:=[.A1]+2")
        })
    });
    refused("the style the sheet left out uses", |b| {
        with_entry(b, "content.xml", |c| {
            c.replace(r#"fo:font-weight="bold""#, r#"fo:font-style="italic""#)
        })
    });
    refused("the frozen pane of the sheet left out", |b| {
        with_entry(b, "settings.xml", |c| {
            c.replace(
                r#"config:name="VerticalSplitPosition" config:type="int">1<"#,
                r#"config:name="VerticalSplitPosition" config:type="int">2<"#,
            )
        })
    });
    refused("a value of the edited sheet", |b| {
        with_entry(b, "content.xml", |c| {
            c.replace(
                r#"office:value="3"><text:p>3</text:p>"#,
                r#"office:value="4"><text:p>4</text:p>"#,
            )
        })
    });
    refused("a new style with an old name", |b| {
        with_entry(b, "content.xml", |c| {
            c.replace(
                "</office:automatic-styles>",
                r#"<style:style style:name="ce1" style:family="table-cell"/></office:automatic-styles>"#,
            )
        })
    });
}

#[test]
fn structural_edits_compare_every_sheet() {
    let e = edit_ods_bytes(
        &two_sheets(),
        &ops(r#"[{"op":"insert_rows","sheet":"Edit","before":1,"count":1}]"#),
    )
    .unwrap();
    assert!(e.check.proven.is_empty());
    assert_eq!(cell(&e, "Edit", 1, 2), "2");
}

/// A sheet `Data` with a chart of `Data.A3:B8` (header row 3, values 4–8), anchored in a
/// cell, its object `Object 1` with plot area, series, label and categories.
fn chart_book() -> Vec<u8> {
    let mut rows = String::from("<table:table-row table:number-rows-repeated=\"2\"><table:table-cell table:number-columns-repeated=\"2\"/></table:table-row>");
    rows.push_str(r#"<table:table-row><table:table-cell office:value-type="string"><text:p>tháng</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>bán</text:p></table:table-cell><table:table-cell><draw:frame draw:z-index="0" svg:width="5cm" svg:height="3cm" svg:x="0cm" svg:y="0cm"><draw:object draw:notify-on-update-of-ranges="Data.A3:Data.B8" xlink:href="./Object 1" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/></draw:frame></table:table-cell></table:table-row>"#);
    for r in 4..=8 {
        rows.push_str(&format!(
            r#"<table:table-row><table:table-cell office:value-type="string"><text:p>t{r}</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="{v}"><text:p>{v}</text:p></table:table-cell></table:table-row>"#,
            v = r * 10
        ));
    }
    let tables = format!(
        r#"<table:table table:name="Data"><table:table-column table:number-columns-repeated="3"/>{rows}</table:table>"#
    );
    let body = content("", &tables).replace(
        "xmlns:manifest=",
        r#"xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:manifest="#,
    );
    let chart = r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:chart="urn:oasis:names:tc:opendocument:xmlns:chart:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" office:version="1.3"><office:body><office:chart><chart:chart chart:class="chart:bar"><chart:plot-area table:cell-range-address="Data.$A$3:.$B$8" chart:data-source-has-labels="both"><chart:categories table:cell-range-address="Data.$A$4:.$A$8"/><chart:series chart:values-cell-range-address="Data.$B$4:.$B$8" chart:label-cell-address="Data.$B$3" chart:class="chart:bar"/></chart:plot-area><table:table table:name="local-table"/></chart:chart></office:chart></office:body></office:document-content>"#;
    let manifest = MANIFEST.replace(
        "</manifest:manifest>",
        r#"<manifest:file-entry manifest:full-path="Object 1/content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="Object 1/" manifest:media-type="application/vnd.oasis.opendocument.chart"/></manifest:manifest>"#,
    );
    package(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("META-INF/manifest.xml", &manifest),
        ("content.xml", &body),
        ("settings.xml", &super::test_writer::settings("Data", &[])),
        ("Object 1/content.xml", chart),
    ])
}

/// The chart's ranges after `json`: (plot area, categories, values, label, notify).
fn chart_ranges(json: &str) -> (String, String, String, String, String) {
    let e = edit_ods_bytes(&chart_book(), &ops(json)).unwrap_or_else(|e| panic!("{json}: {e}"));
    let obj = text(&e.bytes, "Object 1/content.xml");
    let c = text(&e.bytes, "content.xml");
    let attr = |xml: &str, el: &str, name: &str| -> String {
        let at = xml
            .find(&format!("<{el} "))
            .unwrap_or_else(|| panic!("{el}"));
        let tag = &xml[at..at + xml[at..].find('>').unwrap()];
        let k = format!("{name}=\"");
        let v = &tag[tag.find(&k).unwrap_or_else(|| panic!("{name}: {tag}")) + k.len()..];
        v[..v.find('"').unwrap()].to_string()
    };
    (
        attr(&obj, "chart:plot-area", "table:cell-range-address"),
        attr(&obj, "chart:categories", "table:cell-range-address"),
        attr(&obj, "chart:series", "chart:values-cell-range-address"),
        attr(&obj, "chart:series", "chart:label-cell-address"),
        attr(&c, "draw:object", "draw:notify-on-update-of-ranges"),
    )
}

fn strs(v: [&str; 5]) -> (String, String, String, String, String) {
    (
        v[0].into(),
        v[1].into(),
        v[2].into(),
        v[3].into(),
        v[4].into(),
    )
}

#[test]
fn chart_ranges_move_with_rows_inserted_before_inside_and_after() {
    assert_eq!(
        chart_ranges(r#"[{"op":"insert_rows","sheet":"Data","before":1,"count":2}]"#),
        strs([
            "Data.$A$5:Data.$B$10",
            "Data.$A$6:Data.$A$10",
            "Data.$B$6:Data.$B$10",
            "Data.$B$5",
            "Data.A5:Data.B10"
        ])
    );
    assert_eq!(
        chart_ranges(r#"[{"op":"insert_rows","sheet":"Data","before":6,"count":1}]"#),
        strs([
            "Data.$A$3:Data.$B$9",
            "Data.$A$4:Data.$A$9",
            "Data.$B$4:Data.$B$9",
            "Data.$B$3",
            "Data.A3:Data.B9"
        ])
    );
    // After the range: the chart object is not rewritten.
    let e = edit_ods_bytes(
        &chart_book(),
        &ops(r#"[{"op":"insert_rows","sheet":"Data","before":20,"count":3}]"#),
    )
    .unwrap();
    assert_eq!(
        entry(&e.bytes, "Object 1/content.xml"),
        entry(&chart_book(), "Object 1/content.xml")
    );
}

#[test]
fn chart_ranges_move_with_rows_deleted_before_inside_and_after() {
    assert_eq!(
        chart_ranges(r#"[{"op":"delete_rows","sheet":"Data","from":1,"count":1}]"#),
        strs([
            "Data.$A$2:Data.$B$7",
            "Data.$A$3:Data.$A$7",
            "Data.$B$3:Data.$B$7",
            "Data.$B$2",
            "Data.A2:Data.B7"
        ])
    );
    assert_eq!(
        chart_ranges(
            r#"[{"op":"delete_rows","sheet":"Data","from":5,"count":2,"allow_ref_errors":true}]"#
        ),
        strs([
            "Data.$A$3:Data.$B$6",
            "Data.$A$4:Data.$A$6",
            "Data.$B$4:Data.$B$6",
            "Data.$B$3",
            "Data.A3:Data.B6"
        ])
    );
    let e = edit_ods_bytes(
        &chart_book(),
        &ops(r#"[{"op":"delete_rows","sheet":"Data","from":12,"count":2}]"#),
    )
    .unwrap();
    assert_eq!(
        entry(&e.bytes, "Object 1/content.xml"),
        entry(&chart_book(), "Object 1/content.xml")
    );
}

#[test]
fn a_chart_range_deleted_whole_becomes_ref_error() {
    let (plot, cats, values, label, notify) = chart_ranges(
        r#"[{"op":"delete_rows","sheet":"Data","from":4,"count":5,"allow_ref_errors":true}]"#,
    );
    assert_eq!(values, "#REF!");
    assert_eq!(cats, "#REF!");
    assert_eq!(label, "Data.$B$3");
    assert_eq!(plot, "Data.$A$3:Data.$B$3");
    assert_eq!(notify, "Data.A3:Data.B3");
}

#[test]
fn chart_ranges_move_with_columns() {
    assert_eq!(
        chart_ranges(r#"[{"op":"insert_cols","sheet":"Data","before":"A","count":1}]"#),
        strs([
            "Data.$B$3:Data.$C$8",
            "Data.$B$4:Data.$B$8",
            "Data.$C$4:Data.$C$8",
            "Data.$C$3",
            "Data.B3:Data.C8"
        ])
    );
    let (_, cats, values, _, _) = chart_ranges(
        r#"[{"op":"delete_cols","sheet":"Data","from":"A","count":1,"allow_ref_errors":true}]"#,
    );
    assert_eq!(cats, "#REF!");
    assert_eq!(values, "Data.$A$4:Data.$A$8");
}

#[test]
fn the_gate_checks_chart_ranges() {
    let json = r#"[{"op":"insert_rows","sheet":"Data","before":1,"count":2}]"#;
    let original = entry(&chart_book(), "Object 1/content.xml").unwrap();
    for (what, f) in [
        (
            "a series range moved wrong",
            Box::new(|b: &[u8]| {
                with_entry(b, "Object 1/content.xml", |c| {
                    c.replace("Data.$B$6:Data.$B$10", "Data.$B$6:Data.$B$11")
                })
            }) as Box<dyn Fn(&[u8]) -> Vec<u8>>,
        ),
        (
            "the chart left as it was",
            Box::new(move |b: &[u8]| {
                let o = String::from_utf8(original.clone()).unwrap();
                with_entry(b, "Object 1/content.xml", move |_| o.clone())
            }),
        ),
        (
            "something else in the chart",
            Box::new(|b: &[u8]| {
                with_entry(b, "Object 1/content.xml", |c| {
                    c.replace("chart:bar", "chart:line")
                })
            }),
        ),
        (
            "the frame's ranges moved wrong",
            Box::new(|b: &[u8]| {
                with_entry(b, "content.xml", |c| {
                    c.replace("Data.A5:Data.B10", "Data.A3:Data.B8")
                })
            }),
        ),
    ] {
        let r = edit_ods_with(&chart_book(), &ops(json), |_| Ok(()), |b| *b = f(b));
        match r {
            Ok(_) => panic!("{what}: accepted"),
            Err(e) => {
                assert_eq!(e.code, "gate_ods_rejected", "{what}: {e}");
                assert!(e.reason.contains("charts:"), "{what}: {e}");
            }
        }
    }
}
