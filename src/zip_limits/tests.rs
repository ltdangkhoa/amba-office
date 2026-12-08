//! Tamper tests: every package is built here, with small limits so they run fast.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::*;
use crate::verifier::package::Package;

const MB: usize = 1 << 20;

fn zip_of(entries: &[(&str, Vec<u8>, CompressionMethod)]) -> Vec<u8> {
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data, method) in entries {
        w.start_file(
            *name,
            SimpleFileOptions::default().compression_method(*method),
        )
        .unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn deflated(name: &str, data: Vec<u8>) -> (&str, Vec<u8>, CompressionMethod) {
    (name, data, CompressionMethod::Deflated)
}

/// Bytes that hardly compress (a simple generator), so the ratio stays near 1:1.
fn noise(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

/// Rewrites the uncompressed size of every entry in the local and central headers.
fn lie_about_sizes(mut zip: Vec<u8>, size: u32) -> Vec<u8> {
    let mut i = 0;
    while i + 30 <= zip.len() {
        let at = match &zip[i..i + 4] {
            b"PK\x03\x04" => Some(i + 22),
            b"PK\x01\x02" => Some(i + 24),
            _ => None,
        };
        if let Some(at) = at {
            zip[at..at + 4].copy_from_slice(&size.to_le_bytes());
        }
        i += 1;
    }
    zip
}

fn assert_too_large<T>(r: Result<T, String>) {
    match r {
        Err(e) => assert!(e.starts_with("package_too_large: "), "{e}"),
        Ok(_) => panic!("accepted a package over its limits"),
    }
}

#[test]
fn bomb_over_the_part_limit_is_refused_from_its_header() {
    let bomb = zip_of(&[deflated("xl/worksheets/sheet1.xml", vec![b'0'; 4 * MB])]);
    assert!(bomb.len() < 64 * 1024);
    let limits = Limits::default()
        .with_max_part_bytes(MB as u64)
        .with_max_ratio(u64::MAX);
    let mut zip = ZipArchive::new(Cursor::new(&bomb[..])).unwrap();
    assert!(check_archive(&mut zip, &limits).is_err_and(|e| e.code() == LimitError::TOO_LARGE));
    // A package reads its parts one by one: it opens (the part may be copied raw, never
    // inflated), and reading the part is refused from its header before anything inflates.
    let mut pkg = Package::open_with_limits(bomb, &limits).expect("opens");
    assert_too_large(pkg.read("xl/worksheets/sheet1.xml"));
}

#[test]
fn a_package_still_checks_the_ratio_and_the_total_when_it_opens() {
    let bomb = zip_of(&[deflated("xl/worksheets/sheet1.xml", vec![b'0'; 4 * MB])]);
    let limits = Limits::default().with_max_part_bytes(MB as u64);
    assert_too_large(Package::open_with_limits(bomb.clone(), &limits));
    let total = Limits::default()
        .with_max_ratio(u64::MAX)
        .with_max_total_bytes(MB as u64);
    assert_too_large(Package::open_with_limits(bomb, &total));
}

#[test]
fn bomb_whose_header_lies_is_stopped_while_reading() {
    let honest = zip_of(&[deflated("word/document.xml", vec![b'0'; 4 * MB])]);
    let bomb = lie_about_sizes(honest, 1000);
    let limits = Limits::default().with_max_part_bytes(MB as u64);
    let mut pkg = Package::open_with_limits(bomb.clone(), &limits).expect("header looks small");
    assert!(pkg.read("word/document.xml").is_err());

    // The helper itself never returns more than the limit, whatever the zip reader allows.
    let mut zip = ZipArchive::new(Cursor::new(&bomb[..])).unwrap();
    let mut f = zip.by_index(0).unwrap();
    let r = read_entry_limited(&mut f, &limits, &mut 0);
    assert!(r.is_err_and(|e| e.code() == LimitError::TOO_LARGE || e.code() == "package_corrupt"));
}

#[test]
fn too_many_parts_are_refused() {
    let entries: Vec<_> = (0..20)
        .map(|i| (format!("p{i}.xml"), vec![b'x'; 10]))
        .collect();
    let refs: Vec<_> = entries
        .iter()
        .map(|(n, d)| deflated(n.as_str(), d.clone()))
        .collect();
    let zip = zip_of(&refs);
    assert_too_large(Package::open_with_limits(
        zip.clone(),
        &Limits::default().with_max_parts(10),
    ));
    assert!(Package::open_with_limits(zip, &Limits::default().with_max_parts(20)).is_ok());
}

#[test]
fn ratio_over_the_cap_is_refused() {
    let zip = zip_of(&[deflated("ppt/slides/slide1.xml", vec![b' '; 2 * MB])]);
    let limits = Limits::default().with_max_ratio(100);
    let e = Package::open_with_limits(zip.clone(), &limits)
        .err()
        .unwrap();
    assert!(
        e.starts_with("package_too_large: ") && e.contains("100:1"),
        "{e}"
    );
    // Under the floor any ratio passes.
    let floor = limits.with_ratio_floor(4 * MB as u64);
    assert!(Package::open_with_limits(zip, &floor).is_ok());
}

#[test]
fn total_over_the_cap_is_refused() {
    let entries: Vec<_> = (0..8)
        .map(|i| (format!("xl/media/p{i}.bin"), noise(256 * 1024, i)))
        .collect();
    let refs: Vec<_> = entries
        .iter()
        .map(|(n, d)| deflated(n.as_str(), d.clone()))
        .collect();
    let zip = zip_of(&refs);
    let limits = Limits::default().with_max_total_bytes(MB as u64);
    assert_too_large(Package::open_with_limits(zip.clone(), &limits));
    assert!(matches!(
        read_all_limited(&zip, &limits),
        Err(LimitError::TooLarge(_))
    ));

    // Headers that understate every part are still caught by the running total.
    let lying = lie_about_sizes(zip, 1000);
    let mut zip = ZipArchive::new(Cursor::new(&lying[..])).unwrap();
    check_archive(&mut zip, &limits).expect("declared sizes are small");
    let mut total = 0;
    let mut refused = false;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        if read_entry_limited(&mut f, &limits, &mut total).is_err() {
            refused = true;
            break;
        }
    }
    assert!(refused && total <= MB as u64);
}

#[test]
fn stored_entries_are_not_capped() {
    let zip = zip_of(&[(
        "ppt/media/v.mp4",
        noise(2 * MB, 7),
        CompressionMethod::Stored,
    )]);
    let limits = Limits::default()
        .with_max_part_bytes(MB as u64)
        .with_max_total_bytes(MB as u64);
    let mut pkg = Package::open_with_limits(zip, &limits).unwrap();
    assert_eq!(pkg.read("ppt/media/v.mp4").unwrap().len(), 2 * MB);
}

fn xlsx() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().write_string(0, 0, "hello").unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn normal_packages_open_with_the_defaults() {
    let docx = crate::docx::neutral::template_bytes().unwrap();
    let pptx = crate::pptx::neutral::template_bytes().unwrap();
    assert!(crate::docx::Document::open(docx).is_ok());
    assert!(crate::pptx::Deck::open(pptx).is_ok());
    assert!(crate::xlsx::Workbook::open(xlsx()).is_ok());
    assert!(crate::xlsx::view::ViewWorkbook::from_bytes(xlsx()).is_ok());
}

#[test]
fn lowered_limits_refuse_what_the_defaults_accept() {
    let few = Limits::default().with_max_parts(2);
    let docx = crate::docx::neutral::template_bytes().unwrap();
    let pptx = crate::pptx::neutral::template_bytes().unwrap();
    assert_too_large(crate::docx::Document::open_with_limits(docx, &few));
    assert_too_large(crate::pptx::Deck::open_with_limits(pptx, &few));
    assert_too_large(crate::xlsx::Workbook::open_with_limits(xlsx(), &few));
    assert_too_large(crate::xlsx::view::ViewWorkbook::from_bytes_with_limits(
        xlsx(),
        &few,
    ));
}

#[test]
fn worksheet_names_are_matched_without_their_relationships() {
    for name in [
        "xl/worksheets/sheet1.xml",
        "/xl/worksheets/Sheet2.XML",
        "XL\\worksheets\\sheet3.xml",
    ] {
        assert!(is_worksheet(name), "{name}");
    }
    for name in [
        "xl/worksheets/_rels/sheet1.xml.rels",
        "xl/worksheets/sub/sheet1.xml",
        "xl/sharedStrings.xml",
        "xl/chartsheets/sheet1.xml",
        "word/document.xml",
    ] {
        assert!(!is_worksheet(name), "{name}");
    }
}

#[test]
fn a_worksheet_bomb_is_refused_on_the_view_path_too() {
    // 64 MB of zeros, declared as 3 GB: past the ratio cap and the package limit.
    let honest = zip_of(&[deflated("xl/worksheets/sheet1.xml", vec![b'0'; 64 * MB])]);
    assert!(honest.len() < MB);
    let bomb = lie_about_sizes(honest.clone(), 3 << 30);
    let mut zip = ZipArchive::new(Cursor::new(&bomb[..])).unwrap();
    assert!(
        check_archive(&mut zip, &Limits::VIEW).is_err_and(|e| e.code() == LimitError::TOO_LARGE)
    );
    // Declared truthfully, it is still refused for its ratio, from the header and while reading.
    let mut zip = ZipArchive::new(Cursor::new(&honest[..])).unwrap();
    let e = check_archive(&mut zip, &Limits::VIEW).unwrap_err();
    assert!(e.to_string().contains("200:1"), "{e}");
    let mut f = zip.by_index(0).unwrap();
    assert!(read_entry_limited(&mut f, &Limits::VIEW, &mut 0)
        .is_err_and(|e| e.code() == LimitError::TOO_LARGE));
    drop(f);
    // A header that understates the size is stopped while reading.
    let liar = lie_about_sizes(honest, 1000);
    let mut zip = ZipArchive::new(Cursor::new(&liar[..])).unwrap();
    assert!(check_archive(&mut zip, &Limits::VIEW).is_ok());
    let mut f = zip.by_index(0).unwrap();
    assert!(read_entry_limited(&mut f, &Limits::VIEW, &mut 0).is_err());
}

#[test]
fn a_big_honest_worksheet_passes_the_view_limits_but_not_the_edit_limits() {
    // 2 MB that barely compresses, declared as 300 MB: a 150:1 ratio (under the 200:1 cap),
    // over the 256 MB per-part cap and under the 1 GB package cap.
    let declared = 300 << 20;
    let sheet = lie_about_sizes(
        zip_of(&[deflated("xl/worksheets/sheet1.xml", noise(2 * MB, 7))]),
        declared,
    );
    let mut zip = ZipArchive::new(Cursor::new(&sheet[..])).unwrap();
    assert!(check_archive(&mut zip, &Limits::VIEW).is_ok());
    let e = check_archive(&mut zip, &Limits::DEFAULT).unwrap_err();
    assert!(e.to_string().contains("per-part limit"), "{e}");
    // The edit paths (whole parts in memory) keep the defaults when they read the part.
    let mut pkg = Package::open(sheet.clone()).expect("opens: nothing is read yet");
    assert_too_large(pkg.read("xl/worksheets/sheet1.xml"));
    assert!(read_all_limited(&sheet, &Limits::DEFAULT)
        .is_err_and(|e| e.code() == LimitError::TOO_LARGE));

    // Only worksheets: any other part of that size is refused on the view path as well.
    let other = lie_about_sizes(
        zip_of(&[deflated("xl/sharedStrings.xml", noise(2 * MB, 7))]),
        declared,
    );
    let mut zip = ZipArchive::new(Cursor::new(&other[..])).unwrap();
    assert!(
        check_archive(&mut zip, &Limits::VIEW).is_err_and(|e| e.code() == LimitError::TOO_LARGE)
    );

    // The package limit still counts worksheets.
    let small_total = Limits::VIEW.with_max_total_bytes(100 << 20);
    let mut zip = ZipArchive::new(Cursor::new(&sheet[..])).unwrap();
    let e = check_archive(&mut zip, &small_total).unwrap_err();
    assert!(e.to_string().contains("package limit"), "{e}");
}

#[test]
fn a_worksheet_over_the_part_cap_is_read_whole_only_under_its_own_cap() {
    // Real inflation, scaled down: a 3 MB worksheet against a 1 MB per-part cap.
    let data = noise(3 * MB, 3);
    let zip = zip_of(&[deflated("xl/worksheets/sheet1.xml", data.clone())]);
    let base = Limits::DEFAULT.with_max_part_bytes(MB as u64);
    assert_too_large(read_all_limited(&zip, &base).map_err(String::from));
    let view = base.with_max_worksheet_bytes(Some(4 * MB as u64));
    let parts = read_all_limited(&zip, &view).unwrap();
    assert_eq!(parts[0].1, data);
    assert_eq!(Limits::DEFAULT.max_worksheet_bytes, None);
    assert_eq!(Limits::VIEW.max_worksheet_bytes, Some(1 << 30));
}
