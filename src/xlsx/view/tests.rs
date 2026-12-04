//! Tests of the view reader on synthetic workbooks: rust_xlsxwriter output, with sheet parts
//! replaced by hand-written XML where a feature needs exact markup.

use std::io::Cursor;

use crate::verifier::package::Package;
use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
use rust_xlsxwriter::{Format, Workbook as Writer};

use super::corpus::parity_corpus;
use super::*;

pub(super) const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

pub(super) fn sheet_xml(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet {NS}>{body}</worksheet>"#
    )
}

/// A workbook with `names.len()` sheets whose parts are replaced by `bodies` (worksheet inner
/// XML), plus an optional rewrite of `xl/workbook.xml`.
pub(super) fn raw_book(
    names: &[&str],
    bodies: &[&str],
    workbook: impl Fn(String) -> String,
) -> Vec<u8> {
    let mut wb = Writer::new();
    for n in names {
        wb.add_worksheet().set_name(*n).unwrap();
    }
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    for (i, b) in bodies.iter().enumerate() {
        p.write(
            &format!("xl/worksheets/sheet{}.xml", i + 1),
            sheet_xml(b).into_bytes(),
        );
    }
    let wb_xml = String::from_utf8(p.read("xl/workbook.xml").unwrap()).unwrap();
    p.write("xl/workbook.xml", workbook(wb_xml).into_bytes());
    p.save().unwrap()
}

fn open(bytes: Vec<u8>) -> ViewWorkbook {
    ViewWorkbook::from_bytes(bytes).unwrap()
}

fn text<'a>(s: &'a ViewSheet, a1: &str) -> CellValue<'a> {
    let r = CellRange::parse(a1).unwrap();
    s.cell(r.first_row, r.first_col)
        .map(|c| c.value)
        .unwrap_or(CellValue::Empty)
}

fn formula(s: &ViewSheet, a1: &str) -> Option<String> {
    let r = CellRange::parse(a1).unwrap();
    s.cell(r.first_row, r.first_col)
        .and_then(|c| c.formula.map(|f| f.into_owned()))
}

