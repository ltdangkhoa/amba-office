//! Edits and saves: encodings, BOMs, delimiters, line ends and quotes kept; untouched bytes
//! spliced.

use super::*;

fn doc(bytes: &[u8]) -> DelimitedDoc {
    DelimitedDoc::open(bytes.to_vec(), &ViewOptions::default())
}

fn utf8(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap()
}

#[test]
fn an_unedited_file_saves_byte_for_byte() {
    let cases: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"a,b\r\n1,\"x\"\"y\"\r\n".to_vec(),
        b"\xEF\xBB\xBFa;b\n\n ; c \rlast".to_vec(),
        b"T\xEAn;Ghi ch\xFA\nTi\xEA\xECng Vi\xEA\xF2t;\"do\xCCng 1\ndo\xCCng 2\"\n".to_vec(),
        [0xFF, 0xFE]
            .into_iter()
            .chain(
                "Tên\tSố\r\n1\t2"
                    .encode_utf16()
                    .flat_map(|u| u.to_le_bytes()),
            )
            .collect(),
        [0xFE, 0xFF]
            .into_iter()
            .chain("x,y\n".encode_utf16().flat_map(|u| u.to_be_bytes()))
            .collect(),
    ];
    for bytes in cases {
        let d = doc(&bytes);
        assert!(!d.is_modified());
        assert_eq!(d.save().unwrap(), bytes);
    }
}

#[test]
fn a_cell_edit_rewrites_one_record_and_keeps_the_rest() {
    let src = b"id; name ;note\r\n1;\"An\";\"x\"\r\n2;B;  y\r\n";
    let mut d = doc(src);
    assert_eq!((d.delimiter(), d.line_ending()), (';', LineEnding::CrLf));
    assert_eq!(d.cell(2, 2).as_deref(), Some("y"));
    d.set_cell(1, 2, "có; dấu").unwrap();
    assert_eq!(d.cell(1, 2).as_deref(), Some("có; dấu"));
    // The untouched fields of the edited record keep their quotes; the new value is quoted
    // because it holds the delimiter (and because the field was quoted).
    assert_eq!(
        utf8(d.save().unwrap()),
        "id; name ;note\r\n1;\"An\";\"có; dấu\"\r\n2;B;  y\r\n"
    );
    d.set_cell(2, 1, "Bé").unwrap();
    assert_eq!(
        utf8(d.save().unwrap()),
        "id; name ;note\r\n1;\"An\";\"có; dấu\"\r\n2;Bé;  y\r\n"
    );
    // Quotes and line breaks in a value are written so they read back.
    d.set_cell(0, 0, "a \"b\"\nc").unwrap();
    let saved = d.save().unwrap();
    // The first physical line no longer shows the delimiter: name it.
    let back = DelimitedView::open(saved, &ViewOptions::default().with_delimiter(';'));
    assert_eq!(back.cell(0, 0).as_deref(), Some("a \"b\"\nc"));
    assert_eq!(back.cell(1, 2).as_deref(), Some("có; dấu"));
}

#[test]
fn rows_insert_delete_and_append() {
    let mut d = doc(b"a\nb\nc\nd");
    assert_eq!(d.row_count(), 4);
    d.insert_rows(1, 2).unwrap();
    d.set_cell(1, 0, "x").unwrap();
    d.set_cell(2, 1, "y").unwrap();
    assert_eq!(utf8(d.save().unwrap()), "a\nx\n,y\nb\nc\nd");
    d.delete_rows(0, 2).unwrap();
    assert_eq!(utf8(d.save().unwrap()), ",y\nb\nc\nd");
    // Appending after a last record without a line end adds one before the new rows; the
    // file still ends without one.
    d.set_cell(5, 0, "z").unwrap();
    assert_eq!(d.row_count(), 6);
    assert_eq!(utf8(d.save().unwrap()), ",y\nb\nc\nd\n\nz");
    d.delete_rows(1, 100).unwrap();
    assert_eq!(
        utf8(d.save().unwrap()),
        ",y",
        "a new last row ends as the file did"
    );
    assert_eq!(d.delete_rows(5, 1), Err(EditError::OutOfRange));
    assert_eq!(d.insert_rows(9, 1), Err(EditError::OutOfRange));

    // An edited last record keeps having no line end.
    let mut d = doc(b"a,b\r\nc,d");
    d.set_cell(1, 1, "e").unwrap();
    assert_eq!(utf8(d.save().unwrap()), "a,b\r\nc,e");
    // Rows split inside an original run, and deletes across runs.
    let mut d = doc(b"0\n1\n2\n3\n4\n");
    d.insert_rows(2, 1).unwrap();
    d.set_cell(2, 0, "n").unwrap();
    d.delete_rows(1, 3).unwrap();
    assert_eq!(utf8(d.save().unwrap()), "0\n3\n4\n");
}

