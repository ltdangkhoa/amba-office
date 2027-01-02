//! Clear all, reapply, a cell's value and text filters, planned on a sheet's filter and on an
//! Excel table's, written by the engine, saved and read back.

use chrono::NaiveDate;
use rust_xlsxwriter::{Format, Table, Workbook as Writer};

use super::*;
use crate::numfmt::Locale;
use crate::xlsx::apply::apply_ops;
use crate::xlsx::filter_criteria::{CustomCond, CustomOp};
use crate::xlsx::test_support::{part_replaced, part_text};
use crate::xlsx::view::ViewWorkbook;
use crate::xlsx::Workbook;

/// `A1:C8` on "Data" (a plain block) and on "Sales" (table `Names` with a totals row 9): Name,
/// Amount, Day. Row 6 has no name; rows 2 and 5 differ in case and spaces only.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let day = Format::new().set_num_format("yyyy-mm-dd");
    let money = Format::new().set_num_format("#,##0.00");
    let names = ["Hue", "Da Nang", "a*b", " HUE ", "", "Hue 2", "axb"];
    for sheet in ["Data", "Sales"] {
        let s = wb.add_worksheet().set_name(sheet).unwrap();
        for (c, h) in ["Name", "Amount", "Day"].iter().enumerate() {
            s.write_string(0, c as u16, *h).unwrap();
        }
        for (i, n) in names.iter().enumerate() {
            let r = i as u32 + 1;
            if !n.is_empty() {
                s.write_string(r, 0, *n).unwrap();
            }
            s.write_number_with_format(r, 1, 1000.0 * f64::from(r), &money)
                .unwrap();
            // 1 June 2024 and the days after it.
            s.write_number_with_format(r, 2, 45444.0 + f64::from(i as u32), &day)
                .unwrap();
        }
        if sheet == "Sales" {
            let t = Table::new().set_name("Names").set_total_row(true);
            s.add_table(0, 0, 8, 2, &t).unwrap();
        }
    }
    wb.save_to_buffer().unwrap()
}

/// `change` planned as of `day` June 2024 on the sheet's filter, or on table `Names`'s.
fn plan_on(bytes: &[u8], table: bool, day: u32, change: &SheetFilterChange) -> EResult<Op> {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let name = if table { "Sales" } else { "Data" };
    let sheet = wb.sheet(name).unwrap();
    let styles = wb.style_table(Locale::from_tag("en")).unwrap();
    let ctx = EvalContext {
        today: NaiveDate::from_ymd_opt(2024, 6, day).unwrap(),
        date1904: styles.date1904,
    };
    if table {
        let t = wb.tables(name).unwrap().remove(0);
        plan_table_filter(name, &t, &sheet, &styles, ctx, change)
    } else {
        plan_sheet_filter(name, &sheet, &styles, ctx, change)
    }
}

fn write(bytes: &[u8], op: Op) -> Vec<u8> {
    let mut wb = Workbook::open(bytes.to_vec()).unwrap();
    apply_ops(&mut wb, &[op]).unwrap();
    wb.save().unwrap()
}

fn done(bytes: &[u8], table: bool, change: &SheetFilterChange) -> Vec<u8> {
    write(bytes, plan_on(bytes, table, 3, change).unwrap())
}

/// The filter as saved and the hidden rows, 1-based.
fn state(bytes: &[u8], table: bool) -> (Option<AutoFilter>, Vec<u32>) {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let name = if table { "Sales" } else { "Data" };
    let s = wb.sheet(name).unwrap();
    let f = if table {
        wb.tables(name).unwrap().remove(0).filter
    } else {
        wb.auto_filter(name).unwrap()
    };
    let hidden = (0..12)
        .filter(|r| s.row_hidden(*r))
        .map(|r| r + 1)
        .collect();
    (f, hidden)
}

fn block() -> Rect {
    Rect::parse("A1:C8").unwrap()
}