#[test]
fn sheet_list_keeps_order_and_visibility() {
    let mut wb = Writer::new();
    wb.add_worksheet().set_name("Tổng hợp").unwrap();
    wb.add_worksheet().set_name("Ẩn").unwrap().set_hidden(true);
    wb.add_worksheet().set_name("Rất ẩn").unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let x = String::from_utf8(p.read("xl/workbook.xml").unwrap()).unwrap();
    let x = x.replace(
        r#"<sheet name="Rất ẩn""#,
        r#"<sheet state="veryHidden" name="Rất ẩn""#,
    );
    p.write("xl/workbook.xml", x.into_bytes());
    let wb = open(p.save().unwrap());

    assert_eq!(wb.sheet_names(), ["Tổng hợp", "Ẩn", "Rất ẩn"]);
    let states: Vec<_> = wb.sheets().iter().map(|s| s.state).collect();
    assert_eq!(
        states,
        [
            SheetState::Visible,
            SheetState::Hidden,
            SheetState::VeryHidden
        ]
    );
    assert!(wb.sheets().iter().all(|s| s.kind == SheetKind::Worksheet));
    assert_eq!(
        wb.sheets()[2].part.as_deref(),
        Some("xl/worksheets/sheet3.xml")
    );
    assert_eq!(wb.active_tab(), 0);
    assert!(!wb.date1904());
    assert!(wb.sheet("Ẩn").unwrap().value_range().is_none());
    assert!(wb.sheet("missing").is_err());
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn layout_merges_widths_heights_hidden_and_frozen_pane() {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    ws.merge_range(0, 0, 0, 3, "Báo cáo quý", &Format::new())
        .unwrap();
    ws.write_number(5, 1, 1.0).unwrap();
    ws.set_column_width(1, 30).unwrap();
    ws.set_column_hidden(4).unwrap();
    ws.set_row_height(2, 40).unwrap();
    ws.set_row_hidden(3).unwrap();
    ws.set_freeze_panes(1, 2).unwrap();
    let wb = open(wb.save_to_buffer().unwrap());
    let s = wb.sheet_at(0).unwrap();

    assert_eq!(s.merges(), [CellRange::parse("A1:D1").unwrap()]);
    assert_eq!(s.merges()[0].to_a1(), "A1:D1");
    assert_eq!(text(&s, "A1"), CellValue::Text("Báo cáo quý"));
    assert!((s.col_width(1) - 30.0).abs() < 1.0, "{}", s.col_width(1));
    assert!(
        (s.col_width(0) - DEFAULT_COL_WIDTH).abs() < 0.1,
        "{}",
        s.col_width(0)
    );
    assert!(s.col_hidden(4) && !s.col_hidden(1));
    // rust_xlsxwriter (0.105+) stores row heights in whole pixels: 40 pt -> 53 px.
    assert_eq!(s.row_height(2), 39.75);
    assert_eq!(s.row_height(7), s.default_row_height());
    assert!(s.row_hidden(3) && !s.row_hidden(2));
    assert_eq!(
        s.frozen(),
        Some(&Frozen {
            rows: 1,
            cols: 2,
            top_left: Some((1, 2))
        })
    );

    let t = s.tile(0..6, 0..6);
    assert_eq!(t.merges.len(), 1);
    assert_eq!(t.row_heights.len(), 6);
    assert_eq!(t.row_heights[2], 39.75);
    assert_eq!(t.hidden_rows, [3]);
    assert_eq!(t.hidden_cols, [4]);
    assert!(t
        .cells
        .iter()
        .any(|c| (c.row, c.col) == (5, 1) && c.value == CellValue::Number(1.0)));
    // The merge's covered cells exist (styled, empty) but hold no value.
    assert!(t
        .cells
        .iter()
        .filter(|c| c.row == 0)
        .skip(1)
        .all(|c| c.value.is_empty()));
    assert!(s.tile(10..20, 0..3).merges.is_empty());
}

/// TASK-747: the master of a shared group holds `"TRÙNG"`; members expand on characters.
#[test]
fn shared_formulas_expand_on_characters() {
    let mut rows = String::from("<sheetData>");
    for r in 1..=3 {
        let (fe, fo) = if r == 1 {
            (
                r#"<f t="shared" ref="E1:E3" si="0">D1-C1+1</f>"#.to_string(),
                r#"<f t="shared" ref="O1:O3" si="1">IF(E1&gt;2,&quot;TRÙNG&quot;,&quot;OK&quot;)</f>"#.to_string(),
            )
        } else {
            (
                r#"<f t="shared" si="0"/>"#.into(),
                r#"<f t="shared" si="1"/>"#.into(),
            )
        };
        rows += &format!(
            r#"<row r="{r}"><c r="C{r}"><v>1</v></c><c r="D{r}"><v>{d}</v></c><c r="E{r}">{fe}<v>{d}</v></c><c r="O{r}" t="str">{fo}<v>{o}</v></c></row>"#,
            d = r + 1,
            o = if r > 1 { "TRÙNG" } else { "OK" },
        );
    }
    rows += "</sheetData>";
    let wb = open(raw_book(&["MoPhong_CTP"], &[&rows], |x| x));
    let s = wb.sheet("MoPhong_CTP").unwrap();
    assert_eq!(
        formula(&s, "O1").as_deref(),
        Some(r#"IF(E1>2,"TRÙNG","OK")"#)
    );
    assert_eq!(
        formula(&s, "O3").as_deref(),
        Some(r#"IF(E3>2,"TRÙNG","OK")"#)
    );
    assert_eq!(formula(&s, "E2").as_deref(), Some("D2-C2+1"));
    assert_eq!(text(&s, "O3"), CellValue::Text("TRÙNG"));
    assert_eq!(text(&s, "E3"), CellValue::Number(4.0));
    assert_eq!(formula(&s, "C1"), None);
}

#[test]
fn inline_strings_errors_booleans_dates_and_escapes() {
    let body = concat!(
        r#"<sheetData><row r="1">"#,
        r#"<c r="A1" t="inlineStr"><is><t xml:space="preserve"> Xin chào </t></is></c>"#,
        r#"<c r="B1" t="inlineStr"><is><r><t>Đỏ</t></r><r><rPr><b/></rPr><t xml:space="preserve"> xanh</t></r><rPh sb="0" eb="1"><t>ド</t></rPh></is></c>"#,
        r#"<c r="C1" t="e"><f>1/0</f><v>#DIV/0!</v></c>"#,
        r#"<c r="D1" t="b"><v>1</v></c><c r="E1" t="b"><v>0</v></c>"#,
        r#"<c r="F1" t="d"><v>2026-11-07T00:00:00</v></c>"#,
        r#"<c r="G1" t="str"><f>A1&amp;"!"</f><v>a &amp; b_x000D_c</v></c>"#,
        r#"<c r="H1" s="2"><v>45000.5</v></c>"#,
        r#"<c r="I1" t="str"><f>"x"</f><v>12</v></c>"#,
        r#"<c r="J1"><v></v></c>"#,
        r#"</row></sheetData>"#,
    );
    let wb = open(raw_book(&["S"], &[body], |x| x));
    let s = wb.sheet("S").unwrap();
    assert_eq!(text(&s, "A1"), CellValue::Text(" Xin chào "));
    assert_eq!(text(&s, "B1"), CellValue::Text("Đỏ xanh"));
    assert_eq!(text(&s, "C1"), CellValue::Error("#DIV/0!"));
    assert_eq!(formula(&s, "C1").as_deref(), Some("1/0"));
    assert_eq!(text(&s, "D1"), CellValue::Bool(true));
    assert_eq!(text(&s, "E1"), CellValue::Bool(false));
    assert_eq!(text(&s, "F1"), CellValue::Text("2026-11-07T00:00:00"));
    assert_eq!(text(&s, "G1"), CellValue::Text("a & b\rc"));
    assert_eq!(formula(&s, "G1").as_deref(), Some(r#"A1&"!""#));
    let h = s.cell(0, 7).unwrap();
    assert_eq!((h.value, h.style), (CellValue::Number(45000.5), 2));
    // A formula string result stays text even when it looks like a number.
    assert_eq!(text(&s, "I1"), CellValue::Text("12"));
    assert_eq!(text(&s, "J1"), CellValue::Empty);
    assert_eq!(s.value_range().unwrap().to_a1(), "A1:I1");
    assert_eq!(s.used_range().unwrap().to_a1(), "A1:J1");
}

#[test]
fn sparse_rows_implicit_positions_and_windows() {
    let body = concat!(
        r#"<dimension ref="B2:F40"/><sheetData>"#,
        r#"<row r="2"><c r="B2"><v>1</v></c><c><v>2</v></c><c r="F2"><v>3</v></c></row>"#,
        r#"<row r="5" ht="30" customHeight="1"><c r="C5" s="4"/></row>"#,
        r#"<row><c r="B6"><v>6</v></c></row>"#,
        r#"<row r="40"><c r="D40"><v>40</v></c></row>"#,
        r#"</sheetData>"#,
    );
    let wb = open(raw_book(&["S"], &[body], |x| x));
    let s = wb.sheet("S").unwrap();
    assert_eq!(s.dimension().unwrap().to_a1(), "B2:F40");
    assert_eq!(text(&s, "C2"), CellValue::Number(2.0));
    assert_eq!(text(&s, "B6"), CellValue::Number(6.0));
    assert_eq!(s.row_height(4), 30.0);
    let styled = s.cell(4, 2).unwrap();
    assert_eq!((styled.value, styled.style), (CellValue::Empty, 4));
    assert_eq!(s.value_range().unwrap().to_a1(), "B2:F40");
    assert_eq!(s.cell_count(), 6);

    let rows: Vec<u32> = s.cells_in(0..100, 0..100).map(|c| c.row).collect();
    assert_eq!(rows, [1, 1, 1, 4, 5, 39]);
    let window: Vec<(u32, u32)> = s.cells_in(1..6, 2..4).map(|c| (c.row, c.col)).collect();
    assert_eq!(window, [(1, 2), (4, 2)]);
    assert_eq!(s.cells_in(6..39, 0..10).count(), 0);
}

#[test]
fn date1904_and_number_format_ids() {
    let mut wb = Writer::new();
    let pct = Format::new().set_num_format_index(10);
    let date = Format::new().set_num_format("dd/mm/yyyy");
    let ws = wb.add_worksheet();
    ws.write_number_with_format(0, 0, 0.25, &pct).unwrap();
    ws.write_number_with_format(1, 0, 45000.0, &date).unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let x = String::from_utf8(p.read("xl/workbook.xml").unwrap()).unwrap();
    let x = x.replacen("<workbookPr", r#"<workbookPr date1904="1""#, 1);
    p.write("xl/workbook.xml", x.into_bytes());
    let wb = open(p.save().unwrap());
    assert!(wb.date1904());
    let s = wb.sheet_at(0).unwrap();
    let pct_style = s.cell(0, 0).unwrap().style as usize;
    let date_style = s.cell(1, 0).unwrap().style as usize;
    assert_eq!(wb.xf_num_fmt_ids()[pct_style], 10);
    assert_eq!(wb.style_num_fmt(pct_style as u32), (10, None));
    let (id, code) = wb.style_num_fmt(date_style as u32);
    assert!(id >= 164);
    assert_eq!(code, Some("dd/mm/yyyy"));
    // Dates stay serial numbers.
    assert_eq!(s.cell(1, 0).unwrap().value, CellValue::Number(45000.0));
}

#[test]
fn shared_strings_flatten_rich_text_and_keep_unicode() {
    let mut wb = Writer::new();
    let bold = Format::new().set_bold();
    let plain = Format::new();
    let ws = wb.add_worksheet();
    ws.write_rich_string(0, 0, &[(&bold, "Tổng "), (&plain, "cộng 日本")])
        .unwrap();
    ws.write_string(1, 0, "Nguyễn Văn A").unwrap();
    ws.write_string(2, 0, "").unwrap();
    let wb = open(wb.save_to_buffer().unwrap());
    let s = wb.sheet_at(0).unwrap();
    assert_eq!(text(&s, "A1"), CellValue::Text("Tổng cộng 日本"));
    assert_eq!(text(&s, "A2"), CellValue::Text("Nguyễn Văn A"));
    assert!(wb.shared_strings().len() >= 2);
}

#[test]
fn sheets_load_once_and_are_shared() {
    let mut wb = Writer::new();
    wb.add_worksheet().write_number(0, 0, 1.0).unwrap();
    let wb = open(wb.save_to_buffer().unwrap());
    let a = wb.sheet_at(0).unwrap();
    let b = wb.sheet_at(0).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
}

// ─── Parity with calamine (the reader it replaces in the viewport) ───

fn calamine_matches(view: CellValue<'_>, old: &Data) -> bool {
    match (view, old) {
        (CellValue::Empty, Data::Empty) => true,
        (CellValue::Number(a), Data::Float(b)) => a == *b,
        (CellValue::Number(a), Data::Int(b)) => a == *b as f64,
        (CellValue::Number(a), Data::DateTime(d)) => a == d.as_f64(),
        (CellValue::Text(a), Data::String(b)) => a == b,
        (CellValue::Bool(a), Data::Bool(b)) => a == *b,
        (CellValue::Error(_), Data::Error(_)) => true,
        _ => false,
    }
}

#[test]
fn values_match_calamine_on_the_synthetic_corpus() {
    for bytes in parity_corpus() {
        let mut old = open_workbook_from_rs::<Xlsx<_>, _>(Cursor::new(bytes.clone())).unwrap();
        let wb = open(bytes);
        assert_eq!(wb.sheet_names(), old.sheet_names());
        for name in wb.sheet_names() {
            let range = old.worksheet_range(&name).unwrap();
            let s = wb.sheet(&name).unwrap();
            let vr = s.value_range();
            assert_eq!(
                vr.map(|r| (r.first_row, r.first_col)),
                range.start(),
                "{name}"
            );
            assert_eq!(vr.map(|r| (r.last_row, r.last_col)), range.end(), "{name}");
            let Some((r0, c0)) = range.start() else {
                continue;
            };
            for (i, row) in range.rows().enumerate() {
                for (j, d) in row.iter().enumerate() {
                    let (r, c) = (r0 + i as u32, c0 + j as u32);
                    let v = s.cell(r, c).map(|x| x.value).unwrap_or(CellValue::Empty);
                    assert!(calamine_matches(v, d), "{name}!({r},{c}): {v:?} vs {d:?}");
                }
            }
        }
    }
}
