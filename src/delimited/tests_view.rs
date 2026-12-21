//! The view's head, find, stats and memory, and the preview of a delimited file.

use super::*;
use crate::preview::{Cancel, Document, Error, FindOptions, Format, Limits, LookIn, ViewFinder};
use crate::xlsx::tile_codec::decode_tile;
use crate::xlsx::view::CellRange;

/// `rows` records of `cols` fields: an id, Vietnamese text, numbers, a quoted field with the
/// delimiter in it every 7th row.
fn synth(rows: u32, cols: u32) -> String {
    let mut s = String::new();
    for r in 0..rows {
        for c in 0..cols {
            if c > 0 {
                s.push(',');
            }
            match c % 4 {
                0 => s.push_str(&r.to_string()),
                1 => s.push_str(&format!("Tiếng Việt {r}")),
                2 if r % 7 == 0 => s.push_str(&format!("\"a,{c}\"")),
                2 => s.push_str(&format!("{}.5", r % 100)),
                _ => s.push('x'),
            }
        }
        s.push('\n');
    }
    s
}

fn range(r0: u32, c0: u32, r1: u32, c1: u32) -> CellRange {
    CellRange {
        first_row: r0,
        first_col: c0,
        last_row: r1,
        last_col: c1,
    }
}

#[test]
fn a_head_shows_the_first_tiles_before_the_whole_file() {
    let text = synth(20_000, 6);
    let bytes = text.clone().into_bytes();
    let whole = DelimitedView::open(bytes.clone(), &ViewOptions::named("a.csv"));
    let head = DelimitedView::head(&bytes, &ViewOptions::named("a.csv"), 500);
    assert!(!head.complete());
    let read = head.rows_read().unwrap();
    assert!((500..20_000).contains(&read), "{read}");
    assert!(head.text().len() < text.len() / 4);
    let hl = head.head_layout();
    assert!(!hl.complete);
    assert_eq!(hl.rows_read, Some(read));
    let json = serde_json::to_string(&hl).unwrap();
    assert!(
        json.contains("\"complete\":false") && json.contains("\"rowsRead\""),
        "{json}"
    );
    assert_eq!(head.tile(0..300, 0..6), whole.tile(0..300, 0..6));
    assert_eq!(head.layout().cols, whole.layout().cols);
    assert!(whole.complete() && whole.head_layout().complete);

    // A small file: the head is the whole file.
    let small = DelimitedView::head(b"a,b\n1,2\n", &ViewOptions::default(), 500);
    assert!(small.complete());
    assert_eq!(small.layout().last_row, Some(1));

    // Windows-1258 and UTF-16 heads decode like the whole file.
    let cp: Vec<u8> = (0..3000)
        .flat_map(|i| format!("{i};Ti\u{1}ng\n").into_bytes())
        .map(|b| if b == 1 { 0xEA } else { b })
        .chain([0xFF])
        .collect();
    let (h, w) = (
        DelimitedView::head(&cp, &ViewOptions::default(), 10),
        DelimitedView::open(cp.clone(), &ViewOptions::default()),
    );
    assert_eq!(h.encoding(), TextEncoding::Windows1258);
    assert_eq!(h.tile(0..100, 0..2), w.tile(0..100, 0..2));
    let u16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(synth(5000, 3).encode_utf16().flat_map(|u| u.to_le_bytes()))
        .collect();
    let (h, w) = (
        DelimitedView::head(&u16, &ViewOptions::default(), 10),
        DelimitedView::open(u16.clone(), &ViewOptions::default()),
    );
    assert!(!h.complete());
    assert_eq!((h.encoding(), h.bom()), (TextEncoding::Utf16Le, true));
    assert_eq!(h.tile(0..150, 0..3), w.tile(0..150, 0..3));
}

#[test]
fn find_pages_through_a_delimited_view_with_the_shared_search() {
    let view = DelimitedView::open(synth(3_000, 8).into_bytes(), &ViewOptions::default());
    let limits = Limits::default();
    let mut f = ViewFinder::new();
    let opts = FindOptions::default();
    // Every field of column 1 matches, row-major with column 5.
    let all = f
        .delimited_find_page(&view, "VIỆT", opts, (0, 0), usize::MAX, &limits)
        .unwrap();
    assert_eq!(all.cells.len(), 6_000);
    assert_eq!(all.next, None);
    assert_eq!(&all.cells[..3], &[(0, 1), (0, 5), (1, 1)]);
    // Pages join up to the whole list, threads or not.
    for threads in [1, 4] {
        let mut opts = opts;
        opts.threads = threads;
        let mut from = (0, 0);
        let mut got = Vec::new();
        loop {
            let p = f
                .delimited_find_page(&view, "việt", opts, from, 1_000, &limits)
                .unwrap();
            got.extend(p.cells);
            match p.next {
                Some(n) => from = n,
                None => break,
            }
        }
        assert_eq!(got, all.cells);
    }
    // Whole cell, case and look-in.
    let mut whole = opts;
    whole.whole_cell = true;
    let p = f
        .delimited_find_page(&view, "a,2", whole, (0, 0), 10, &limits)
        .unwrap();
    assert_eq!(
        p.cells,
        vec![
            (0, 2),
            (7, 2),
            (14, 2),
            (21, 2),
            (28, 2),
            (35, 2),
            (42, 2),
            (49, 2),
            (56, 2),
            (63, 2)
        ]
    );
    let mut case = opts;
    case.case_sensitive = true;
    assert!(f
        .delimited_find_page(&view, "VIỆT", case, (0, 0), 10, &limits)
        .unwrap()
        .cells
        .is_empty());
    let mut formulas = opts;
    formulas.look_in = LookIn::Formulas;
    formulas.for_replace = true;
    let p = f
        .delimited_find_page(&view, "tiếng việt 2999", formulas, (0, 0), 10, &limits)
        .unwrap();
    assert_eq!(p.cells, vec![(2_999, 1), (2_999, 5)]);
    assert!(f
        .delimited_find_page(&view, "", opts, (0, 0), 10, &limits)
        .unwrap()
        .cells
        .is_empty());
}

