use std::collections::HashMap;

use rust_xlsxwriter::{
    ConditionalFormatCell, ConditionalFormatCellRule, ConditionalFormatDataBar, Format,
    Workbook as Writer,
};

use super::*;
use crate::numfmt::Locale;
use crate::xlsx::cond_format::parse_conditional_formats;
use crate::xlsx::tile_codec::{decode_tile, encode_tile};
use crate::xlsx::view::ViewWorkbook;

fn sheet(blocks: &str) -> Vec<ConditionalFormat> {
    let xml = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/>{blocks}</worksheet>"#
    );
    parse_conditional_formats(xml.as_bytes())
}

/// Column A, rows 1..=n, holding `values`.
fn column(values: &[Val]) -> HashMap<(u32, u32), Val> {
    values
        .iter()
        .enumerate()
        .map(|(i, v)| ((i as u32 + 1, 1), v.clone()))
        .collect()
}

fn run(f: &[ConditionalFormat], m: &HashMap<(u32, u32), Val>, row: u32) -> CellMatch {
    let look = |r: u32, c: u32| m.get(&(r, c)).cloned().unwrap_or(Val::Empty);
    let stats = stats_cache(f);
    cell_match(f, &stats, &Theme::office(), row, 1, &look)
}

fn nums(v: &[f64]) -> HashMap<(u32, u32), Val> {
    column(&v.iter().map(|&n| Val::Num(n)).collect::<Vec<_>>())
}

#[test]
fn colour_scale_interpolates_between_its_points() {
    let f = sheet(
        r#"<conditionalFormatting sqref="A1:A5"><cfRule type="colorScale" priority="1"><colorScale><cfvo type="min"/><cfvo type="max"/><color rgb="FFFF0000"/><color rgb="FF00FF00"/></colorScale></cfRule></conditionalFormatting>"#,
    );
    let m = nums(&[0.0, 5.0, 10.0, 2.5, 7.5]);
    assert_eq!(run(&f, &m, 1).fill, Some(Rgba::rgb(0xFF, 0, 0)));
    assert_eq!(run(&f, &m, 3).fill, Some(Rgba::rgb(0, 0xFF, 0)));
    assert_eq!(run(&f, &m, 2).fill, Some(Rgba::rgb(0x80, 0x80, 0)));
    // A cell without a number gets no colour.
    assert_eq!(run(&f, &m, 9).fill, None);
}

const ARROWS: &str = r#"<conditionalFormatting sqref="A1:A3"><cfRule type="iconSet" priority="2"><iconSet iconSet="3Arrows"><cfvo type="percent" val="0"/><cfvo type="percent" val="33"/><cfvo type="percent" val="67"/></iconSet></cfRule></conditionalFormatting>"#;
const FLAGS: &str = r#"<conditionalFormatting sqref="A1:A3"><cfRule type="iconSet" priority="3"><iconSet iconSet="3Flags" reverse="1" showValue="0"><cfvo type="percent" val="0"/><cfvo type="num" val="5"/><cfvo type="num" val="10" gte="0"/></iconSet></cfRule></conditionalFormatting>"#;

#[test]
fn data_bars_and_icons() {
    let bars = sheet(&format!(
        r#"<conditionalFormatting sqref="A1:A3"><cfRule type="dataBar" priority="1"><dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF638EC6"/></dataBar></cfRule></conditionalFormatting>{ARROWS}"#
    ));
    let m = nums(&[0.0, 5.0, 10.0]);
    let bar = |row| match run(&bars, &m, row).bar {
        Some(Graphic::DataBar { start, end, color }) => (start, end, color),
        g => panic!("{g:?}"),
    };
    // The arrows lie over the bar, whichever counts first.
    assert_eq!(
        run(&bars, &m, 3).graphic,
        Some(Graphic::Icon { set: 0, index: 2 })
    );
    assert_eq!(bar(1), (0.0, 0.1, Rgba(0x638E_C6FF)));
    assert!((bar(2).1 - 0.5).abs() < 1e-6);
    assert!((bar(3).1 - 0.9).abs() < 1e-6);
    let icon = |f: &[ConditionalFormat], row| match run(f, &m, row).graphic {
        Some(Graphic::Icon { set, index }) => (set, index),
        g => panic!("{g:?}"),
    };
    let arrows = sheet(ARROWS);
    assert_eq!(
        [1, 2, 3].map(|r| icon(&arrows, r)),
        [(0, 0), (0, 1), (0, 2)]
    );
    // Reversed; 10 is not above the `gte="0"` threshold 10, so it stays in the middle band.
    let flags = sheet(FLAGS);
    assert_eq!(icon(&flags, 1), (2, 2));
    assert_eq!(icon(&flags, 3), (2, 1));
    assert!(run(&flags, &m, 1).hide_value);
}

