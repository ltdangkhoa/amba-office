//! The filter splice against the engine, op by op, on a small synthetic book; its row tag
//! and tail rules; its routing.

use std::io::{Cursor, Read, Write};

use chrono::NaiveDate;

use super::{edit_filter_fast, edit_filter_spliced, set_hidden, FilterEdited};
use crate::gate_filter::verify_filter_patch;
use crate::numfmt::Locale;
use crate::xlsx::apply::apply_ops;
use crate::xlsx::auto_filter::{AutoFilter, FILTER_DATABASE};
use crate::xlsx::filter_criteria::{
    CustomCond, CustomFilters, CustomOp, DynamicFilter, EvalContext, Top10,
};
use crate::xlsx::ops::Op;
use crate::xlsx::sort::Rect;
use crate::xlsx::view::filter_plan::{plan_sheet_filter, SheetFilterChange};
use crate::xlsx::view::ViewWorkbook;
use crate::xlsx::Workbook;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// The filtered sheet's data rows: 2..=13, row 8 has no `<row>` (all blank).
const LAST: u32 = 13;

fn put(z: &mut zip::ZipWriter<Cursor<Vec<u8>>>, name: &str, body: &str) {
    let o = crate::zip_write::options(zip::CompressionMethod::Deflated);
    z.start_file(name, o).unwrap();
    z.write_all(body.as_bytes()).unwrap();
}

fn cell_a(r: u32) -> Option<&'static str> {
    match r {
        11 => None,
        _ if r.is_multiple_of(3) => Some("Kho B"),
        _ => Some("Kho A"),
    }
}

