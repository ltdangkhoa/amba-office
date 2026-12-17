//! Excel's automatic row heights and default column width through the view reader
//! (TASK-766; rules in `autosize.rs`).

use crate::verifier::package::Package;
use rust_xlsxwriter::{Format, Workbook as Writer};

use super::*;

fn open(bytes: Vec<u8>) -> ViewWorkbook {
    ViewWorkbook::from_bytes(bytes).unwrap()
}

/// `bytes` with `part` rewritten by `f`.
fn patch(bytes: Vec<u8>, part: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let mut p = Package::open(bytes).unwrap();
    let xml = String::from_utf8(p.read(part).unwrap()).unwrap();
    p.write(part, f(xml).into_bytes());
    p.save().unwrap()
}

#[test]
fn rows_grow_to_their_largest_font() {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "mặc định").unwrap();
    ws.write_string_with_format(1, 0, "CHỮ HOA CÓ DẤU", &Format::new().set_font_size(14))
        .unwrap();
    ws.write_string(2, 0, "nhỏ").unwrap();
    ws.write_string_with_format(2, 1, "LỚN", &Format::new().set_font_size(18))
        .unwrap();
    ws.write_string_with_format(2, 2, "vừa", &Format::new().set_font_size(14))
        .unwrap();
    ws.write_string_with_format(3, 0, "nhỏ hơn", &Format::new().set_font_size(8))
        .unwrap();
    // A large font on an empty cell does not grow the row.
    ws.write_blank(4, 0, &Format::new().set_font_size(18))
        .unwrap();
    ws.write_number_with_format(5, 0, 12.5, &Format::new().set_font_size(14))
        .unwrap();
    let wb = open(wb.save_to_buffer().unwrap());
    let s = wb.sheet_at(0).unwrap();

    assert_eq!(s.default_row_height(), 15.0);
    assert_eq!(s.row_height(0), 15.0);
    assert_eq!(s.row_height(1), 18.75);
    assert_eq!(s.row_height(2), 23.25);
    assert_eq!(s.row_height(3), 15.0, "rows never shrink below the default");
    assert_eq!(s.row_height(4), 15.0);
    assert_eq!(s.row_height(5), 18.75, "numbers count too");
    assert!(s
        .row_metas()
        .iter()
        .all(|(r, m)| m.fitted == [1, 2, 5].contains(r)));

    let l = sheet_layout(&s);
    let runs: Vec<_> = l
        .rows
        .iter()
        .map(|r| (r.first, r.last, r.size, r.hidden))
        .collect();
    assert_eq!(
        runs,
        [
            (1, 1, 18.75, false),
            (2, 2, 23.25, false),
            (5, 5, 18.75, false)
        ]
    );
}

#[test]
fn custom_hidden_merged_and_zero_height_rows_are_kept() {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    let big = Format::new().set_font_size(18);
    ws.write_string_with_format(0, 0, "custom", &big).unwrap();
    ws.set_row_height(0, 12).unwrap();
    ws.write_string_with_format(1, 0, "hidden", &big).unwrap();
    ws.set_row_hidden(1).unwrap();
    // A merge across rows does not grow its first row; one across columns does.
    ws.merge_range(3, 0, 4, 1, "", &big).unwrap();
    ws.write_string_with_format(3, 0, "tall merge", &big)
        .unwrap();
    ws.merge_range(6, 0, 6, 3, "", &big).unwrap();
    ws.write_string_with_format(6, 0, "TIÊU ĐỀ", &big).unwrap();
    let wb = open(wb.save_to_buffer().unwrap());
    let s = wb.sheet_at(0).unwrap();

    assert_eq!(s.row_height(0), 12.0);
    assert!(s.row_hidden(1));
    assert_eq!((s.row_height(3), s.row_height(4)), (15.0, 15.0));
    assert_eq!(s.row_height(6), 23.25);
    let l = sheet_layout(&s);
    assert!(l.rows.iter().any(|r| r.first == 1 && r.hidden));
}

