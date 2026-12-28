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
