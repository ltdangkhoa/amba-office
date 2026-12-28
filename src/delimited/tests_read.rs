//! What a field is, which encoding and delimiter a file has, and what is cut of a hostile one.

use super::*;
use crate::xlsx::tile_codec::decode_tile;

fn rows(text: &str, delim: char) -> Vec<Vec<String>> {
    Records::new(text, delim).collect()
}

#[test]
fn a_quote_inside_a_field_is_a_character() {
    let text = "5\" pipe,x\nsay \"a,b\",c\n \"q,r\" ,s\n\"a\"b\"c,d";
    let want: [&[&str]; 4] = [
        &["5\" pipe", "x"],
        &["say \"a", "b\"", "c"],
        &["q,r", "s"],
        &["ab\"c", "d"],
    ];
    assert_eq!(rows(text, ','), want);
    // The editor reads the same, and leaves the quotes of the fields beside the one it writes.
    let mut doc = DelimitedDoc::open(text.into(), &ViewOptions::default());
    for (r, want) in want.iter().enumerate() {
        assert_eq!(doc.row(r as u32).unwrap(), *want);
    }
    doc.set_cell(0, 1, "7\" pipe").unwrap();
    let out = String::from_utf8(doc.save().unwrap()).unwrap();
    assert!(out.starts_with("5\" pipe,\"7\"\" pipe\"\nsay"), "{out}");
    assert_eq!(rows(&out, ',')[0], ["5\" pipe", "7\" pipe"]);
}

#[test]
fn spaces_are_kept_when_asked_for() {
    let text = "  a ,\" b \" ,c\n";
    assert_eq!(rows(text, ','), [["a", "b", "c"]]);
    let opts = ViewOptions::default().with_keep_spaces(true);
    let view = DelimitedView::open(text.into(), &opts);
    let cells = |c| view.cell(0, c).unwrap();
    assert_eq!([cells(0), cells(1), cells(2)], ["  a ", " b ", "c"]);
    let mut doc = DelimitedDoc::open(text.into(), &opts);
    doc.set_cell(0, 2, " d").unwrap();
    assert_eq!(doc.save().unwrap(), b"  a ,\" b \" , d\n");
    assert_eq!(doc.cell(0, 0).as_deref(), Some("  a "));
}

#[test]
fn the_delimiter_is_looked_for_outside_quotes_and_below_a_title() {
    for (text, want) in [
        ("\"a,b,c\";d\n1;2", ';'),
        ("\"a \"\"x,y,z\"\" ,\";d\n", ';'),
        ("Report of May\n\nid;name\n1;An\n", ';'),
        ("5\" a;b\n", ';'),
        ("one\ntwo\n", ','),
        ("\"never closed; ; ;", ','),
    ] {
        assert_eq!(detect_delimiter(text), want, "{text:?}");
    }
    let late = format!("{}a;b\n", "x\n".repeat(30));
    assert_eq!(
        detect_delimiter(&late),
        ',',
        "only the first lines are looked at"
    );
}

#[test]
fn a_line_that_names_the_delimiter_is_no_row_and_stays() {
    for (line, delim) in [("sep=;\r\n", ';'), ("\"sep=|\"\n", '|'), ("SEP=\t\n", '\t')] {
        let text = format!("{line}a{delim}b,c\n1{delim}2\n");
        let view = DelimitedView::open(text.clone().into(), &ViewOptions::named("x.csv"));
        assert_eq!((view.delimiter(), view.row_count()), (delim, 2));
        assert_eq!(view.cell(0, 1).as_deref(), Some("b,c"));
        let head = DelimitedView::head(text.as_bytes(), &ViewOptions::default(), 1);
        assert_eq!(head.cell(1, 0).as_deref(), Some("1"));
        let mut doc = DelimitedDoc::open(text.clone().into(), &ViewOptions::default());
        assert_eq!(doc.save().unwrap(), text.as_bytes());
        doc.insert_rows(0, 1).unwrap();
        doc.set_cell(0, 0, "new").unwrap();
        let out = String::from_utf8(doc.save().unwrap()).unwrap();
        assert!(out.starts_with(&format!("{line}new")), "{out}");
    }
    for text in ["sep=", "sep=ab\n1", "sep=1\n", "separate;x\n"] {
        let view = DelimitedView::open(text.into(), &ViewOptions::default());
        assert_eq!(view.cell(0, 0).as_deref(), text.split([';', '\n']).next());
    }
}

