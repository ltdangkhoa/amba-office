//! A prefetched sheet past the document's cell budget: its layout is kept, its cells are not,
//! and its first tile still comes from a head read, never a whole read.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::grid_cache::GridCache;
use super::synth::{self, ReportSheet};
use super::*;
use crate::xlsx::view::corpus::{large_book, LargeMode};
use crate::xlsx::view::{ViewSheet, ViewWorkbook};

const ROWS: u32 = 20_000;

fn open(bytes: &[u8]) -> Document {
    Document::open(bytes, Some("large.xlsx"), &Limits::page()).expect("opens")
}

/// Prefetches every sheet of `doc` and finishes each step.
fn prefetch_all(doc: &mut Document) -> Vec<FinishedSheet> {
    let mut prefetch = doc.prefetch_layouts().unwrap();
    let mut done = Vec::new();
    while let Some(step) = prefetch.run_next() {
        done.push(doc.finish_prefetched_sheet_kept(step.unwrap()).unwrap());
    }
    done
}

#[test]
fn a_prefetched_sheet_not_kept_serves_its_first_tile_from_a_head() {
    let bytes = large_book(ROWS, 4, LargeMode::Numeric);
    let want = {
        let mut fresh = open(&bytes);
        fresh.sheet_complete(0).unwrap();
        fresh.sheet_tile(0, 0..64, 0..4).unwrap()
    };

    let mut doc = open(&bytes);
    doc.grid.set_max_cells(1_000);
    let done = prefetch_all(&mut doc);
    assert_eq!(
        done,
        [FinishedSheet {
            sheet: 0,
            layout_taken: true,
            kept: false
        }]
    );
    assert!(!doc.grid.has_sheet(0));
    assert!(doc.sheet_layout(0).unwrap().complete, "the layout is kept");
    assert_eq!(doc.head_read(), None);

    let tile = doc.sheet_tile(0, 0..64, 0..4).unwrap();
    assert_eq!(tile, want);
    let (tab, rows) = doc.head_read().expect("served from a head");
    assert_eq!(tab, 0);
    assert!(
        rows < ROWS / 2,
        "a head of {rows} rows, not the whole sheet"
    );
    assert!(!doc.grid.has_sheet(0), "no whole read on a tile");
    // The layout stays the exact one.
    assert!(doc.sheet_layout(0).unwrap().complete);
}

#[test]
fn a_kept_prefetched_sheet_serves_tiles_from_the_whole_sheet() {
    let bytes = large_book(ROWS, 4, LargeMode::Numeric);
    let mut doc = open(&bytes);
    let done = prefetch_all(&mut doc);
    assert!(done[0].kept && done[0].layout_taken);
    assert!(doc.grid.has_sheet(0));
    doc.sheet_tile(0, 0..64, 0..4).unwrap();
    doc.sheet_tile(0, 10_000..10_064, 0..4).unwrap();
    assert_eq!(doc.head_read(), None, "kept: no head is read");
    // A second finish of the same sheet keeps what the document has.
    let again = doc.prefetch_layouts().unwrap();
    assert!(again.sheets().is_empty());
}

/// `large_book(ROWS, 6, Mixed)` (merged section titles, wrapped text) with what a head
/// does not see: a colour scale over column B whose highest value is in the last row, a
/// hyperlink, formulas without a cached value in the first rows, and `extra_cf` (another
/// `<cfRule>` of the scale's block).
fn rich_book(extra_cf: &str) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let plain = large_book(ROWS, 6, LargeMode::Mixed);
    let mut zip = zip::ZipArchive::new(Cursor::new(plain)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let last = ROWS + 1;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let mut body = String::new();
        f.read_to_string(&mut body).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            for r in 2..8 {
                let f = format!("<f>B{r}*2</f>");
                let at = body.find(&format!("{f}<v>")).unwrap() + f.len();
                let end = at + body[at..].find("</v>").unwrap() + "</v>".len();
                body.replace_range(at..end, "");
            }
            let cell = format!(r#"<c r="B{last}"><v>"#);
            let at = body.find(&cell).unwrap() + cell.len();
            let end = at + body[at..].find("</v>").unwrap();
            body.replace_range(at..end, "99999.5");
            let tail = format!(
                r#"<conditionalFormatting sqref="B2:B{last}"><cfRule type="colorScale" priority="1"><colorScale><cfvo type="min"/><cfvo type="max"/><color rgb="FFF8696B"/><color rgb="FF63BE7B"/></colorScale></cfRule>{extra_cf}</conditionalFormatting><hyperlinks><hyperlink ref="A3" location="'Large'!A1" display="top"/></hyperlinks></worksheet>"#
            );
            body = body.replace("</worksheet>", &tail);
        }
        out.start_file(name, opts).unwrap();
        out.write_all(body.as_bytes()).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// Tiles of `bytes`' sheet read in full, and of its head alone.
fn whole_and_head_tiles(
    bytes: &[u8],
    windows: &[(Range<u32>, Range<u32>)],
) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let mut head = open(bytes);
    let heads = windows
        .iter()
        .map(|(r, c)| head.sheet_tile(0, r.clone(), c.clone()).unwrap())
        .collect();
    let mut whole = open(bytes);
    whole.sheet_complete(0).unwrap();
    let wholes = windows
        .iter()
        .map(|(r, c)| whole.sheet_tile(0, r.clone(), c.clone()).unwrap())
        .collect();
    (wholes, heads)
}

