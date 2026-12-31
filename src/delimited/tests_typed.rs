//! Typed fields, typed tiles and the conversions to and from xlsx.

use super::*;
use crate::numfmt::Locale;
use crate::xlsx::tile_codec::{decode_tile, DecodedValue};
use crate::xlsx::view::ViewWorkbook;

#[test]
fn fields_are_typed_by_the_locale_and_nothing_is_guessed() {
    let vi = Typing::vi();
    let en = Typing::en_us();
    let cases: &[(&str, TypedValue, TypedValue)] = &[
        ("12", TypedValue::Number(12.0), TypedValue::Number(12.0)),
        ("-1.234,5", TypedValue::Number(-1234.5), TypedValue::Text),
        ("1,234.5", TypedValue::Text, TypedValue::Number(1234.5)),
        ("1,5", TypedValue::Number(1.5), TypedValue::Text),
        ("1.5", TypedValue::Text, TypedValue::Number(1.5)),
        (
            "1.234.567",
            TypedValue::Number(1_234_567.0),
            TypedValue::Text,
        ),
        ("12.34.567", TypedValue::Text, TypedValue::Text),
        ("0,25", TypedValue::Number(0.25), TypedValue::Text),
        ("007", TypedValue::Text, TypedValue::Text),
        ("0", TypedValue::Number(0.0), TypedValue::Number(0.0)),
        (
            "1e3",
            TypedValue::Number(1000.0),
            TypedValue::Number(1000.0),
        ),
        ("1.000e3", TypedValue::Text, TypedValue::Number(1000.0)),
        ("50%", TypedValue::Percent(0.5), TypedValue::Percent(0.5)),
        ("12,5 %", TypedValue::Percent(0.125), TypedValue::Text),
        ("TRUE", TypedValue::Bool(true), TypedValue::Bool(true)),
        ("false", TypedValue::Bool(false), TypedValue::Bool(false)),
        (
            "2026-12-31",
            TypedValue::Date(46387.0),
            TypedValue::Date(46387.0),
        ),
        ("31/12/2026", TypedValue::Date(46387.0), TypedValue::Text),
        ("12/31/2026", TypedValue::Text, TypedValue::Date(46387.0)),
        ("2026-02-30", TypedValue::Text, TypedValue::Text),
        ("1/2/26", TypedValue::Text, TypedValue::Text),
        ("", TypedValue::Text, TypedValue::Text),
        ("abc", TypedValue::Text, TypedValue::Text),
        ("1,", TypedValue::Text, TypedValue::Text),
        ("-", TypedValue::Text, TypedValue::Text),
        ("inf", TypedValue::Text, TypedValue::Text),
        ("0912 345 678", TypedValue::Text, TypedValue::Text),
    ];
    for (s, v, e) in cases {
        assert_eq!(vi.type_field(s), *v, "vi {s:?}");
        assert_eq!(en.type_field(s), *e, "en {s:?}");
    }
    let plain = Typing::plain();
    assert_eq!(plain.type_field("1,234"), TypedValue::Text);
    assert_eq!(plain.type_field("31/12/2026"), TypedValue::Text);
    assert_eq!(Typing::default(), vi);
    assert_eq!(
        vi.with_dates(DateOrder::Mdy).type_field("12/31/2026"),
        TypedValue::Date(46387.0)
    );
}

#[test]
fn the_sheet_of_the_workbook_takes_the_name_given() {
    let view = DelimitedView::open(b"a,b\n".to_vec(), &ViewOptions::default());
    let names = |xlsx| ViewWorkbook::from_bytes(xlsx).unwrap().sheet_names();
    let named = to_xlsx_named(&view, "Chi & thu").unwrap();
    assert_eq!(names(named), ["Chi & thu"]);
    for bad in ["", "a/b", &"x".repeat(32)] {
        assert!(to_xlsx_named(&view, bad).is_err(), "{bad:?}");
    }
}

#[test]
fn codes_of_more_digits_than_a_number_keeps_are_text_in_a_workbook_too() {
    let en = Typing::en_us();
    for text in [
        "9704123456789012345",
        "1234567890123456",
        "-1234567890123456",
        "1,234,567,890,123,456",
        "1234567890123456.5",
        "1234567890123456%",
    ] {
        assert_eq!(en.type_field(text), TypedValue::Text, "{text}");
    }
    let most = TypedValue::Number(123_456_789_012_345.0);
    assert_eq!(en.type_field("123456789012345"), most);
    assert_eq!(en.type_field("123,456,789,012,345"), most);
    let long = TypedValue::Number(0.333_333_333_333_333_3);
    assert_eq!(en.type_field("0.33333333333333331"), long);

    let csv = b"card,amount\n9704123456789012345,12\n".to_vec();
    let view = DelimitedView::open(csv, &ViewOptions::default().with_typing(en));
    let wb = ViewWorkbook::from_bytes(to_xlsx(&view).unwrap()).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let cells: Vec<_> = sheet.cells_in(1..2, 0..2).map(|c| c.value).collect();
    use crate::xlsx::view::CellValue;
    let want = [
        CellValue::Text("9704123456789012345"),
        CellValue::Number(12.0),
    ];
    assert_eq!(cells, want);
}

