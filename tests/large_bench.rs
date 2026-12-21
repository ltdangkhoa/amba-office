//! Large-sheet benches (epic X5): time and peak heap of the paths a grid host takes to its
//! first layout and first tile, on synthetic sheets of `AMBA_BENCH_ROWS` rows (default
//! 200 000) × `AMBA_BENCH_COLS` columns (default 20), generated in memory.
//!
//! ```text
//! cargo test --features test-support --test large_bench -- --ignored --nocapture
//! AMBA_BENCH_ROWS=1000000 AMBA_BENCH_MODES=numeric cargo test --features test-support \
//!     --test large_bench -- --ignored --nocapture
//! ```
//!
//! `large_find_bench` times find, workbook find and range stats on a whole sheet (X5 P3):
//! `cargo test --features test-support --test large_bench large_find_bench -- --ignored
//! --nocapture`. Find runs on worker threads, which contend on this file's allocation
//! counters; `AMBA_BENCH_UNCOUNTED_FIND=1` stops counting once the sheet is read.
//!
//! `styled_blanks_bench` reads a sheet of `AMBA_BENCH_ROWS` rows (default 900) ×
//! `AMBA_BENCH_COLS` cells (default 16 379) that are styled blanks past the first 23 columns
//! (`corpus::styled_blanks_book`): `cargo test --features test-support --test large_bench
//! styled_blanks_bench -- --ignored --nocapture`.
//!
//! `AMBA_BENCH_MODES` is a comma list of `numeric`, `sst`, `mixed`, `filtered` (default: all).
//! This file is its own test binary, so the counting allocator below wraps the system
//! allocator for these benches only. `peak` is the highest live heap above the level at the
//! start of the step; the workbook bytes, held by the caller, are not counted.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use amba_office::numfmt::Locale;
use amba_office::preview::{Document, Limits};
use amba_office::xlsx::tile_codec::encode_tile;
use amba_office::xlsx::view::corpus::{large_book, styled_blanks_book, LargeMode};
use amba_office::xlsx::view::{sheet_layout, ViewWorkbook};

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// Off: allocations are not counted (`AMBA_BENCH_UNCOUNTED_FIND=1` turns counting off while
/// find runs, so its worker threads do not contend on these counters; peaks then read 0).
static COUNTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn grew(by: usize) {
    if !COUNTING.load(Relaxed) {
        return;
    }
    let now = CURRENT.fetch_add(by, Relaxed) + by;
    PEAK.fetch_max(now, Relaxed);
}

// SAFETY: every call is forwarded to `System` unchanged; the counters only observe sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        if COUNTING.load(Relaxed) {
            CURRENT.fetch_sub(layout.size(), Relaxed);
        }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            let old = layout.size();
            if new_size >= old {
                grew(new_size - old);
            } else if COUNTING.load(Relaxed) {
                CURRENT.fetch_sub(old - new_size, Relaxed);
            }
        }
        p
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Time and peak heap since `start`.
struct Probe {
    level: usize,
    t: Instant,
}

impl Probe {
    fn start() -> Probe {
        let level = CURRENT.load(Relaxed);
        PEAK.store(level, Relaxed);
        Probe {
            level,
            t: Instant::now(),
        }
    }

    fn line(&self, what: &str) -> String {
        format!(
            "  {what:<34} {:>9.1} ms  peak {:>7.1} MB  held {:>7.1} MB",
            self.t.elapsed().as_secs_f64() * 1000.0,
            PEAK.load(Relaxed).saturating_sub(self.level) as f64 / 1_048_576.0,
            CURRENT.load(Relaxed).saturating_sub(self.level) as f64 / 1_048_576.0,
        )
    }
}

fn env_num(name: &str, default: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.replace('_', "").parse().ok())
        .unwrap_or(default)
}

fn modes() -> Vec<(&'static str, LargeMode)> {
    let all = [
        ("numeric", LargeMode::Numeric),
        ("sst", LargeMode::SstHeavy),
        ("mixed", LargeMode::Mixed),
        ("filtered", LargeMode::Filtered),
    ];
    let pick = std::env::var("AMBA_BENCH_MODES").unwrap_or_default();
    all.into_iter()
        .filter(|(n, _)| pick.is_empty() || pick.split(',').any(|p| p.trim() == *n))
        .collect()
}

