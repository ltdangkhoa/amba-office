use super::*;
use crate::test_store::Desk;
use crate::{Actor, CellBatch, Hash, Limits, SheetRef};
use amba_office::numfmt::Locale;

fn grid() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "grid")
}

fn code<T: std::fmt::Debug>(r: Result<T, SessionError>) -> String {
    match r {
        Err(SessionError::Invalid { code, .. }) => code,
        Err(SessionError::Conflict { .. }) => "conflict".into(),
        other => panic!("{other:?}"),
    }
}

fn set(row: u32, col: u32, value: &str) -> TextEdit {
    TextEdit::Set {
        cells: vec![CellEdit::new(row, col, value)],
    }
}

/// The version as a viewer has it.
fn seen(d: &Desk) -> Version {
    let info = d.session.layout(&d.target, SheetRef::First).unwrap();
    Version::from(info.file_version)
}

fn change(d: &Desk, edits: &[TextEdit]) -> Result<TextEditOutcome, SessionError> {
    d.session.edit_text(&d.target, edits, &seen(d), &grid())
}

/// `edits` applied and the text of the file after them; then undone, byte for byte.
fn edited(from: &[u8], edits: &[TextEdit]) -> String {
    let d = Desk::new("a.csv", from.to_vec());
    let out = change(&d, edits).unwrap();
    let after = d.bytes();
    assert_eq!(out.write.after_hash, Hash::of(&after));
    let rev = out.write.recorded.revision().unwrap();
    d.session.undo(&d.target, rev, &seen(&d), &grid()).unwrap();
    assert!(d.bytes() == from);
    String::from_utf8(after).unwrap()
}

#[test]
fn what_is_typed_is_written_as_typed_and_the_rest_keeps_its_bytes() {
    let from = b"id;\"name\" ;  n\r\n001;An;1,50\r\n\r\n\"3\";;x";
    for value in ["00123", "1/2", "=A1", "1e5", " two ", "TRUE"] {
        assert_eq!(
            edited(from, &[set(1, 2, value)]),
            format!("id;\"name\" ;  n\r\n001;An;{value}\r\n\r\n\"3\";;x")
        );
    }
    assert_eq!(
        edited(from, &[set(1, 1, "a;b\n\"c\""), set(5, 1, "new")]),
        "id;\"name\" ;  n\r\n001;\"a;b\n\"\"c\"\"\";1,50\r\n\r\n\"3\";;x\r\n\r\n;new"
    );
}

#[test]
fn rows_and_columns_come_and_go() {
    let from = b"a,b,c\n1,2,3\n4,5,6\n";
    let rows = |at, count| TextEdit::InsertRows { at, count };
    let cols = |at, count| TextEdit::InsertCols { at, count };
    assert_eq!(edited(from, &[rows(1, 2)]), "a,b,c\n\n\n1,2,3\n4,5,6\n");
    assert_eq!(
        edited(from, &[TextEdit::DeleteRows { at: 1, count: 9 }]),
        "a,b,c\n"
    );
    assert_eq!(
        edited(from, &[cols(1, 1), set(0, 1, "x")]),
        "a,x,b,c\n1,,2,3\n4,,5,6\n"
    );
    assert_eq!(
        edited(from, &[TextEdit::DeleteCols { at: 0, count: 2 }]),
        "c\n3\n6\n"
    );
    let d = Desk::new("a.csv", from.to_vec());
    for edit in [
        set(MAX_ROWS, 0, "x"),
        set(0, MAX_COLS, "x"),
        rows(0, u32::MAX),
        cols(3, MAX_COLS),
    ] {
        assert_eq!(code(change(&d, &[edit])), "delimited_out_of_range");
    }
    // Nothing is there: nothing is written, and nothing is to be undone.
    for edit in [
        set(9, 9, ""),
        rows(3, 1),
        TextEdit::DeleteRows { at: 3, count: 1 },
    ] {
        let out = change(&d, &[edit]).unwrap();
        assert_eq!(out.write.recorded.revision(), None);
    }
    assert!(d.bytes() == d.original);
}