#[test]
fn a_head_tile_of_a_sheet_not_kept_equals_the_whole_sheets_tile() {
    let bytes = rich_book("");
    let windows = [(0..64, 0..6), (64..160, 0..6)];
    let (want, plain_heads) = whole_and_head_tiles(&bytes, &windows);
    assert_ne!(want, plain_heads, "a plain head tile lacks the tail");

    let mut doc = open(&bytes);
    // A head read before the prefetch (no tail yet) is not reused after it.
    doc.sheet_tile(0, 0..64, 0..6).unwrap();
    doc.grid.set_max_cells(1_000);
    let done = prefetch_all(&mut doc);
    assert!(!done[0].kept && done[0].layout_taken);
    assert!(doc.grid.layout(0).unwrap().tail.is_some(), "a tail is kept");
    for ((r, c), want) in windows.iter().zip(&want) {
        let tile = doc.sheet_tile(0, r.clone(), c.clone()).unwrap();
        assert!(tile == *want, "tile {r:?} differs from the whole sheet's");
    }
    let (_, rows) = doc.head_read().expect("served from a head");
    assert!(rows < ROWS / 2, "a head of {rows} rows");
    assert!(!doc.grid.has_sheet(0), "no whole read on a tile");
}

#[test]
fn a_sheet_whose_formats_evaluate_formulas_is_read_in_full_for_tiles() {
    let bytes = rich_book(
        r#"<cfRule type="expression" dxfId="0" priority="2"><formula>$B$20001&gt;B2</formula></cfRule>"#,
    );
    let (want, _) = whole_and_head_tiles(&bytes, &[(0..64, 0..6)]);
    let mut doc = open(&bytes);
    doc.grid.set_max_cells(1_000);
    let done = prefetch_all(&mut doc);
    assert!(!done[0].kept);
    assert!(doc.grid.layout(0).unwrap().tail.is_none());
    assert_eq!(doc.sheet_tile(0, 0..64, 0..6).unwrap(), want[0]);
    assert_eq!(doc.head_read(), None, "read in full");
}

fn sheet(rows: u32) -> Arc<ViewSheet> {
    let wb = ViewWorkbook::from_bytes(large_book(rows, 2, LargeMode::Numeric)).unwrap();
    wb.sheet_at(0).unwrap()
}

#[test]
fn offer_sheet_drops_older_sheets_but_never_the_newest() {
    let (a, b, c, d) = (sheet(99), sheet(149), sheet(149), sheet(199));
    let (na, nb, nc, nd) = (
        a.cell_count(),
        b.cell_count(),
        c.cell_count(),
        d.cell_count(),
    );
    assert!(na > 0 && nd > nc);
    let mut grid = GridCache::default();
    grid.set_max_cells(nb + nc);
    // Nothing kept: a sheet over the budget is refused.
    assert!(!grid.offer_sheet(9, sheet(400)));
    grid.keep_sheet(0, a.clone());
    grid.keep_sheet(1, b.clone());
    assert_eq!(grid.kept_tabs(), [0, 1]);
    // C fits beside B (the sheet in use) once A is dropped.
    assert!(grid.offer_sheet(2, c.clone()));
    assert_eq!(grid.kept_tabs(), [2, 1]);
    // D does not fit beside B: refused, nothing dropped.
    assert!(nb + nd > nb + nc);
    assert!(!grid.offer_sheet(3, d));
    assert_eq!(grid.kept_tabs(), [2, 1]);
    // Kept already: reported kept, order unchanged.
    assert!(grid.offer_sheet(2, c));
    assert!(grid.offer_sheet(1, b));
    assert_eq!(grid.kept_tabs(), [2, 1]);
    // Room enough: kept as least recently used, nothing dropped.
    let mut roomy = GridCache::default();
    roomy.keep_sheet(0, a.clone());
    assert!(roomy.offer_sheet(1, sheet(149)));
    assert_eq!(roomy.kept_tabs(), [1, 0]);
}

/// First tile of a prefetched sheet the budget did not keep, on a three-sheet book with one
/// sheet over a million cells (release:
/// `cargo test --release --lib prefetch_keep_profile -- --ignored --nocapture`).
#[test]
#[ignore]
fn prefetch_keep_profile() {
    let sheets = [
        ReportSheet {
            name: "Summary",
            rows: 60,
            cols: 12,
            huge_print_area: false,
        },
        ReportSheet {
            name: "Input",
            rows: 20_000,
            cols: 60,
            huge_print_area: false,
        },
        ReportSheet {
            name: "Brands",
            rows: 400,
            cols: 20,
            huge_print_area: false,
        },
    ];
    let bytes = synth::xlsx_report(&sheets);
    let cells = ViewWorkbook::from_bytes(bytes.clone())
        .unwrap()
        .sheet_at(1)
        .unwrap()
        .cell_count();
    eprintln!("book: {} KB, input sheet {cells} cells", bytes.len() / 1024);
    let mut whole = open(&bytes);
    let t = Instant::now();
    whole.sheet_complete(1).unwrap();
    eprintln!("whole read of the input sheet: {:?}", t.elapsed());
    let mut best = Duration::MAX;
    for _ in 0..3 {
        let mut doc = open(&bytes);
        doc.sheet_complete(0).unwrap();
        doc.sheet_fonts(0).unwrap();
        // A budget below the input sheet's cells: it is not kept, as past 8M cells.
        doc.grid.set_max_cells(100_000);
        let done = prefetch_all(&mut doc);
        eprintln!("prefetched: {done:?}");
        let t = Instant::now();
        doc.sheet_tile(1, 0..64, 0..32).unwrap();
        let first = t.elapsed();
        eprintln!(
            "first tile of the input sheet: {first:?} (head {:?})",
            doc.head_read()
        );
        best = best.min(first);
    }
    eprintln!("best first tile: {best:?}");
}