#[test]
fn typing_is_off_by_default_and_types_tiles_when_on() {
    let bytes = b"a;b;c;d\n1,5;x;TRUE;31/12/2026\n007;15%;;\n".to_vec();
    let off = DelimitedView::open(bytes.clone(), &ViewOptions::default());
    let t = decode_tile(&off.tile(0..5, 0..5)).unwrap();
    assert!(t
        .cells
        .iter()
        .all(|c| matches!(c.value, DecodedValue::Text(_))));

    let on = DelimitedView::open(bytes, &ViewOptions::default().with_typing(Typing::vi()));
    let t = decode_tile(&on.tile(0..5, 0..5)).unwrap();
    let at = |r: u32, c: u32| t.cells.iter().find(|x| x.row == r && x.col == c).unwrap();
    assert_eq!(at(1, 0).value, DecodedValue::Number(1.5));
    assert_eq!(
        (at(1, 0).text.as_deref(), at(1, 0).flags & 0b11),
        (Some("1,5"), 1)
    );
    assert_eq!(at(1, 1).value, DecodedValue::Text("x".into()));
    assert_eq!(
        (at(1, 2).value.clone(), at(1, 2).flags & 0b11),
        (DecodedValue::Bool(true), 2)
    );
    assert_eq!(at(1, 3).value, DecodedValue::Number(46387.0));
    assert_eq!(
        at(1, 3).text.as_deref(),
        Some("31/12/2026"),
        "the field as written"
    );
    assert_eq!(
        (at(2, 0).value.clone(), at(2, 0).flags & 0b11),
        (DecodedValue::Text("007".into()), 0)
    );
    assert_eq!(at(2, 1).value, DecodedValue::Number(0.15));
}

#[test]
fn a_delimited_file_converts_to_an_xlsx_the_readers_open() {
    let bytes =
        "Tên;Số;Tỉ lệ;Ngày;Có\nAn;1.234,5;15%;31/12/2026;TRUE\n\n\"Bình; Chi\";007;12,5%;x;\n"
            .as_bytes()
            .to_vec();
    // Text: every field a string, as the grid shows it.
    let view = DelimitedView::open(bytes.clone(), &ViewOptions::default());
    let wb = ViewWorkbook::from_bytes(to_xlsx(&view).unwrap()).unwrap();
    assert_eq!(wb.sheet_names(), vec![SHEET_NAME.to_string()]);
    let sheet = wb.sheet_at(0).unwrap();
    let cells: Vec<_> = sheet.cells_in(0..10, 0..10).collect();
    assert!(cells
        .iter()
        .all(|c| matches!(c.value, crate::xlsx::view::CellValue::Text(_))));
    assert!(cells
        .iter()
        .any(|c| (c.row, c.col) == (3, 0)
            && c.value == crate::xlsx::view::CellValue::Text("Bình; Chi")));
    assert_eq!(
        crate::xlsx::view::sheet_layout(&sheet).cols.len(),
        view.layout().cols.len()
    );

    // Typed: values with formats, and back to CSV with the shown text.
    let typed = DelimitedView::open(bytes, &ViewOptions::default().with_typing(Typing::vi()));
    let wb = ViewWorkbook::from_bytes(to_xlsx(&typed).unwrap()).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    let csv = String::from_utf8(sheet_to_csv(&sheet, &table, &CsvExport::default())).unwrap();
    assert_eq!(
        csv,
        "\u{feff}Tên,Số,Tỉ lệ,Ngày,Có\r\nAn,1234.5,15%,12/31/2026,TRUE\r\n,,,,\r\nBình; Chi,007,12.50%,x,\r\n"
    );
    let tsv = sheet_to_csv(
        &sheet,
        &table,
        &CsvExport::tsv()
            .with_bom(false)
            .with_line_ending(LineEnding::Lf),
    );
    assert!(String::from_utf8(tsv)
        .unwrap()
        .starts_with("Tên\tSố\tTỉ lệ\tNgày\tCó\nAn\t1234.5\t"));
    let empty = ViewWorkbook::from_bytes(
        to_xlsx(&DelimitedView::open(Vec::new(), &ViewOptions::default())).unwrap(),
    )
    .unwrap();
    assert_eq!(
        sheet_to_csv(&empty.sheet_at(0).unwrap(), &table, &CsvExport::default()),
        "\u{feff}".as_bytes()
    );
}

