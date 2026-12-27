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

fn change(d: &Desk, edits: &[TextEdit]) -> Result<TextEditOutcome, SessionError> {
    d.session.edit_text(&d.target, edits, &d.version(), &grid())
}

/// `edits` applied and the text of the file after them; then undone, byte for byte.
fn edited(from: &[u8], edits: &[TextEdit]) -> String {
    let d = Desk::new("a.csv", from.to_vec());
    let out = change(&d, edits).unwrap();
    let after = d.bytes();
    assert_eq!(out.write.after_hash, Hash::of(&after));
    let rev = out.write.recorded.revision().unwrap();
    d.session
        .undo(&d.target, rev, &d.version(), &grid())
        .unwrap();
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
    let seen = d.version();
    let cells = [CellEdit::new(1, 1, "07")];
    let batch = CellBatch::new("Sheet 1", &cells, Locale::ViVn);
    let out = d
        .session
        .edit_cells(&d.target, batch, &seen, &grid())
        .unwrap();
    assert_eq!(out.cells[0].previous, "2");
    assert_eq!(d.bytes(), b"a\tb\n1\t07\n");
    let shown = d.session.views().get_csv(&d.target.path).unwrap();
    assert_eq!(shown.cell(1, 1).as_deref(), Some("07"));
    // A change made on a version that is not there any more.
    let late = d
        .session
        .edit_text(&d.target, &[set(0, 0, "x")], &seen, &grid());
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
            .convert_text(&d.target, to, &d.version(), &grid())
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
    d.session
        .undo(&d.target, rev, &d.version(), &grid())
        .unwrap();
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
    assert_eq!(code(change(&d, &[])), "unsupported_type");
    let how = ReadTextAs::default();
    assert_eq!(
        code(d.session.read_text_as(&d.target, how)),
        "unsupported_type"
    );
}