#[test]
fn range_rules() {
    let f = sheet(
        r#"<conditionalFormatting sqref="A1:A6">
<cfRule type="top10" dxfId="0" priority="1" rank="2"/>
<cfRule type="top10" dxfId="1" priority="2" rank="1" bottom="1"/>
<cfRule type="aboveAverage" dxfId="2" priority="3"/>
<cfRule type="aboveAverage" dxfId="3" priority="4" aboveAverage="0" equalAverage="1"/>
<cfRule type="duplicateValues" dxfId="4" priority="5"/>
<cfRule type="uniqueValues" dxfId="5" priority="6"/>
</conditionalFormatting>"#,
    );
    assert!(f[0].rules.iter().all(|r| r.supported));
    let m = column(&[
        Val::Num(1.0),
        Val::Num(9.0),
        Val::Num(5.0),
        Val::Num(5.0),
        Val::Text("x".into()),
        Val::Num(10.0),
    ]);
    // Mean of the numbers is 6.
    assert_eq!(run(&f, &m, 6).dxfs, vec![0, 2, 5]);
    assert_eq!(run(&f, &m, 2).dxfs, vec![0, 2, 5]);
    assert_eq!(run(&f, &m, 1).dxfs, vec![1, 3, 5]);
    assert_eq!(run(&f, &m, 3).dxfs, vec![3, 4]);
    assert_eq!(run(&f, &m, 5).dxfs, vec![5]);
    // Top 50 percent of 5 numbers: 2 values.
    let p = sheet(
        r#"<conditionalFormatting sqref="A1:A6"><cfRule type="top10" dxfId="0" priority="1" rank="50" percent="1"/></conditionalFormatting>"#,
    );
    let hits: Vec<u32> = (1..=6)
        .filter(|&r| !run(&p, &m, r).dxfs.is_empty())
        .collect();
    assert_eq!(hits, vec![2, 6]);
}

#[test]
fn text_blank_and_error_rules() {
    let f = sheet(
        r#"<conditionalFormatting sqref="A1:A4">
<cfRule type="containsText" dxfId="0" priority="1" operator="containsText" text="OK"><formula>NOT(ISERROR(SEARCH("OK",A1)))</formula></cfRule>
<cfRule type="beginsWith" dxfId="1" priority="2" operator="beginsWith" text="no"/>
<cfRule type="containsBlanks" dxfId="2" priority="3"/>
<cfRule type="containsErrors" dxfId="3" priority="4"/>
<cfRule type="notContainsText" dxfId="4" priority="5" operator="notContains" text="ok"/>
</conditionalFormatting>"#,
    );
    let m = column(&[
        Val::Text("not ok".into()),
        Val::Text("  ".into()),
        Val::Text("#DIV/0!".into()),
        Val::Num(12.0),
    ]);
    assert_eq!(run(&f, &m, 1).dxfs, vec![0, 1]);
    assert_eq!(run(&f, &m, 2).dxfs, vec![2, 4]);
    assert_eq!(run(&f, &m, 3).dxfs, vec![3, 4]);
    assert_eq!(run(&f, &m, 4).dxfs, vec![4]);
}