#[test]
fn the_grid_types_into_it_like_into_a_workbook() {
    let d = Desk::new("a.tsv", b"a\tb\n1\t2\n".to_vec());
    d.session.layout(&d.target, SheetRef::First).unwrap();
    let before = d.version();
    let cells = [CellEdit::new(1, 1, "07")];
    let batch = CellBatch::new("Sheet 1", &cells, Locale::ViVn);
    let out = d
        .session
        .edit_cells(&d.target, batch, &before, &grid())
        .unwrap();
    assert_eq!(out.cells[0].previous, "2");
    assert_eq!(d.bytes(), b"a\tb\n1\t07\n");
    let shown = d.session.views().get_csv(&d.target.path).unwrap();
    assert_eq!(shown.cell(1, 1).as_deref(), Some("07"));
    // A change made on a version that is not there any more.
    let late = d
        .session
        .edit_text(&d.target, &[set(0, 0, "x")], &before, &grid());
    assert_eq!(code(late), "conflict");
}

#[test]
fn a_file_is_read_as_chosen_until_it_is_closed() {
    // "東京" in Shift_JIS.
    let from = b"\x93\x8C\x8B\x9E|1,5\n".to_vec();
    let d = Desk::new("a.csv", from.clone());
    let cell = || {
        let view = d.session.views().get_csv(&d.target.path).unwrap();
        view.cell(0, 0).unwrap()
    };
    let format = || d.session.text_format(&d.target).unwrap();
    assert_eq!(
        (format().encoding, format().delimiter),
        ("windows-1258", ',')
    );
    let how = ReadTextAs::new(Some(TextEncoding::ShiftJis), Some('|'));
    d.session.read_text_as(&d.target, how).unwrap();
    assert_eq!(cell(), "東京");
    let f = format();
    assert_eq!((f.encoding, f.delimiter), ("shift_jis", '|'));
    assert!(f.encoding_chosen && f.delimiter_chosen && !f.bom);
    assert!(d.bytes() == d.original);
    // Edits are read and written the same way.
    change(&d, &[set(0, 1, "東")]).unwrap();
    assert_eq!(d.bytes(), b"\x93\x8C\x8B\x9E|\x93\x8C\n");
    d.session.close(&d.target);
    assert!(!format().encoding_chosen);
    assert_ne!(cell(), "東京");
    d.session
        .set_legacy_text_encoding(Some(TextEncoding::ShiftJis));
    assert_eq!(cell(), "東京|東");
    for bad in ['a', '"', '\n', 'é'] {
        let how = ReadTextAs::new(None, Some(bad));
        assert_eq!(
            code(d.session.read_text_as(&d.target, how)),
            "bad_delimiter"
        );
    }
}

#[test]
fn a_character_the_encoding_lacks_needs_another_encoding_first() {
    let from = b"T\xEAn,1\n".to_vec();
    let d = Desk::new("a.csv", from.clone());
    let how = ReadTextAs::new(Some(TextEncoding::Windows1252), None);
    d.session.read_text_as(&d.target, how).unwrap();
    assert_eq!(
        code(change(&d, &[set(0, 1, "東")])),
        "delimited_unencodable"
    );
    assert!(d.bytes() == d.original);
    let convert = |to| {
        d.session
            .convert_text(&d.target, to, &seen(&d), &grid())
            .unwrap()
    };
    let out = convert(TextEncoding::Utf8);
    assert_eq!(d.bytes(), "\u{feff}Tên,1\n".as_bytes());
    let f = d.session.text_format(&d.target).unwrap();
    assert_eq!(
        (f.encoding, f.bom, f.encoding_chosen),
        ("utf-8", true, false)
    );
    // Undone, it is read as before.
    let rev = out.recorded.revision().unwrap();
    d.session.undo(&d.target, rev, &seen(&d), &grid()).unwrap();
    assert!(d.bytes() == from);
    let f = d.session.text_format(&d.target).unwrap();
    assert_eq!((f.encoding, f.bom), ("windows-1252", false));
    convert(TextEncoding::Utf8);
    change(&d, &[set(0, 1, "東")]).unwrap();
    assert_eq!(d.bytes(), "\u{feff}Tên,東\n".as_bytes());
    // Back to one without a mark: the choice says which.
    change(&d, &[set(0, 1, "é")]).unwrap();
    convert(TextEncoding::Windows1252);
    assert_eq!(d.bytes(), b"T\xEAn,\xE9\n");
    let f = d.session.text_format(&d.target).unwrap();
    assert_eq!((f.encoding, f.encoding_chosen), ("windows-1252", true));
}