/// The book with its filter on and no criterion.
fn on(table: bool) -> Vec<u8> {
    let b = book();
    if state(&b, table).0.is_some() {
        return b;
    }
    done(&b, table, &SheetFilterChange::On { range: block() })
}

fn rule(col: u32, and: bool, conds: &[(CustomOp, &str)]) -> SheetFilterChange {
    SheetFilterChange::Rule {
        col,
        custom: Some(CustomFilters {
            and,
            conds: conds
                .iter()
                .map(|(op, v)| CustomCond {
                    op: *op,
                    val: v.to_string(),
                })
                .collect(),
        }),
        top10: None,
        dynamic: None,
    }
}

fn dynamic(col: u32, kind: &str) -> SheetFilterChange {
    SheetFilterChange::Rule {
        col,
        custom: None,
        top10: None,
        dynamic: Some(DynamicFilter {
            kind: kind.into(),
            val: None,
            max_val: None,
        }),
    }
}

#[test]
fn a_cells_value_filters_its_column_by_the_shown_text() {
    let at = |row, col| SheetFilterChange::CellValue {
        row,
        col,
        range: None,
    };
    for table in [false, true] {
        let b = on(table);
        // "Hue" also keeps " HUE ", not "Hue 2".
        let out = done(&b, table, &at(1, 0));
        let (f, hidden) = state(&out, table);
        assert_eq!(f.unwrap().columns[0].values, ["Hue"], "table {table}");
        assert_eq!(hidden, [3, 4, 6, 7, 8], "table {table}");
        // From the variant with spaces: the same rows.
        assert_eq!(state(&done(&b, table, &at(4, 0)), table).1, hidden);
        // An empty cell filters blanks.
        let (f, hidden) = state(&done(&b, table, &at(5, 0)), table);
        let c = f.unwrap().columns.remove(0);
        assert!(c.blank && c.values.is_empty());
        assert_eq!(hidden, [2, 3, 4, 5, 7, 8]);
        // A number by what it shows; the other column's criterion still counts.
        let two = done(&out, table, &at(4, 1));
        let (f, hidden) = state(&two, table);
        assert_eq!(f.unwrap().column(1).unwrap().values, ["4,000.00"]);
        assert_eq!(hidden, [2, 3, 4, 6, 7, 8]);
        // The header row, a row below and a column beside are not the filter's.
        for (r, c) in [(0, 0), (8, 0), (1, 5)] {
            let e = plan_on(&b, table, 3, &at(r, c)).unwrap_err();
            assert!(e.contains("of the filter below the header row"), "{e}");
        }
    }
}

#[test]
fn a_cells_value_turns_the_filter_on_in_the_same_change() {
    let b = book();
    let change = |range| SheetFilterChange::CellValue {
        row: 3,
        col: 0,
        range,
    };
    assert_eq!(
        plan_on(&b, false, 3, &change(None)).unwrap_err(),
        "the sheet has no filter"
    );
    let (f, hidden) = state(&done(&b, false, &change(Some(block()))), false);
    let f = f.unwrap();
    // "a*b" is a value, not a pattern: "axb" does not pass.
    assert_eq!(
        (f.range, f.columns[0].values.clone()),
        (block(), vec!["a*b".to_string()])
    );
    assert_eq!(hidden, [2, 3, 5, 6, 7, 8]);
    // A table whose buttons are off: its own header and data rows, never the totals row.
    let off = done(&on(true), true, &SheetFilterChange::Off);
    assert_eq!(state(&off, true).0, None);
    let (f, hidden) = state(&done(&off, true, &change(None)), true);
    assert_eq!(f.unwrap().range, block());
    assert_eq!(hidden, [2, 3, 5, 6, 7, 8]);
}