#[test]
fn wrapped_text_grows_rows_without_a_stored_height() {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    let wrap = Format::new().set_text_wrap();
    // Default column (64 px, 59 px usable). Measured with Carlito, "two words" is 63 px, so
    // the text takes four lines: two / words / here and / more (the estimate from Calibri
    // proportions, used without the bundled fonts, says three).
    ws.write_string_with_format(0, 0, "two words here and more", &wrap)
        .unwrap();
    ws.write_string_with_format(1, 0, "dòng một\ndòng hai", &wrap)
        .unwrap();
    ws.write_string_with_format(2, 0, "fits", &wrap).unwrap();
    // A stored height wins over wrapping, as in Excel.
    ws.write_string_with_format(3, 0, "two words here and more", &wrap)
        .unwrap();
    ws.set_row_height(3, 20).unwrap();
    // Wrapped text in a merge does not grow the row.
    ws.merge_range(
        4,
        0,
        4,
        1,
        "two words here and more two words here and more",
        &wrap,
    )
    .unwrap();
    ws.write_string_with_format(
        5,
        0,
        "two words here and more",
        &wrap.clone().set_font_size(14),
    )
    .unwrap();
    let wb = open(wb.save_to_buffer().unwrap());
    let s = wb.sheet_at(0).unwrap();

    let lines = if cfg!(feature = "bundled-fonts") {
        4.0
    } else {
        3.0
    };
    assert_eq!(s.row_height(0), lines * 15.0);
    assert_eq!(s.row_height(1), 30.0);
    assert_eq!(s.row_height(2), 15.0);
    // rust_xlsxwriter (0.105+) stores row heights in whole pixels: 20 pt -> 27 px.
    assert_eq!(s.row_height(3), 20.25);
    assert_eq!(s.row_height(4), 15.0);
    let h14 = s.row_height(5);
    assert!(h14 >= 3.0 * 18.75 && (h14 / 18.75).fract() == 0.0, "{h14}");
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn sheet_format_defaults_follow_excel() {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "x").unwrap();
    ws.write_string_with_format(1, 0, "y", &Format::new().set_font_size(14))
        .unwrap();
    ws.set_row_height(2, 30).unwrap();
    ws.write_string(2, 0, "z").unwrap();
    let base = wb.save_to_buffer().unwrap();

    // `ht` without `customHeight` smaller than the font: grows; no `defaultRowHeight` and a
    // 10 pt default font: the default row is that font's line height.
    let bytes = patch(base.clone(), "xl/worksheets/sheet1.xml", |x| {
        let x = x
            .replace(r#"customHeight="1""#, "")
            .replace(r#"ht="30""#, r#"ht="12""#);
        let start = x.find("<sheetFormatPr").unwrap();
        let end = start + x[start..].find("/>").unwrap() + 2;
        format!(
            "{}<sheetFormatPr baseColWidth=\"10\"/>{}",
            &x[..start],
            &x[end..]
        )
    });
    let bytes = patch(bytes, "xl/styles.xml", |x| {
        x.replacen(r#"<sz val="11"/>"#, r#"<sz val="10"/>"#, 1)
    });
    let wb = open(bytes);
    let s = wb.sheet_at(0).unwrap();
    assert_eq!(s.default_row_height(), 12.75);
    assert_eq!(s.row_height(0), 12.75);
    assert_eq!(s.row_height(1), 18.75);
    assert_eq!(
        s.row_height(2),
        12.75,
        "ht 12 < the 10 pt line, not custom: grows"
    );
    assert_eq!(s.default_col_width_px(), 80);
    assert_eq!(sheet_layout(&s).default_col_width_px, 80);

    // The writer's defaults: `defaultRowHeight` 15 kept, the default column is 64 px.
    let wb = open(base.clone());
    let s = wb.sheet_at(0).unwrap();
    assert_eq!(s.default_row_height(), 15.0);
    assert_eq!(s.default_col_width(), DEFAULT_COL_WIDTH);
    assert_eq!((s.default_col_width_px(), s.col_width_px(5)), (64, 64));
    let l = sheet_layout(&s);
    assert_eq!(
        (l.default_col_width, l.default_col_width_px),
        (9.140625, 64)
    );

    // An explicit `defaultColWidth` is a stored width.
    let bytes = patch(base, "xl/worksheets/sheet1.xml", |x| {
        x.replacen(
            "<sheetFormatPr ",
            r#"<sheetFormatPr defaultColWidth="11.5703125" "#,
            1,
        )
    });
    let s = open(bytes).sheet_at(0).unwrap();
    assert_eq!(s.default_col_width_px(), 81);
}

/// A workbook whose column A (wrapText header in row 0, text in hidden row 1) gets `width`
/// and `hide`; returns the heights of rows 0 and 2 and the default row height.
fn narrow_wrap_sheet(width: f64, hide: bool) -> (f64, f64, f64) {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    let wrap = Format::new().set_text_wrap();
    ws.write_string_with_format(0, 0, "a long header that would wrap a lot", &wrap)
        .unwrap();
    ws.write_string_with_format(1, 0, "hidden row text that is long", &wrap)
        .unwrap();
    ws.write_string(2, 1, "plain").unwrap();
    ws.set_column_width(0, width).unwrap();
    if hide {
        ws.set_column_hidden(0).unwrap();
    }
    ws.set_row_hidden(1).unwrap();
    let wb = open(wb.save_to_buffer().unwrap());
    let s = wb.sheet_at(0).unwrap();
    (s.row_height(0), s.row_height(2), s.default_row_height())
}

#[test]
fn wrapped_text_in_a_zero_width_or_hidden_column_does_not_grow_the_row() {
    // Zero width (the drag-to-0 case) and hidden: row 0 keeps the default height.
    for (width, hide) in [(0.0, false), (0.0, true), (20.0, true)] {
        let (row0, row2, default) = narrow_wrap_sheet(width, hide);
        assert_eq!(row0, default, "width {width} hidden {hide}");
        assert_eq!(row2, default);
    }
}

#[test]
fn a_visible_narrow_column_still_autosizes_wrapped_text() {
    let (row0, _, default) = narrow_wrap_sheet(4.0, false);
    assert!(row0 > default, "row 0 is {row0}, default {default}");
}

/// A workbook whose Normal font is `name` at `size` points, with General numbers in A1:A2
/// (default column) and B1 (a 19-character column).
fn normal_font_book(name: &str, size: f64) -> ViewWorkbook {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    ws.write_number(0, 0, 28.2119213).unwrap();
    ws.write_number(1, 0, 123456789012.0).unwrap();
    ws.write_number(0, 1, 28.2119213).unwrap();
    ws.set_column_width(1, 19.0).unwrap();
    let bytes = patch(wb.save_to_buffer().unwrap(), "xl/styles.xml", |x| {
        x.replacen(r#"<sz val="11"/>"#, &format!(r#"<sz val="{size}"/>"#), 1)
            .replacen(
                r#"<name val="Calibri"/>"#,
                &format!(r#"<name val="{name}"/>"#),
                1,
            )
    });
    open(bytes)
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn column_widths_count_the_normal_fonts_digits() {
    let s = normal_font_book("Calibri", 11.0).sheet_at(0).unwrap();
    assert_eq!(s.max_digit_width(), 7.0);
    assert_eq!(s.default_col_width_px(), 64);
    // Arial 11 has 8 px digits: the default column is 8 × 8 + 5 → 72 px.
    let s = normal_font_book("Arial", 11.0).sheet_at(0).unwrap();
    assert_eq!(s.max_digit_width(), 8.0);
    assert_eq!(s.default_col_width_px(), 72);
    assert_eq!(sheet_layout(&s).max_digit_width, 8.0);
    assert_eq!(s.col_width_px(1), col_width_px(s.col_width(1), 8.0));
}

#[test]
fn general_numbers_fit_their_column() {
    use crate::xlsx::paint::paint_cell;
    let wb = normal_font_book("Calibri", 11.0);
    let s = wb.sheet_at(0).unwrap();
    let table = wb.style_table(crate::numfmt::Locale::EnUs).unwrap();
    let text = |row, col| {
        let cell = s.cell(row, col).unwrap();
        paint_cell(&table, &s, &cell).formatted.unwrap().text
    };
    assert_eq!(text(0, 0), "28.21192");
    assert_eq!(text(1, 0), "1.23E+11");
    assert_eq!(text(0, 1), "28.2119213");
}

/// Sheets of wrapped text in every kind of row: no `<row>`, a stored `ht` with and without
/// `customHeight`, hidden, merged, under `zeroHeight`, with repeated and unique texts.
fn wrapped_book(variant: u32) -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    let wrap = Format::new().set_text_wrap();
    let big = Format::new()
        .set_text_wrap()
        .set_font_size(14)
        .set_font_name("Arial");
    ws.set_column_width(0, 9).unwrap();
    ws.set_column_width(1, 22).unwrap();
    for r in 0..300u32 {
        let text = match r % 4 {
            0 => "doanh thu tăng trưởng đều ở các khu vực".to_string(),
            1 => format!("mục {r} của báo cáo tháng sáu, ghi chú dài"),
            2 => "ngắn".to_string(),
            _ => "quarterly revenue grew across every region\nsecond line".to_string(),
        };
        let f = if r % 5 == 0 { &big } else { &wrap };
        ws.write_string_with_format(r, (r % 3) as u16, &text, f)
            .unwrap();
        ws.write_string_with_format(r, 1, &text, &wrap).unwrap();
        if r % 7 == 0 {
            ws.set_row_height(r, 30).unwrap();
        }
        if r % 11 == 0 {
            ws.set_row_hidden(r).unwrap();
        }
    }
    ws.merge_range(40, 0, 40, 1, "một dòng gộp có chữ xuống dòng", &wrap)
        .unwrap();
    ws.merge_range(50, 0, 52, 0, "gộp ba dòng có chữ xuống dòng", &wrap)
        .unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    patch(bytes, "xl/worksheets/sheet1.xml", |xml| match variant {
        // Stored heights Excel fitted itself (no customHeight).
        1 => xml.replace(r#" customHeight="1""#, ""),
        // Rows without a `<row>` hidden by default.
        2 => xml.replace("<sheetFormatPr ", r#"<sheetFormatPr zeroHeight="1" "#),
        _ => xml,
    })
}

#[test]
fn fit_rows_shortcuts_leave_every_row_height_as_it_was() {
    use super::sheet::FIT_SHORTCUTS;
    for variant in 0..3 {
        let bytes = wrapped_book(variant);
        let read = |shortcuts: bool| {
            FIT_SHORTCUTS.with(|s| s.set(shortcuts));
            let s = open(bytes.clone()).sheet_at(0).unwrap();
            FIT_SHORTCUTS.with(|s| s.set(true));
            (sheet_layout(&s), s.row_metas().to_vec())
        };
        let (fast, slow) = (read(true), read(false));
        assert_eq!(fast, slow, "variant {variant}");
        // Rows fitted for wrapped text (none under zeroHeight): the comparison is not vacuous.
        assert_eq!(
            fast.1.iter().any(|(_, m)| m.fitted),
            variant != 2,
            "variant {variant}"
        );
    }
}
