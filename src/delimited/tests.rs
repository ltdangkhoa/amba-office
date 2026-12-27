//! Parity with the host's own CSV reader: the same text, delimiter, records, alignment,
//! layout and tiles (each host case ported as is), and the index scanner against the record
//! parser.

use super::scan::Scan;
use super::*;
use crate::xlsx::tile_codec::{decode_tile, DecodedTile, DecodedValue};

fn text_at(t: &DecodedTile, row: u32, col: u32) -> Option<String> {
    t.cells
        .iter()
        .find(|c| c.row == row && c.col == col)
        .and_then(|c| c.text.clone())
}

#[test]
fn decodes_bom_utf16_and_windows_1258() {
    assert_eq!(decode_text(b"\xEF\xBB\xBFa,b".to_vec()), "a,b");
    let utf16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain("Tên;Số".encode_utf16().flat_map(|u| u.to_le_bytes()))
        .collect();
    assert_eq!(decode_text(utf16.clone()), "Tên;Số");
    assert_eq!(decode_text("Tiếng Việt".as_bytes().to_vec()), "Tiếng Việt");
    // "Tiếng Việt" in Windows-1258: ê = 0xEA plus combining acute 0xEC; ệ = 0xEA plus dot below 0xF2.
    let cp1258 = b"Ti\xEA\xECng Vi\xEA\xF2t".to_vec();
    assert!(std::str::from_utf8(&cp1258).is_err());
    assert_eq!(decode_text(cp1258.clone()), "Tiếng Việt");

    // The encoding and BOM found, for a save to write back.
    let d = decode(b"\xEF\xBB\xBFa,b".to_vec());
    assert_eq!(
        (d.encoding, d.bom, d.lossy),
        (TextEncoding::Utf8, true, false)
    );
    let d = decode(utf16);
    assert_eq!((d.encoding, d.bom), (TextEncoding::Utf16Le, true));
    let be: Vec<u8> = [0xFE, 0xFF]
        .into_iter()
        .chain("Số".encode_utf16().flat_map(|u| u.to_be_bytes()))
        .collect();
    let d = decode(be);
    assert_eq!(
        (d.text.as_str(), d.encoding, d.bom),
        ("Số", TextEncoding::Utf16Be, true)
    );
    let d = decode(cp1258);
    assert_eq!((d.encoding, d.bom), (TextEncoding::Windows1258, false));
    let d = decode(b"plain".to_vec());
    assert_eq!((d.encoding, d.bom), (TextEncoding::Utf8, false));
    let d = decode(b"\xEF\xBB\xBFa\xFF".to_vec());
    assert_eq!(
        (d.text.as_str(), d.lossy),
        ("a\u{FFFD}", true),
        "a BOM decides, even over bad bytes"
    );
}

#[test]
fn records_follow_quotes_line_breaks_and_delimiters() {
    let text = "Mã;\"Mô tả\nhai dòng\";\"có \"\"ngoặc\"\"\"\r\n\r\nHD-01 ; x;1,5\rcuối";
    assert_eq!(delimiter_for("csv", text), ';');
    assert_eq!(delimiter_for("tsv", "a,b"), '\t');
    assert_eq!(delimiter_for("TAB", "a,b"), '\t');
    let recs: Vec<Vec<String>> = Records::new(text, ';').collect();
    assert_eq!(
        recs,
        vec![
            vec![
                "Mã".to_string(),
                "Mô tả\nhai dòng".into(),
                "có \"ngoặc\"".into()
            ],
            vec!["".to_string()],
            vec!["HD-01".to_string(), "x".into(), "1,5".into()],
            vec!["cuối".to_string()],
        ]
    );
    assert_eq!(general_align("-12.50"), AlignHint::Right);
    assert_eq!(general_align("15%"), AlignHint::Right);
    assert_eq!(general_align("1,5"), AlignHint::Left);
    assert_eq!(general_align("inf"), AlignHint::Left);
    assert_eq!(general_align("2026-11-08"), AlignHint::Left);
}

#[test]
fn delimiter_detection_matches_the_host_rule() {
    // The host's adapter case: semicolons with quoted line breaks.
    let csv = "Mã HĐ;\"Mô tả chi tiết\nXuống dòng 2\";Giá trị\nHD-01;\"Gói phát triển\nToàn diện\";1000000";
    assert_eq!(detect_delimiter(csv), ';');
    let rows: Vec<Vec<String>> = Records::new(csv, ';').collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][0], "Mã HĐ");
    assert_eq!(rows[0][1], "Mô tả chi tiết\nXuống dòng 2");
    assert_eq!(rows[1][1], "Gói phát triển\nToàn diện");
    assert_eq!(detect_delimiter("a\tb\tc,d\n"), '\t');
    assert_eq!(detect_delimiter("a,b;c\n"), ',', "a tie is a comma");
    assert_eq!(detect_delimiter(""), ',');
    assert_eq!(
        detect_delimiter("x;y\r\n1,2,3,4"),
        ';',
        "only the first line counts"
    );
}