/// The new `.ods`, read back, against the xlsx of the same view: the same values at the same cells.
#[test]
fn a_delimited_file_converts_to_an_ods_with_the_same_values() {
    let text = "Tên;Số;Tỉ lệ;Ngày;Có\nAn;1.234,5;15%;31/12/2026;TRUE\n\n\n;;\"Bình; <Chi> & \"\"Dũng\"\"\";007;12,5%\n  hai  cách ;a\tb;\" \n dòng 2\";-0,5;15/01/1900\n1234567890123456;x;01/03/1900;;FALSE\n";
    let values = |xlsx: Vec<u8>| {
        let wb = ViewWorkbook::from_bytes(xlsx).unwrap();
        let sheet = wb.sheet_at(0).unwrap();
        let table = wb.style_table(Locale::ViVn).unwrap();
        let cells: Vec<String> = sheet
            .cells_in(0..100, 0..100)
            .map(|c| format!("{},{} {:?}", c.row, c.col, c.value))
            .collect();
        let shown = sheet_to_csv(&sheet, &table, &CsvExport::default());
        (cells, String::from_utf8(shown).unwrap(), wb.sheet_names())
    };
    for typing in [None, Some(Typing::vi())] {
        let o = ViewOptions {
            typing,
            ..ViewOptions::default()
        };
        let view = DelimitedView::open(text.as_bytes().to_vec(), &o);
        let ods = to_ods(&view, Some("Chi & thu")).unwrap();
        let report = crate::ods::convert(&ods).unwrap();
        assert!(report.report.unsupported.is_empty());
        let (cells, shown, names) = values(report.xlsx.clone());
        let (want, want_shown, _) = values(to_xlsx(&view).unwrap());
        assert_eq!(cells, want);
        assert_eq!(names, ["Chi & thu"]);
        if typing.is_some() {
            assert_eq!(shown, want_shown);
            assert!(shown.contains("31/12/2026"), "{shown}");
        }
        // The widths of its columns, to a hundredth of a point.
        let wb = ViewWorkbook::from_bytes(report.xlsx).unwrap();
        let cols = crate::xlsx::view::sheet_layout(&wb.sheet_at(0).unwrap()).cols;
        for run in &view.layout().cols {
            let have = cols
                .iter()
                .find(|c| (c.first..=c.last).contains(&run.first));
            let have = have.unwrap_or_else(|| panic!("no width at {}", run.first));
            assert!((have.size - run.size).abs() < 0.02, "{have:?} {run:?}");
        }
    }
    for bad in ["a/b", "x".repeat(32).as_str()] {
        let view = DelimitedView::open(b"a".to_vec(), &ViewOptions::default());
        assert!(to_ods(&view, Some(bad)).is_err());
    }
}

#[test]
fn a_new_ods_starts_with_its_type_and_can_be_edited() {
    let view = DelimitedView::open(
        b"a,1\nb,2\n".to_vec(),
        &ViewOptions::default().with_typing(Typing::plain()),
    );
    let ods = to_ods(&view, None).unwrap();
    assert_eq!(&ods[30..38], b"mimetype");
    assert_eq!(
        &ods[38..84],
        b"application/vnd.oasis.opendocument.spreadsheet"
    );
    let ops: Vec<crate::xlsx::ops::Op> = serde_json::from_value(serde_json::json!([
        { "op": "set_cells", "sheet": SHEET_NAME, "cells": [{ "ref": "B3", "formula": "=SUM(B1:B2)" }] }
    ]))
    .unwrap();
    let edited = crate::edit::edit_ods_bytes(&ods, &ops).unwrap();
    let wb = ViewWorkbook::from_bytes(crate::ods::to_xlsx(&edited.bytes).unwrap()).unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    let csv = sheet_to_csv(&wb.sheet_at(0).unwrap(), &table, &CsvExport::default());
    assert_eq!(
        String::from_utf8(csv).unwrap(),
        "\u{feff}a,1\r\nb,2\r\n,3\r\n"
    );
    // Another reader of such files finds the same.
    use calamine::{Data, Reader};
    let mut other: calamine::Ods<_> =
        calamine::open_workbook_from_rs(std::io::Cursor::new(ods)).unwrap();
    let range = other.worksheet_range(SHEET_NAME).unwrap();
    let found: Vec<_> = range.used_cells().map(|(_, _, v)| v.clone()).collect();
    let text = |t: &str| Data::String(t.into());
    assert_eq!(
        found,
        [text("a"), Data::Float(1.0), text("b"), Data::Float(2.0)]
    );
    // An empty file is a sheet with nothing in it.
    let empty = to_ods(
        &DelimitedView::open(Vec::new(), &ViewOptions::default()),
        None,
    )
    .unwrap();
    assert!(crate::ods::to_xlsx(&empty).is_ok());
}
