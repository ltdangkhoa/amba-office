//! Damaged parts and packages fail with errors, never panics.

use super::records::{all, rt, MAX_DEPTH};
use super::test_writer::*;
use super::*;

fn with_sheet(data: Vec<u8>) -> Vec<u8> {
    package(
        &workbook_part(&BookSpec {
            sheets: vec![("S".into(), 0)],
            ..BookSpec::default()
        }),
        &styles_part(&sample_styles()),
        None,
        &[data],
    )
}

#[test]
fn framing_errors() {
    // Truncated type, truncated size, a five-byte size, a body past the end.
    for bad in [
        vec![0x81],
        vec![0x01, 0x80],
        vec![0x01, 0x80, 0x80, 0x80, 0x80, 0x01],
        vec![0x01, 0xFF, 0xFF, 0xFF, 0x7F],
        vec![0x81, 0x81, 0x00],
    ] {
        assert!(matches!(all(&bad), Err(XlsbError::Corrupt(_))), "{bad:?}");
    }
}

#[test]
fn unbalanced_and_deep_nesting() {
    let end_only = mark(rt::END_SHEET);
    assert!(all(&end_only).is_err());
    let open_only = mark(rt::BEGIN_SHEET);
    assert!(all(&open_only).is_err());
    let crossed = [
        mark(rt::BEGIN_SHEET),
        mark(rt::BEGIN_SHEET_DATA),
        mark(rt::END_SHEET),
        mark(rt::END_SHEET_DATA),
    ]
    .concat();
    assert!(all(&crossed).is_err());
    let deep = |n: usize| {
        let mut v = Vec::new();
        (0..n).for_each(|_| v.extend(mark(0x0023)));
        (0..n).for_each(|_| v.extend(mark(0x0024)));
        v
    };
    assert!(all(&deep(MAX_DEPTH)).is_ok());
    assert!(all(&deep(MAX_DEPTH + 1)).is_err());
    assert_eq!(
        convert(&with_sheet(deep(MAX_DEPTH + 1)))
            .err()
            .map(|e| e.code()),
        Some("xlsb_corrupt")
    );
}

#[test]
fn bad_cells_are_errors() {
    let sheet = |data: Vec<Vec<u8>>| {
        sheet_part(&SheetSpec {
            data,
            ..SheetSpec::default()
        })
    };
    for data in [
        vec![row_hdr(2_000_000, 300, false, false)],
        vec![row_hdr(0, 300, false, false), real(20_000, 0, 1.0)],
        // Shared string index with no table.
        vec![row_hdr(0, 300, false, false), isst(0, 0, 0)],
        // A truncated real.
        vec![row_hdr(0, 300, false, false), rec(0x0005, &[0; 10])],
        // A formula whose token count runs past the body.
        vec![
            row_hdr(0, 300, false, false),
            rec(0x0009, &B::new().cell(0, 0).f64(1.0).u16(0).u32(u32::MAX).0),
        ],
    ] {
        let err = convert(&with_sheet(sheet(data))).err();
        assert_eq!(err.map(|e| e.code()), Some("xlsb_corrupt"));
    }
}

#[test]
fn refusals_are_specific() {
    assert_eq!(convert(b"hello").err(), Some(XlsbError::NotXlsb));
    let xlsx_like = zip_parts(&[(
        "_rels/.rels".into(),
        br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.to_vec(),
    )]);
    assert_eq!(convert(&xlsx_like).err(), Some(XlsbError::NotXlsb));
    let empty = zip_parts(&[]);
    assert_eq!(convert(&empty).err(), Some(XlsbError::NotXlsb));
}

#[test]
fn truncated_and_flipped_samples_do_not_panic() {
    let s = sample();
    for cut in (0..s.len()).step_by(37) {
        let _ = convert(&s[..cut]);
    }
    // Damage inside the record streams (stored, so bytes map to records).
    let parts = vec![
        ("xl/worksheets/sheet1.bin", sheet_part(&sample_sheet1())),
        ("xl/workbook.bin", workbook_part(&sample_book())),
        ("xl/styles.bin", styles_part(&sample_styles())),
    ];
    for (name, data) in parts {
        for at in 0..data.len() {
            let mut bad = data.clone();
            bad[at] ^= 0xA5;
            let _ = all(&bad);
            let _ = ledger(name, &bad);
        }
        for cut in 0..data.len() {
            let _ = all(&data[..cut]);
        }
    }
    let sheet = sheet_part(&sample_sheet1());
    for at in (0..sheet.len()).step_by(3) {
        let mut bad = sheet.clone();
        bad[at] ^= 0xFF;
        let _ = convert(&package(
            &workbook_part(&sample_book()),
            &styles_part(&sample_styles()),
            Some(&sst_part(&SAMPLE_STRINGS)),
            &[bad, sheet_part(&sample_sheet2())],
        ));
    }
}