#[test]
fn columns_insert_and_delete_in_every_record() {
    let mut d = doc(b"a,\"b\",c\n1,2,3\n\nx\n");
    d.set_cell(1, 1, "two").unwrap();
    d.insert_cols(1, 1).unwrap();
    assert_eq!(d.cell(1, 2).as_deref(), Some("two"));
    d.set_cell(0, 1, "new").unwrap();
    assert_eq!(utf8(d.save().unwrap()), "a,new,\"b\",c\n1,,two,3\n\nx\n");
    d.delete_cols(0, 2).unwrap();
    assert_eq!(utf8(d.save().unwrap()), "\"b\",c\ntwo,3\n\n\n");
    d.insert_rows(0, 1).unwrap();
    d.set_cell(0, 2, "z").unwrap();
    d.insert_cols(0, 1).unwrap();
    assert_eq!(d.row(0).unwrap(), vec!["", "", "", "z"]);
}

#[test]
fn windows_1258_saves_as_1258_and_refuses_what_it_cannot_write() {
    let src = b"T\xEAn;Ghi ch\xFA\r\nAn;x\r\n".to_vec();
    let mut d = doc(&src);
    assert_eq!(d.encoding(), TextEncoding::Windows1258);
    d.set_cell(1, 1, "Tiếng Việt").unwrap();
    let out = d.save().unwrap();
    // ế = ê (0xEA) + acute (0xEC); ệ = ê + dot below (0xF2): Windows-1258's own spelling.
    assert_eq!(out, b"T\xEAn;Ghi ch\xFA\r\nAn;Ti\xEA\xECng Vi\xEA\xF2t\r\n");
    assert_eq!(decode_text(out), "Tên;Ghi chú\r\nAn;Tiếng Việt\r\n");
    d.set_cell(1, 0, "中").unwrap();
    assert_eq!(
        d.save(),
        Err(EditError::Unencodable {
            ch: '中',
            row: Some(1),
            col: Some(0)
        })
    );
    // The host may write UTF-8 with a BOM instead.
    let out = d.save_with(&SaveOptions::utf8_bom()).unwrap();
    assert_eq!(utf8(out), "\u{feff}Tên;Ghi chú\r\n中;Tiếng Việt\r\n");
    assert_eq!(EditError::OutOfRange.code(), "delimited_out_of_range");
}

#[test]
fn utf16_and_bom_choices_round_trip() {
    let src: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(
            "a\tb\r\n1\t2\r\n"
                .encode_utf16()
                .flat_map(|u| u.to_le_bytes()),
        )
        .collect();
    let mut d = DelimitedDoc::open(src, &ViewOptions::named("x.tsv"));
    assert_eq!(
        (d.encoding(), d.bom(), d.delimiter()),
        (TextEncoding::Utf16Le, true, '\t')
    );
    d.set_cell(1, 1, "Số").unwrap();
    let out = d.save().unwrap();
    let back = decode(out);
    assert_eq!(
        (back.text.as_str(), back.encoding, back.bom),
        ("a\tb\r\n1\tSố\r\n", TextEncoding::Utf16Le, true)
    );
    let be = d
        .save_with(&SaveOptions::default().with_encoding(TextEncoding::Utf16Be))
        .unwrap();
    assert_eq!(&be[..2], &[0xFE, 0xFF]);
    let plain = d
        .save_with(
            &SaveOptions::default()
                .with_encoding(TextEncoding::Utf8)
                .with_bom(false),
        )
        .unwrap();
    assert_eq!(utf8(plain), "a\tb\r\n1\tSố\r\n");
    // UTF-8 to Windows-1258 on request.
    let cp = d
        .save_with(&SaveOptions::default().with_encoding(TextEncoding::Windows1258))
        .unwrap();
    assert_eq!(cp, b"a\tb\r\n1\tS\xF4\xEC\r\n");
}

