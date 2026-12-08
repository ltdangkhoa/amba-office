//! A workbook whose untouched sheet is past the per-part cap: the core properties, an edit of
//! another sheet and its gate never inflate that part, an edit inside it is refused with the
//! code, and every forbidden change around it is still refused. The cap is lowered to 2 MB
//! so the book stays small; the real 256 MB case runs in `tests/big_part.rs` (ignored).

use std::io::{Cursor, Read, Write};

use rust_xlsxwriter::{DocProperties, ExcelDateTime, Note, Workbook};
use serde_json::json;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::core_props::stamp_author_with;
use crate::edit::{edit_xlsx_bytes_with, Edited};
use crate::gate::{verify_xlsx_edit, verify_xlsx_edit_with, GateReport};
use crate::verifier::package::Package;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::view::ViewWorkbook;
use crate::zip_limits::{LimitError, Limits};

const BIG: &str = "xl/worksheets/sheet2.xml";
const TOO_LARGE: &str = LimitError::TOO_LARGE;

fn small() -> Limits {
    Limits::DEFAULT.with_max_part_bytes(2 << 20)
}

/// Sheet "Small": a few cells. Sheet "Big": 60,000 rows of a shared string and two numbers
/// (about 6 MB of XML), with a note.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let created = ExcelDateTime::from_ymd(2026, 1, 1).unwrap();
    wb.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let s = wb.add_worksheet().set_name("Small").unwrap();
    s.write_string(0, 0, "Hello").unwrap();
    for r in 1..20u32 {
        s.write_number(r, 0, f64::from(r)).unwrap();
    }
    let b = wb.add_worksheet().set_name("Big").unwrap();
    for r in 0..60_000u32 {
        b.write_string(r, 0, format!("k{}", r % 50).as_str())
            .unwrap();
        b.write_number(r, 1, f64::from(r) * 1.25).unwrap();
        b.write_number(r, 2, f64::from(r % 977)).unwrap();
    }
    b.insert_note(0, 0, &Note::new("a note").set_author("QA"))
        .unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    assert!(
        size_of(&bytes, BIG) > 2 << 20,
        "the big part is past the lowered cap"
    );
    bytes
}

fn size_of(bytes: &[u8], part: &str) -> u64 {
    let mut a = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let i = a.index_for_name(part).unwrap();
    let size = a.by_index_raw(i).unwrap().size();
    size
}

/// The raw (compressed) bytes and CRC of `part`.
fn raw(bytes: &[u8], part: &str) -> (u32, Vec<u8>) {
    let mut a = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let i = a.index_for_name(part).unwrap();
    let mut f = a.by_index_raw(i).unwrap();
    let mut v = Vec::new();
    let crc = f.crc32();
    f.read_to_end(&mut v).unwrap();
    (crc, v)
}

fn edit(input: &[u8], ops: serde_json::Value) -> Result<Edited, String> {
    edit_xlsx_bytes_with(input, &parse_ops(&ops).unwrap(), &small())
}

fn number_on_small(input: &[u8]) -> Edited {
    edit(
        input,
        json!([{"op": "set_cells", "sheet": "Small", "cells": [{"ref": "B2", "value": 99}]}]),
    )
    .unwrap()
}

fn gate(orig: &[u8], e: &Edited) -> GateReport {
    verify_xlsx_edit_with(orig, &e.bytes, &e.scope, &small())
}

fn refused(r: &GateReport, why: &str) {
    assert!(!r.ok, "accepted: {r:?}");
    assert!(
        r.problems
            .iter()
            .any(|p| p.starts_with(TOO_LARGE) && p.contains(why)),
        "{:?}",
        r.problems
    );
}

/// `bytes` with `part` rewritten by `f` (read under the defaults, the rest copied raw).
fn tamper(bytes: &[u8], part: &str, f: impl FnOnce(String) -> String) -> Vec<u8> {
    let mut p = Package::open(bytes.to_vec()).unwrap();
    let s = p.read_str(part).unwrap();
    let t = f(s.clone());
    assert_ne!(s, t, "{part} unchanged");
    p.write(part, t.into_bytes());
    p.save().unwrap()
}

#[test]
fn the_big_part_cannot_be_read_under_the_lowered_cap() {
    let bytes = book();
    let mut p = Package::open_with_limits(bytes, &small()).expect("opens: nothing is read yet");
    assert!(p.read(BIG).is_err_and(|e| e.starts_with(TOO_LARGE)));
}