#[test]
fn every_encoding_is_read_when_named_and_written_back() {
    let words = [
        (TextEncoding::Utf8, "né"),
        (TextEncoding::Utf16Le, "né"),
        (TextEncoding::Utf16Be, "né"),
        (TextEncoding::Windows1252, "né"),
        (TextEncoding::Windows1258, "Tiếng"),
        (TextEncoding::ShiftJis, "東京ｱ"),
        (TextEncoding::EucKr, "서울"),
        (TextEncoding::Gb18030, "北京𠀀"),
    ];
    assert_eq!(words.map(|w| w.0).len(), TextEncoding::ALL.len());
    for (enc, word) in words {
        assert_eq!(
            TextEncoding::from_name(&enc.name().to_uppercase()),
            Some(enc)
        );
        let mut bytes = Vec::new();
        enc.encode_into(&format!("a,{word}\n1,2\n"), &mut bytes)
            .unwrap();
        let opts = ViewOptions::default().with_encoding(enc);
        let view = DelimitedView::open(bytes.clone(), &opts);
        assert_eq!((view.encoding(), view.bom()), (enc, false));
        assert_eq!(view.cell(0, 1).as_deref(), Some(word));
        let head = DelimitedView::head(&bytes, &opts, 1);
        assert_eq!(head.cell(0, 1).as_deref(), Some(word));
        let mut doc = DelimitedDoc::open(bytes.clone(), &opts);
        assert_eq!(doc.save().unwrap(), bytes, "{enc:?}");
        doc.set_cell(1, 1, word).unwrap();
        let mut want = Vec::new();
        enc.encode_into(&format!("a,{word}\n1,{word}\n"), &mut want)
            .unwrap();
        assert_eq!(doc.save().unwrap(), want, "{enc:?}");
        // To another encoding and back.
        let utf8 = doc.save_with(&SaveOptions::utf8_bom()).unwrap();
        assert_eq!(decode(utf8).text, format!("a,{word}\n1,{word}\n"));
    }
    assert_eq!(TextEncoding::from_name("latin"), None);
}

#[test]
fn a_file_that_is_not_utf8_is_read_in_the_encoding_of_the_language() {
    let mut bytes = Vec::new();
    TextEncoding::ShiftJis
        .encode_into("東京,1\n", &mut bytes)
        .unwrap();
    let opts = ViewOptions::default().with_legacy_encoding(TextEncoding::ShiftJis);
    let view = DelimitedView::open(bytes, &opts);
    assert_eq!(view.encoding(), TextEncoding::ShiftJis);
    assert_eq!(view.cell(0, 0).as_deref(), Some("東京"));
    let view = DelimitedView::open("東京,1\n".into(), &opts);
    assert_eq!(view.encoding(), TextEncoding::Utf8);
}

#[test]
fn a_second_byte_that_looks_like_the_delimiter_is_none() {
    // "ポ" in Shift_JIS ends with the byte of "|".
    let bytes = b"\x83|a|b\n1|2\n".to_vec();
    let opts = ViewOptions::default()
        .with_encoding(TextEncoding::ShiftJis)
        .with_delimiter('|');
    let view = DelimitedView::open(bytes.clone(), &opts);
    assert_eq!(view.cell(0, 0).as_deref(), Some("ポa"));
    let mut doc = DelimitedDoc::open(bytes, &opts);
    assert_eq!(doc.row(0).unwrap(), ["ポa", "b"]);
    doc.set_cell(0, 1, "c").unwrap();
    assert_eq!(doc.save().unwrap(), b"\x83|a|c\n1|2\n");
}

#[test]
fn a_character_the_encoding_lacks_is_refused_with_its_place() {
    for (enc, ch) in [
        (TextEncoding::Windows1252, 'ế'),
        (TextEncoding::ShiftJis, '€'),
        // Written as a backslash it would read back as one.
        (TextEncoding::ShiftJis, '¥'),
        (TextEncoding::EucKr, 'ế'),
    ] {
        let opts = ViewOptions::default().with_encoding(enc);
        let mut doc = DelimitedDoc::open(b"a,b\n".to_vec(), &opts);
        doc.set_cell(0, 1, &format!("x{ch}y")).unwrap();
        let error = EditError::Unencodable {
            ch,
            row: Some(0),
            col: Some(1),
        };
        assert_eq!(doc.save(), Err(error));
    }
}

#[test]
fn what_is_cut_of_a_field_or_a_record_is_not_lost() {
    let long = "é".repeat(MAX_FIELD_BYTES);
    let text = format!("{long},x\n{}\n", ",".repeat(20_000));
    let view = DelimitedView::open(
        format!("{text}{},y\n", ",".repeat(20_000)).into(),
        &ViewOptions::default(),
    );
    assert!(view.cuts_columns());
    assert_eq!(
        (view.col_count(), view.layout().last_col),
        (MAX_COLS, Some(MAX_COLS - 1))
    );
    let tile = decode_tile(&view.tile(0..3, 0..2)).unwrap();
    assert_eq!(tile.cells[0].text.as_ref().unwrap().len(), MAX_FIELD_BYTES);
    assert_eq!(tile.cells[1].text.as_deref(), Some("x"));
    let mut doc = DelimitedDoc::open(text.clone().into(), &ViewOptions::default());
    assert_eq!(doc.set_cell(0, 0, "short"), Err(EditError::TooLong));
    assert_eq!(doc.save().unwrap(), text.as_bytes());
    doc.set_cell(0, 1, "z").unwrap();
    assert!(doc
        .save()
        .unwrap()
        .starts_with(format!("{long},z\n,,").as_bytes()));
}

#[test]
fn a_read_that_is_given_up_ends_early() {
    let cancel = crate::preview::Cancel::new();
    cancel.cancel();
    let stop = crate::stop::Stop::new().with_cancel(cancel);
    let text = "a,b\n".repeat(10_000);
    let read = stop.run(|| DelimitedView::open(text.into(), &ViewOptions::default()));
    assert!(read.is_err());
}
