//! Legacy `.xls` fixtures (`x-xls-open`): small BIFF8 books made with the office
//! crate's synthetic writer, wrapped in an OLE2 container here (the writer's own wrapper needs
//! `cfb`, which only test builds of the crate carry). Kinds: `xls-values` (strings, number
//! formats, a date, a merge, two sheets) and `xls-formulas` (a cross-sheet reference and a
//! shared formula), `xls-structure` (a SUM, cross-sheet formulas and a sheet with a chart), `xls-macros` (values plus a VBA storage) and `xls-locked` (password-protected).
//! Encrypted: `xls-crypto` (the values book encrypted with RC4 CryptoAPI under [`QA_XLS_PASSWORD`])
//! and `xls-velvet` (RC4 under Excel's default password: it opens with no prompt).

use std::path::Path;

use amba_office::offcrypto::{self, Method};
use amba_office::xls::test_writer::{
    formula, label_sst, number, rec, sheet, sst, standard_globals, stream, B,
};

/// Test password of the `xls-crypto` fixture (a QA value, never a real secret).
pub const QA_XLS_PASSWORD: &str = "amba-qa-1";

/// Cell XFs of `standard_globals`: 15 plain, 16 bold, 17 date (format 14), 18 `#,##0.000`.
const PLAIN: u16 = 15;
const BOLD: u16 = 16;
const DATE: u16 = 17;
const THOUSANDS: u16 = 18;
/// Relative-reference flags of a cell column word.
const REL: u16 = 0xC000;

/// `Workbook` stream in an OLE2 file, with extra empty storages (`_VBA_PROJECT_CUR` marks VBA).
fn ole(stream: &[u8], storages: &[&str]) -> Result<Vec<u8>, String> {
    let mut w = amba_office::cfb::Writer::new();
    w.stream("Workbook", stream.to_vec());
    for name in storages {
        w.storage(name);
    }
    w.finish().map_err(|e| e.to_string())
}

/// `Số liệu`: header A1:B1 (bold), TM, 2.500 (custom format), the date 31/01/2024, 1234.5 and
/// A4:C4 merged ("Gộp"); `Ghi chú`: one string.
fn values(first_sheet: &str) -> Vec<u8> {
    let mut g = standard_globals();
    g.push(sst(&["Mã", "Số dư", "TM", "Gộp", "Ghi chú 1"]));
    let main = vec![
        label_sst(0, 0, BOLD, 0),
        label_sst(0, 1, BOLD, 1),
        label_sst(1, 0, PLAIN, 2),
        number(1, 1, THOUSANDS, 2.5),
        number(2, 0, DATE, 45322.0),
        number(2, 1, PLAIN, 1234.5),
        label_sst(3, 0, PLAIN, 3),
        rec(0x00E5, &B::new().u16(1).u16(3).u16(3).u16(0).u16(2).0),
    ];
    let notes = vec![label_sst(0, 0, PLAIN, 4)];
    stream(&g, &[sheet(first_sheet, main), sheet("Ghi chú", notes)])
}

/// `Tổng`: A1:A3 = 1, 2, 3; B1:B3 the shared formula `A1*2`; C1 `Data!A2+1`. `Data`: A1:A3 =
/// 10, 20, 30. EXTERNSHEET entry 0 is the sheet `Data` of this workbook.
fn formulas() -> Vec<u8> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    g.push(rec(0x0017, &B::new().u16(1).u16(0).u16(1).u16(1).0));
    let exp = B::new().u8(0x01).u16(0).u16(1).0;
    // ptgRefN one column left, times two.
    let shared = [
        B::new().u8(0x2C).u16(0).u16(0xFF | REL).0,
        vec![0x1E, 2, 0, 0x05],
    ]
    .concat();
    let shrfmla = rec(
        0x04BC,
        &B::new()
            .u16(0)
            .u16(2)
            .u8(1)
            .u8(1)
            .u8(0)
            .u8(3)
            .u16(shared.len() as u16)
            .raw(&shared)
            .0,
    );
    // Data!A2 + 1 (ptgRef3d, ptgInt, ptgAdd).
    let cross = [
        B::new().u8(0x3A).u16(0).u16(1).u16(REL).0,
        vec![0x1E, 1, 0, 0x03],
    ]
    .concat();
    let total = vec![
        number(0, 0, PLAIN, 1.0),
        formula(0, 1, PLAIN, 2.0, &exp),
        shrfmla,
        formula(0, 2, PLAIN, 21.0, &cross),
        number(1, 0, PLAIN, 2.0),
        formula(1, 1, PLAIN, 4.0, &exp),
        number(2, 0, PLAIN, 3.0),
        formula(2, 1, PLAIN, 6.0, &exp),
    ];
    let data = vec![
        number(0, 0, PLAIN, 10.0),
        number(1, 0, PLAIN, 20.0),
        number(2, 0, PLAIN, 30.0),
    ];
    stream(&g, &[sheet("Tổng", total), sheet("Data", data)])
}