/// Of a colour scale and a fill, the rule that counts first paints the cell.
#[test]
fn a_colour_scale_and_a_fill() {
    use crate::xlsx::paint::paint_cell;
    use rust_xlsxwriter::ConditionalFormat2ColorScale;
    let fill = |scale_first: bool| {
        let mut wb = Writer::new();
        let ws = wb.add_worksheet();
        ws.write_number(0, 0, 10.0).unwrap();
        ws.write_number(1, 0, 30.0).unwrap();
        let scale = ConditionalFormat2ColorScale::new()
            .set_minimum_color(0xFFFFFF)
            .set_maximum_color(0x0000FF);
        let red = ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::GreaterThan(5))
            .set_format(Format::new().set_background_color(0xFF0000));
        if scale_first {
            ws.add_conditional_format(0, 0, 1, 0, &scale).unwrap();
        }
        ws.add_conditional_format(0, 0, 1, 0, &red).unwrap();
        if !scale_first {
            ws.add_conditional_format(0, 0, 1, 0, &scale).unwrap();
        }
        let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
        let table = wb.style_table(Locale::EnUs).unwrap();
        let sheet = wb.sheet_at(0).unwrap();
        let cell = sheet.cells_in(1..2, 0..1).next().unwrap();
        let painted = paint_cell(&table, &sheet, &cell);
        painted.style.fill.color.map(|c| c.0 >> 8)
    };
    assert_eq!(fill(true), Some(0x0000FF));
    assert_eq!(fill(false), Some(0xFF0000));
}

fn workbook(value: f64) -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    for (r, v) in [value, 20.0, 40.0].iter().enumerate() {
        ws.write_number(r as u32, 0, *v).unwrap();
        ws.write_number(r as u32, 1, *v).unwrap();
    }
    let red = Format::new().set_background_color(0xFF0000);
    let cf = ConditionalFormatCell::new()
        .set_rule(ConditionalFormatCellRule::GreaterThan(25))
        .set_format(red);
    ws.add_conditional_format(0, 0, 2, 0, &cf).unwrap();
    ws.add_conditional_format(0, 1, 2, 1, &ConditionalFormatDataBar::new())
        .unwrap();
    wb.save_to_buffer().unwrap()
}

/// A cellIs fill and a data bar reach the tile, and follow the value when it changes.
#[test]
fn tiles_carry_rules_and_follow_values() {
    let tile = |value: f64| {
        let wb = ViewWorkbook::from_bytes(workbook(value)).unwrap();
        let table = wb.style_table(Locale::EnUs).unwrap();
        decode_tile(&encode_tile(
            &wb.sheet_at(0).unwrap(),
            &table,
            0,
            0..3,
            0..2,
        ))
        .unwrap()
    };
    let fill_a1 = |t: &crate::xlsx::tile_codec::DecodedTile| {
        let c = t.cells.iter().find(|c| c.row == 0 && c.col == 0).unwrap();
        t.styles[c.style as usize].fill
    };
    let bar_b1 = |t: &crate::xlsx::tile_codec::DecodedTile| {
        t.extras
            .graphics
            .iter()
            .find(|g| (g.row, g.col) == (0, 1))
            .map(|g| g.graphic)
    };
    let low = tile(10.0);
    assert_eq!(fill_a1(&low), None);
    assert!(matches!(bar_b1(&low), Some(Graphic::DataBar { end, .. }) if (end - 0.1).abs() < 1e-6));
    let high = tile(30.0);
    assert_eq!(fill_a1(&high).map(|c| c.0 >> 8), Some(0xFF0000));
    assert!(matches!(bar_b1(&high), Some(Graphic::DataBar { end, .. }) if end > 0.4));
}

#[test]
fn time_periods() {
    let d = |y, m, day| chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap();
    // Wednesday 2 December 2026.
    let today = d(2026, 12, 2);
    assert_eq!(period_days("today", today), Some((today, today)));
    assert_eq!(
        period_days("last7Days", today),
        Some((d(2026, 11, 26), today))
    );
    assert_eq!(
        period_days("thisWeek", today),
        Some((d(2026, 11, 29), d(2026, 12, 5)))
    );
    assert_eq!(
        period_days("nextMonth", today),
        Some((d(2027, 1, 1), d(2027, 1, 31)))
    );
    assert_eq!(
        period_days("lastMonth", today),
        Some((d(2026, 11, 1), d(2026, 11, 30)))
    );
    assert_eq!(period_days("someday", today), None);
    // 46358 is 2 December 2026.
    assert_eq!(serial_date(46358.5), Some(today));
}