#[test]
fn clear_all_keeps_the_filter_and_shows_every_row() {
    for table in [false, true] {
        let b = on(table);
        let e = plan_on(&b, table, 3, &SheetFilterChange::ClearAll).unwrap_err();
        assert!(e.contains("no column"), "{e}");
        let b = done(
            &b,
            table,
            &rule(1, true, &[(CustomOp::GreaterThan, "2000")]),
        );
        let b = done(&b, table, &rule(0, true, &[(CustomOp::Equal, "h*")]));
        assert_eq!(state(&b, table).1, [2, 3, 4, 6, 8], "table {table}");
        let (f, hidden) = state(&done(&b, table, &SheetFilterChange::ClearAll), table);
        let f = f.unwrap();
        assert_eq!((f.range, f.columns.len()), (block(), 0));
        assert!(hidden.is_empty(), "table {table}: {hidden:?}");
    }
}

#[test]
fn reapply_evaluates_the_saved_criteria_on_current_values() {
    for table in [false, true] {
        let b = on(table);
        assert!(plan_on(&b, table, 3, &SheetFilterChange::Reapply).is_err());
        // Today is 3 June: row 4. The text rule keeps rows 4 ("a*b") and 8 ("axb").
        let b = done(&b, table, &rule(0, true, &[(CustomOp::Equal, "a*")]));
        let b = done(&b, table, &dynamic(2, "today"));
        assert_eq!(state(&b, table).1, [2, 3, 5, 6, 7, 8], "table {table}");
        // A name typed since; the day is now 7 June: row 8 alone passes both.
        let mut wb = Workbook::open(b.clone()).unwrap();
        let sheet = if table { "Sales" } else { "Data" };
        let typed = serde_json::json!([{ "op": "set_cells", "sheet": sheet, "cells": [{ "ref": "A4", "value": "Other" }] }]);
        apply_ops(&mut wb, &crate::xlsx::ops::parse_ops(&typed).unwrap()).unwrap();
        let b = wb.save().unwrap();
        let op = plan_on(&b, table, 7, &SheetFilterChange::Reapply).unwrap();
        let Op::SetAutoFilter { set, clear, .. } = &op else {
            panic!("{op:?}")
        };
        // Only the date criterion's bounds moved.
        assert_eq!((set.len(), clear.len()), (1, 0));
        let d = set[0].dynamic.as_ref().unwrap();
        assert_eq!((d.val, d.max_val), (Some(45450.0), Some(45451.0)));
        let out = write(&b, op);
        let (f, hidden) = state(&out, table);
        assert_eq!(hidden, [2, 3, 4, 5, 6, 7], "table {table}");
        let f = f.unwrap();
        assert_eq!(
            f.column(0).unwrap().custom.as_ref().unwrap().conds[0].val,
            "a*"
        );
        // Again, with nothing changed: no row and no criterion to write.
        let Op::SetAutoFilter {
            set, hide, show, ..
        } = plan_on(&out, table, 7, &SheetFilterChange::Reapply).unwrap()
        else {
            panic!()
        };
        assert!(set.is_empty() && hide.is_empty() && show.is_empty());
    }
}

#[test]
fn reapply_refuses_a_criterion_it_cannot_evaluate() {
    let mut b = on(false);
    b = done(&b, false, &rule(0, true, &[(CustomOp::Equal, "h*")]));
    let wb = ViewWorkbook::from_bytes(b).unwrap();
    let styles = wb.style_table(Locale::from_tag("en")).unwrap();
    let sheet = wb.sheet("Data").unwrap();
    let mut f = sheet.auto_filter().unwrap().clone();
    f.columns.push(FilterColumn {
        col: 1,
        other: true,
        ..Default::default()
    });
    let ctx = EvalContext {
        today: NaiveDate::from_ymd_opt(2024, 6, 3).unwrap(),
        date1904: false,
    };
    let target = Target {
        name: "Data",
        table: None,
        filter: Some(&f),
    };
    let e = plan(&target, &sheet, &styles, ctx, &SheetFilterChange::Reapply).unwrap_err();
    assert!(e.contains("icon"), "{e}");
    // Clear all still removes it.
    let op = plan(&target, &sheet, &styles, ctx, &SheetFilterChange::ClearAll).unwrap();
    let Op::SetAutoFilter { clear, .. } = op else {
        panic!()
    };
    assert_eq!(clear, [0, 1]);
}