#[test]
fn core_properties_are_stamped_and_the_big_part_is_copied_raw() {
    let bytes = book();
    let out = stamp_author_with(&bytes, "Tester", &small())
        .unwrap()
        .expect("changed");
    assert_eq!(raw(&out, BIG), raw(&bytes, BIG));
    let mut p = Package::open(out).unwrap();
    assert!(p.read_str("docProps/core.xml").unwrap().contains("Tester"));
}

#[test]
fn a_number_on_another_sheet_passes_the_gate_without_reading_the_big_part() {
    let bytes = book();
    let e = number_on_small(&bytes);
    // Recalculation would read every sheet: skipped, as for a workbook over its cell budget.
    assert!(e.recalc.skipped);
    assert_eq!(raw(&e.bytes, BIG), raw(&bytes, BIG));
    let r = gate(&bytes, &e);
    assert!(r.ok, "{:?}", r.problems);
    assert!(r
        .parts_changed
        .iter()
        .any(|p| p == "xl/worksheets/sheet1.xml"));
    assert!(!r.parts_changed.iter().any(|p| p == BIG));
}

#[test]
fn a_new_text_appends_a_shared_string_and_passes() {
    let bytes = book();
    let e = edit(
        &bytes,
        json!([{"op": "set_cells", "sheet": "Small", "cells": [{"ref": "C3", "value": "Zebra"}]}]),
    )
    .unwrap();
    assert!(e.recalc.skipped);
    let r = gate(&bytes, &e);
    assert!(r.ok, "{:?}", r.problems);
}

#[test]
fn a_cell_inside_the_big_sheet_is_refused_with_the_code() {
    let bytes = book();
    let e = edit(
        &bytes,
        json!([{"op": "set_cells", "sheet": "Big", "cells": [{"ref": "B2", "value": 1}]}]),
    );
    assert!(e.is_err_and(|m| m.contains(TOO_LARGE)));
}

#[test]
fn a_structural_step_is_refused() {
    let bytes = book();
    let e = edit(
        &bytes,
        json!([{"op": "insert_rows", "sheet": "Small", "before": 3, "count": 1}]),
    );
    match e {
        Err(m) => assert!(m.contains(TOO_LARGE), "{m}"),
        Ok(e) => refused(&gate(&bytes, &e), "structural step"),
    }
}

#[test]
fn a_changed_shared_string_is_refused() {
    let bytes = book();
    let e = number_on_small(&bytes);
    let bad = tamper(&e.bytes, "xl/sharedStrings.xml", |s| {
        s.replacen(">k1<", ">kX<", 1)
    });
    let r = verify_xlsx_edit_with(&bytes, &bad, &e.scope, &small());
    refused(&r, "shared strings changed");
}

#[test]
fn a_changed_style_is_refused() {
    let bytes = book();
    let e = number_on_small(&bytes);
    let bad = tamper(&e.bytes, "xl/styles.xml", |s| {
        s.replacen("<sz val=\"11\"/>", "<sz val=\"12\"/>", 1)
    });
    refused(
        &verify_xlsx_edit_with(&bytes, &bad, &e.scope, &small()),
        "styles changed",
    );
}

#[test]
fn a_changed_part_related_to_the_big_sheet_is_refused() {
    let bytes = book();
    let e = number_on_small(&bytes);
    let bad = tamper(&e.bytes, "xl/comments1.xml", |s| {
        s.replacen("a note", "a lie", 1)
    });
    refused(
        &verify_xlsx_edit_with(&bytes, &bad, &e.scope, &small()),
        "xl/comments1.xml",
    );
}

#[test]
fn a_big_sheet_pointing_past_the_strings_is_refused_when_strings_are_appended() {
    // The original's big sheet points at a string the original does not have (damage); once
    // the edit appends strings, that cell would show one of them.
    let bytes = tamper(&book(), BIG, |s| {
        s.replacen("t=\"s\"><v>1</v>", "t=\"s\"><v>999999</v>", 1)
    });
    let e = edit(
        &bytes,
        json!([{"op": "set_cells", "sheet": "Small", "cells": [{"ref": "C3", "value": "Zebra"}]}]),
    )
    .unwrap();
    refused(&gate(&bytes, &e), "points past the original shared strings");
}