#[test]
fn find_stops_on_cancel_and_deadline() {
    let view = DelimitedView::open(synth(2_000, 4).into_bytes(), &ViewOptions::default());
    let cancel = Cancel::new();
    cancel.cancel();
    let mut f = ViewFinder::new();
    let got = f.delimited_find_page(
        &view,
        "x",
        FindOptions::default(),
        (0, 0),
        10,
        &Limits::default().with_cancel(&cancel),
    );
    assert_eq!(got, Err(Error::Cancelled));
    let past = Limits::default().with_deadline(Some(std::time::Instant::now()));
    assert_eq!(
        f.delimited_find_page(&view, "x", FindOptions::default(), (0, 0), 10, &past),
        Err(Error::Timeout)
    );
    assert_eq!(view.stats(range(0, 0, 10, 3), &past), Err(Error::Timeout));
}

#[test]
fn stats_count_text_and_sum_typed_numbers() {
    let bytes = b"a;b;c\n1,5;x;TRUE\n2;;15%\n\n".to_vec();
    let text = DelimitedView::open(bytes.clone(), &ViewOptions::default());
    let limits = Limits::default();
    assert_eq!(
        text.stats(range(0, 0, 100, 100), &limits).unwrap(),
        r#"{"sum":0.0,"count":8,"numericCount":0,"average":null,"min":null,"max":null}"#
    );
    let typed = DelimitedView::open(bytes, &ViewOptions::default().with_typing(Typing::vi()));
    assert_eq!(
        typed.stats(range(1, 0, 2, 2), &limits).unwrap(),
        r#"{"sum":3.65,"count":5,"numericCount":3,"average":1.2166666666666666,"min":0.15,"max":2.0}"#
    );
    assert_eq!(
        typed.stats(range(1, 1, 1, 1), &limits).unwrap(),
        r#"{"sum":0.0,"count":1,"numericCount":0,"average":null,"min":null,"max":null}"#
    );
}

#[test]
fn memory_is_about_the_file_size() {
    let text = synth(50_000, 20);
    let len = text.len();
    let view = DelimitedView::from_text(text, "csv");
    assert_eq!(view.row_count(), 50_000);
    assert_eq!(view.col_count(), 20);
    // The text plus one mark per 64 records.
    assert_eq!(view.index_len(), 50_000 / INDEX_STRIDE + 1);
    assert!(view.text().len() == len);
}

#[test]
fn preview_opens_csv_and_tsv_by_name() {
    let csv = "Tên,Số\nAn,1.5\n\"Bình, Chi\",2\n".as_bytes();
    let mut doc = Document::open(csv, Some("bảng.csv"), &Limits::default()).unwrap();
    assert_eq!(doc.format(), Format::Csv);
    assert_eq!(doc.page_count().unwrap(), 1);
    let sheets = doc.sheets().unwrap();
    assert_eq!(sheets.len(), 1);
    let found = doc.sheet_find(0, "bình", FindOptions::default()).unwrap();
    assert_eq!(found.cells, vec![(2, 0)]);
    let tile = decode_tile(&doc.sheet_tile(0, 0..10, 0..5).unwrap()).unwrap();
    assert!(tile
        .cells
        .iter()
        .any(|c| c.text.as_deref() == Some("Bình, Chi")));
    assert_eq!(
        doc.sheet_stats(0, range(0, 0, 9, 9)).unwrap(),
        r#"{"sum":0.0,"count":6,"numericCount":0,"average":null,"min":null,"max":null}"#,
        "the preview reads fields as text, as the grid shows them"
    );
    #[cfg(feature = "fallback-fonts")]
    {
        let thumb = doc.thumbnail(128).unwrap();
        assert!(thumb.width.max(thumb.height) <= 128);
    }
    #[cfg(feature = "pdf")]
    assert!(doc.to_pdf(None).unwrap().starts_with(b"%PDF"));

    let tsv = b"a\tb\n1\t2\n";
    let mut doc = Document::open(tsv, Some("x.tab"), &Limits::default()).unwrap();
    assert_eq!(doc.format(), Format::Tsv);
    assert_eq!(
        doc.sheet_find(0, "2", FindOptions::default())
            .unwrap()
            .cells,
        vec![(1, 1)]
    );

    // The same typed errors and limits as other formats.
    assert_eq!(
        Document::open(
            csv,
            Some("a.csv"),
            &Limits::default().with_max_input_bytes(8)
        )
        .err(),
        Some(Error::TooLarge(crate::preview::Limit::InputBytes))
    );
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        Document::open(csv, Some("a.csv"), &Limits::default().with_cancel(&cancel)).err(),
        Some(Error::Cancelled)
    );
    assert_eq!(
        Document::open(csv, None, &Limits::default()).err(),
        Some(Error::Unsupported(Format::Unknown))
    );
    // A zip named .csv is read as what it is.
    let xlsx = to_xlsx(&DelimitedView::open(
        b"q\n".to_vec(),
        &ViewOptions::default(),
    ))
    .unwrap();
    assert_eq!(
        Document::open(&xlsx, Some("a.csv"), &Limits::default())
            .unwrap()
            .format(),
        Format::Xlsx
    );
}
