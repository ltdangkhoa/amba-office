//! Saving edits back into `.xls` (BIN2): no-op identity, every value type, SST growth with
//! CONTINUE splits, the formula compiler oracle, preservation of opaque records and streams,
//! refusals, gate negatives and damaged input.

use serde_json::json;

use super::biff_write as bw;
use super::test_writer::*;
use super::*;
use crate::edit::{edit_xls_bytes, edit_xls_with};
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Value as V, Workbook};
use crate::xlsx::scope::EditScope;

fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

fn set(sheet: &str, cells: serde_json::Value) -> Vec<Op> {
    ops(json!([{ "op": "set_cells", "sheet": sheet, "cells": cells }]))
}

fn reopen(bytes: &[u8]) -> Workbook {
    Workbook::from_bytes(convert(bytes).expect("convert").xlsx).expect("xlsx")
}

fn value(wb: &Workbook, sheet: &str, row: u32, col: u32) -> (String, Option<String>) {
    let s = wb.sheet(sheet, Formulas::Cached).unwrap();
    let c = s.cell(row, col).expect("cell");
    let v = match c.value {
        V::Number(n) => n.to_string(),
        V::Text(t) => t.to_string(),
        V::Bool(b) => b.to_string(),
        V::Error(e) => e.to_string(),
        V::DateTime(d) => d.serial.to_string(),
        V::Empty => String::new(),
    };
    (v, c.formula.map(|f| f.into_owned()))
}

/// Globals with a SUPBOOK for this workbook, EXTERNSHEET entries for both sheets and a
/// defined name `Rate` = `Data!$A$1`.
fn linked_globals() -> Vec<Vec<u8>> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    g.push(rec(
        0x0017,
        &B::new().u16(2).u16(0).u16(0).u16(0).u16(0).u16(1).u16(1).0,
    ));
    let rgce = B::new().u8(0x3A).u16(1).u16(0).u16(0).0;
    let name = B::new()
        .u16(0)
        .u8(0)
        .u8(4)
        .u16(rgce.len() as u16)
        .u16(0)
        .u16(0)
        .u32(0)
        .u8(0)
        .raw(b"Rate")
        .raw(&rgce)
        .0;
    g.push(rec(0x0018, &name));
    g.push(sst(&["Tổng", "x"]));
    g.push(rec(0x00FF, &B::new().u16(8).u32(0).u16(0).u16(0).0));
    g
}

fn linked_book(extra: Vec<Vec<u8>>) -> Vec<u8> {
    let mut main = vec![
        label_sst(0, 0, 15, 0),
        number(0, 1, 15, 2.5),
        number(1, 1, 15, 3.0),
    ];
    main.extend(extra);
    xls(
        &linked_globals(),
        &[
            sheet("Sổ", main),
            sheet("Data", vec![number(0, 0, 15, 7.0)]),
        ],
    )
}

#[test]
fn noop_save_keeps_the_workbook_stream_byte_identical() {
    let book = sample_book();
    let twin = convert(&book).unwrap().xlsx;
    let saved = save(&book, &twin, &EditScope::default()).unwrap();
    assert_eq!(workbook(&saved.bytes).unwrap(), workbook(&book).unwrap());
    assert_eq!(saved.report, SaveReport::default());
}

