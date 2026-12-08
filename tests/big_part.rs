//! A workbook whose second sheet inflates past the 256 MB per-part cap (generated in memory,
//! never written to disk): heap peaks of the core properties update, an edit of the small
//! sheet and its gate, a resize splice of the big sheet, and (extrapolated from a smaller
//! sheet of the same shape) an edit inside the big sheet, the case the edit paths refuse.
//! Run once with `cargo test --test big_part -- --ignored --nocapture`; `BIG_PART_ROWS` sets
//! the rows (default 1,000,000, about 330 bytes of XML each), `BIG_PART_INSIDE_ROWS` those
//! of the smaller sheet (default 100,000).

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{Cursor, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;

use amba_office::core_props::stamp_author;
use amba_office::edit::edit_xlsx_bytes;
use amba_office::gate::verify_xlsx_edit;
use amba_office::gate_sizes::verify_size_patch;
use amba_office::xlsx::ops::{apply_ops, parse_ops};
use amba_office::xlsx::size_patch::patch_sheet_sizes;
use amba_office::xlsx::Workbook;
use amba_office::zip_limits::{LimitError, Limits};
use serde_json::json;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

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

fn grew(by: usize) {
    let now = CURRENT.fetch_add(by, Relaxed) + by;
    PEAK.fetch_max(now, Relaxed);
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// One measurement at a time: the counters are global.
static SERIAL: Mutex<()> = Mutex::new(());

const MB: f64 = 1024.0 * 1024.0;
const BIG: &str = "xl/worksheets/sheet2.xml";

/// Runs `f` and prints its heap peak above the bytes live before it.
fn measure<T>(case: &str, f: impl FnOnce() -> T) -> (T, f64) {
    let base = CURRENT.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = Instant::now();
    let out = f();
    let peak = (PEAK.load(Relaxed) - base) as f64 / MB;
    println!(
        "{case}: peak {peak:.1} MB above start, {} ms",
        t.elapsed().as_millis()
    );
    (out, peak)
}

fn put(w: &mut ZipWriter<Cursor<Vec<u8>>>, name: &str, body: &str) {
    w.start_file(name, opts()).unwrap();
    w.write_all(body.as_bytes()).unwrap();
}

fn opts() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1))
        .large_file(true)
}

const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Sheet "Small" (20 numbers) and sheet "Big" (`rows` rows of ten numbers and inline
/// text), streamed into the zip writer row by row.
fn workbook(rows: u32) -> Vec<u8> {
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    put(
        &mut w,
        "[Content_Types].xml",
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
</Types>",
    );
    put(&mut w, "_rels/.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
</Relationships>");
    put(&mut w, "docProps/core.xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:creator>Someone</dc:creator></cp:coreProperties>");
    put(&mut w, "xl/workbook.xml", &format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"{NS}\" xmlns:r=\"{R}\"><sheets>\
<sheet name=\"Small\" sheetId=\"1\" r:id=\"rId1\"/><sheet name=\"Big\" sheetId=\"2\" r:id=\"rId2\"/>\
</sheets></workbook>"));
    put(&mut w, "xl/_rels/workbook.xml.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet2.xml\"/>\
</Relationships>");
    let mut small = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><worksheet xmlns=\"{NS}\"><sheetData>");
    for r in 1..=20 {
        small.push_str(&format!(
            "<row r=\"{r}\"><c r=\"A{r}\"><v>{r}</v></c></row>"
        ));
    }
    small.push_str("</sheetData></worksheet>");
    put(&mut w, "xl/worksheets/sheet1.xml", &small);

    w.start_file(BIG, opts()).unwrap();
    w.write_all(format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><worksheet xmlns=\"{NS}\"><sheetData>").as_bytes()).unwrap();
    let mut row = String::with_capacity(512);
    let mut x = 0x2545_f491u32;
    for r in 1..=rows {
        row.clear();
        row.push_str(&format!("<row r=\"{r}\">"));
        for (i, col) in "ABCDEFGHIJ".chars().enumerate() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            if i == 0 {
                row.push_str(&format!(
                    "<c r=\"{col}{r}\" t=\"inlineStr\"><is><t>Item {}</t></is></c>",
                    x % 10_000
                ));
            } else {
                row.push_str(&format!(
                    "<c r=\"{col}{r}\"><v>{}.{}</v></c>",
                    x % 100_000,
                    x % 97
                ));
            }
        }
        row.push_str("</row>");
        w.write_all(row.as_bytes()).unwrap();
    }
    w.write_all(b"</sheetData></worksheet>").unwrap();
    w.finish().unwrap().into_inner()
}

fn big_xml(bytes: &[u8]) -> Vec<u8> {
    let mut a = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut f = a.by_name(BIG).unwrap();
    let mut v = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut v).unwrap();
    v
}