#[test]
fn limits_and_other_files() {
    let limits = Limits::default().with_csv_bytes(10);
    let d = Desk::with("a.csv", b"1,2\n".to_vec(), limits);
    assert_eq!(code(change(&d, &[set(0, 0, "0123456789")])), "edit");
    assert!(d.bytes() == d.original);
    let d = Desk::new("a.xlsx", b"PK".to_vec());
    let none = d.session.edit_text(&d.target, &[], &d.version(), &grid());
    assert_eq!(code(none), "unsupported_type");
    let how = ReadTextAs::default();
    assert_eq!(
        code(d.session.read_text_as(&d.target, how)),
        "unsupported_type"
    );
}

#[test]
fn cells_are_cleared_and_their_text_replaced() {
    let area = |first_row, first_col, last_row, last_col| CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    };
    let from = b"a,b,c\n1,\"x, y\",3\n4,,6\n";
    let clear = TextEdit::Clear {
        areas: vec![area(1, 1, u32::MAX, u32::MAX), area(0, 0, 0, 0)],
    };
    assert_eq!(edited(from, &[clear]), ",b,c\n1,\"\",\n4,,\n");

    let from = "Tên,tên\n\"tên;x\",10\n".as_bytes();
    let replace = |options, cell| TextEdit::Replace {
        find: "tên".into(),
        with: "a,b".into(),
        options,
        cell,
    };
    let any = Options::default();
    let mut exact = any;
    (exact.match_case, exact.entire_cell) = (true, true);
    assert_eq!(
        edited(from, &[replace(any, None)]),
        "\"a,b\",\"a,b\"\n\"a,b;x\",10\n"
    );
    assert_eq!(
        edited(from, &[replace(exact, None)]),
        "Tên,\"a,b\"\n\"tên;x\",10\n"
    );
    assert_eq!(
        edited(from, &[replace(any, Some((1, 0)))]),
        "Tên,tên\n\"a,b;x\",10\n"
    );
    let d = Desk::new("a.csv", from.to_vec());
    let found = |o| d.session.text_matches(&d.target, "tên", o).unwrap();
    assert_eq!(found(&any).cells, [0, 0, 0, 1, 1, 0]);
    assert_eq!((found(&exact).cells, found(&exact).total), (vec![0, 1], 1));
    let out = change(&d, &[replace(any, None)]).unwrap();
    assert_eq!(out.replaced, 3);
    let out = change(&d, &[replace(any, None)]).unwrap();
    assert_eq!((out.replaced, out.write.recorded.revision()), (0, None));
}