#[test]
fn every_value_type_saves_as_xls() {
    let book = linked_book(vec![]);
    let edited = edit_xls_bytes(
        &book,
        &set(
            "Sổ",
            json!([
                { "ref": "A3", "value": 42 },
                { "ref": "B3", "value": 2.25 },
                { "ref": "C3", "value": 0.1 },
                { "ref": "D3", "value": -1e300 },
                { "ref": "A4", "value": "Tổng" },
                { "ref": "B4", "value": "mới nhất" },
                { "ref": "C4", "value": true },
                { "ref": "B1", "value": "chữ" },
                { "ref": "A5", "formula": "=SUM(B2:B3)" },
                { "ref": "B5", "formula": "=Data!A1*2" },
                { "ref": "C5", "formula": "=Rate+1" },
                { "ref": "D5", "formula": "=IF(B2>1,\"lớn\",\"nhỏ\")" },
                { "ref": "E5", "formula": "=1/0" }
            ]),
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(&edited.bytes[..4], &[0xD0, 0xCF, 0x11, 0xE0]);
    assert_eq!(edited.report.strings_added, 2);
    let wb = reopen(&edited.bytes);
    assert_eq!(value(&wb, "Sổ", 2, 0).0, "42");
    assert_eq!(value(&wb, "Sổ", 2, 1).0, "2.25");
    assert_eq!(value(&wb, "Sổ", 2, 2).0, "0.1");
    assert_eq!(value(&wb, "Sổ", 2, 3).0.parse::<f64>().unwrap(), -1e300);
    assert_eq!(value(&wb, "Sổ", 3, 0).0, "Tổng");
    assert_eq!(value(&wb, "Sổ", 3, 1).0, "mới nhất");
    assert_eq!(value(&wb, "Sổ", 3, 2).0, "true");
    assert_eq!(value(&wb, "Sổ", 0, 1).0, "chữ");
    assert_eq!(
        value(&wb, "Sổ", 4, 0),
        ("5.25".into(), Some("SUM(B2:B3)".into()))
    );
    assert_eq!(
        value(&wb, "Sổ", 4, 1),
        ("14".into(), Some("Data!A1*2".into()))
    );
    assert_eq!(value(&wb, "Sổ", 4, 2).1.as_deref(), Some("Rate+1"));
    assert_eq!(
        value(&wb, "Sổ", 4, 3),
        ("lớn".into(), Some("IF(B2>1,\"lớn\",\"nhỏ\")".into()))
    );
    let twin = Workbook::from_bytes(edited.twin.bytes.clone()).unwrap();
    assert_eq!(value(&wb, "Sổ", 4, 4), value(&twin, "Sổ", 4, 4));
    // The untouched sheet is copied byte for byte.
    let (a, b) = (workbook(&book).unwrap(), workbook(&edited.bytes).unwrap());
    let tail = |s: &[u8]| s[s.len() - 40..].to_vec();
    assert_eq!(tail(&a), tail(&b));
}

#[test]
fn sst_grows_past_one_record_with_split_strings() {
    let book = linked_book(vec![]);
    let cells: Vec<serde_json::Value> = (0..700)
        .map(|i| {
            let text = if i % 2 == 0 {
                format!("plain text number {i:05} padded out")
            } else {
                format!("chuỗi tiếng Việt số {i:05} có dấu")
            };
            json!({ "ref": format!("{}{}", col_name(i / 100), 10 + i % 100), "value": text })
        })
        .collect();
    let edited = edit_xls_bytes(&book, &set("Sổ", json!(cells))).unwrap_or_else(|e| panic!("{e}"));
    let stream = workbook(&edited.bytes).unwrap();
    let continues = substream(&stream, 0)
        .unwrap()
        .iter()
        .filter(|r| r.id == bw::CONTINUE)
        .count();
    assert!(continues >= 2, "{continues} CONTINUE records");
    let wb = reopen(&edited.bytes);
    assert_eq!(
        value(&wb, "Sổ", 9 + 99, 6).0,
        "chuỗi tiếng Việt số 00699 có dấu"
    );
    assert_eq!(
        value(&wb, "Sổ", 9, 0).0,
        "plain text number 00000 padded out"
    );
    let g = substream(&stream, 0).unwrap();
    let sst_at = g.iter().position(|r| r.id == bw::SST).unwrap();
    let end = g[sst_at + 1..]
        .iter()
        .find(|r| r.id != bw::CONTINUE)
        .unwrap()
        .start;
    let positions = bw::sst_positions(&stream, g[sst_at].start, end).unwrap();
    assert_eq!(positions.len(), 702);
    let ext = g.iter().find(|r| r.id == bw::EXTSST).unwrap();
    assert_eq!(ext.body(&stream), &bw::extsst(&positions)[4..]);
}

#[test]
fn split_string_in_one_cell_longer_than_a_record() {
    let long = "ộ".repeat(5000);
    let edited = edit_xls_bytes(
        &linked_book(vec![]),
        &set("Sổ", json!([{ "ref": "A9", "value": long }])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(value(&reopen(&edited.bytes), "Sổ", 8, 0).0, long);
}

#[test]
fn formula_compiler_round_trips_through_the_decoder() {
    let stream = workbook(&linked_book(vec![])).unwrap();
    let book = globals::read(&stream).unwrap();
    let names: Vec<String> = book.sheets.iter().map(|s| s.name.clone()).collect();
    let ctx = compile::Ctx {
        book: &book,
        sheet_names: &names,
        sheet: 0,
        biff: compile::Biff::V8,
    };
    let dctx = formula::Ctx {
        book: &book,
        sheet_names: &names,
        base: (5, 5),
    };
    let mut cases: Vec<String> = [
        "1+2*3",
        "(1+2)*3",
        "-A1^2",
        "A1%",
        "A1&\"x\"",
        "$A$1:B$2",
        "A:A",
        "$C:D",
        "3:5",
        "IF(A1>0,,1)",
        "\"a\"\"b\"",
        "#N/A",
        "TRUE",
        "FALSE",
        "Rate*2",
        "Data!A1:B2",
        "Data!$B$7",
        "1<>2",
        "A1<=B1",
        "A1>=B1",
        "+A1",
        "2.5",
        "70000",
        "1E+20",
        "SUM(A1:A3,4,Data!A1)",
        "PI()",
        "Sổ!A1",
        "NOW()",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for index in 0..=400u16 {
        if let Some((name, argc)) = functions::lookup(index) {
            let n = argc.map_or(2, |n| n as usize);
            let args = vec!["A1"; n].join(",");
            cases.push(format!("{name}({args})"));
        }
    }
    for f in &cases {
        let rgce = compile::compile(f, &ctx).unwrap_or_else(|e| panic!("{f}: {e}"));
        assert_eq!(
            &formula::decode(&rgce, &[], &dctx).unwrap(),
            f,
            "{rgce:02X?}"
        );
    }
    for bad in [
        "IFERROR(A1,0)",
        "A1:",
        "SUM(",
        "{1,2}",
        "Nope!A1",
        "Missing+1",
        "IW1",
        "A65537",
        "'My sheet'!A1",
    ] {
        assert!(compile::compile(bad, &ctx).is_err(), "{bad} compiled");
    }
}

#[test]
fn structural_and_unsupported_edits_are_refused() {
    // A row edit on a sheet with a query table would have to move its ranges.
    let validated = linked_book(vec![rec(0x01AD, &[0; 18])]);
    let insert = ops(json!([{ "op": "insert_rows", "sheet": "Sổ", "before": 1, "count": 1 }]));
    let r = edit_xls_bytes(&validated, &insert);
    if let Ok(e) = &r {
        panic!("insert saved: {:?}", e.twin.scope);
    }
    assert_eq!(r.err().unwrap().code, "xls_structure_unsupported");
    let book = linked_book(vec![]);
    let newer = set("Sổ", json!([{ "ref": "A7", "formula": "=IFERROR(1/0,0)" }]));
    assert_eq!(
        edit_xls_bytes(&book, &newer).err().unwrap().code,
        "xls_formula_unsupported"
    );
    let bold = ops(
        json!([{ "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "A1", "value": 1 }], "style": { "bold": true } }]),
    );
    // Bold matches the book's existing bold XF 16, so it saves; a new fill needs a new XF.
    let saved = edit_xls_bytes(&book, &bold).unwrap_or_else(|e| panic!("{e}"));
    let wb = reopen(&saved.bytes);
    assert_eq!(
        wb.sheet("Sổ", Formulas::Cached)
            .unwrap()
            .cell(0, 0)
            .unwrap()
            .style,
        16
    );
    let mut g = standard_globals();
    g.push(rec(0x002F, &[0; 6]));
    let encrypted = xls(&g, &[sheet("A", vec![])]);
    assert_eq!(
        edit_xls_bytes(&encrypted, &set("A", json!([{ "ref": "A1", "value": 1 }])))
            .err()
            .unwrap()
            .code,
        "xls_encrypted"
    );
}

#[test]
fn new_styles_append_fonts_formats_and_cell_formats() {
    let book = linked_book(vec![]);
    let before = Book::of(&book);
    let style = json!({
        "fill": "#FF0000", "font_color": "#0000FF", "italic": true, "size": 14,
        "num_format": "#,##0.000 \"đ\"", "align": "center", "wrap": true,
        "border": { "bottom": { "style": "medium", "color": "#00FF00" } }
    });
    let batch = ops(json!([
        { "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "A1", "value": 1234.5 }], "style": style },
        { "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "B2", "value": 2 }], "style": { "fill": "#7F7F7F" } }
    ]));
    let saved = edit_xls_bytes(&book, &batch).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(saved.report.styles_added, 2, "{:?}", saved.report);
    let after = Book::of(&saved.bytes);
    // Existing records keep their indexes; new ones are appended.
    assert_eq!(after.xf_bodies[..before.xfs], before.xf_bodies[..]);
    assert_eq!(after.xfs, before.xfs + 2);
    assert!(after.fonts > before.fonts && after.formats == before.formats + 1);
    let wb = reopen(&saved.bytes);
    let s = wb.sheet("Sổ", Formulas::Cached).unwrap();
    let table = crate::xlsx::style_table::StyleTable::from_xlsx(
        &convert(&saved.bytes).unwrap().xlsx,
        crate::numfmt::Locale::EnUs,
    )
    .unwrap();
    let a1 = &table.styles[s.cell(0, 0).unwrap().style as usize];
    assert!(a1.font.italic && a1.font.size == 14.0 && a1.alignment.wrap);
    assert_eq!(a1.num_fmt.code, "#,##0.000 \"đ\"");
    assert_eq!(a1.fill.fg.map(|c| c.0 >> 8), Some(0xFF0000));
    assert_eq!(a1.border.bottom.color.map(|c| c.0 >> 8), Some(0x00FF00));
    // #7F7F7F is not in the palette: the nearest palette colour (grey 50%) is kept.
    let b2 = &table.styles[s.cell(1, 1).unwrap().style as usize];
    assert_eq!(b2.fill.fg.map(|c| c.0 >> 8), Some(0x808080));
    // A no-op save of the result is still byte-identical.
    let again = edit_xls_bytes(&saved.bytes, &[]).unwrap();
    assert_eq!(
        workbook(&again.bytes).unwrap(),
        workbook(&saved.bytes).unwrap()
    );
}

/// Style record counts and the XF record bodies of a `.xls`.
struct Book {
    fonts: usize,
    formats: usize,
    xfs: usize,
    xf_bodies: Vec<Vec<u8>>,
}

impl Book {
    fn of(bytes: &[u8]) -> Self {
        let stream = workbook(bytes).unwrap();
        let globals = substream(&stream, 0).unwrap();
        let count = |id: u16| globals.iter().filter(|r| r.id == id).count();
        let xf_bodies: Vec<Vec<u8>> = globals
            .iter()
            .filter(|r| r.id == 0x00E0)
            .map(|r| r.body(&stream).to_vec())
            .collect();
        Book {
            fonts: count(0x0031),
            formats: count(0x041E),
            xfs: xf_bodies.len(),
            xf_bodies,
        }
    }
}

#[test]
fn opaque_records_and_other_streams_survive_a_cell_edit() {
    let chart = [
        rec(
            0x0809,
            &B::new().u16(0x0600).u16(0x0020).u32(0).u32(0).u32(0).0,
        ),
        rec(0x1002, &[1, 2, 3, 4, 5, 6, 7, 8]),
        rec(0x000A, &[]),
    ];
    let drawing = rec(0x00EC, &[0x0F, 0, 2, 0xF0, 0, 0, 0, 0]);
    let note = rec(
        0x001C,
        &B::new().u16(0).u16(0).u16(0).u16(1).str16("Kris").0,
    );
    let mut extra = vec![rec(
        0x023E,
        &B::new().u16(0x06B6).u16(0).u16(0).u16(0x40).u32(0).0,
    )];
    extra.extend([drawing.clone(), note.clone()]);
    extra.extend(chart.iter().cloned());
    let stream = stream(
        &linked_globals(),
        &[sheet("Sổ", [vec![number(0, 1, 15, 2.5)], extra].concat())],
    );
    let mut w = crate::cfb::Writer::new();
    w.stream("Workbook", stream);
    w.stream("_VBA_PROJECT_CUR/VBA/dir", vec![9; 5000]);
    w.stream("\u{5}SummaryInformation", vec![7; 300]);
    let book = w.finish().unwrap();
    let edited = edit_xls_bytes(
        &book,
        &set(
            "Sổ",
            json!([{ "ref": "B1", "value": "đã sửa" }, { "ref": "C2", "value": 3 }]),
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let out = workbook(&edited.bytes).unwrap();
    for r in [&drawing, &note, &chart[1]] {
        assert!(
            out.windows(r.len()).any(|w| w == &r[..]),
            "lost {:02X?}",
            &r[..4]
        );
    }
    let file = crate::cfb::Compound::open(&edited.bytes, &Default::default()).unwrap();
    assert_eq!(
        file.stream("_VBA_PROJECT_CUR/VBA/dir").unwrap(),
        vec![9; 5000]
    );
}

#[test]
fn mulrk_splits_and_row_blocks_are_regenerated() {
    let mulrk = rec(
        0x00BD,
        &B::new()
            .u16(0)
            .u16(0)
            .u16(15)
            .u32((1 << 2) | 2)
            .u16(15)
            .u32((2 << 2) | 2)
            .u16(15)
            .u32((3 << 2) | 2)
            .u16(2)
            .0,
    );
    let records = vec![
        rec(0x020B, &B::new().u32(0).u32(0).u32(1).u32(0).u32(0).0),
        rec(0x0055, &B::new().u16(8).0),
        rec(0x0200, &B::new().u32(0).u32(1).u16(0).u16(3).u16(0).0),
        bw::row(0, 0, 3, 0x00FF),
        mulrk,
        bw::dbcell(20 + 22, &[0]),
        rec(
            0x023E,
            &B::new().u16(0x06B6).u16(0).u16(0).u16(0x40).u32(0).0,
        ),
    ];
    let book = xls(
        &linked_globals(),
        &[
            sheet("Sổ", records),
            sheet("Data", vec![number(0, 0, 15, 7.0)]),
        ],
    );
    let edited = edit_xls_bytes(
        &book,
        &set(
            "Sổ",
            json!([{ "ref": "B1", "value": "giữa" }, { "ref": "A40", "value": 5 }]),
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let wb = reopen(&edited.bytes);
    assert_eq!(value(&wb, "Sổ", 0, 0).0, "1");
    assert_eq!(value(&wb, "Sổ", 0, 1).0, "giữa");
    assert_eq!(value(&wb, "Sổ", 0, 2).0, "3");
    assert_eq!(value(&wb, "Sổ", 39, 0).0, "5");
    // The saved file (valid INDEX now) is edited again with a new string, which moves its
    // first sheet: the gate checks that sheet's shifted INDEX still points at DBCELLs.
    let again = edit_xls_bytes(
        &edited.bytes,
        &set("Data", json!([{ "ref": "B2", "value": "dời" }])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(value(&reopen(&again.bytes), "Data", 1, 1).0, "dời");
}

/// A new row takes the sheet's default height (here 15 pt, DEFAULTROWHEIGHT 300 twips), not
/// 12.75 pt: the gate's round trip saw any other height as a custom-sized row (BIN20, most
/// of the public .xls corpus).
#[test]
fn a_new_row_takes_the_sheet_default_height() {
    let records = vec![
        rec(0x0225, &B::new().u16(0).u16(300).0),
        bw::row(0, 0, 1, 300),
        number(0, 0, 15, 1.0),
    ];
    let book = xls(
        &linked_globals(),
        &[sheet("Sổ", records), sheet("Data", vec![])],
    );
    let edited = edit_xls_bytes(&book, &set("Sổ", json!([{ "ref": "A5", "value": 5 }])))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(value(&reopen(&edited.bytes), "Sổ", 4, 0).0, "5");
}

#[test]
fn shared_formula_anchor_is_refused() {
    let shr = rec(
        0x04BC,
        &B::new()
            .u16(0)
            .u16(1)
            .u8(0)
            .u8(0)
            .u16(0)
            .u16(2)
            .raw(&[0x1E, 1, 0])
            .0,
    );
    let f = formula_raw(0, 0, 15, &1f64.to_le_bytes(), 0x0008, &[0x01, 0, 0, 0, 0]);
    let book = xls(
        &linked_globals(),
        &[sheet("Sổ", vec![f, shr]), sheet("Data", vec![])],
    );
    let r = edit_xls_bytes(&book, &set("Sổ", json!([{ "ref": "A1", "value": 2 }])));
    assert_eq!(r.err().unwrap().code, "xls_shared_formula_unsupported");
}

#[test]
fn gate_rejects_an_undeclared_change_in_the_binary() {
    let book = linked_book(vec![rec(
        0x001C,
        &B::new().u16(0).u16(0).u16(0).u16(1).str16("ab").0,
    )]);
    let one = set("Sổ", json!([{ "ref": "D1", "value": 1 }]));
    let tamper = |bytes: &mut Vec<u8>| {
        let mut s = workbook(bytes).unwrap();
        let at = s.windows(4).position(|w| w == b"a\0b\0").unwrap();
        s[at] ^= 1;
        let mut w = crate::cfb::Writer::new();
        w.stream("Workbook", s);
        *bytes = w.finish().unwrap();
    };
    let r = edit_xls_with(&book, &one, |_| Ok(()), tamper);
    let err = r.err().unwrap();
    assert_eq!(err.code, "gate_bin_rejected");
    assert!(err.reason.contains("ledger"), "{}", err.reason);
    let value_swap = |bytes: &mut Vec<u8>| {
        let mut s = workbook(bytes).unwrap();
        let at = s
            .windows(6)
            .position(|w| w == [0x03, 0x02, 14, 0, 1, 0])
            .unwrap();
        s[at + 10] ^= 0x40;
        let mut w = crate::cfb::Writer::new();
        w.stream("Workbook", s);
        *bytes = w.finish().unwrap();
    };
    let err = edit_xls_with(&book, &one, |_| Ok(()), value_swap)
        .err()
        .unwrap();
    assert!(err.reason.contains("round trip"), "{}", err.reason);
}

#[test]
fn damaged_input_returns_errors_without_panicking() {
    let book = linked_book(vec![]);
    let twin = convert(&book).unwrap().xlsx;
    let mut scope = EditScope::default();
    scope.cell("Sổ", 0, 3);
    let s = workbook(&book).unwrap();
    for cut in [10, 30, s.len() / 2, s.len() - 3] {
        let mut w = crate::cfb::Writer::new();
        w.stream("Workbook", s[..cut].to_vec());
        let broken = w.finish().unwrap();
        assert!(save(&broken, &twin, &scope).is_err(), "cut {cut}");
    }
    let mut bad_offset = s.clone();
    let at = bad_offset
        .windows(2)
        .position(|w| w == [0x85, 0x00])
        .unwrap();
    bad_offset[at + 4..at + 8].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut w = crate::cfb::Writer::new();
    w.stream("Workbook", bad_offset);
    assert!(save(&w.finish().unwrap(), &twin, &scope).is_err());
    assert!(save(b"not a compound file", &twin, &scope).is_err());
}

/// ONLYOFFICE x2t as an independent reader: it converts the original and the saved `.xls`
/// to xlsx; the saved file shows the edited cells, and every other cell reads as x2t read it
/// in the original. Run with `X2T=/path/to/x2t cargo test -- --ignored x2t`.
#[test]
#[ignore = "needs ONLYOFFICE x2t (X2T env var)"]
fn x2t_reads_the_saved_file_like_the_edited_twin() {
    let x2t = std::env::var("X2T").expect("X2T");
    let dir = std::env::temp_dir().join(format!("bin2-x2t-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let book = linked_book(vec![number(5, 5, 15, 9.0)]);
    let edits = json!([
        { "ref": "A3", "value": 42 }, { "ref": "B4", "value": "mới" },
        { "ref": "B1", "value": 0.5 }, { "ref": "A5", "formula": "=SUM(B1:B2)" },
        { "ref": "B5", "formula": "=Data!A1*2" }
    ]);
    let edited = edit_xls_bytes(&book, &set("Sổ", edits)).unwrap_or_else(|e| panic!("{e}"));
    let read = |name: &str, bytes: &[u8]| {
        let input = dir.join(format!("{name}.xls"));
        let output = dir.join(format!("{name}.xlsx"));
        std::fs::write(&input, bytes).unwrap();
        let status = std::process::Command::new(&x2t)
            .arg(&input)
            .arg(&output)
            .status()
            .unwrap();
        assert!(status.success(), "x2t failed on {name}");
        Workbook::from_bytes(std::fs::read(&output).unwrap()).unwrap()
    };
    let (before, after) = (read("original", &book), read("edited", &edited.bytes));
    let twin = Workbook::from_bytes(edited.twin.bytes.clone()).unwrap();
    assert_eq!(value(&after, "Sổ", 2, 0).0, "42");
    assert_eq!(value(&after, "Sổ", 5, 5).0, "9");
    for sheet in ["Sổ", "Data"] {
        let a = after.sheet(sheet, Formulas::Cached).unwrap();
        let declared = edited
            .twin
            .scope
            .cells
            .get(sheet)
            .cloned()
            .unwrap_or_default();
        for cell in a.cells() {
            let (row, col) = (cell.row, cell.col);
            let got = value(&after, sheet, row, col);
            if declared.contains(&(row, col)) {
                let want = value(&twin, sheet, row, col);
                assert_eq!(got.1, want.1, "{sheet} {row},{col} formula");
                if want.1.is_none() {
                    assert_eq!(got.0, want.0, "{sheet} {row},{col}");
                }
            } else {
                assert_eq!(got, value(&before, sheet, row, col), "{sheet} {row},{col}");
            }
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}