#[test]
fn a_change_beside_a_criterion_we_cannot_evaluate_keeps_what_it_hides() {
    // A colour hides row 3; the name rule hides all but the rows 2, 3 and 5.
    let b = done(
        &on(false),
        false,
        &rule(0, false, &[(CustomOp::Equal, "*")]),
    );
    let mut wb = Workbook::open(b).unwrap();
    let hide = serde_json::json!([{ "op": "set_lines_hidden", "sheet": "Data", "rows": "3:3", "hidden": true }]);
    apply_ops(&mut wb, &crate::xlsx::ops::parse_ops(&hide).unwrap()).unwrap();
    let b = wb.save().unwrap();
    let wb = ViewWorkbook::from_bytes(b).unwrap();
    let styles = wb.style_table(Locale::from_tag("en")).unwrap();
    let sheet = wb.sheet("Data").unwrap();
    let mut f = sheet.auto_filter().unwrap().clone();
    f.columns.push(FilterColumn {
        col: 1,
        other: true,
        ..Default::default()
    });
    let ctx = EvalContext {
        today: NaiveDate::from_ymd_opt(2024, 6, 3).unwrap(),
        date1904: false,
    };
    let target = Target {
        name: "Data",
        table: None,
        filter: Some(&f),
    };
    let shown = |change: &SheetFilterChange| match plan(&target, &sheet, &styles, ctx, change) {
        Ok(Op::SetAutoFilter { show, .. }) => show,
        o => panic!("{o:?}"),
    };
    // Row 6, without a name, comes back; row 3 does not until the colour goes.
    assert_eq!(shown(&SheetFilterChange::Clear { col: 0 }), [6]);
    assert_eq!(shown(&SheetFilterChange::Clear { col: 1 }), [3]);
    assert_eq!(shown(&SheetFilterChange::ClearAll), [3, 6]);
}

#[test]
fn dates_pass_by_their_year_month_and_day() {
    for table in [false, true] {
        let b = on(table);
        let june = |day| DateGroup {
            year: 2024,
            month: Some(6),
            day,
            ..Default::default()
        };
        let set = |dates| SheetFilterChange::Set {
            col: 2,
            values: vec![],
            blank: false,
            dates,
        };
        let (f, hidden) = state(
            &done(&b, table, &set(vec![june(Some(2)), june(Some(4))])),
            table,
        );
        assert_eq!(hidden, [2, 4, 6, 7, 8]);
        assert_eq!(f.unwrap().columns[0].dates, [june(Some(2)), june(Some(4))]);
        assert!(state(&done(&b, table, &set(vec![june(None)])), table)
            .1
            .is_empty());
        // By the cell a date is kept as a date; a further column leaves it in force.
        let by_cell = SheetFilterChange::CellValue {
            row: 4,
            col: 2,
            range: None,
        };
        let b = done(&b, table, &by_cell);
        let b = done(&b, table, &rule(1, false, &[(CustomOp::GreaterThan, "0")]));
        let (f, hidden) = state(&b, table);
        assert_eq!(hidden, [2, 3, 4, 6, 7, 8]);
        let c = f.unwrap().column(2).unwrap().clone();
        assert_eq!((c.values.len(), c.dates), (0, vec![june(Some(4))]));
    }
}