/// `bytes` with the big sheet replaced by `xml` and every other entry copied raw.
fn repackage(bytes: &[u8], xml: &[u8]) -> Vec<u8> {
    let mut a = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut w = ZipWriter::new(Cursor::new(Vec::with_capacity(
        bytes.len() + bytes.len() / 8,
    )));
    for i in 0..a.len() {
        let f = a.by_index_raw(i).unwrap();
        if f.name().unwrap() == BIG {
            drop(f);
            w.start_file(BIG, opts()).unwrap();
            w.write_all(xml).unwrap();
        } else {
            w.raw_copy_file(f).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

fn raw(bytes: &[u8], part: &str) -> (u32, u64, u64) {
    let mut a = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let f = a.by_name(part).unwrap();
    (f.crc32(), f.size(), f.compressed_size())
}

#[test]
#[ignore]
fn big_part_paths() {
    let _g = SERIAL.lock().unwrap();
    let rows = std::env::var("BIG_PART_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_000_000u32);
    let t = Instant::now();
    let bytes = workbook(rows);
    let (_, size, packed) = raw(&bytes, BIG);
    println!(
        "{rows} rows: {BIG} {:.1} MB inflated, {:.1} MB compressed; package {:.1} MB; built in {} ms",
        size as f64 / MB,
        packed as f64 / MB,
        bytes.len() as f64 / MB,
        t.elapsed().as_millis()
    );
    assert!(size > 256 << 20, "the part must be past the per-part cap");

    // Core properties: only docProps/core.xml is inflated.
    let (out, peak) = measure("core properties", || {
        stamp_author(&bytes, "Tester").unwrap().expect("changed")
    });
    assert_eq!(raw(&out, BIG), raw(&bytes, BIG));
    assert!(peak < 3.0 * bytes.len() as f64 / MB + 16.0, "{peak}");
    drop(out);

    // An edit of the small sheet and its gate.
    let ops = parse_ops(&json!([{"op": "set_cells", "sheet": "Small",
        "cells": [{"ref": "B2", "value": 99}]}]))
    .unwrap();
    let (edited, peak_edit) = measure("edit Small!B2", || edit_xlsx_bytes(&bytes, &ops).unwrap());
    assert!(edited.recalc.skipped);
    assert_eq!(raw(&edited.bytes, BIG), raw(&bytes, BIG));
    let (gate, peak_gate) = measure("gate of that edit", || {
        verify_xlsx_edit(&bytes, &edited.bytes, &edited.scope)
    });
    assert!(gate.ok, "{:?}", gate.problems);
    // Package-sized buffers only, nowhere near the inflated part.
    assert!(
        peak_edit < 128.0 + 3.0 * bytes.len() as f64 / MB,
        "{peak_edit}"
    );
    assert!(
        peak_gate < 128.0 + 4.0 * bytes.len() as f64 / MB,
        "{peak_gate}"
    );
    drop((edited, gate));

    // An edit inside the big sheet: refused with the code under the defaults.
    let inside = parse_ops(&json!([{"op": "set_cells", "sheet": "Big",
        "cells": [{"ref": "B2", "value": 1}]}]))
    .unwrap();
    let e = edit_xlsx_bytes(&bytes, &inside).err().expect("refused");
    assert!(e.contains(LimitError::TOO_LARGE), "{e}");

    // A resize splice of the big sheet, as the viewer's fast path does it: the sheet XML is
    // read whole, patched as bytes (no tree) and checked against the original.
    let (ok, peak_resize) = measure("resize splice of Big (read + patch + zip + check)", || {
        let xml = big_xml(&bytes);
        let patch = patch_sheet_sizes(&xml, &[(1, 30.0)], &[])
            .unwrap()
            .expect("the splice covers the sheet");
        let out = repackage(&bytes, &patch.xml);
        verify_size_patch(&bytes, &out, BIG, &xml, &patch.xml, &[(1, 30.0)], &[]).ok
    });
    assert!(ok);
    println!("resize splice: {peak_resize:.1} MB");

    drop(bytes);

    // What lifting the refusal would cost: the same edit inside a smaller sheet of the same
    // shape (under the cap), per MB of sheet XML, to extrapolate. The full-size case takes
    // several GB and is not run.
    let rows = std::env::var("BIG_PART_INSIDE_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100_000u32);
    let small = workbook(rows);
    let xml_mb = raw(&small, BIG).1 as f64 / MB;
    let (_, peak_ops) = measure("edit inside Big (open + ops + save)", || {
        let mut wb = Workbook::open_with_limits(small.clone(), &Limits::DEFAULT).unwrap();
        apply_ops(&mut wb, &inside).unwrap();
        wb.save().unwrap().len()
    });
    let (edited, peak_edit) = measure("edit inside Big (edit_xlsx_bytes)", || {
        edit_xlsx_bytes(&small, &inside).unwrap()
    });
    let (gate, peak_gate) = measure("gate of the edit inside Big", || {
        verify_xlsx_edit(&small, &edited.bytes, &edited.scope)
    });
    assert!(gate.ok, "{:?}", gate.problems);
    let full_mb = size as f64 / MB;
    for (case, peak) in [
        ("open+ops+save", peak_ops),
        ("edit", peak_edit),
        ("gate", peak_gate),
    ] {
        println!(
            "inside, {case}: {peak:.1} MB for {xml_mb:.1} MB of XML ({rows} rows) = {:.2} MB/MB; \
             at {full_mb:.1} MB of XML about {:.0} MB",
            peak / xml_mb,
            peak / xml_mb * full_mb
        );
    }
}