/// `Tổng`: A1:A3 = 1, 2, 3, A4 `SUM(A1:A3)`, B1 `Data!A1*2`. `Data`: A1 7, A2 `Tổng!A4`.
/// `Biểu đồ`: one string and an embedded chart substream (`x-xls-structure`).
fn structure() -> Vec<u8> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(3).u16(0x0401).0));
    g.push(rec(
        0x0017,
        &B::new().u16(2).u16(0).u16(0).u16(0).u16(0).u16(1).u16(1).0,
    ));
    g.push(sst(&["Biểu đồ doanh thu"]));
    let sum = B::new()
        .u8(0x25)
        .u16(0)
        .u16(2)
        .u16(REL)
        .u16(REL)
        .u8(0x19)
        .u8(0x10)
        .u16(0)
        .0;
    let times2 = [
        B::new().u8(0x3A).u16(1).u16(0).u16(REL).0,
        vec![0x1E, 2, 0, 0x05],
    ]
    .concat();
    let total = vec![
        number(0, 0, PLAIN, 1.0),
        formula(0, 1, PLAIN, 14.0, &times2),
        number(1, 0, PLAIN, 2.0),
        number(2, 0, PLAIN, 3.0),
        formula(3, 0, PLAIN, 6.0, &sum),
    ];
    let data = vec![
        number(0, 0, PLAIN, 7.0),
        formula(
            1,
            0,
            PLAIN,
            6.0,
            &B::new().u8(0x3A).u16(0).u16(3).u16(REL).0,
        ),
    ];
    let bof = rec(
        0x0809,
        &B::new().u16(0x0600).u16(0x0020).u32(0).u32(0).u32(0).0,
    );
    let chart = vec![label_sst(0, 0, PLAIN, 0), bof, rec(0x000A, &[])];
    stream(
        &g,
        &[
            sheet("Tổng", total),
            sheet("Data", data),
            sheet("Biểu đồ", chart),
        ],
    )
}

/// One cell, and a FILEPASS record: the workbook is password-protected.
fn locked() -> Vec<u8> {
    let mut g = standard_globals();
    g.insert(0, rec(0x002F, &[0, 0, 1, 0, 1, 0]));
    stream(&g, &[sheet("Khóa", vec![number(0, 0, PLAIN, 1.0)])])
}

/// Writes the fixture of `kind`; `None` when the kind is not an `xls-` one.
pub fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let (book, storages): (_, &[&str]) = match kind {
        "xls-values" => (values("Số liệu"), &[]),
        "xls-formulas" => (formulas(), &[]),
        "xls-structure" => (structure(), &[]),
        // The values book (first sheet `Macro`) with a VBA project storage: the upgrade leaves
        // the macros out.
        "xls-macros" => (values("Macro"), &["_VBA_PROJECT_CUR"]),
        "xls-locked" => (locked(), &[]),
        "xls-crypto" | "xls-velvet" => (values("Số liệu"), &[]),
        // The formulas book in a damaged container (a mini sector size the lenient
        // reader repairs); a save writes it clean.
        "xls-damaged" => (formulas(), &[]),
        _ => return None,
    };
    let lock = match kind {
        "xls-crypto" => Some((Method::CryptoApi, QA_XLS_PASSWORD)),
        "xls-velvet" => Some((Method::Rc4, offcrypto::DEFAULT_XLS_PASSWORD)),
        _ => None,
    };
    let encrypt = |bytes: Vec<u8>| match lock {
        Some((method, password)) => {
            offcrypto::lock_new(&bytes, method, password).map_err(|e| e.to_string())
        }
        None => Ok(bytes),
    };
    let damage = |mut bytes: Vec<u8>| {
        if kind == "xls-damaged" {
            bytes[0x20] = 12;
        }
        bytes
    };
    Some(ole(&book, storages).map(damage).and_then(encrypt).and_then(|bytes| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    }))
}

/// Writes the `.xlsb` fixture of `kind`: `xlsb-sample` is the office crate's sample
/// book (`Doanh thu`: numbers, Vietnamese text, SUM, shared and array formulas, a merge, a
/// frozen row; `Chi tiết`: 7 in A1 and a note in A2); `xlsb-rich` adds a filter, a
/// conditional format and a link on `Chi tiết` and a note on `Doanh thu`!A1;
/// `xlsb-pivot` adds a pivot table on `Chi tiết`!D3:E6 over `Doanh thu`!A1:B5.
/// `None` for another kind.
pub fn write_xlsb(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let bytes = match kind {
        "xlsb-sample" => amba_office::xlsb::test_writer::sample(),
        "xlsb-rich" => amba_office::xlsb::test_writer::rich(),
        "xlsb-pivot" => amba_office::xlsb::test_pivot::pivot(),
        _ => return None,
    };
    Some((|| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    })())
}