/// The sheet XML of "S": a header row, data rows 2..=13 (A text, B number, C number or
/// blank, D a date), row 8 missing, a hidden row 20 outside the filter, merged cells and
/// page margins after the rows.
fn sheet_xml(filter: &str) -> String {
    let mut x = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:D20"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Kho</t></is></c><c r="B1" t="inlineStr"><is><t>SL</t></is></c><c r="C1" t="inlineStr"><is><t>N</t></is></c><c r="D1" t="inlineStr"><is><t>Ngày</t></is></c></row>"#
    );
    for r in 2..=LAST {
        if r == 8 {
            continue;
        }
        x.push_str(&format!(r#"<row r="{r}" spans="1:4">"#));
        if let Some(a) = cell_a(r) {
            x.push_str(&format!(
                r#"<c r="A{r}" t="inlineStr"><is><t>{a}</t></is></c>"#
            ));
        }
        x.push_str(&format!(r#"<c r="B{r}"><v>{}</v></c>"#, r * 3));
        if r % 4 != 0 {
            x.push_str(&format!(r#"<c r="C{r}"><v>{r}</v></c>"#));
        }
        x.push_str(&format!(
            r#"<c r="D{r}" s="1"><v>{}</v></c></row>"#,
            45292 + (r - 2) * 30
        ));
    }
    x.push_str(r#"<row r="20" hidden="1"><c r="A20"><v>1</v></c></row></sheetData>"#);
    x.push_str(filter);
    x.push_str(r#"<mergeCells count="1"><mergeCell ref="F1:G1"/></mergeCells><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#);
    x
}

/// A two-sheet book; the filtered sheet "S" is the second (its local name id is 1).
fn book() -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    put(
        &mut z,
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#,
    );
    put(
        &mut z,
        "_rels/.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    );
    put(
        &mut z,
        "xl/workbook.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets><sheet name="First" sheetId="1" r:id="rId1"/><sheet name="S" sheetId="2" r:id="rId2"/></sheets><definedNames><definedName name="Kept">First!$A$1</definedName></definedNames><calcPr calcId="191029"/></workbook>"#
        ),
    );
    put(
        &mut z,
        "xl/_rels/workbook.xml.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rIdS" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#
        ),
    );
    put(
        &mut z,
        "xl/styles.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf/><xf numFmtId="14" applyNumberFormat="1"/></cellXfs></styleSheet>"#
        ),
    );
    put(
        &mut z,
        "xl/worksheets/sheet1.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}"><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>"#
        ),
    );
    put(&mut z, "xl/worksheets/sheet2.xml", &sheet_xml(""));
    z.finish().unwrap().into_inner()
}

fn ctx(table: &crate::xlsx::style_table::StyleTable) -> EvalContext {
    EvalContext {
        today: NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
        date1904: table.date1904,
    }
}

/// The op of `change` on sheet "S" of `bytes`, planned on the parsed sheet.
fn plan(bytes: &[u8], change: &SheetFilterChange) -> Op {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let sheet = wb.sheet("S").unwrap();
    let table = wb.style_table(Locale::from_tag("en")).unwrap();
    plan_sheet_filter("S", &sheet, &table, ctx(&table), change).unwrap()
}

fn engine(bytes: &[u8], ops: &[Op]) -> Vec<u8> {
    let mut wb = Workbook::open(bytes.to_vec()).unwrap();
    apply_ops(&mut wb, ops).unwrap();
    wb.save().unwrap()
}

fn fast(bytes: &[u8], ops: &[Op]) -> FilterEdited {
    let done = edit_filter_spliced(bytes, ops).unwrap().expect("spliced");
    let gate = verify_filter_patch(bytes, &done.bytes, ops, &done.patch);
    assert!(gate.ok, "gate: {:?}", gate.problems);
    done
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut a = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    a.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

/// The sheet's filter, its hidden rows (1-based, rows 1..=25) and its filter name
/// (`localSheetId`, hidden, text).
type State = (
    Option<AutoFilter>,
    Vec<u32>,
    Option<(String, String, String)>,
);

fn state(bytes: &[u8]) -> State {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let f = wb.auto_filter("S").unwrap();
    let s = wb.sheet("S").unwrap();
    let hidden = (0..25)
        .filter(|r| s.row_hidden(*r))
        .map(|r| r + 1)
        .collect();
    let doc = crate::verifier::xml::parse(part(bytes, "xl/workbook.xml").as_bytes()).unwrap();
    let name = doc.root.child("definedNames").and_then(|d| {
        d.els()
            .find(|e| e.get("name") == Some(FILTER_DATABASE))
            .map(|e| {
                (
                    e.get("localSheetId").unwrap_or("").to_string(),
                    e.get("hidden").unwrap_or("").to_string(),
                    e.text(),
                )
            })
    });
    (f, hidden, name)
}

/// A scratch folder removed on drop.
struct Dir(std::path::PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The view of `before` refreshed by the patch reads as a parse of the spliced file.
fn refreshed_like_a_parse(what: &str, before: &[u8], done: &FilterEdited) {
    let dir = Dir(std::env::temp_dir().join(format!(
        "amba-filter-patch-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    )));
    std::fs::create_dir_all(&dir.0).unwrap();
    let file = dir.0.join("book.xlsx");
    std::fs::write(&file, &done.bytes).unwrap();
    let view = ViewWorkbook::from_bytes(before.to_vec()).unwrap();
    let held = view.sheet("S").unwrap();
    let (fresh, how) = view
        .with_sheet_filter_patched(&file, &done.patch, Some(&held))
        .unwrap();
    assert_eq!(how, crate::xlsx::view::SheetRefresh::Patched, "{what}");
    let parsed = ViewWorkbook::from_bytes(done.bytes.clone()).unwrap();
    let (a, b) = (fresh.sheet("S").unwrap(), parsed.sheet("S").unwrap());
    assert_eq!(a.auto_filter(), b.auto_filter(), "{what}: filter");
    assert_eq!(a.row_metas(), b.row_metas(), "{what}: rows");
    for r in 0..30 {
        assert_eq!(a.row_hidden(r), b.row_hidden(r), "{what}: row {}", r + 1);
    }
    assert_eq!(
        fresh.auto_filter("S").unwrap(),
        parsed.auto_filter("S").unwrap()
    );
}

fn changes() -> Vec<(&'static str, SheetFilterChange)> {
    let rule = |col, custom, top10, dynamic| SheetFilterChange::Rule {
        col,
        custom,
        top10,
        dynamic,
    };
    vec![
        (
            "on from a selection",
            SheetFilterChange::On {
                range: Rect::parse(&format!("A1:D{LAST}")).unwrap(),
            },
        ),
        (
            "set values",
            SheetFilterChange::Set {
                col: 0,
                values: vec!["Kho A".into()],
                blank: false,
                dates: vec![],
            },
        ),
        (
            "values and blanks",
            SheetFilterChange::Set {
                col: 2,
                values: vec!["5".into(), "7".into(), "13".into()],
                blank: true,
                dates: vec![],
            },
        ),
        (
            "custom rule",
            rule(
                1,
                Some(CustomFilters {
                    and: false,
                    conds: vec![CustomCond {
                        op: CustomOp::GreaterThan,
                        val: "12".into(),
                    }],
                }),
                None,
                None,
            ),
        ),
        (
            "top 10",
            rule(
                2,
                None,
                Some(Top10 {
                    top: true,
                    percent: false,
                    val: 4.0,
                    filter_val: None,
                }),
                None,
            ),
        ),
        (
            "dynamic average",
            rule(
                1,
                None,
                None,
                Some(DynamicFilter {
                    kind: "belowAverage".into(),
                    val: None,
                    max_val: None,
                }),
            ),
        ),
        (
            "dynamic date bucket",
            rule(
                3,
                None,
                None,
                Some(DynamicFilter {
                    kind: "Q1".into(),
                    val: None,
                    max_val: None,
                }),
            ),
        ),
        (
            "text rule",
            rule(
                0,
                Some(CustomFilters {
                    and: true,
                    conds: vec![
                        CustomCond {
                            op: CustomOp::Equal,
                            val: "kho*".into(),
                        },
                        CustomCond {
                            op: CustomOp::NotEqual,
                            val: "*~**".into(),
                        },
                    ],
                }),
                None,
                None,
            ),
        ),
        ("reapply", SheetFilterChange::Reapply),
        ("clear one column", SheetFilterChange::Clear { col: 1 }),
        ("clear all", SheetFilterChange::ClearAll),
        (
            "a cell's value",
            SheetFilterChange::CellValue {
                row: 1,
                col: 0,
                range: None,
            },
        ),
        ("off", SheetFilterChange::Off),
        (
            "a cell's value turns the filter on",
            SheetFilterChange::CellValue {
                row: 3,
                col: 2,
                range: Rect::parse(&format!("A1:D{LAST}")),
            },
        ),
        ("off again", SheetFilterChange::Off),
    ]
}

/// Each change through the engine and through the splice, each path from its own previous
/// result: the same filter, hidden rows and filter name after every step.
#[test]
fn the_splice_matches_the_engine_op_by_op() {
    let (mut e, mut f) = (book(), book());
    let mut hid_any = false;
    for (what, change) in changes() {
        let op_e = plan(&e, &change);
        let op_f = plan(&f, &change);
        assert_eq!(
            format!("{op_e:?}"),
            format!("{op_f:?}"),
            "{what}: the plans differ"
        );
        e = engine(&e, std::slice::from_ref(&op_e));
        let done = fast(&f, std::slice::from_ref(&op_f));
        refreshed_like_a_parse(what, &f, &done);
        f = done.bytes;
        let (se, sf) = (state(&e), state(&f));
        assert_eq!(se, sf, "{what}");
        hid_any |= !se.1.is_empty() && se.1 != [20];
        match &change {
            SheetFilterChange::Off => {
                assert_eq!(se.0, None, "{what}");
                assert_eq!(se.2, None, "{what}");
                assert_eq!(se.1, vec![20], "{what}: only the row outside stays hidden");
            }
            _ => {
                assert_eq!(
                    se.2,
                    Some(("1".into(), "1".into(), format!("'S'!$A$1:$D${LAST}"))),
                    "{what}"
                );
                assert!(se.1.contains(&20), "{what}: the row outside keeps its flag");
            }
        }
        if what == "set values" {
            // Kho B (rows 3, 6, 9, 12), the empty row 11 and the missing row 8.
            assert_eq!(se.1, vec![3, 6, 8, 9, 11, 12, 20], "{what}");
            assert_eq!(done.patch.inserted, vec![7], "{what}: row 8 added hidden");
            assert!(part(&f, "xl/worksheets/sheet2.xml").contains(r#"<row r="8" hidden="1"/>"#));
        }
    }
    assert!(hid_any);
}

/// The filter goes before `mergeCells` (its schema position); turning it off leaves the
/// sheet as it was but for the rows' flags.
#[test]
fn the_filter_is_written_at_its_schema_place_and_removed_cleanly() {
    let on = plan(
        &book(),
        &SheetFilterChange::On {
            range: Rect::parse("A1:D13").unwrap(),
        },
    );
    let done = fast(&book(), std::slice::from_ref(&on));
    let xml = part(&done.bytes, "xl/worksheets/sheet2.xml");
    assert!(
        xml.contains(r#"</sheetData><autoFilter ref="A1:D13"/><mergeCells"#),
        "{xml}"
    );
    let off = plan(&done.bytes, &SheetFilterChange::Off);
    let back = fast(&done.bytes, std::slice::from_ref(&off));
    assert_eq!(part(&back.bytes, "xl/worksheets/sheet2.xml"), sheet_xml(""));
    // Only the sheet and the workbook part changed.
    let names = |b: &[u8]| {
        let mut a = zip::ZipArchive::new(Cursor::new(b)).unwrap();
        (0..a.len())
            .map(|i| {
                let f = a.by_index_raw(i).unwrap();
                (f.name().unwrap().to_string(), f.crc32())
            })
            .collect::<Vec<_>>()
    };
    let (a, b) = (names(&book()), names(&back.bytes));
    let changed: Vec<&str> = a
        .iter()
        .zip(&b)
        .filter(|(x, y)| x != y)
        .map(|(x, _)| x.0.as_str())
        .collect();
    assert_eq!(changed, ["xl/workbook.xml"]);
}

#[test]
fn row_tags_get_and_lose_their_flag() {
    let t = |s: &str, h| set_hidden(s.as_bytes(), h).map(|v| String::from_utf8(v).unwrap());
    assert_eq!(
        t(r#"<row r="3">"#, true).as_deref(),
        Some(r#"<row r="3" hidden="1">"#)
    );
    assert_eq!(
        t(r#"<row r="3"/>"#, true).as_deref(),
        Some(r#"<row r="3" hidden="1"/>"#)
    );
    assert_eq!(t(r#"<row r="3" hidden="1">"#, true), None);
    assert_eq!(
        t(r#"<row r="3" hidden="true" ht="20">"#, true).as_deref(),
        Some(r#"<row r="3" hidden="1" ht="20">"#)
    );
    assert_eq!(
        t(r#"<row r="3" hidden="1" ht="20">"#, false).as_deref(),
        Some(r#"<row r="3" ht="20">"#)
    );
    assert_eq!(t(r#"<row r="3">"#, false), None);
}

/// Small sheets go to the engine; a table's filter and other ops are not the splice's.
#[test]
fn small_sheets_and_other_ops_go_to_the_engine() {
    let on = plan(
        &book(),
        &SheetFilterChange::On {
            range: Rect::parse("A1:D13").unwrap(),
        },
    );
    assert!(edit_filter_fast(&book(), std::slice::from_ref(&on))
        .unwrap()
        .is_none());
    let table = Op::SetAutoFilter {
        sheet: "S".into(),
        table: Some("T".into()),
        range: Some("A1:D13".into()),
        set: vec![],
        clear: vec![],
        hide: vec![],
        show: vec![],
    };
    assert!(edit_filter_spliced(&book(), std::slice::from_ref(&table))
        .unwrap()
        .is_none());
    assert!(edit_filter_fast(&book(), &[table]).unwrap().is_none());
    assert!(edit_filter_spliced(&book(), &[on.clone(), on])
        .unwrap()
        .is_none());
}