/// The path a host on `ViewWorkbook` takes: open, the whole sheet, its layout, the first
/// tile (what the grid waits for before it paints).
fn full_path(bytes: Vec<u8>, cols: u32) {
    let p = Probe::start();
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    eprintln!("{}", p.line("view open"));
    let sheet = wb.sheet_at(0).unwrap();
    eprintln!("{}", p.line("view full read (sheet_at)"));
    let layout = sheet_layout(&sheet);
    eprintln!("{}", p.line("view first layout (full)"));
    let table = wb.style_table(Locale::EnUs).unwrap();
    let tile = encode_tile(&sheet, &table, 0, 0..100, 0..cols.min(30));
    eprintln!(
        "{}  ({} cells, {} row runs, tile {} B)",
        p.line("view first tile (full)"),
        sheet.cell_count(),
        layout.rows.len(),
        tile.len()
    );
}

/// The head-first path of `ViewWorkbook`: `sheet_head` for the first layout and tile.
fn head_path(bytes: Vec<u8>, cols: u32) {
    let p = Probe::start();
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let head = wb.sheet_head(0, 2_048).unwrap();
    let layout = head.layout();
    eprintln!(
        "{}  (complete {}, rows read {:?})",
        p.line("view first layout (sheet_head)"),
        layout.complete,
        layout.rows_read
    );
    let table = wb.style_table(Locale::EnUs).unwrap();
    encode_tile(&head.sheet, &table, 0, 0..100, 0..cols.min(30));
    eprintln!("{}", p.line("view first tile (sheet_head)"));
}

/// The head-first path of `preview::Document`: layout and first tile from the head, then
/// the whole sheet.
fn preview_path(bytes: &[u8], cols: u32) {
    let p = Probe::start();
    let limits = Limits::page();
    let mut doc = Document::open(bytes, Some("large.xlsx"), &limits).unwrap();
    let layout = doc.sheet_layout(0).unwrap();
    eprintln!(
        "{}  (complete {}, rows read {:?})",
        p.line("preview first layout (head)"),
        layout.complete,
        layout.rows_read
    );
    doc.sheet_tile(0, 0..100, 0..cols.min(30)).unwrap();
    eprintln!("{}", p.line("preview first tile (head)"));
    doc.sheet_complete(0).unwrap();
    eprintln!("{}", p.line("preview sheet_complete"));
}

#[test]
#[ignore]
fn large_sheet_bench() {
    let rows = env_num("AMBA_BENCH_ROWS", 200_000);
    let cols = env_num("AMBA_BENCH_COLS", 20);
    for (name, mode) in modes() {
        let t = Instant::now();
        let bytes = large_book(rows, cols, mode);
        eprintln!(
            "large bench {name}: {rows} rows × {cols} cols, {:.1} MB zipped (generated in {:.2?}), {}",
            bytes.len() as f64 / 1_048_576.0,
            t.elapsed(),
            if cfg!(debug_assertions) {
                "debug assertions on"
            } else {
                "optimised"
            }
        );
        preview_path(&bytes, cols);
        head_path(bytes.clone(), cols);
        full_path(bytes, cols);
    }
}

