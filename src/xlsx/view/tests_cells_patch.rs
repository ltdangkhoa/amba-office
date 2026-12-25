//! A fast cell edit patched into the open view ([`ViewWorkbook::with_sheet_cells_patched`])
//! against a fresh parse of the edited file, cell by cell: values, recalculated caches,
//! styles, runs of styled blanks, ranges, dimension and row heights, over several edits.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::{SheetRefresh, ViewSheet, ViewWorkbook};
use crate::gate_cells::verify_cell_patch;
use crate::xlsx::cell_patch::{edit_cells_fast, FastEdited};
use crate::xlsx::ops::parse_ops;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn col_name(c: u32) -> String {
    crate::xlsx::cell_name(0, c)
        .trim_end_matches('1')
        .to_string()
}

/// `Data` with `rows` rows under a header: A a date, B a code (shared string), C–G amounts,
/// H `SUM(C:G)`, I a shared formula `H*2` (rows 2–10), runs of filled blanks J–P every 7th
/// row, a wrapping text J5, a large font K6, booleans and errors, a row with a row style
/// (12), a lone value far right (Z2), a merge, and wide columns L–N with a column style.
/// Every cached value is current.
pub(super) fn patch_book(rows: u32) -> Vec<u8> {
    let codes = 20u32;
    let mut sst = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="{MAIN}" count="{n}" uniqueCount="{n}"><si><t>Code</t></si>"#,
        n = codes + 1
    );
    for i in 0..codes {
        sst.push_str(&format!("<si><t>KH-{i:03}</t></si>"));
    }
    sst.push_str("</sst>");
    let last = rows + 1;
    let mut x = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:Z{last}"/><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="3" max="8" width="15" customWidth="1"/><col min="10" max="10" width="12" customWidth="1"/><col min="12" max="14" width="10" style="3" customWidth="1"/></cols><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Head</t></is></c><c r="B1" t="s"><v>0</v></c></row>"#
    );
    for r in 2..=last {
        let row_attrs = if r == 12 {
            r#" s="3" customFormat="1""#
        } else {
            ""
        };
        x.push_str(&format!(
            r#"<row r="{r}"{row_attrs}><c r="A{r}" s="1"><v>{}</v></c><c r="B{r}" t="s"><v>{}</v></c>"#,
            45_292 + r % 1_461,
            1 + r % codes
        ));
        let mut sum = 0i64;
        for (k, c) in ["C", "D", "E", "F", "G"].iter().enumerate() {
            let v = ((r as i64 * 37 + k as i64 * 101) % 2_000) - 300;
            sum += v;
            x.push_str(&format!(r#"<c r="{c}{r}" s="2"><v>{v}</v></c>"#));
        }
        x.push_str(&format!(
            r#"<c r="H{r}" s="2"><f>SUM(C{r}:G{r})</f><v>{sum}</v></c>"#
        ));
        if (2..=10).contains(&r) {
            let f = if r == 2 {
                r#"<f t="shared" ref="I2:I10" si="0">H2*2</f>"#.to_string()
            } else {
                r#"<f t="shared" si="0"/>"#.to_string()
            };
            x.push_str(&format!(r#"<c r="I{r}">{f}<v>{}</v></c>"#, sum * 2));
        }
        if r % 7 == 0 {
            for c in 9..=15 {
                x.push_str(&format!(r#"<c r="{}{r}" s="3"/>"#, col_name(c)));
            }
        } else if r == 5 {
            x.push_str(r#"<c r="J5" s="4" t="s"><v>1</v></c>"#);
        } else if r == 6 {
            x.push_str(r#"<c r="K6" s="5"><v>6</v></c>"#);
        } else if r % 11 == 0 {
            x.push_str(&format!(
                r#"<c r="K{r}" t="b"><v>1</v></c><c r="L{r}" s="3" t="e"><v>#N/A</v></c><c r="M{r}" s="3"/>"#
            ));
        } else if r == 12 {
            x.push_str(r#"<c r="J12" s="3"/><c r="K12" s="3"/><c r="L12"/>"#);
        }
        if r == 2 {
            x.push_str(r#"<c r="Z2"><v>1</v></c>"#);
        }
        x.push_str("</row>");
    }
    x.push_str(r#"</sheetData><mergeCells count="1"><mergeCell ref="J3:K3"/></mergeCells><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#);

    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{MAIN}"><numFmts count="1"><numFmt numFmtId="164" formatCode="dd/mm/yyyy"/></numFmts><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><sz val="20"/><name val="Calibri"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/></patternFill></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="6"><xf/><xf numFmtId="164" applyNumberFormat="1"/><xf numFmtId="3" applyNumberFormat="1"/><xf fillId="2" applyFill="1"/><xf applyAlignment="1"><alignment wrapText="1"/></xf><xf fontId="1" applyFont="1"/></cellXfs></styleSheet>"#
    );
    let parts = [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#
                .to_string(),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rId3" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
            ),
        ),
        ("xl/styles.xml", styles),
        ("xl/sharedStrings.xml", sst),
        ("xl/worksheets/sheet1.xml", x),
    ];
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in parts {
        zip.start_file(name, opts).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// `bytes` with part `name` replaced by `body`.
fn with_part(bytes: &[u8], name: &str, body: &[u8]) -> Vec<u8> {
    let mut a = ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for i in 0..a.len() {
        let mut f = a.by_index(i).unwrap();
        let n = f.name().unwrap().to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        zip.start_file(n.as_str(), opts).unwrap();
        zip.write_all(if n == name { body } else { &data }).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

pub(super) struct Dir(PathBuf);

impl Dir {
    pub(super) fn new(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!(
            "amba-cells-patch-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    pub(super) fn file(&self) -> PathBuf {
        self.0.join("book.xlsx")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The fast edit of `cells` on sheet `Data`, checked by the scoped gate.
fn fast_edit(input: &[u8], cells: Value, style: Option<Value>) -> FastEdited {
    let mut op = json!({ "op": "set_cells", "sheet": "Data", "cells": cells });
    if let Some(s) = style {
        op["style"] = s;
    }
    let ops = parse_ops(&json!([op])).unwrap();
    let fast = edit_cells_fast(input, &ops)
        .unwrap()
        .expect("the splice takes this edit");
    let gate = verify_cell_patch(
        input,
        &fast.bytes,
        &fast.patch.part,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        &ops,
        &fast.patch.recalculated,
    );
    assert!(gate.ok, "{:?}", gate.problems);
    fast
}

/// Everything a reader of the sheet sees, cell by cell.
pub(super) fn assert_same(got: &ViewSheet, want: &ViewSheet, what: &str) {
    let cells = |s: &ViewSheet| -> Vec<String> {
        s.cells_in(0..u32::MAX, 0..u32::MAX)
            .map(|c| {
                format!(
                    "{},{} s{} {:?} {:?}",
                    c.row, c.col, c.style, c.value, c.formula
                )
            })
            .collect()
    };
    let (g, w) = (cells(got), cells(want));
    assert_eq!(got.auto_filter(), want.auto_filter(), "{what}: autoFilter");
    if g != w {
        let first = g
            .iter()
            .zip(&w)
            .position(|(a, b)| a != b)
            .unwrap_or(g.len().min(w.len()));
        panic!(
            "{what}: cells differ at {first}: got {:?}, want {:?} ({} vs {} cells)",
            g.get(first),
            w.get(first),
            g.len(),
            w.len()
        );
    }
    assert_eq!(
        got.blank_runs_for_tests(),
        want.blank_runs_for_tests(),
        "{what}: runs"
    );
    assert_eq!(got.cell_count(), want.cell_count(), "{what}: count");
    assert_eq!(
        got.held_cell_count(),
        want.held_cell_count(),
        "{what}: held"
    );
    assert_eq!(got.dimension(), want.dimension(), "{what}: dimension");
    assert_eq!(got.used_range(), want.used_range(), "{what}: used");
    assert_eq!(got.value_range(), want.value_range(), "{what}: values");
    assert_eq!(got.shown_range(), want.shown_range(), "{what}: shown");
    assert_eq!(got.row_metas(), want.row_metas(), "{what}: rows");
    assert_eq!(got.col_spans(), want.col_spans(), "{what}: cols");
    assert_eq!(got.merges(), want.merges(), "{what}: merges");
    assert_eq!(got.frozen(), want.frozen(), "{what}: frozen");
    assert_eq!(got.default_row_height(), want.default_row_height());
    assert_eq!(got.max_digit_width(), want.max_digit_width());
    assert_eq!(
        got.uncached_formula_count(),
        want.uncached_formula_count(),
        "{what}: uncached"
    );
    let tile = |s: &ViewSheet| {
        let t = s.tile(0..30, 0..30);
        (t.row_heights, t.col_widths, t.hidden_rows, t.cells.len())
    };
    assert_eq!(tile(got), tile(want), "{what}: tile");
}

/// Patches `view` after `fast` was written to `path` and checks it against a fresh read.
fn patch_and_check(
    view: &ViewWorkbook,
    path: &Path,
    fast: &FastEdited,
    what: &str,
) -> ViewWorkbook {
    std::fs::write(path, &fast.bytes).unwrap();
    let (patched, how) = view
        .with_sheet_cells_patched(path, &fast.patch, None)
        .unwrap();
    assert_eq!(how, SheetRefresh::Patched, "{what}");
    let fresh = ViewWorkbook::open(path).unwrap();
    assert_same(
        &patched.sheet_at(0).unwrap(),
        &fresh.sheet_at(0).unwrap(),
        what,
    );
    assert_eq!(patched.shared_strings().len(), fresh.shared_strings().len());
    assert_eq!(patched.xf_num_fmt_ids(), fresh.xf_num_fmt_ids());
    patched
}

/// The edit shapes: (name, cells, style).
fn shapes(rows: u32) -> Vec<(&'static str, Value, Option<Value>)> {
    let past = rows + 4;
    vec![
        (
            "text",
            json!([
                { "ref": "B5", "value": "a new code" },
                { "ref": "J5", "value": "a long text that wraps over several lines in its narrow column" }
            ]),
            None,
        ),
        (
            "number",
            json!([{ "ref": "D6", "value": 10.5 }, { "ref": "K6", "value": 3 }]),
            None,
        ),
        (
            "formula input",
            json!([{ "ref": "C3", "value": 1000 }]),
            None,
        ),
        (
            "outside the extent",
            json!([
                { "ref": format!("Q{past}"), "value": 7 },
                { "ref": "AB4", "value": "x" }
            ]),
            None,
        ),
        (
            "clear",
            json!([
                { "ref": "E7", "value": null },
                { "ref": "Z2", "value": null }
            ]),
            None,
        ),
        (
            "into a run of blanks",
            json!([{ "ref": "M14", "value": 5 }, { "ref": "J21", "value": "t" }]),
            None,
        ),
        (
            "new format and formula",
            json!([{ "ref": "C9", "value": 2.5 }, { "ref": "Q3", "formula": "H3*3" }]),
            Some(json!({ "num_format": "0.000" })),
        ),
        (
            "row style row",
            json!([{ "ref": "K12", "value": 1 }, { "ref": "L12", "value": null }]),
            None,
        ),
    ]
}

#[test]
fn a_patched_sheet_reads_as_a_fresh_parse_for_each_edit_shape() {
    let rows = 300;
    let base = patch_book(rows);
    for (name, cells, style) in shapes(rows) {
        let dir = Dir::new("shape");
        let path = dir.file();
        std::fs::write(&path, &base).unwrap();
        let view = ViewWorkbook::open(&path).unwrap();
        let held = view.sheet_at(0).unwrap();
        let fast = fast_edit(&base, cells, style);
        let patched = patch_and_check(&view, &path, &fast, name);
        // The held sheet is untouched, the new view holds the patched one.
        assert!(!Arc::ptr_eq(&held, &patched.sheet_at(0).unwrap()));
        assert_eq!(patched.parsed_sheet_count(), 1);
    }
}

#[test]
fn a_patched_sheet_keeps_its_auto_filter() {
    let rows = 300;
    let plain = patch_book(rows);
    let mut sheet = String::new();
    ZipArchive::new(std::io::Cursor::new(&plain))
        .unwrap()
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut sheet)
        .unwrap();
    let filter = format!(
        r#"</sheetData><autoFilter ref="A1:H{}"><filterColumn colId="1"><filters><filter val="KH-001"/></filters></filterColumn></autoFilter>"#,
        rows + 1
    );
    let sheet = sheet.replacen("</sheetData>", &filter, 1);
    let base = with_part(&plain, "xl/worksheets/sheet1.xml", sheet.as_bytes());
    let dir = Dir::new("filter");
    let path = dir.file();
    std::fs::write(&path, &base).unwrap();
    let view = ViewWorkbook::open(&path).unwrap();
    let held = view.sheet_at(0).unwrap();
    let before = held.auto_filter().cloned();
    assert!(before.is_some(), "the fixture has an autoFilter");
    let fast = fast_edit(&base, json!([{ "ref": "D6", "value": 10.5 }]), None);
    let patched = patch_and_check(&view, &path, &fast, "autoFilter");
    assert_eq!(patched.sheet_at(0).unwrap().auto_filter().cloned(), before);
}

#[test]
fn consecutive_edits_patch_the_patched_sheet() {
    let rows = 200;
    let dir = Dir::new("chain");
    let path = dir.file();
    let mut bytes = patch_book(rows);
    std::fs::write(&path, &bytes).unwrap();
    let mut view = ViewWorkbook::open(&path).unwrap();
    view.sheet_at(0).unwrap();
    for (name, cells, style) in shapes(rows) {
        let fast = fast_edit(&bytes, cells, style);
        view = patch_and_check(&view, &path, &fast, name);
        bytes = fast.bytes;
    }
    // The recalculated caches followed: H3 and the shared member I3.
    let s = view.sheet_at(0).unwrap();
    let h3 = s.cell(2, 7).unwrap();
    let i3 = s.cell(2, 8).unwrap();
    assert_eq!(h3.formula.as_deref(), Some("SUM(C3:G3)"));
    assert_eq!(i3.formula.as_deref(), Some("H3*2"));
    match (h3.value, i3.value) {
        (super::CellValue::Number(h), super::CellValue::Number(i)) => assert_eq!(i, h * 2.0),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_patch_it_cannot_be_sure_of_reads_the_sheet_again() {
    let rows = 120;
    let base = patch_book(rows);
    let fast = fast_edit(&base, json!([{ "ref": "C3", "value": 9 }]), None);
    let check = |view: &ViewWorkbook,
                 bytes: &[u8],
                 held: Option<&Arc<ViewSheet>>,
                 cap: Option<usize>,
                 why: &str| {
        let dir = Dir::new("reread");
        let path = dir.file();
        std::fs::write(&path, bytes).unwrap();
        let (after, how) = view
            .with_sheet_cells_patched(&path, &fast.patch, held)
            .unwrap();
        match how {
            SheetRefresh::Reread(r) => assert!(r.contains(why), "{r}"),
            SheetRefresh::Patched => panic!("patched: {why}"),
        }
        // Read again from the file: still what a fresh read gives.
        let mut fresh = ViewWorkbook::open(&path).unwrap();
        if let Some(n) = cap {
            fresh = fresh.with_cell_cap(n);
        }
        assert_same(
            &after.sheet_at(0).unwrap(),
            &fresh.sheet_at(0).unwrap(),
            why,
        );
    };
    let base_view = || ViewWorkbook::from_bytes(base.clone()).unwrap();

    // Nothing parsed to patch.
    check(&base_view(), &fast.bytes, None, None, "not parsed");
    // A view that keeps only part of each sheet.
    let capped = base_view().with_cell_cap(50);
    capped.sheet_at(0).unwrap();
    check(&capped, &fast.bytes, None, Some(50), "part of each sheet");
    // A held sheet from another file.
    let other = ViewWorkbook::from_bytes(patch_book(rows + 9)).unwrap();
    let stranger = other.sheet_at(0).unwrap();
    let v = base_view();
    v.sheet_at(0).unwrap();
    check(
        &v,
        &fast.bytes,
        Some(&stranger),
        None,
        "not the edited file",
    );
    // Shared strings rewritten rather than appended to.
    let sst = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="{MAIN}"><si><t>Other</t></si></sst>"#
    );
    let rewritten = with_part(&fast.bytes, "xl/sharedStrings.xml", sst.as_bytes());
    let v = base_view();
    v.sheet_at(0).unwrap();
    check(&v, &rewritten, None, None, "shared strings");
    // The held sheet, passed by the host after the view dropped it, is patched.
    let dir = Dir::new("held");
    let path = dir.file();
    std::fs::write(&path, &fast.bytes).unwrap();
    let v = base_view();
    let held = v.sheet_at(0).unwrap();
    let dropped = v.with_sheet_cells_at(&path, 0).unwrap();
    assert_eq!(dropped.parsed_sheet_count(), 0);
    let (after, how) = dropped
        .with_sheet_cells_patched(&path, &fast.patch, Some(&held))
        .unwrap();
    // `dropped` already reads the edited file: its head is not the edit's start, but the
    // held sheet's is.
    assert_eq!(how, SheetRefresh::Patched);
    let fresh = ViewWorkbook::open(&path).unwrap();
    assert_same(
        &after.sheet_at(0).unwrap(),
        &fresh.sheet_at(0).unwrap(),
        "held",
    );
}

/// Edit-to-ready on a 150,000 × 8 sheet: the fast edit, its gate and the write, then the
/// view ready to show the edited sheet, by a parse of the new file (before) and by the
/// in-memory patch (after).
/// `cargo test -p amba-office --lib tests_cells_patch::bench -- --ignored --nocapture`
#[test]
#[ignore = "bench: builds a 150k-row book"]
fn bench_edit_to_ready_150k_rows() {
    use crate::xlsx::cell_patch::tests::{long_book, Extra};
    let input = long_book(150_000, &Extra::default());
    let dir = Dir::new("bench");
    let path = dir.file();
    std::fs::write(&path, &input).unwrap();
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let ops = parse_ops(&json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "C150001", "value": 4321 }] }])).unwrap();
    let mut rows: Vec<String> = Vec::new();
    for round in 0..3 {
        let view = ViewWorkbook::open(&path).unwrap();
        view.sheet_at(0).unwrap();
        let t = Instant::now();
        let fast = edit_cells_fast(&input, &ops).unwrap().expect("fast path");
        let edit = ms(t);
        let t = Instant::now();
        let gate = verify_cell_patch(
            &input,
            &fast.bytes,
            &fast.patch.part,
            &fast.patch.orig_xml,
            &fast.patch.xml,
            &ops,
            &fast.patch.recalculated,
        );
        assert!(gate.ok);
        let gate_ms = ms(t);
        let edited = dir.0.join("edited.xlsx");
        let t = Instant::now();
        std::fs::write(&edited, &fast.bytes).unwrap();
        let write = ms(t);

        let t = Instant::now();
        let reread = view.with_sheet_cells_at(&edited, 0).unwrap();
        let a = reread.sheet_at(0).unwrap();
        let before = ms(t);
        let t = Instant::now();
        let (patched, how) = view
            .with_sheet_cells_patched(&edited, &fast.patch, None)
            .unwrap();
        let b = patched.sheet_at(0).unwrap();
        let after = ms(t);
        assert_eq!(how, SheetRefresh::Patched);
        if round == 0 {
            assert_same(&b, &a, "bench");
        }
        let common = edit + gate_ms + write;
        rows.push(format!(
            "round {round}: edit {edit:.0} + gate {gate_ms:.0} + write {write:.0} = {common:.0} ms; view ready: re-read {before:.0} ms (total {:.0}), patch {after:.0} ms (total {:.0})",
            common + before,
            common + after
        ));
    }
    for r in rows {
        eprintln!("{r}");
    }
}