#[test]
fn a_one_cell_edit_of_a_large_file_parses_one_record() {
    let mut src = String::new();
    for i in 0..200_000 {
        src.push_str(&format!("{i},\"dòng {i}\",x\n"));
    }
    let mut d = doc(src.as_bytes());
    d.set_cell(150_000, 2, "y").unwrap();
    assert_eq!(
        d.edited_len(),
        1,
        "only the edited record is parsed and kept"
    );
    let out = d.save().unwrap();
    let expect = src.replace("150000,\"dòng 150000\",x\n", "150000,\"dòng 150000\",y\n");
    assert_eq!(utf8(out), expect);
}

/// A cell that is written leaves the bytes of its neighbours, also bytes that are no character.
#[test]
fn the_other_fields_of_an_edited_record_keep_their_bytes() {
    let edited = |bytes: &[u8], encoding| {
        let opts = ViewOptions::named("a.csv").with_encoding(encoding);
        let mut doc = DelimitedDoc::open(bytes.to_vec(), &opts);
        doc.set_cell(0, 1, "x").unwrap();
        doc.save().unwrap()
    };
    // Cut-off UTF-8, a tone before a tone that composes the other way round, half a character.
    let cases: [(&[u8], TextEncoding, &[u8]); 3] = [
        (b"a\xC3,b,c\xFF\n", TextEncoding::Utf8, b"a\xC3,x,c\xFF\n"),
        (b"\xFC\xF2,b\n", TextEncoding::Windows1258, b"\xFC\xF2,x\n"),
        (b"\x81,b\n", TextEncoding::ShiftJis, b"\x81,x\n"),
    ];
    for (file, encoding, want) in cases {
        assert_eq!(edited(file, encoding), want, "{encoding:?}");
    }
}

#[test]
fn a_letter_with_two_marks_is_written_whichever_comes_first() {
    let mut doc = DelimitedDoc::open(
        b"\xE0\n".to_vec(),
        &ViewOptions::named("a.csv").with_encoding(TextEncoding::Windows1258),
    );
    doc.set_cell(0, 0, "\u{1EE5}\u{308}").unwrap();
    assert_eq!(doc.save().unwrap(), b"\xFC\xF2\n");
}

#[test]
fn what_is_written_after_a_quote_that_never_closes_stays_out_of_it() {
    let mut doc = DelimitedDoc::open(b"1\n\"open".to_vec(), &ViewOptions::named("a.csv"));
    assert_eq!(doc.save().unwrap(), b"1\n\"open");
    doc.set_cell(2, 0, "next").unwrap();
    assert_eq!(doc.save().unwrap(), b"1\n\"open\"\nnext");
    doc.set_cell(1, 1, "beside").unwrap();
    assert_eq!(doc.save().unwrap(), b"1\n\"open\",beside\nnext");
}

/// In GB18030 `\xBB|` is one character.
#[test]
fn a_delimiter_does_not_complete_half_a_character() {
    let opts = ViewOptions::named("a.csv").with_encoding(TextEncoding::Gb18030);
    let mut doc = DelimitedDoc::open(b"a|b\xBB\n".to_vec(), &opts.with_delimiter('|'));
    doc.set_cell(0, 2, "c").unwrap();
    let e = doc.save().unwrap_err();
    assert!(
        matches!(
            e,
            EditError::Unencodable {
                row: Some(0),
                col: Some(1),
                ..
            }
        ),
        "{e}"
    );
    doc.set_cell(0, 1, "b").unwrap();
    assert_eq!(doc.save().unwrap(), b"a|b|c\n");
}