/// Find on a whole sheet: each query once cold and once again, then how fast a cancel stops
/// a running find. Queries match rarely, so the whole sheet is searched.
fn find_path(bytes: &[u8]) {
    use amba_office::preview::{Cancel, FindOptions};
    let limits = Limits::page();
    let mut doc = Document::open(bytes, Some("large.xlsx"), &limits).unwrap();
    let p = Probe::start();
    doc.sheet_complete(0).unwrap();
    eprintln!("{}", p.line("find setup (sheet_complete)"));
    if std::env::var("AMBA_BENCH_UNCOUNTED_FIND").is_ok_and(|v| v == "1") {
        // Allocations made from here on (and freed later) are not counted: CURRENT may drift.
        COUNTING.store(false, Relaxed);
        eprintln!("  (allocations not counted from here: peaks read 0)");
    }
    let queries = ["zzz", "12345.6", "mục 0001234"];
    for q in queries {
        for pass in ["cold", "again"] {
            let p = Probe::start();
            let m = doc.sheet_find(0, q, FindOptions::default()).unwrap();
            eprintln!(
                "{}  ({} hits{})",
                p.line(&format!("find {q:?} {pass}")),
                m.cells.len(),
                if m.truncated { ", truncated" } else { "" }
            );
        }
    }
    // A different query on the same sheet (warm caches), one thread, the first page.
    for (q, opts, what) in [
        ("99999.9", FindOptions::default(), "new query"),
        (
            "88888.8",
            FindOptions::default().with_threads(1),
            "new query, 1 thread",
        ),
    ] {
        let p = Probe::start();
        let m = doc.sheet_find(0, q, opts).unwrap();
        eprintln!(
            "{}  ({} hits)",
            p.line(&format!("find {q:?} {what}")),
            m.cells.len()
        );
    }
    let p = Probe::start();
    let page = doc
        .sheet_find_page(0, "1", FindOptions::default(), (0, 0), 100)
        .unwrap();
    eprintln!(
        "{}  ({} hits, next {:?})",
        p.line("find page \"1\" (100)"),
        page.cells.len(),
        page.next
    );
    let p = Probe::start();
    let w = doc.workbook_find("zzz", FindOptions::default()).unwrap();
    eprintln!(
        "{}  ({} hits)",
        p.line("workbook_find \"zzz\""),
        w.cells.len()
    );
    // Range stats: column A whole, then the whole sheet.
    for a1 in ["A1:A1048576", "A1:XFD1048576"] {
        let range = amba_office::preview::CellRange::parse(a1).unwrap();
        let p = Probe::start();
        let json = doc.sheet_stats(0, range).unwrap();
        eprintln!(
            "{}  {}",
            p.line(&format!("sheet_stats {a1}")),
            &json[..json.len().min(90)]
        );
    }
    // A query not searched yet, cancelled 10 ms in.
    let cancel = Cancel::new();
    doc.set_cancel(Some(&cancel));
    let c2 = cancel.clone();
    let at = std::sync::Arc::new(std::sync::Mutex::new(None));
    let at2 = at.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(10));
        *at2.lock().unwrap() = Some(Instant::now());
        c2.cancel();
    });
    let r = doc.sheet_find(
        0,
        "77777.7",
        FindOptions::default().with_case_sensitive(true),
    );
    let end = Instant::now();
    t.join().unwrap();
    let stopped = at.lock().unwrap().map(|a| end.saturating_duration_since(a));
    eprintln!(
        "  find cancelled 10 ms in: {} ; stop latency {:?}",
        if r.is_err() {
            "stopped"
        } else {
            "finished first"
        },
        stopped
    );
    doc.set_cancel(None);
    drop(doc);
    COUNTING.store(true, Relaxed);
}

#[test]
#[ignore]
fn large_find_bench() {
    let rows = env_num("AMBA_BENCH_ROWS", 200_000);
    let cols = env_num("AMBA_BENCH_COLS", 20);
    for (name, mode) in modes() {
        let bytes = large_book(rows, cols, mode);
        eprintln!(
            "large find bench {name}: {rows} rows × {cols} cols, {}",
            if cfg!(debug_assertions) {
                "debug assertions on"
            } else {
                "optimised"
            }
        );
        find_path(&bytes);
        view_find_path(bytes);
    }
}

/// Find over an open `ViewWorkbook` (`preview::ViewFinder`): the first page and the whole
/// sheet, with values, formulas and replace semantics.
fn view_find_path(bytes: Vec<u8>) {
    use amba_office::preview::{FindOptions, LookIn, ViewFinder};
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let p = Probe::start();
    let sheet = wb.sheet_at(0).unwrap();
    let table = wb.style_table(Locale::default()).unwrap();
    eprintln!("{}", p.line("view find setup (sheet_at)"));
    if std::env::var("AMBA_BENCH_UNCOUNTED_FIND").is_ok_and(|v| v == "1") {
        COUNTING.store(false, Relaxed);
    }
    let limits = Limits::default();
    let mut finder = ViewFinder::new();
    for (what, opts) in [
        ("values", FindOptions::default()),
        (
            "formulas",
            FindOptions::default().with_look_in(LookIn::Formulas),
        ),
        (
            "replace values",
            FindOptions::default().with_for_replace(true),
        ),
        (
            "replace formulas",
            FindOptions::default()
                .with_look_in(LookIn::Formulas)
                .with_for_replace(true),
        ),
    ] {
        // The first page of a common query, then a rare one over the whole sheet (cold, then
        // a second rare query with the shared strings already folded).
        for (q, limit, step) in [
            ("1", 100, "first page"),
            ("12345.6", usize::MAX, "whole sheet"),
            ("=b9", usize::MAX, "whole sheet"),
        ] {
            let p = Probe::start();
            let page = finder
                .sheet_find_page(&sheet, &table, q, opts, (0, 0), limit, &limits)
                .unwrap();
            eprintln!(
                "{}  ({} hits, next {:?})",
                p.line(&format!("view {what} {step} {q:?}")),
                page.cells.len(),
                page.next
            );
        }
    }
    drop(finder);
    COUNTING.store(true, Relaxed);
}

