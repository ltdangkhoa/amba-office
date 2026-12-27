use super::*;
use crate::test_dir::{session, TestDir};
use crate::{SheetInfo, SheetRef, Target, TileArea};
use amba_office::numfmt::{AlignHint, Locale};
use amba_office::xlsx::tile_codec::{decode_tile, DecodedTile, DecodedValue};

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
    assert_eq!(decode_text(utf16), "Tên;Số");
    assert_eq!(decode_text("Tiếng Việt".as_bytes().to_vec()), "Tiếng Việt");
    // "Tiếng Việt" in Windows-1258: ê = 0xEA plus combining acute 0xEC; ệ = 0xEA plus dot below 0xF2.
    let cp1258 = b"Ti\xEA\xECng Vi\xEA\xF2t".to_vec();
    assert!(std::str::from_utf8(&cp1258).is_err());
    assert_eq!(decode_text(cp1258), "Tiếng Việt");
}

#[test]
fn records_follow_quotes_line_breaks_and_delimiters() {
    let text = "Mã;\"Mô tả\nhai dòng\";\"có \"\"ngoặc\"\"\"\r\n\r\nHD-01 ; x;1,5\rcuối";
    assert_eq!(delimiter_for("csv", text), ';');
    assert_eq!(delimiter_for("tsv", "a,b"), '\t');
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
fn csv_layout_and_tiles_from_the_cache() {
    let dir = TestDir::new();
    dir.file("bom.csv", b"\xEF\xBB\xBFName,Amount\nAn,1.50\n");
    dir.file(
        "vn.csv",
        b"T\xEAn;Ghi ch\xFA\nTi\xEA\xECng Vi\xEA\xF2t;\"do\xCCng 1\ndo\xCCng 2\"\n\n;007\n",
    );
    let session = session();
    let target = |name: &str| Target::without_revisions(dir.path().join(name));
    let layout = |name, sheet| -> SheetInfo { session.layout(&target(name), sheet).unwrap() };
    let tile = |name, sheet| {
        let area = TileArea {
            row: 0,
            col: 0,
            rows: 10,
            cols: 5,
        };
        decode_tile(
            &session
                .tile(&target(name), sheet, area, Locale::ViVn, None)
                .unwrap(),
        )
        .unwrap()
    };

    let l = layout("bom.csv", SheetRef::Name("Sheet 1"));
    assert_eq!(
        (
            l.sheet_names.clone(),
            l.sheet_index,
            l.layout.last_row,
            l.layout.last_col
        ),
        (vec!["Sheet 1".to_string()], 0, Some(1), Some(1))
    );
    assert_eq!(l.layout.default_col_width_px, 64);
    assert!(
        l.layout.cols.is_empty(),
        "short columns keep the 64 px default"
    );
    let t = tile("bom.csv", SheetRef::Name("Sheet 1"));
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

    let l = layout("vn.csv", SheetRef::First);
    assert_eq!((l.layout.last_row, l.layout.last_col), (Some(3), Some(1)));
    assert_eq!(l.layout.cols.len(), 1, "the long first column is widened");
    let t = tile("vn.csv", SheetRef::First);
    assert_eq!(text_at(&t, 0, 0).as_deref(), Some("Tên"));
    assert_eq!(text_at(&t, 1, 0).as_deref(), Some("Tiếng Việt"));
    assert_eq!(text_at(&t, 1, 1).as_deref(), Some("dòng 1\ndòng 2"));
    assert_eq!(text_at(&t, 2, 0), None, "a blank line is an empty row");
    assert_eq!(
        text_at(&t, 3, 1).as_deref(),
        Some("007"),
        "raw text, no number format"
    );
    assert_eq!(session.views().len(), 2);
}

#[test]
fn tiles_deep_in_a_large_file_parse_only_their_rows() {
    let mut text = String::from("id\tname\n");
    for i in 0..10_000 {
        text.push_str(&format!("{i}\tdòng {i}\n"));
    }
    let view = CsvView::from_text(text, "tsv");
    assert_eq!(view.delimiter(), '\t');
    assert_eq!(
        view.record_count() / INDEX_STRIDE + 1,
        10_001 / INDEX_STRIDE + 1
    );
    let t = decode_tile(&view.tile(9_000..9_064, 0..2)).unwrap();
    assert_eq!((t.row0, t.row_count, t.cells.len()), (9_000, 64, 128));
    assert_eq!(text_at(&t, 9_000, 1).as_deref(), Some("dòng 8999"));
    assert_eq!(text_at(&t, 9_063, 0).as_deref(), Some("9062"));
    let t = decode_tile(&view.tile(10_000..10_100, 0..2)).unwrap();
    assert_eq!(text_at(&t, 10_000, 0).as_deref(), Some("9999"));
    assert_eq!(t.cells.len(), 2);
}