#[test]
fn a_time_counts_by_the_cell_only_where_it_is_shown() {
    for (format, want) in [("yyyy-mm-dd", 2), ("yyyy-mm-dd hh:mm", 1)] {
        let mut wb = Writer::new();
        let s = wb.add_worksheet().set_name("Data").unwrap();
        let day = Format::new().set_num_format(format);
        s.write_string(0, 0, "Day").unwrap();
        for (r, n) in [(1, 45444.0), (2, 45444.5), (3, 45445.0)] {
            s.write_number_with_format(r, 0, n, &day).unwrap();
        }
        let by_cell = SheetFilterChange::CellValue {
            row: 2,
            col: 0,
            range: Some(Rect::parse("A1:A4").unwrap()),
        };
        let b = done(&wb.save_to_buffer().unwrap(), false, &by_cell);
        assert_eq!(3 - state(&b, false).1.len(), want, "{format}");
    }
}

/// `A1:B7` on "Data": yellow in row 2, yellow by a conditional format in row 3 (over 50), green with a
/// red text in row 4, plain in rows 5 and 6, an empty yellow cell in row 7.
fn colored() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let yellow = Format::new().set_background_color(0xFFFF00);
    let green = Format::new()
        .set_background_color(0x00B050)
        .set_font_color(0xFF0000);
    s.write_string(0, 0, "Amount").unwrap();
    s.write_string(0, 1, "Name").unwrap();
    for r in 1..7 {
        s.write_string(r, 1, format!("n{r}")).unwrap();
    }
    s.write_number_with_format(1, 0, 10, &yellow).unwrap();
    s.write_number(2, 0, 60).unwrap();
    s.write_number_with_format(3, 0, 20, &green).unwrap();
    s.write_number(4, 0, 30).unwrap();
    s.write_number(5, 0, 40).unwrap();
    s.write_blank(6, 0, &yellow).unwrap();
    let over = rust_xlsxwriter::ConditionalFormatCell::new()
        .set_rule(rust_xlsxwriter::ConditionalFormatCellRule::GreaterThan(50))
        .set_format(yellow);
    s.add_conditional_format(1, 0, 5, 0, &over).unwrap();
    let b = wb.save_to_buffer().unwrap();
    let range = Rect::parse("A1:B7").unwrap();
    done(&b, false, &SheetFilterChange::On { range })
}

fn by_color(cell: bool, color: &str) -> SheetFilterChange {
    SheetFilterChange::Color {
        col: 0,
        cell,
        color: color.into(),
    }
}

/// The colour criterion of column A as the styles of `b` tell it.
fn kept_color(b: &[u8]) -> ColorFilter {
    let wb = ViewWorkbook::from_bytes(b.to_vec()).unwrap();
    let styles = wb.style_table(Locale::from_tag("en")).unwrap();
    let f = with_colors(&wb.auto_filter("Data").unwrap().unwrap(), &styles);
    assert!(!f.columns[0].other);
    f.columns[0].color.clone().unwrap()
}

#[test]
fn rows_pass_by_the_colour_they_show() {
    let b = colored();
    for (cell, color, hidden) in [
        (true, "FFFF00", vec![4, 5, 6]),
        (true, "00B050", vec![2, 3, 5, 6, 7]),
        (true, "none", vec![2, 3, 4, 7]),
        (false, "FF0000", vec![2, 3, 5, 6, 7]),
        (false, "none", vec![4]),
    ] {
        let out = done(&b, false, &by_color(cell, color));
        assert_eq!(state(&out, false).1, hidden, "{cell} {color}");
        let k = kept_color(&out);
        assert_eq!((k.cell, k.color.as_deref()), (cell, Some(color)));
        // Applied again it hides the same; another column's rule keeps it in force.
        let again = done(&out, false, &SheetFilterChange::Reapply);
        assert_eq!(state(&again, false).1, hidden);
        let both = done(&out, false, &rule(1, false, &[(CustomOp::Equal, "n*")]));
        assert_eq!(state(&both, false).1, hidden);
        assert_eq!(kept_color(&both), k);
    }
    assert!(plan_on(&b, false, 3, &by_color(true, "yellow")).is_err());
}

