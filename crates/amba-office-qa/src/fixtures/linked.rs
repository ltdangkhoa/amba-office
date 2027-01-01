//! Synthetic workbook of the `x-edit-linked` scenario: sheets that read each other, as stock books do.
//! Made-up codes and numbers only.
//!
//! `Nhập` has [`ROWS`] receipts (code in A, quantity in B, a note in C, and in D the value: the
//! quantity by the price of the code). `Tồn` sums them per code (`SUMIF` over `Nhập`) and has a day
//! (`TODAY()`). `Giá` holds the prices. The cached values are right, but for the day.

use std::path::Path;

use amba_office::verifier::package::Package;
use amba_office::xlsx::recalc::recalc_package;
use rust_xlsxwriter::{Formula, Workbook};

pub const ROWS: u32 = 3_000;
pub const CODES: u32 = 200;

/// The code of the receipt in row `r` (0-based, from 1).
pub fn code(r: u32) -> String {
    format!("MH-{:03}", (r - 1) % CODES + 1)
}

pub fn linked_xlsx(path: &Path) -> Result<(), String> {
    let mut book = Workbook::new();
    let e = |e: rust_xlsxwriter::XlsxError| e.to_string();
    let last = ROWS + 1;
    let s = book.add_worksheet().set_name("Nhập").map_err(e)?;
    for (c, t) in ["Mã", "Số lượng", "Ghi chú", "Thành tiền"]
        .iter()
        .enumerate()
    {
        s.write(0, c as u16, *t).map_err(e)?;
    }
    for r in 1..=ROWS {
        s.write(r, 0, code(r)).map_err(e)?;
        s.write(r, 1, r % 7 + 1).map_err(e)?;
        let f = format!(
            "B{0}*INDEX(Giá!$B$2:$B${1},MATCH(A{0},Giá!$A$2:$A${1},0))",
            r + 1,
            CODES + 1
        );
        s.write(r, 3, Formula::new(f)).map_err(e)?;
    }
    let s = book.add_worksheet().set_name("Tồn").map_err(e)?;
    for (c, t) in ["Mã", "Tổng số lượng", "Tổng tiền"].iter().enumerate() {
        s.write(0, c as u16, *t).map_err(e)?;
    }
    s.write(0, 5, Formula::new("TODAY()").set_result("46000"))
        .map_err(e)?;
    for r in 1..=CODES {
        s.write(r, 0, code(r)).map_err(e)?;
        for (c, from) in [(1, "B"), (2, "D")] {
            let f = format!(
                "SUMIF(Nhập!$A$2:$A${last},$A{},Nhập!${from}$2:${from}${last})",
                r + 1
            );
            s.write(r, c, Formula::new(f)).map_err(e)?;
        }
    }
    let s = book.add_worksheet().set_name("Giá").map_err(e)?;
    for r in 1..=CODES {
        s.write(r, 0, code(r)).map_err(e)?;
        s.write(r, 1, r * 1_000).map_err(e)?;
    }
    let bytes = book.save_to_buffer().map_err(e)?;
    let (bytes, _) = recalc_package(bytes).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// The same book, set to manual calculation (`x-calc-manual`).
pub fn linked_manual_xlsx(path: &Path) -> Result<(), String> {
    linked_xlsx(path)?;
    let e = |e: std::io::Error| e.to_string();
    let mut book = Package::open(std::fs::read(path).map_err(e)?)?;
    let part = "xl/workbook.xml";
    let xml = book.read_str(part)?;
    let (from, to) = (xml.find("<calcPr"), xml.find("</workbook>"));
    let (Some(from), Some(to)) = (from, to) else {
        return Err("no calcPr".into());
    };
    let hand = r#"<calcPr calcId="191029" calcMode="manual"/>"#;
    book.write(
        part,
        format!("{}{hand}{}", &xml[..from], &xml[to..]).into_bytes(),
    );
    std::fs::write(path, book.save()?).map_err(e)
}