/// `bytes` with `name` added as a deflated entry holding `data`.
fn with_entry(bytes: &[u8], name: &str, data: &[u8]) -> Vec<u8> {
    let mut a = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..a.len() {
        w.raw_copy_file(a.by_index_raw(i).unwrap()).unwrap();
    }
    w.start_file(name, crate::zip_write::options(CompressionMethod::Deflated))
        .unwrap();
    w.write_all(data).unwrap();
    w.finish().unwrap().into_inner()
}

#[test]
fn a_bomb_is_refused_on_every_path() {
    // 8 MB of zeros: about 1000:1, past the 200:1 ratio cap; under the 256 MB part cap.
    let bomb = with_entry(&book(), "xl/worksheets/sheet9.xml", &vec![b'0'; 8 << 20]);
    let too_large = |e: String| e.contains(TOO_LARGE);
    assert!(crate::core_props::stamp_author(&bomb, "Tester").is_err_and(too_large));
    assert!(crate::xlsx::Workbook::open(bomb.clone()).is_err_and(too_large));
    assert!(Package::open(bomb.clone()).is_err_and(too_large));
    let e = crate::edit::edit_xlsx_bytes(
        &bomb,
        &parse_ops(
            &json!([{"op": "set_cells", "sheet": "Small", "cells": [{"ref": "B2", "value": 1}]}]),
        )
        .unwrap(),
    );
    assert!(e.is_err_and(too_large));
    // The gate on a bomb, as original or as output, under the defaults and the lowered cap.
    let plain = number_on_small(&book());
    for limits in [Limits::DEFAULT, small()] {
        let r = verify_xlsx_edit_with(&bomb, &bomb, &plain.scope, &limits);
        assert!(
            !r.ok && r.problems.iter().any(|p| p.contains(TOO_LARGE)),
            "{r:?}"
        );
    }
    let r = verify_xlsx_edit(&book(), &bomb, &plain.scope);
    assert!(
        !r.ok && r.problems.iter().any(|p| p.contains(TOO_LARGE)),
        "{r:?}"
    );
}

/// Rewrites the declared uncompressed size of entry `name` in its local and central headers.
fn declare_size(mut zip: Vec<u8>, name: &str, size: u32) -> Vec<u8> {
    let n = name.as_bytes();
    let mut i = 0;
    while i + 46 <= zip.len() {
        let (len_at, name_at, size_at) = match &zip[i..i + 4] {
            b"PK\x03\x04" => (i + 26, i + 30, i + 22),
            b"PK\x01\x02" => (i + 28, i + 46, i + 24),
            _ => {
                i += 1;
                continue;
            }
        };
        let len = u16::from_le_bytes([zip[len_at], zip[len_at + 1]]) as usize;
        if zip.get(name_at..name_at + len) == Some(n) {
            zip[size_at..size_at + 4].copy_from_slice(&size.to_le_bytes());
        }
        i += 1;
    }
    zip
}

/// Bytes that hardly compress.
fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

/// [`book`] whose big sheet is declared as 300 MB (2 MB of noise: 150:1, under the ratio
/// cap, past the 256 MB default part cap). The sheet is never read.
fn declared_300mb() -> Vec<u8> {
    let bytes = book();
    let mut a = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..a.len() {
        let f = a.by_index_raw(i).unwrap();
        if f.name().unwrap() == BIG {
            drop(f);
            w.start_file(BIG, crate::zip_write::options(CompressionMethod::Deflated))
                .unwrap();
            w.write_all(&noise(2 << 20)).unwrap();
        } else {
            w.raw_copy_file(f).unwrap();
        }
    }
    declare_size(w.finish().unwrap().into_inner(), BIG, 300 << 20)
}

#[test]
fn the_open_view_is_patched_after_a_resize_under_the_view_limits() {
    let bytes = declared_300mb();
    assert_eq!(size_of(&bytes, BIG), 300 << 20);
    let view = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let index = view.sheet_index("Small").unwrap();
    view.sheet_at(index).unwrap();
    // The resize wrote new bytes; here the same ones stand in for them.
    let next = view.with_sheet_sizes(bytes, index, None, &[]);
    assert!(next.is_ok(), "{:?}", next.err());
}

#[test]
fn core_properties_are_stamped_past_the_default_cap() {
    let bytes = declared_300mb();
    let out = crate::core_props::stamp_author(&bytes, "Tester")
        .unwrap()
        .expect("changed");
    assert_eq!(raw(&out, BIG), raw(&bytes, BIG));
}