#[test]
fn a_colour_has_one_format_in_the_styles() {
    let count = |b: &[u8]| {
        let wb = ViewWorkbook::from_bytes(b.to_vec()).unwrap();
        wb.style_table(Locale::EnUs).unwrap().dxfs.len()
    };
    let b = colored();
    let first = done(&b, false, &by_color(true, "FFFF00"));
    // Beside the conditional format's own, which has its colour at the back.
    assert_eq!(count(&first), count(&b) + 1);
    let green = done(&first, false, &by_color(true, "00B050"));
    let yellow = done(&green, false, &by_color(true, "FFFF00"));
    assert_eq!(count(&yellow), count(&first) + 1);
    // The splice of a large sheet leaves a new colour to the engine.
    let op = plan_on(&b, false, 3, &by_color(true, "FFFF00")).unwrap();
    assert!(crate::xlsx::filter_patch::edit_filter_spliced(&b, &[op])
        .unwrap()
        .is_none());
}

#[test]
fn the_colour_of_a_filter_format_is_in_front() {
    let read = |format: &str| {
        let xml = format!("<styleSheet><fonts><font><color theme=\"1\"/></font></fonts><dxfs><dxf>{format}</dxf></dxfs></styleSheet>");
        let styles = StyleTable::parse(xml.as_bytes(), None, Locale::EnUs).unwrap();
        let mut f = AutoFilter {
            range: block(),
            columns: vec![FilterColumn::default()],
        };
        let cell = format.contains("fill");
        f.columns[0].color = Some(ColorFilter {
            cell,
            color: None,
            dxf: Some(0),
        });
        let c = with_colors(&f, &styles).columns.remove(0);
        (c.other, c.color.unwrap().color)
    };
    let solid = |front: &str, back: &str| {
        format!("<fill><patternFill patternType=\"solid\"><fgColor {front}/><bgColor {back}/></patternFill></fill>")
    };
    let some = |c: &str| (false, Some(c.to_string()));
    assert_eq!(
        read(&solid("rgb=\"FFFFFF00\"", "rgb=\"FF000000\"")),
        some("FFFF00")
    );
    assert_eq!(
        read(&solid("indexed=\"64\"", "rgb=\"FFFFFF00\"")),
        some("FFFF00")
    );
    assert_eq!(
        read("<fill><patternFill patternType=\"none\"/></fill>"),
        some("none")
    );
    assert_eq!(read("<font><color theme=\"1\"/></font>"), some("none"));
    assert_eq!(
        read("<font><color rgb=\"FFFF0000\"/></font>"),
        some("FF0000")
    );
    assert!(read("<alignment fill=\"1\"/>").0, "no fill is told");
}

#[test]
fn text_filters_and_between_survive_save_and_reopen() {
    use CustomOp::*;
    for table in [false, true] {
        let b = on(table);
        let check = |col, and, conds: &[(CustomOp, &str)], hidden: &[u32]| {
            let (f, h) = state(&done(&b, table, &rule(col, and, conds)), table);
            assert_eq!(h, hidden, "table {table}: {conds:?}");
            let cf = f.unwrap().columns.remove(0).custom.unwrap();
            assert_eq!(cf.and, and);
            let back: Vec<(CustomOp, &str)> =
                cf.conds.iter().map(|c| (c.op, c.val.as_str())).collect();
            assert_eq!(back, conds);
        };
        // contains "*", typed literally: "a*b" alone; does not contain: all the others.
        check(0, false, &[(Equal, "*~**")], &[2, 3, 5, 6, 7, 8]);
        check(0, false, &[(NotEqual, "*~**")], &[4]);
        // begins with "hue" and does not end with "2".
        check(
            0,
            true,
            &[(Equal, "hue*"), (NotEqual, "*2")],
            &[3, 4, 6, 7, 8],
        );
        // Amounts between 2,000 and 4,000; days between 2 and 3 June.
        let between = |a, b| [(GreaterThanOrEqual, a), (LessThanOrEqual, b)];
        check(1, true, &between("2000", "4000"), &[2, 6, 7, 8]);
        check(2, true, &between("45445", "45446"), &[2, 5, 6, 7, 8]);
    }
}