#[test]
#[ignore]
fn styled_blanks_bench() {
    let rows = env_num("AMBA_BENCH_ROWS", 900);
    let cols = env_num("AMBA_BENCH_COLS", 16_379);
    let t = Instant::now();
    let bytes = styled_blanks_book(rows, cols);
    eprintln!(
        "styled blanks bench: {rows} rows × {cols} cells, {:.1} MB zipped (generated in {:.2?}), {}",
        bytes.len() as f64 / 1_048_576.0,
        t.elapsed(),
        if cfg!(debug_assertions) {
            "debug assertions on"
        } else {
            "optimised"
        }
    );
    preview_path(&bytes, 30);
    head_path(bytes.clone(), 30);
    full_path(bytes.clone(), 30);
    let wb = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let layout = sheet_layout(&sheet);
    eprintln!(
        "  layout last row {:?}, last col {:?}; used {:?}; shown {:?}",
        layout.last_row,
        layout.last_col,
        sheet.used_range(),
        sheet.shown_range()
    );
    drop(sheet);
    drop(wb);
    find_path(&bytes);
}

/// A synthetic delimited file of `rows` × `cols` fields (ids, Vietnamese text, decimals, a
/// quoted field with the delimiter every 7th row), generated in memory.
fn delimited_text(rows: u32, cols: u32) -> Vec<u8> {
    let mut s = String::with_capacity(rows as usize * cols as usize * 10);
    for r in 0..rows {
        for c in 0..cols {
            if c > 0 {
                s.push(',');
            }
            match c % 4 {
                0 => s.push_str(&r.to_string()),
                1 => s.push_str("Tiếng Việt"),
                2 if r % 7 == 0 => s.push_str("\"a,b\""),
                2 => s.push_str(&format!("{}.5", r % 1000)),
                _ => s.push_str(&c.to_string()),
            }
        }
        s.push_str("\r\n");
    }
    s.into_bytes()
}

/// Delimited text (CSV) on the grid host's path: the head's first layout and tile, the whole
/// file's open and index, a tile deep in the file, a find of every match, range stats, a
/// one-cell edit saved by splicing. `AMBA_BENCH_ROWS` (default 1 000 000) ×
/// `AMBA_BENCH_COLS` (default 20): `cargo test --features test-support --test large_bench
/// delimited_bench -- --ignored --nocapture`.
#[test]
#[ignore]
fn delimited_bench() {
    use amba_office::delimited::{DelimitedDoc, DelimitedView, ViewOptions};
    use amba_office::preview::{FindOptions, ViewFinder};
    use amba_office::xlsx::view::CellRange;

    let rows = env_num("AMBA_BENCH_ROWS", 1_000_000);
    let cols = env_num("AMBA_BENCH_COLS", 20);
    let bytes = delimited_text(rows, cols);
    eprintln!(
        "delimited {rows} rows x {cols} cols, {:.1} MB",
        bytes.len() as f64 / 1_048_576.0
    );
    let opts = ViewOptions::named("large.csv");

    let p = Probe::start();
    let head = DelimitedView::head(&bytes, &opts, 2_048);
    let layout = head.head_layout();
    head.tile(0..100, 0..cols.min(30));
    eprintln!(
        "{}  (complete {}, rows read {:?})",
        p.line("head first layout + tile"),
        layout.complete,
        layout.rows_read
    );
    drop(head);

    let p = Probe::start();
    let view = DelimitedView::open(bytes.clone(), &opts);
    eprintln!("{}", p.line("open + index (whole)"));
    assert_eq!(view.row_count(), rows);
    let p = Probe::start();
    let tile = view.tile(rows / 2..rows / 2 + 100, 0..cols.min(30));
    eprintln!("{}  (tile {} B)", p.line("tile mid-file"), tile.len());

    let p = Probe::start();
    let page = ViewFinder::new()
        .delimited_find_page(
            &view,
            "việt",
            FindOptions::default(),
            (0, 0),
            usize::MAX,
            &Limits::default(),
        )
        .unwrap();
    eprintln!("{}  ({} matches)", p.line("find all"), page.cells.len());
    let p = Probe::start();
    let range = CellRange {
        first_row: 0,
        first_col: 0,
        last_row: rows,
        last_col: cols,
    };
    view.stats(range, &Limits::default()).unwrap();
    eprintln!("{}", p.line("stats (whole sheet)"));
    drop(view);

    let p = Probe::start();
    let mut doc = DelimitedDoc::open(bytes, &opts);
    doc.set_cell(rows / 2, 1, "đã sửa").unwrap();
    let out = doc.save().unwrap();
    eprintln!(
        "{}  ({} B)",
        p.line("edit one cell + save (splice)"),
        out.len()
    );
}

