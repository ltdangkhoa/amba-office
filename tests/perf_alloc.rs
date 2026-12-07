//! Allocation benches: how many bytes the main entry points allocate, at peak and in total,
//! and what stays live afterwards.
//!
//! This file is its own test binary, so the counting allocator below wraps the system
//! allocator for these benches only; the library is not affected.
//!
//! ```text
//! cargo test --test perf_alloc -- --nocapture                # regular sizes
//! cargo test --test perf_alloc -- --ignored --nocapture      # large sizes
//! AMBA_OFFICE_ALLOC_JSON=1 cargo test --test perf_alloc -- --nocapture   # JSON lines on stdout
//! ```
//!
//! Every input is generated in memory (synthetic values only) and temporary files are deleted.
//! The regular cases have ceilings on peak bytes and allocation count (see `CEILINGS`); the
//! large cases are reported, not checked.
//!
//! Columns: `peak` is the highest live heap above the level at the start of the case, `live`
//! the heap still held at its end (above the same level), `total` every byte allocated
//! (reallocations count their new size), `count` the number of allocations.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::io::{Cursor, Write};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;

use amba_office::display::pdf::{render_pdf, PdfOptions};
use amba_office::docx_layout::{layout_docx, LayoutOptions};
use amba_office::edit::edit_xlsx_bytes;
use amba_office::gate::verify_xlsx_edit;
use amba_office::numfmt::Locale;
use amba_office::text::FontLibrary;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::tile_codec::encode_tile;
use amba_office::xlsx::view::{sheet_layout, RowMeta, ViewWorkbook};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

// ---------------------------------------------------------------------------------------------
// Counting allocator

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize, total: usize) {
    let now = CURRENT.fetch_add(by, Relaxed) + by;
    PEAK.fetch_max(now, Relaxed);
    TOTAL.fetch_add(total, Relaxed);
    COUNT.fetch_add(1, Relaxed);
}

// SAFETY: every call is forwarded to `System` unchanged; the counters only observe sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grew(layout.size(), layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grew(layout.size(), layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        CURRENT.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            let old = layout.size();
            if new_size >= old {
                grew(new_size - old, new_size);
            } else {
                CURRENT.fetch_sub(old - new_size, Relaxed);
                TOTAL.fetch_add(new_size, Relaxed);
                COUNT.fetch_add(1, Relaxed);
            }
        }
        p
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// The counters are process-wide: cases run one at a time, also across the two tests.
static SERIAL: Mutex<()> = Mutex::new(());

fn current() -> usize {
    CURRENT.load(Relaxed)
}

/// One measured case.
struct Sample {
    case: String,
    peak: usize,
    live: isize,
    total: usize,
    count: usize,
    ms: f64,
    note: String,
}

/// Starts a case: the peak is reset to the current level.
struct Probe {
    start: usize,
    total: usize,
    count: usize,
    t: Instant,
}

impl Probe {
    fn start() -> Probe {
        let start = current();
        PEAK.store(start, Relaxed);
        Probe {
            start,
            total: TOTAL.load(Relaxed),
            count: COUNT.load(Relaxed),
            t: Instant::now(),
        }
    }

    fn finish(self, case: &str) -> Sample {
        let ms = self.t.elapsed().as_secs_f64() * 1000.0;
        let peak = PEAK.load(Relaxed).saturating_sub(self.start);
        let live = current() as isize - self.start as isize;
        Sample {
            case: case.to_string(),
            peak,
            live,
            total: TOTAL.load(Relaxed) - self.total,
            count: COUNT.load(Relaxed) - self.count,
            ms,
            note: String::new(),
        }
    }
}

/// A level that is not a case (live heap above a baseline), reported in the same table.
fn level(case: &str, baseline: usize, note: String) -> Sample {
    Sample {
        case: case.to_string(),
        peak: 0,
        live: current() as isize - baseline as isize,
        total: 0,
        count: 0,
        ms: 0.0,
        note,
    }
}

fn mb(b: f64) -> String {
    format!("{:.1}", b / 1_048_576.0)
}