#[test]
fn a_copy_as_xlsx_reads_numbers_by_the_signs_given() {
    use crate::{CopyOptions, Target};
    use amba_office::numfmt::NumberLocale;
    let from = "code;sum;day\n00123;1.234,5;28/12/2026\n12;1.5;x\n";
    let d = Desk::new("a.csv", from.as_bytes().to_vec());
    let copy = |name: &str, numbers: Option<NumberLocale>| {
        let to = Target::without_revisions(d.target.path.with_file_name(name));
        let o = CopyOptions::default().with_numbers(numbers);
        d.session.copy_as_xlsx(&d.target, &to, o, &grid()).unwrap();
        let wb = d.session.views().get(&to.path).unwrap();
        let sheet = wb.sheet_at(0).unwrap();
        let cells = sheet.cells_in(1..3, 0..3);
        cells.map(|c| format!("{:?}", c.value)).collect::<Vec<_>>()
    };
    let vi = copy("vi.xlsx", Some(Locale::ViVn.numbers()));
    let plain = copy("plain.xlsx", None);
    // A code keeps its zeros whatever the signs are.
    assert!(
        vi[0].contains("00123") && plain[0].contains("00123"),
        "{vi:?}"
    );
    assert!(
        vi[1].contains("1234.5") && !vi[1].contains("1.234"),
        "{vi:?}"
    );
    assert!(vi[2].contains("46384"), "{vi:?}");
    assert!(plain[1].contains("1.234,5") && plain[2].contains("28/12/2026"));
    assert!(d.bytes() == d.original);
}

#[test]
fn a_write_made_on_another_reading_is_refused() {
    let from = b"a,b|c\n1,2|3\n".to_vec();
    let d = Desk::new("a.csv", from.clone());
    let shown = || {
        let info = d.session.layout(&d.target, SheetRef::First).unwrap();
        Version::from(info.file_version)
    };
    let commas = shown();
    assert_eq!(commas, d.version());
    let how = ReadTextAs::new(None, Some('|'));
    d.session.read_text_as(&d.target, how).unwrap();
    let bars = shown();
    assert_ne!(bars, commas);
    let edit = |base: &Version| {
        d.session
            .edit_text(&d.target, &[set(1, 1, "x")], base, &grid())
    };
    // Column 1 was another one then.
    assert_eq!(code(edit(&commas)), "conflict");
    let area = crate::TileArea {
        row: 0,
        col: 0,
        rows: 2,
        cols: 2,
    };
    let tile = |v: &Version| {
        d.session
            .tile(&d.target, SheetRef::First, area, Locale::EnUs, Some(v))
    };
    assert_eq!(code(tile(&commas)), "conflict");
    tile(&bars).unwrap();
    let out = edit(&bars).unwrap().write;
    assert_eq!(d.bytes(), b"a,b|c\n1,2|x\n");
    assert_eq!(out.version, Some(shown()));
    let rev = out.recorded.revision().unwrap();
    let undone = d.session.undo(&d.target, rev, &shown(), &grid()).unwrap();
    assert!(d.bytes() == from);
    assert_eq!(undone.version, Some(shown()));
    d.session
        .read_text_as(&d.target, ReadTextAs::default())
        .unwrap();
    assert_eq!(code(edit(&bars)), "conflict");
    edit(&shown()).unwrap();
    assert_eq!(d.bytes(), b"a,b|c\n1,x\n");
}

/// Without its first column the line has as many commas as semicolons, which reads as commas.
#[test]
fn a_file_keeps_its_delimiter_while_it_is_open() {
    let from = b"Total;1,5;2,5;3\nx;1;2;3\n";
    let d = Desk::new("a.csv", from.to_vec());
    let delimiter = || d.session.text_format(&d.target).unwrap().delimiter;
    let out = change(&d, &[TextEdit::DeleteCols { at: 0, count: 1 }]).unwrap();
    assert_eq!(d.bytes(), b"1,5;2,5;3\n1;2;3\n");
    assert_eq!(delimiter(), ';');
    assert_eq!(out.write.version, Some(seen(&d)), "the reader's version");
    let rev = out.write.recorded.revision().unwrap();
    d.session.undo(&d.target, rev, &seen(&d), &grid()).unwrap();
    assert_eq!((d.bytes(), delimiter()), (from.to_vec(), ';'));
}