/// `.ods` saved in place: a one-cell edit (twin edit, save, both gates) and a no-op save of
/// an `AMBA_BENCH_ROWS` (default 100 000) × `AMBA_BENCH_COLS` (default 10) book with a
/// formula column. `cargo test --release --features test-support --test large_bench
/// ods_save_bench -- --ignored --nocapture`.
#[test]
#[ignore]
fn ods_save_bench() {
    use amba_office::edit::edit_ods_bytes;
    use amba_office::ods::test_writer::{content, ods};
    use amba_office::xlsx::ops::Op;

    let rows = env_num("AMBA_BENCH_ROWS", 100_000);
    let cols = env_num("AMBA_BENCH_COLS", 10);
    let mut tables = String::from(r#"<table:table table:name="S">"#);
    for r in 0..rows {
        tables.push_str("<table:table-row>");
        for c in 0..cols {
            if c + 1 == cols {
                tables.push_str(&format!(
                    r#"<table:table-cell table:formula="of:=[.A{n}]*2" office:value-type="float" office:value="{v}"><text:p>{v}</text:p></table:table-cell>"#,
                    n = r + 1,
                    v = r * 2
                ));
            } else if c % 2 == 0 {
                tables.push_str(&format!(
                    r#"<table:table-cell office:value-type="float" office:value="{r}"><text:p>{r}</text:p></table:table-cell>"#
                ));
            } else {
                tables.push_str(&format!(
                    r#"<table:table-cell office:value-type="string"><text:p>việt {r} {c}</text:p></table:table-cell>"#
                ));
            }
        }
        tables.push_str("</table:table-row>");
    }
    tables.push_str("</table:table>");
    let bytes = ods(&content("", &tables));
    drop(tables);
    eprintln!(
        "ods {rows} rows x {cols} cols, {:.1} MB",
        bytes.len() as f64 / 1_048_576.0
    );

    if std::env::var("AMBA_BENCH_PHASES").is_ok() {
        let op: Vec<Op> = serde_json::from_str(
            r#"[{"op":"set_cells","sheet":"S","cells":[{"cell":"B5","value":"x"}]}]"#,
        )
        .unwrap();
        // The cell splice (`edit_ods_bytes`), then the engine and full OOXML gate (a hook).
        let fast = edit_ods_bytes(&bytes, &op).unwrap();
        let engine = amba_office::edit::edit_ods_with(&bytes, &op, |_| Ok(()), |_| {}).unwrap();
        for (path, e) in [("splice", &fast), ("engine", &engine)] {
            for (phase, ms) in &e.timings {
                eprintln!("  {path:<7} {phase:<14} {ms:>9.1} ms");
            }
        }
    }
    let p = Probe::start();
    let noop = edit_ods_bytes(&bytes, &[]).unwrap();
    eprintln!("{}  ({} B)", p.line("no-op save + gates"), noop.bytes.len());

    let op: Vec<Op> = serde_json::from_str(&format!(
        r#"[{{"op":"set_cells","sheet":"S","cells":[{{"cell":"B{}","value":"đã sửa"}}]}}]"#,
        rows / 2
    ))
    .unwrap();
    let p = Probe::start();
    let out = edit_ods_bytes(&bytes, &op).unwrap();
    eprintln!(
        "{}  ({} B, {} cell)",
        p.line("edit one cell + save + gates"),
        out.bytes.len(),
        out.report.cells_written
    );
    let op: Vec<Op> = serde_json::from_str(
        r#"[{"op":"set_cells","sheet":"S","cells":[{"cell":"A2","value":7}]}]"#,
    )
    .unwrap();
    let p = Probe::start();
    let out = edit_ods_bytes(&bytes, &op).unwrap();
    eprintln!(
        "{}  ({} formula(s) recached)",
        p.line("edit one input cell (recalc) + save + gates"),
        out.report.formulas_recached
    );
}
