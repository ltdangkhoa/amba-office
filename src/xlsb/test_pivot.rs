//! A synthetic `.xlsb` with a pivot table (X2P-close), for tests and the debug app's QA
//! fixtures: the `test_writer` sample book plus a pivot table on `Chi tiết`!D3:E6 (header
//! row 3, data from row 4, column E) whose cache source is `Doanh thu`!A1:B5. `Chi tiết`
//! has a binary index, as Excel writes one.
//!
//! The pivot parts hold only the records with cell positions (BrtBeginSXView with the name,
//! BrtBeginSXLocation, BrtBeginPCDSRange) and a few without; Excel would rebuild the rest on
//! refresh.

use super::save::entries;
use super::test_writer::{rec, rels_part, sample, zip_parts, B};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The pivot table part.
pub const TABLE: &str = "xl/pivotTables/pivotTable1.bin";
/// The cache definition part.
pub const CACHE: &str = "xl/pivotCache/pivotCacheDefinition1.bin";
/// The binary index of `Chi tiết`.
pub const INDEX: &str = "xl/worksheets/binaryIndex2.bin";

/// A pivot table part: BrtBeginSXView named `name`, BrtBeginSXLocation with `area`
/// (r0, r1, c0, c1), `heads` (first header row, first data row, first data column) and
/// `pages` page field rows, and one record that holds no position.
pub fn table_part(name: &str, area: [u32; 4], heads: [u32; 3], pages: u32) -> Vec<u8> {
    let view = B::new().raw(&[0; 32]).wide(name).0;
    let loc = B::new()
        .rfx(area[0], area[1], area[2], area[3])
        .u32(heads[0])
        .u32(heads[1])
        .u32(heads[2])
        .u32(pages)
        .u32(0)
        .0;
    [rec(0x0118, &view), rec(0x013A, &loc), rec(0x0119, &[])].concat()
}

/// A cache definition whose source is `sheet`!`area` (r0, r1, c0, c1).
pub fn cache_part(sheet: &str, area: [u32; 4]) -> Vec<u8> {
    let src = B::new()
        .raw(&[0, 0, 2])
        .wide(sheet)
        .rfx(area[0], area[1], area[2], area[3])
        .0;
    [rec(0x00BB, &src), rec(0x00BC, &[]), rec(0x00BA, &[])].concat()
}

/// The workbook described in the module docs.
pub fn pivot() -> Vec<u8> {
    let mut parts = entries(&sample()).expect("the sample package");
    let types = String::from_utf8(parts[0].1.clone())
        .expect("UTF-8 content types")
        .replace(
            "</Types>",
            &format!(
                "<Override PartName=\"/{TABLE}\" ContentType=\"application/vnd.ms-excel.pivotTable\"/>\
                 <Override PartName=\"/{CACHE}\" ContentType=\"application/vnd.ms-excel.pivotCacheDefinition\"/>\
                 <Override PartName=\"/{INDEX}\" ContentType=\"application/vnd.ms-excel.binIndexWs\"/></Types>"
            ),
        );
    parts[0].1 = types.into_bytes();
    parts.extend([
        (
            TABLE.to_string(),
            table_part("PivotTable1", [2, 5, 3, 4], [2, 3, 4], 0),
        ),
        (
            "xl/pivotTables/_rels/pivotTable1.bin.rels".into(),
            rels_part(&[(
                "rId1".into(),
                format!("{REL}/pivotCacheDefinition"),
                "../pivotCache/pivotCacheDefinition1.bin".into(),
            )]),
        ),
        (CACHE.to_string(), cache_part("Doanh thu", [0, 4, 0, 1])),
        (INDEX.to_string(), vec![0x95, 0x04, 0]),
        (
            "xl/worksheets/_rels/sheet2.bin.rels".into(),
            rels_part(&[
                (
                    "rId1".into(),
                    format!("{REL}/pivotTable"),
                    "../pivotTables/pivotTable1.bin".into(),
                ),
                (
                    "rId2".into(),
                    "http://schemas.microsoft.com/office/2006/relationships/xlBinaryIndex".into(),
                    "binaryIndex2.bin".into(),
                ),
            ]),
        ),
    ]);
    zip_parts(&parts)
}
