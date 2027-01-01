//! A filter change on a sheet whose XML is past the per-part cap: 900 rows of values, every
//! row written out to the last column (XEY) with styled blanks, an active filter. The
//! filter's value is changed, then the filter is turned off, both by the stream splice and
//! checked by its gate; a table's filter on that sheet is refused with a typed error. The
//! heap peak (this file is its own test binary, with a counting allocator) and the time of
//! each step are printed and checked against loose bounds.
//!
//! The book is generated in memory; nothing is written to disk.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{Cursor, Write};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use amba_office::gate_filter::verify_filter_patch;
use amba_office::numfmt::Locale;
use amba_office::xlsx::filter_criteria::EvalContext;
use amba_office::xlsx::filter_patch::edit_filter_fast;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::filter_plan::{plan_sheet_filter, SheetFilterChange};
use amba_office::xlsx::view::ViewWorkbook;
use amba_office::zip_limits::Limits;

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize) {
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
        CURRENT.fetch_sub(layout.size(), Relaxed);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            CURRENT.fetch_sub(layout.size(), Relaxed);
            grew(new_size);
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// Runs `f`; its time in ms and its heap peak above the heap at the start, in MB.
fn measure<T>(f: impl FnOnce() -> T) -> (T, f64, f64) {
    let base = CURRENT.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = Instant::now();
    let out = f();
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let peak = (PEAK.load(Relaxed).saturating_sub(base)) as f64 / 1e6;
    (out, ms, peak)
}

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const ROWS: u32 = 900;
const COLS: u32 = 16_379;
/// Data columns (A..AM); column G holds the filtered value.
const DATA_COLS: u32 = 39;
const FILTER_COL: u32 = 6;

fn letters(mut n: u32) -> String {
    let mut s = Vec::new();
    n += 1;
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

/// Whether data row `r` (1-based) holds "Kho A" (two rows in three).
fn is_a(r: u32) -> bool {
    !r.is_multiple_of(3)
}

/// The book: one sheet, `G = "Kho A"` filtered, the other rows hidden, the sheet's filter
/// name.
fn book() -> Vec<u8> {
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1))
        .large_file(true);
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let last = letters(COLS - 1);
    let put = |z: &mut zip::ZipWriter<Cursor<Vec<u8>>>, n: &str, b: String| {
        z.start_file(n, opts).unwrap();
        z.write_all(b.as_bytes()).unwrap();
    };
    put(&mut z, "[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.into());
    put(
        &mut z,
        "_rels/.rels",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    );
    put(
        &mut z,
        "xl/workbook.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets><sheet name="Sheet" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Sheet!$A$1:${last}${ROWS}</definedName></definedNames></workbook>"#
        ),
    );
    put(
        &mut z,
        "xl/_rels/workbook.xml.rels",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdS" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#
        ),
    );
    put(
        &mut z,
        "xl/styles.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><i/><sz val="10"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf/><xf fontId="1" applyFont="1"/></cellXfs></styleSheet>"#
        ),
    );
    let names: Vec<String> = (0..COLS).map(letters).collect();
    z.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
    let mut buf = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:{last}{ROWS}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData>"#
    );
    for r in 1..=ROWS {
        let hidden = if r > 1 && !is_a(r) {
            r#" hidden="1""#
        } else {
            ""
        };
        buf.push_str(&format!(r#"<row r="{r}" spans="1:{COLS}"{hidden}>"#));
        for (c, l) in names.iter().enumerate() {
            let c = c as u32;
            if c >= DATA_COLS {
                buf.push_str(&format!(r#"<c r="{l}{r}" s="1"/>"#));
            } else if r == 1 {
                buf.push_str(&format!(
                    r#"<c r="{l}{r}" t="inlineStr"><is><t>H{c}</t></is></c>"#
                ));
            } else if c == FILTER_COL {
                let v = if is_a(r) { "Kho A" } else { "Kho B" };
                buf.push_str(&format!(
                    r#"<c r="{l}{r}" t="inlineStr"><is><t>{v}</t></is></c>"#
                ));
            } else {
                buf.push_str(&format!(r#"<c r="{l}{r}"><v>{}</v></c>"#, r * 100 + c));
            }
        }
        buf.push_str("</row>");
        if buf.len() > 1 << 16 {
            z.write_all(buf.as_bytes()).unwrap();
            buf.clear();
        }
    }
    buf.push_str(&format!(
        r#"</sheetData><autoFilter ref="A1:{last}{ROWS}"><filterColumn colId="{FILTER_COL}"><filters><filter val="Kho A"/></filters></filterColumn></autoFilter><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#
    ));
    z.write_all(buf.as_bytes()).unwrap();
    z.finish().unwrap().into_inner()
}

fn plan(bytes: &[u8], change: &SheetFilterChange) -> Op {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let sheet = wb.sheet("Sheet").unwrap();
    let table = wb.style_table(Locale::from_tag("en")).unwrap();
    let ctx = EvalContext {
        today: chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
        date1904: table.date1904,
    };
    plan_sheet_filter("Sheet", &sheet, &table, ctx, change).unwrap()
}

/// Edit and gate of one op on the big sheet; the output.
fn step(label: &str, bytes: &[u8], op: Op) -> Vec<u8> {
    let ops = [op];
    let (done, ms, peak) = measure(|| edit_filter_fast(bytes, &ops));
    let done = done
        .unwrap()
        .expect("the splice takes a filter op on the big sheet");
    let (gate, gms, gpeak) = measure(|| verify_filter_patch(bytes, &done.bytes, &ops, &done.patch));
    assert!(gate.ok, "{label}: gate {:?}", gate.problems);
    let p = &done.patch;
    println!(
        "{label}: edit {ms:.0} ms (peak {peak:.1} MB, phases {:?}), gate {gms:.0} ms (peak {gpeak:.1} MB); \
         sheet XML {:.1} MB -> {:.1} MB, zip {:.1} MB; rows hidden {}, shown {}",
        done.timings,
        p.bytes_before as f64 / 1e6,
        p.bytes_after as f64 / 1e6,
        done.bytes.len() as f64 / 1e6,
        p.hidden.len(),
        p.shown.len(),
    );
    assert!(
        p.bytes_before > Limits::DEFAULT.max_part_bytes,
        "{label}: under the cap"
    );
    // Loose bounds (debug builds): the stream holds a few chunks, never the sheet's XML.
    // The heap follows the zip's size (the input, the compressed sheet, the output), not the
    // XML's: a few zips' worth, and well under the XML (a whole-part edit holds the XML,
    // its tree and the XML written again).
    let part_mb = p.bytes_before as f64 / 1e6;
    let zip_mb = bytes.len() as f64 / 1e6;
    for (what, mb) in [("edit", peak), ("gate", gpeak)] {
        assert!(
            mb < 0.7 * part_mb && mb < 3.5 * zip_mb,
            "{label}: {what} peak {mb:.1} MB (sheet XML {part_mb:.1} MB, zip {zip_mb:.1} MB)"
        );
    }
    assert!(ms < 120_000.0 && gms < 120_000.0, "{label}: too slow");
    done.bytes
}

#[test]
fn a_filter_change_on_a_sheet_past_the_part_cap() {
    let (bytes, ms, _) = measure(book);
    println!("book: {ms:.0} ms, zip {:.1} MB", bytes.len() as f64 / 1e6);
    let a_rows = (2..=ROWS).filter(|r| is_a(*r)).count();
    let b_rows = (ROWS - 1) as usize - a_rows;

    // The value: "Kho B" instead of "Kho A".
    let (set, ms, _) = measure(|| {
        plan(
            &bytes,
            &SheetFilterChange::Set {
                col: FILTER_COL,
                values: vec!["Kho B".into()],
                blank: false,
                dates: vec![],
            },
        )
    });
    println!("plan (sheet parse included): {ms:.0} ms");
    let Op::SetAutoFilter { hide, show, .. } = &set else {
        panic!("not a filter op")
    };
    assert_eq!((hide.len(), show.len()), (a_rows, b_rows));
    let changed = step("set value", &bytes, set);

    // A table's filter on that sheet cannot be written: a typed refusal.
    let table = Op::SetAutoFilter {
        sheet: "Sheet".into(),
        table: Some("T".into()),
        range: None,
        set: vec![],
        clear: vec![],
        hide: vec![],
        show: vec![],
    };
    let err = edit_filter_fast(&changed, &[table]).err().expect("refused");
    assert!(err.contains("[too_large]"), "{err}");

    // Off: every hidden row shown, the filter and its name gone.
    let off = plan(&changed, &SheetFilterChange::Off);
    let Op::SetAutoFilter { show, .. } = &off else {
        panic!("not a filter op")
    };
    assert_eq!(show.len(), a_rows);
    let gone = step("off", &changed, off);
    let wb = ViewWorkbook::from_bytes(gone).unwrap();
    assert!(wb.sheet_names().contains(&"Sheet".to_string()));
}