fn report(samples: &[Sample]) {
    let json = std::env::var_os("AMBA_OFFICE_ALLOC_JSON").is_some_and(|v| v != "0");
    for s in samples {
        if json {
            let line = serde_json::json!({
                "case": s.case,
                "peak_bytes": s.peak,
                "live_bytes": s.live,
                "total_bytes": s.total,
                "allocations": s.count,
                "ms": (s.ms * 10.0).round() / 10.0,
                "note": s.note,
            });
            println!("{line}");
        }
    }
    let mut t = String::new();
    let _ = writeln!(
        t,
        "{:<36} {:>9} {:>9} {:>10} {:>10} {:>9}  note",
        "case", "peak MB", "live MB", "total MB", "allocs", "ms"
    );
    for s in samples {
        let _ = writeln!(
            t,
            "{:<36} {:>9} {:>9} {:>10} {:>10} {:>9.1}  {}",
            s.case,
            mb(s.peak as f64),
            mb(s.live as f64),
            mb(s.total as f64),
            s.count,
            s.ms,
            s.note
        );
    }
    eprintln!("\n{t}");
}

// ---------------------------------------------------------------------------------------------
// Synthetic inputs

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CODES: u32 = 2_000;

fn zip_opts() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1))
}

fn put(zip: &mut ZipWriter<Cursor<Vec<u8>>>, name: &str, body: &str) {
    zip.start_file(name, zip_opts()).unwrap();
    zip.write_all(body.as_bytes()).unwrap();
}

/// Deterministic xorshift generator.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn money(out: &mut String, cents: i64) {
    let sign = if cents < 0 { "-" } else { "" };
    let a = cents.unsigned_abs();
    let _ = write!(out, "{sign}{}.{:02}", a / 100, a % 100);
}