/// Files that end some lines with `\r` and some with `\n`.
#[test]
fn an_empty_row_after_a_lone_cr_is_not_lost() {
    let mut doc = DelimitedDoc::open(b"a\nb\rc\nd\n".to_vec(), &ViewOptions::named("a.csv"));
    doc.set_cell(2, 0, "").unwrap();
    let saved = doc.save().unwrap();
    assert_eq!(saved, b"a\nb\r\n\nd\n");
    let read = DelimitedDoc::open(saved, &ViewOptions::named("a.csv"));
    assert_eq!(
        (read.row_count(), read.cell(3, 0).as_deref()),
        (4, Some("d"))
    );
}

/// A file of that line alone: a row written behind it is not part of it.
#[test]
fn a_sep_line_without_an_end_gets_one() {
    for (file, saved) in [
        ("sep=;", "sep=;\r\n\r\n;x\r\n"),
        ("sep=;\n", "sep=;\n\n;x\n"),
    ] {
        let opts = ViewOptions::named("a.csv");
        let mut doc = DelimitedDoc::open(file.as_bytes().to_vec(), &opts);
        assert_eq!(doc.save().unwrap(), file.as_bytes(), "no change");
        doc.set_cell(1, 1, "x").unwrap();
        let bytes = doc.save().unwrap();
        assert_eq!(
            bytes.escape_ascii().to_string(),
            saved.escape_default().to_string()
        );
        let read = DelimitedDoc::open(bytes, &opts);
        assert_eq!(read.cell(1, 1).as_deref(), Some("x"));
    }
}

/// What the document at `file` is saved as after `edit`, and that it reads back the same.
fn saved_and_read(file: &str, edit: impl Fn(&mut DelimitedDoc)) -> String {
    let opts = ViewOptions::named("a.csv");
    let mut doc = DelimitedDoc::open(file.as_bytes().to_vec(), &opts);
    edit(&mut doc);
    let saved = doc.save().unwrap();
    let read = DelimitedDoc::open(saved.clone(), &opts);
    assert_eq!(read.delimiter(), doc.delimiter(), "the delimiter");
    for row in 0..doc.row_count().max(read.row_count()) {
        for col in 0..4 {
            assert_eq!(read.cell(row, col), doc.cell(row, col), "{row}, {col}");
        }
    }
    String::from_utf8(saved).unwrap()
}

/// The first line tells the delimiter to whoever opens the file next.
#[test]
fn a_typed_title_does_not_change_the_delimiter() {
    let typed =
        |text: &'static str| move |doc: &mut DelimitedDoc| doc.set_cell(0, 0, text).unwrap();
    assert_eq!(
        saved_and_read("Total;Date\n1,5;2\n", typed("Total, VND, 2026")),
        "\"Total, VND, 2026\";Date\n1,5;2\n"
    );
    assert_eq!(
        saved_and_read("a,b\n1,2\n", typed("x;y;z")),
        "\"x;y;z\",b\n1,2\n"
    );
    // Nothing to mistake: no quotes.
    assert_eq!(
        saved_and_read("a;b;c\n1;2;3\n", typed("1,5")),
        "1,5;b;c\n1;2;3\n"
    );
}

#[test]
fn a_first_row_that_reads_as_a_sep_line_stays_a_row() {
    let typed = |doc: &mut DelimitedDoc| doc.set_cell(0, 0, "sep=;").unwrap();
    assert_eq!(saved_and_read("a\nb\n", typed), "sep=,\n\"sep=;\"\nb\n");
    // The quote is closed when a row follows.
    let below = |doc: &mut DelimitedDoc| doc.set_cell(1, 0, "b").unwrap();
    assert_eq!(saved_and_read("\"sep=;", below), "sep=,\r\n\"sep=;\"\r\nb");
}