#[test]
fn csv_layout_and_tiles() {
    let opts = ViewOptions::named("bom.csv");
    let v = DelimitedView::open(b"\xEF\xBB\xBFName,Amount\nAn,1.50\n".to_vec(), &opts);
    let l = v.layout();
    assert_eq!((l.last_row, l.last_col), (Some(1), Some(1)));
    assert_eq!(l.default_col_width_px, 64);
    assert!(l.cols.is_empty(), "short columns keep the 64 px default");
    let t = decode_tile(&v.tile(0..10, 0..5)).unwrap();
    assert_eq!(text_at(&t, 0, 0).as_deref(), Some("Name"));
    let amount = t.cells.iter().find(|c| c.row == 1 && c.col == 1).unwrap();
    assert_eq!(
        (
            amount.value.clone(),
            amount.text.as_deref(),
            amount.flags & 0b11
        ),
        (DecodedValue::Text("1.50".into()), Some("1.50"), 1)
    );
    assert_eq!(
        t.cells
            .iter()
            .find(|c| c.row == 1 && c.col == 0)
            .unwrap()
            .flags
            & 0b11,
        0
    );

    let bytes = b"T\xEAn;Ghi ch\xFA\nTi\xEA\xECng Vi\xEA\xF2t;\"do\xCCng 1\ndo\xCCng 2\"\n\n;007\n"
        .to_vec();
    let v = DelimitedView::open(bytes.clone(), &ViewOptions::named("vn.csv"));
    assert_eq!(v.encoding(), TextEncoding::Windows1258);
    let l = v.layout();
    assert_eq!((l.last_row, l.last_col), (Some(3), Some(1)));
    assert_eq!(l.cols.len(), 1, "the long first column is widened");
    let t = decode_tile(&v.tile(0..10, 0..5)).unwrap();
    assert_eq!(text_at(&t, 0, 0).as_deref(), Some("Tên"));
    assert_eq!(text_at(&t, 1, 0).as_deref(), Some("Tiếng Việt"));
    assert_eq!(text_at(&t, 1, 1).as_deref(), Some("dòng 1\ndòng 2"));
    assert_eq!(text_at(&t, 2, 0), None, "a blank line is an empty row");
    assert_eq!(
        text_at(&t, 3, 1).as_deref(),
        Some("007"),
        "raw text, no number format"
    );

    // The host's list grid: blank records dropped, the rest keep their record numbers.
    let text = decode_text(bytes);
    let kept: Vec<(usize, Vec<String>)> = Records::new(&text, ';')
        .enumerate()
        .filter(|(_, r)| !r.iter().all(String::is_empty))
        .map(|(i, r)| (i + 1, r))
        .collect();
    assert_eq!(kept[0].1, vec!["Tên".to_string(), "Ghi chú".into()]);
    assert_eq!(kept.iter().map(|k| k.0).collect::<Vec<_>>(), vec![1, 2, 4]);
}

#[test]
fn tiles_deep_in_a_large_file_parse_only_their_rows() {
    let mut text = String::from("id\tname\n");
    for i in 0..10_000 {
        text.push_str(&format!("{i}\tdòng {i}\n"));
    }
    let view = DelimitedView::from_text(text, "tsv");
    assert_eq!(view.delimiter(), '\t');
    assert_eq!(view.index_len(), 10_001 / INDEX_STRIDE + 1);
    let t = decode_tile(&view.tile(9_000..9_064, 0..2)).unwrap();
    assert_eq!((t.row0, t.row_count, t.cells.len()), (9_000, 64, 128));
    assert_eq!(text_at(&t, 9_000, 1).as_deref(), Some("dòng 8999"));
    assert_eq!(text_at(&t, 9_063, 0).as_deref(), Some("9062"));
    let t = decode_tile(&view.tile(10_000..10_100, 0..2)).unwrap();
    assert_eq!(text_at(&t, 10_000, 0).as_deref(), Some("9999"));
    assert_eq!(t.cells.len(), 2);
}

#[test]
fn the_index_scan_finds_the_records_the_parser_reads() {
    let cases = [
        "",
        "a",
        "a\n",
        "\n",
        "\n\n",
        "\"\"",
        "\"\"\n",
        " ",
        " \n x",
        "a,b\r\nc\rd\n\r\n",
        "\"a\nb\",c\n\"x\"\"y\"",
        "a\"b,c\"d,e\nf",
        "\u{a0}, \u{2003}\n,\n,,x",
        "\"unterminated, quote\nstill",
        "x;\"y\"\"\"\";z\r",
        "Tiếng;Việt\n\"dòng\r\nhai\";3",
    ];
    for text in cases {
        for delim in [',', ';', '\t'] {
            let recs: Vec<Vec<String>> = Records::new(text, delim).collect();
            let scan: Vec<_> = Scan::new(text.as_bytes(), 0, Split::at(delim_byte(delim)))
                .values()
                .collect();
            assert_eq!(scan.len(), recs.len(), "{text:?} {delim:?}");
            for (s, r) in scan.iter().zip(&recs) {
                assert_eq!(s.fields as usize, r.len(), "{text:?}");
                assert_eq!(s.has_value, r.iter().any(|f| !f.is_empty()), "{text:?}");
                let again: Vec<Vec<String>> = Records::new(&text[s.start..s.next], delim).collect();
                assert_eq!(again.first(), Some(r), "{text:?}");
            }
        }
    }
}

#[test]
fn delimiter_override_and_names() {
    let v = DelimitedView::open(
        b"a|b,c\n1|2,3\n".to_vec(),
        &ViewOptions::default().with_delimiter('|'),
    );
    assert_eq!(v.delimiter(), '|');
    assert_eq!(v.cell(1, 1).as_deref(), Some("2,3"));
    let v = DelimitedView::open(b"a,b\n".to_vec(), &ViewOptions::named("C:\\data\\x.TSV"));
    assert_eq!(v.delimiter(), '\t');
    assert_eq!(ext_of("dir.v2/file"), "");
    assert_eq!(ext_of("a/b.Tab"), "tab");
}