/// One sheet of `rows` data rows × 8 columns under a styled, frozen header: A a date, B one
/// of 2 000 shared-string codes, C–G amounts, H `SUM(C:G)` with its cached value. The sheet
/// part is streamed into the zip entry.
fn long_xlsx(rows: u32) -> Vec<u8> {
    let header = [
        "Date", "Customer", "Quantity", "Price", "Tax", "Fee", "Discount", "Total",
    ];
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    put(
        &mut zip,
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#,
    );
    put(
        &mut zip,
        "_rels/.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    );
    put(
        &mut zip,
        "xl/workbook.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#
        ),
    );
    put(
        &mut zip,
        "xl/_rels/workbook.xml.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rId3" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
        ),
    );
    put(
        &mut zip,
        "xl/styles.xml",
        &format!(
            r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><numFmts count="2"><numFmt numFmtId="164" formatCode="dd/mm/yyyy"/><numFmt numFmtId="165" formatCode="#,##0.00"/></numFmts><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><color rgb="FFFFFFFF"/><name val="Calibri"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF1F4E78"/></patternFill></fill></fills><borders count="2"><border/><border><bottom style="medium"><color rgb="FF000000"/></bottom></border></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="4"><xf/><xf fontId="1" fillId="2" borderId="1" applyFont="1" applyFill="1" applyBorder="1"/><xf numFmtId="164" applyNumberFormat="1"/><xf numFmtId="165" applyNumberFormat="1"/></cellXfs></styleSheet>"##
        ),
    );
    let mut sst = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="{MAIN}" count="{}" uniqueCount="{}">"#,
        header.len() + rows as usize,
        header.len() + CODES as usize
    );
    for h in header {
        let _ = write!(sst, "<si><t>{h}</t></si>");
    }
    for i in 1..=CODES {
        let _ = write!(sst, "<si><t>C-{i:05}</t></si>");
    }
    sst.push_str("</sst>");
    put(&mut zip, "xl/sharedStrings.xml", &sst);

    zip.start_file("xl/worksheets/sheet1.xml", zip_opts())
        .unwrap();
    let last = rows + 1;
    let mut buf = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:H{last}"/><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="12" customWidth="1"/><col min="2" max="2" width="11" customWidth="1"/><col min="3" max="8" width="15" customWidth="1"/></cols><sheetData><row r="1">"#
    );
    for (c, col) in ["A", "B", "C", "D", "E", "F", "G", "H"].iter().enumerate() {
        let _ = write!(buf, r#"<c r="{col}1" s="1" t="s"><v>{c}</v></c>"#);
    }
    buf.push_str("</row>");
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for r in 2..=last {
        let date = 45_292 + (r % 1_461);
        let code = header.len() as u32 + (r.wrapping_mul(7_919) % CODES);
        let _ = write!(
            buf,
            r#"<row r="{r}"><c r="A{r}" s="2"><v>{date}</v></c><c r="B{r}" t="s"><v>{code}</v></c>"#
        );
        let x = rng.next();
        let qty = (x % 999 + 1) as i64;
        let price = ((x >> 10) % 2_000 + 1) as i64 * 50_000;
        let tax = (qty * price * 8).div_euclid(100);
        let fee = [0i64, 1_500_000, 2_500_000, 5_000_000][((x >> 22) % 4) as usize];
        let discount = -(((x >> 24) % 6) as i64) * 1_000_000;
        let mut sum = 0i64;
        for (c, cents) in [
            ("C", qty * 100),
            ("D", price),
            ("E", tax),
            ("F", fee),
            ("G", discount),
        ] {
            sum += cents;
            let _ = write!(buf, r#"<c r="{c}{r}" s="3"><v>"#);
            money(&mut buf, cents);
            buf.push_str("</v></c>");
        }
        let _ = write!(buf, r#"<c r="H{r}" s="3"><f>SUM(C{r}:G{r})</f><v>"#);
        money(&mut buf, sum);
        buf.push_str("</v></c></row>");
        if r % 512 == 0 {
            zip.write_all(buf.as_bytes()).unwrap();
            buf.clear();
        }
    }
    buf.push_str("</sheetData></worksheet>");
    zip.write_all(buf.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

/// Filler words from a fixed syllable list (no real text).
fn words(seed: usize, n: usize) -> String {
    const SYL: [&str; 16] = [
        "ka", "lo", "mi", "ne", "ru", "to", "sa", "vi", "de", "pa", "zu", "ho", "ri", "ba", "fe",
        "gu",
    ];
    let mut out = String::new();
    let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    for i in 0..n {
        if i > 0 {
            out.push(' ');
        }
        for _ in 0..(1 + x % 3) {
            out.push_str(SYL[x % SYL.len()]);
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345) >> 3;
        }
    }
    out
}

/// A Word document of `paras` body paragraphs of about 90 words, a heading every 20.
fn long_docx(paras: usize) -> Vec<u8> {
    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    put(
        &mut zip,
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
    );
    put(
        &mut zip,
        "_rels/.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#
        ),
    );
    let mut body = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="{W}"><w:body>"#
    );
    for i in 0..paras {
        if i % 20 == 0 {
            let _ = write!(
                body,
                r#"<w:p><w:pPr><w:spacing w:before="240" w:after="120"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="32"/></w:rPr><w:t>Part {}: {}</w:t></w:r></w:p>"#,
                i / 20 + 1,
                words(i, 4)
            );
        }
        let _ = write!(
            body,
            r#"<w:p><w:pPr><w:spacing w:after="120"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            words(i + 7, 90)
        );
    }
    body.push_str(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#);
    put(&mut zip, "word/document.xml", &body);
    zip.finish().unwrap().into_inner()
}

/// A BIFF8 book of `sheets` sheets × `rows` rows of values with a product formula per row and
/// a SUM per sheet, written with the crate's synthetic BIFF writer (debug builds only).
#[cfg(debug_assertions)]
fn long_xls(sheets: usize, rows: u16) -> Vec<u8> {
    use amba_office::xls::test_writer::{
        formula, label_sst, number, ole, sheet, sst, standard_globals, stream, B,
    };
    const PLAIN: u16 = 15;
    const BOLD: u16 = 16;
    const DATE: u16 = 17;
    const THOUSANDS: u16 = 18;
    const REL_RC: u16 = 0xC000;
    let header = ["Item", "Date", "Quantity", "Price", "Amount"];
    let codes: Vec<String> = (1..=200).map(|i| format!("IT-{i:04}")).collect();
    let mut all: Vec<&str> = header.to_vec();
    all.extend(codes.iter().map(String::as_str));
    let mut g = standard_globals();
    g.push(sst(&all));
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut out = Vec::new();
    for s in 0..sheets {
        let mut recs = Vec::with_capacity(rows as usize * 5 + 8);
        for c in 0..header.len() {
            recs.push(label_sst(0, c as u16, BOLD, c as u32));
        }
        let mut total = 0.0;
        for r in 1..=rows {
            let qty = (rng.next() % 500 + 1) as f64;
            let price = (rng.next() % 9_000_000) as f64 / 1_000.0;
            total += qty * price;
            recs.push(label_sst(
                r,
                0,
                PLAIN,
                header.len() as u32 + u32::from(r) % 200,
            ));
            recs.push(number(r, 1, DATE, 43_831.0 + f64::from(r % 2_922)));
            recs.push(number(r, 2, PLAIN, qty));
            recs.push(number(r, 3, THOUSANDS, price));
            let rgce = [
                B::new()
                    .u8(0x24)
                    .u16(r)
                    .u16(2 | REL_RC)
                    .u8(0x24)
                    .u16(r)
                    .u16(3 | REL_RC)
                    .0,
                vec![0x05],
            ]
            .concat();
            recs.push(formula(r, 4, THOUSANDS, qty * price, &rgce));
        }
        let sum = B::new()
            .u8(0x25)
            .u16(1)
            .u16(rows)
            .u16(4 | REL_RC)
            .u16(4 | REL_RC)
            .u8(0x19)
            .u8(0x10)
            .u16(0)
            .0;
        recs.push(formula(rows + 1, 4, THOUSANDS, total, &sum));
        out.push(sheet(&format!("Data {}", s + 1), recs));
    }
    ole(&stream(&g, &out), "Workbook", &[])
}

// ---------------------------------------------------------------------------------------------
// Cases

/// Tile size of a typical grid viewer request (rows × columns).
const TILE_ROWS: u32 = 200;
const TILE_COLS: u32 = 30;

fn xlsx_cases(rows: u32, edit: bool, out: &mut Vec<Sample>) {
    let tag = format!("xlsx {}k", rows / 1000);
    let bytes = long_xlsx(rows);
    let file_len = bytes.len();
    let path = std::env::temp_dir().join(format!(
        "amba-office-alloc-{}-{rows}.xlsx",
        std::process::id()
    ));
    std::fs::write(&path, &bytes).unwrap();
    let edit_input = edit.then(|| bytes.clone());
    drop(bytes);

    let baseline = current();
    let p = Probe::start();
    let wb = ViewWorkbook::open(&path).unwrap();
    let mut s = p.finish(&format!("{tag} ViewWorkbook::open"));
    s.note = format!("file {} MB", mb(file_len as f64));
    out.push(s);
    let after_open = current() - baseline;

    let p = Probe::start();
    let sheet = wb.sheet_at(0).unwrap();
    let mut s = p.finish(&format!("{tag} sheet_at(0)"));
    s.note = format!("{} cells", sheet.cell_count());
    out.push(s);
    let after_sheet = current() - baseline;

    let p = Probe::start();
    let layout = sheet_layout(&sheet);
    out.push(p.finish(&format!("{tag} sheet_layout")));

    let p = Probe::start();
    let table = wb.style_table(Locale::default()).unwrap();
    let tile = encode_tile(&sheet, &table, 0, 0..TILE_ROWS, 0..TILE_COLS);
    let mut s = p.finish(&format!("{tag} style_table + 1st tile"));
    s.note = format!("{TILE_ROWS}x{TILE_COLS}, {} B encoded", tile.len());
    out.push(s);
    drop(tile);

    let p = Probe::start();
    let mut encoded = 0;
    for i in 0..10 {
        let r = i * TILE_ROWS;
        encoded += encode_tile(&sheet, &table, 0, r..r + TILE_ROWS, 0..TILE_COLS).len();
    }
    let mut s = p.finish(&format!("{tag} 10 tiles"));
    s.note = format!("{encoded} B encoded");
    out.push(s);

    out.push(level(
        &format!("{tag} live while held"),
        baseline,
        format!(
            "open {} MB + sheet {} MB + layout/styles",
            mb(after_open as f64),
            mb((after_sheet - after_open) as f64)
        ),
    ));

    // Breakdown from the types, for the record (see the perf log).
    let sst = wb.shared_strings();
    let sst_text: usize = (0..sst.len())
        .filter_map(|i| sst.get(i))
        .map(str::len)
        .sum();
    out.push(level(
        &format!("{tag} breakdown (estimate)"),
        current(),
        format!(
            "package {} MB; sst {} strings, >= {} KB; cells {} x 32 B = {} MB; row metas {} x {} B x 2",
            mb(file_len as f64),
            sst.len(),
            (sst_text + 4 * sst.len()) / 1024,
            sheet.cell_count(),
            mb((sheet.cell_count() * 32) as f64),
            sheet.row_metas().len(),
            std::mem::size_of::<(u32, RowMeta)>(),
        ),
    ));

    drop(layout);
    drop(table);
    drop(sheet);
    drop(wb);
    out.push(level(&format!("{tag} after drop"), baseline, String::new()));
    std::fs::remove_file(&path).ok();

    if let Some(input) = edit_input {
        let op: Op = serde_json::from_value(serde_json::json!({
            "op": "set_cells",
            "sheet": "Data",
            "cells": [{ "ref": "C5", "value": 42 }],
        }))
        .unwrap();
        let p = Probe::start();
        let edited = edit_xlsx_bytes(&input, &[op]).unwrap();
        let mut s = p.finish(&format!("{tag} edit_xlsx_bytes (1 cell)"));
        s.note = format!("out {} MB", mb(edited.bytes.len() as f64));
        out.push(s);
        let p = Probe::start();
        let gate = verify_xlsx_edit(&input, &edited.bytes, &edited.scope);
        let mut s = p.finish(&format!("{tag} verify_xlsx_edit"));
        s.note = format!("ok {}", gate.ok);
        out.push(s);
    }
}

/// Lays out the document; returns the font library and the heap level before it was made, so
/// the caller can tell what the library keeps (its caches) from what the layout leaks.
fn docx_cases(paras: usize, out: &mut Vec<Sample>) -> (FontLibrary, usize) {
    let bytes = long_docx(paras);
    let before_fonts = current();
    let fonts = FontLibrary::bundled();
    let p = Probe::start();
    let doc = layout_docx(&bytes, &fonts, &LayoutOptions::default()).unwrap();
    let mut s = p.finish(&format!("docx {paras} paras layout_docx"));
    s.note = format!("{} pages, file {} KB", doc.pages.len(), bytes.len() / 1024);
    out.push(s);
    drop(doc);
    out.push(level(
        &format!("docx {paras} paras after doc drop"),
        before_fonts,
        "font library still held".into(),
    ));
    // A second layout of the same file: growth here would be per-call retention.
    let doc = layout_docx(&bytes, &fonts, &LayoutOptions::default()).unwrap();
    drop(doc);
    out.push(level(
        &format!("docx {paras} paras after 2nd layout"),
        before_fonts,
        "font library still held".into(),
    ));
    (fonts, before_fonts)
}

fn pdf_case(fonts: &FontLibrary, out: &mut Vec<Sample>) {
    let bytes = long_docx(20);
    let doc = layout_docx(&bytes, fonts, &LayoutOptions::default()).unwrap();
    let lists: Vec<_> = doc.pages.iter().map(|p| &p.list).collect();
    let p = Probe::start();
    let pdf = render_pdf(&lists, fonts, &PdfOptions::default()).unwrap();
    let mut s = p.finish("render_pdf (small docx)");
    s.note = format!("{} pages, {} KB", lists.len(), pdf.len() / 1024);
    out.push(s);
}

#[cfg(debug_assertions)]
fn xls_case(sheets: usize, rows: u16, out: &mut Vec<Sample>) {
    let bytes = long_xls(sheets, rows);
    let p = Probe::start();
    let converted = amba_office::xls::convert(&bytes).unwrap();
    let mut s = p.finish(&format!("xls {sheets}x{rows} xls::convert"));
    s.note = format!(
        "in {} MB, xlsx {} MB",
        mb(bytes.len() as f64),
        mb(converted.xlsx.len() as f64)
    );
    out.push(s);
}

#[cfg(not(debug_assertions))]
fn xls_case(_sheets: usize, _rows: u16, _out: &mut Vec<Sample>) {
    eprintln!("xls case skipped: the synthetic BIFF writer exists in debug builds only");
}

fn check(samples: &[Sample]) {
    report(samples);
    for s in samples.iter().filter(|s| s.count > 0 || s.ms > 0.0) {
        assert!(s.peak > 0, "{} allocated nothing", s.case);
    }
}

// ---------------------------------------------------------------------------------------------
// Ceilings

/// A regular case's limits: peak heap bytes above the case's start, and allocations.
struct Ceiling {
    case: &'static str,
    peak: usize,
    allocs: usize,
}

const fn ceiling(case: &'static str, peak: usize, allocs: usize) -> Ceiling {
    Ceiling { case, peak, allocs }
}

/// Ceilings of the regular cases, set at the measured value + 25 % (for the tiny cases at
/// least 64 KiB and 64 allocations more), rounded up. The counting allocator sees the sizes
/// the code asks for, not what the system allocator does with them, so the numbers are the
/// same on every platform for the same code and features (the gate's three fixed threads only
/// move the peak by a few hundred KB); they were measured on macOS (aarch64). A failure is a
/// regression, or an improvement: then lower the ceiling to the new measurement + 25 %.
const CEILINGS: &[Ceiling] = &[
    // xlsx, 20,000 rows x 8 columns (1.3 MB file). Comments: the measured peak and allocations.
    ceiling("xlsx 20k ViewWorkbook::open", 1_940_000, 249), // 1_544_705 B, 185
    ceiling("xlsx 20k sheet_layout", 65_700, 68),           // 117 B, 4
    ceiling("xlsx 20k edit_xlsx_bytes (1 cell)", 236_000_000, 5_100_000), // 188_737_700 B, 4_075_013
    ceiling("xlsx 20k verify_xlsx_edit", 545_000_000, 9_850_000), // 435_980_371 B, 7_874_431
    // .xls, 3 sheets x 1,700 rows (debug builds only: the synthetic writer).
    ceiling("xls 3x1700 xls::convert", 10_200_000, 186_000), // 8_126_508 B, 148_452
];

/// Cases whose counts depend on the fonts: the bundled metric twins, or the fallback without them.
/// Both sets are static data compiled into the crate (`FontLibrary::bundled`); system fonts are
/// never loaded here and the library has no OS-specific code path, so the counts depend on the
/// feature, not on the platform.
#[cfg(feature = "bundled-fonts")]
const FONT_CEILINGS: &[Ceiling] = &[
    ceiling("xlsx 20k sheet_at(0)", 11_800_000, 430_000), // 9_420_563 B, 343_824
    ceiling("xlsx 20k style_table + 1st tile", 364_000, 57_700), // 290_925 B, 46_129
    ceiling("xlsx 20k 10 tiles", 393_000, 579_000),       // 313_962 B, 462_442
    ceiling("docx 330 paras layout_docx", 17_400_000, 586_000), // 13_874_420 B, 468_342
    ceiling("render_pdf (small docx)", 1_030_000, 89_300), // 820_935 B, 71_418
];
#[cfg(not(feature = "bundled-fonts"))]
const FONT_CEILINGS: &[Ceiling] = &[
    ceiling("xlsx 20k sheet_at(0)", 11_800_000, 426_000), // 9_420_563 B, 340_346
    ceiling("xlsx 20k style_table + 1st tile", 364_000, 50_700), // 290_925 B, 40_557
    ceiling("xlsx 20k 10 tiles", 393_000, 509_000),       // 313_962 B, 406_470
    ceiling("docx 330 paras layout_docx", 19_700_000, 1_220_000), // 15_719_869 B, 971_474
    ceiling("render_pdf (small docx)", 3_860_000, 161_000), // 3_083_956 B, 128_510
];

/// Every ceiling whose case ran is checked; all breaches are reported together.
fn check_ceilings(samples: &[Sample]) {
    let mut over = Vec::new();
    for c in CEILINGS.iter().chain(FONT_CEILINGS) {
        let Some(s) = samples.iter().find(|s| s.case == c.case) else {
            // The .xls case needs the debug-only writer; any other missing case is a renamed one.
            if cfg!(debug_assertions) || !c.case.starts_with("xls ") {
                over.push(format!("{}: no such case ran", c.case));
            }
            continue;
        };
        if s.peak > c.peak {
            over.push(format!(
                "{}: peak {} B > ceiling {} B",
                c.case, s.peak, c.peak
            ));
        }
        if s.count > c.allocs {
            over.push(format!(
                "{}: {} allocations > ceiling {}",
                c.case, s.count, c.allocs
            ));
        }
    }
    assert!(
        over.is_empty(),
        "allocation ceilings exceeded:\n{}",
        over.join("\n")
    );
}

#[test]
fn alloc_benches() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let mut out = Vec::new();
    xlsx_cases(20_000, true, &mut out);
    let (fonts, before_fonts) = docx_cases(330, &mut out);
    pdf_case(&fonts, &mut out);
    drop(fonts);
    out.push(level(
        "docx after font library drop",
        before_fonts,
        String::new(),
    ));
    xls_case(3, 1_700, &mut out);
    check(&out);
    check_ceilings(&out);
}

/// The large sizes: a 200 000-row sheet, a document of about 300 pages and the largest
/// `.xls` the synthetic writer makes in reasonable time.
#[test]
#[ignore]
fn alloc_benches_large() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let mut out = Vec::new();
    xlsx_cases(200_000, false, &mut out);
    let (fonts, before_fonts) = docx_cases(3_300, &mut out);
    drop(fonts);
    out.push(level(
        "docx after font library drop",
        before_fonts,
        String::new(),
    ));
    xls_case(3, 17_000, &mut out);
    check(&out);
}