#[test]
fn the_new_changes_read_from_json() {
    let read = |j: &str| serde_json::from_str::<SheetFilterChange>(j).unwrap();
    assert_eq!(read(r#"{"kind":"clearAll"}"#), SheetFilterChange::ClearAll);
    assert_eq!(read(r#"{"kind":"reapply"}"#), SheetFilterChange::Reapply);
    assert_eq!(
        read(r#"{"kind":"cellValue","row":3,"col":1}"#),
        SheetFilterChange::CellValue {
            row: 3,
            col: 1,
            range: None
        }
    );
}

/// Sheet `Data`: a filter on A1:B7; A2:A7 with the numbers 1, 5, 9, 2, 6 and a text, and arrows by them.
fn with_arrows() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_string(0, 0, "Score").unwrap();
    s.write_string(0, 1, "Name").unwrap();
    for (r, n) in (1..).zip([1.0, 5.0, 9.0, 2.0, 6.0]) {
        s.write_number(r, 0, n).unwrap();
        s.write_string(r, 1, format!("n{r}")).unwrap();
    }
    s.write_string(6, 0, "none").unwrap();
    s.write_string(6, 1, "n6").unwrap();
    let arrows = rust_xlsxwriter::ConditionalFormatIconSet::new()
        .set_icon_type(rust_xlsxwriter::ConditionalFormatIconType::ThreeArrows);
    s.add_conditional_format(1, 0, 6, 0, &arrows).unwrap();
    let b = wb.save_to_buffer().unwrap();
    let range = Rect::parse("A1:B7").unwrap();
    done(&b, false, &SheetFilterChange::On { range })
}

fn by_icon(set: &str, index: u32) -> SheetFilterChange {
    SheetFilterChange::Icon {
        col: 0,
        set: set.into(),
        index,
    }
}

#[test]
fn rows_pass_by_the_icon_they_show() {
    let b = with_arrows();
    for (index, hidden) in [
        (0, vec![3, 4, 6, 7]),
        (1, vec![2, 4, 5, 7]),
        (2, vec![2, 3, 5, 6, 7]),
    ] {
        let out = done(&b, false, &by_icon("3Arrows", index));
        assert_eq!(state(&out, false).1, hidden, "{index}");
        let xml = part_text(&out, "xl/worksheets/sheet1.xml");
        let kept = format!(r#"<iconFilter iconSet="3Arrows" iconId="{index}"/>"#);
        assert!(xml.contains(&kept), "{xml}");
        let again = done(&out, false, &SheetFilterChange::Reapply);
        assert_eq!(state(&again, false).1, hidden);
    }
    for (set, index) in [("3Arrows", 3), ("3Ducks", 0)] {
        assert!(plan_on(&b, false, 3, &by_icon(set, index)).is_err());
    }
}

/// The file may show it by a rule of a later version, which is not painted.
#[test]
fn a_filter_by_an_icon_that_no_cell_shows_keeps_its_rows() {
    let out = done(&with_arrows(), false, &by_icon("3Arrows", 2));
    let part = "xl/worksheets/sheet1.xml";
    let out = part_replaced(
        out,
        part,
        r#"iconFilter iconSet="3Arrows""#,
        r#"iconFilter iconSet="3Flags""#,
    );
    let hidden = state(&out, false).1;
    assert!(plan_on(&out, false, 3, &SheetFilterChange::Reapply).is_err());
    let both = done(&out, false, &rule(1, false, &[(CustomOp::Equal, "n*")]));
    assert_eq!(state(&both, false).1, hidden);
}
