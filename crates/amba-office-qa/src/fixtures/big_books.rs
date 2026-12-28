//! Two more big workbooks for the scenarios of speed and memory: `wide-styled-xlsx`, [`WIDE_ROWS`] ×
//! [`WIDE_COLS`] cells, each with a look of its own, and `big-xls`, a BIFF8 book of values with a
//! product formula in each row and a sum in each sheet.

use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use zip::ZipWriter;

use super::big::{col_name, xlsx_head, zip_opts, Rng, MAIN, REL};
use super::word_perf::words;

pub const WIDE_ROWS: u32 = 2_000;
pub const WIDE_COLS: u32 = 120;
/// Sheets and data rows per sheet of `big-xls`.
pub const BIG_XLS_SHEETS: usize = 3;
pub const BIG_XLS_ROWS: u16 = 17_000;

/// Writes the workbook of `kind`; `None` when it is not one of these.
pub(super) fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let put = |bytes: Vec<u8>| std::fs::write(path, bytes).map_err(|e| e.to_string());
    Some(match kind {
        "wide-styled-xlsx" => wide_xlsx(path, WIDE_ROWS, WIDE_COLS),
        "big-xls" => big_xls(BIG_XLS_SHEETS, BIG_XLS_ROWS).and_then(put),
        _ => return None,
    })
}

/// Distinct fonts, fills and borders of `wide-styled-xlsx`.
const WIDE_LOOKS: usize = 40;
/// Cell formats per look: text, number, vi-VN currency, date, percent.
const WIDE_KINDS: usize = 5;
const WIDE_WORDS: usize = 400;

fn wide_styles() -> String {
    let names = ["Calibri", "Arial", "Times New Roman", "Tahoma"];
    let mut fonts = String::new();
    let mut fills = String::from(r#"<fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>"#);
    let mut borders = String::new();
    let styles = ["thin", "medium", "dashed", "dotted", "double", "hair", "thick", "mediumDashed"];
    for i in 0..WIDE_LOOKS {
        let b = if i % 3 == 0 { "<b/>" } else { "" };
        let it = if i % 5 == 0 { "<i/>" } else { "" };
        let color = format!("FF{:02X}{:02X}{:02X}", (i * 53) % 200, (i * 97) % 200, (i * 31) % 200);
        let _ = write!(fonts, r#"<font>{b}{it}<sz val="{}"/><color rgb="{color}"/><name val="{}"/></font>"#, 9 + i % 6, names[i % names.len()]);
        let fill = format!("FF{:02X}{:02X}{:02X}", 255 - (i * 5) % 90, 230 - (i * 11) % 80, 200 + (i * 7) % 55);
        let _ = write!(fills, r#"<fill><patternFill patternType="solid"><fgColor rgb="{fill}"/><bgColor indexed="64"/></patternFill></fill>"#);
        let s = styles[i % styles.len()];
        let line = format!(r#"FF{:02X}{:02X}{:02X}"#, (i * 41) % 160, (i * 13) % 160, (i * 71) % 160);
        let _ = write!(borders, r#"<border><left style="{s}"><color rgb="{line}"/></left><right style="{s}"><color rgb="{line}"/></right><top style="{s}"><color rgb="{line}"/></top><bottom style="{s}"><color rgb="{line}"/></bottom><diagonal/></border>"#);
    }
    // 0 General text, 165 #,##0.00, 166 vi-VN currency, 164 dd/mm/yyyy, 10 0.00%.
    let fmts = [0u32, 165, 166, 164, 10];
    let mut xfs = String::from("<xf/>");
    for look in 0..WIDE_LOOKS {
        for f in fmts {
            let _ = write!(xfs, r#"<xf numFmtId="{f}" fontId="{look}" fillId="{}" borderId="{look}" applyNumberFormat="1" applyFont="1" applyFill="1" applyBorder="1"/>"#, look + 2);
        }
    }
    format!(
        r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><numFmts count="3"><numFmt numFmtId="164" formatCode="dd/mm/yyyy"/><numFmt numFmtId="165" formatCode="#,##0.00"/><numFmt numFmtId="166" formatCode="#,##0\ &quot;₫&quot;"/></numFmts><fonts count="{WIDE_LOOKS}">{fonts}</fonts><fills count="{}">{fills}</fills><borders count="{WIDE_LOOKS}">{borders}</borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="{}">{xfs}</cellXfs></styleSheet>"##,
        WIDE_LOOKS + 2,
        1 + WIDE_LOOKS * WIDE_KINDS
    )
}

/// `Bảng rộng`: `rows` × `cols`, every cell styled. The look (font, fill, border) varies by
/// cell; the column decides the kind: text, number, vi-VN currency, date or percent.
pub fn wide_xlsx(path: &Path, rows: u32, cols: u32) -> Result<(), String> {
    let strings: Vec<String> = (0..WIDE_WORDS).map(|i| words(i, 2 + i % 4)).collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = zip_opts();
    let text_cells = (rows as usize) * (0..cols).filter(|c| c % WIDE_KINDS as u32 == 0).count();
    xlsx_head(&mut zip, opts, "Bảng rộng", &wide_styles(), &strings, text_cells)?;
    zip.start_file("xl/worksheets/sheet1.xml", opts).map_err(|e| e.to_string())?;
    let names: Vec<String> = (0..cols).map(col_name).collect();
    let mut buf = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:{}{rows}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="{cols}" width="14" customWidth="1"/></cols><sheetData>"#,
        names[cols as usize - 1]
    );
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    for r in 1..=rows {
        let _ = write!(buf, r#"<row r="{r}">"#);
        for (c, name) in names.iter().enumerate() {
            let kind = c % WIDE_KINDS;
            let look = (r as usize * 3 + c * 7) % WIDE_LOOKS;
            let s = 1 + look * WIDE_KINDS + kind;
            let x = rng.next();
            match kind {
                0 => {
                    let _ = write!(buf, r#"<c r="{name}{r}" s="{s}" t="s"><v>{}</v></c>"#, x % WIDE_WORDS as u64);
                }
                1 => {
                    // A computed value at full double precision, as Excel stores one.
                    let v = (x % 2_000_000_000) as f64 / 7.0 - 40_000_000.0;
                    let _ = write!(buf, r#"<c r="{name}{r}" s="{s}"><v>{v}</v></c>"#);
                }
                2 => {
                    let _ = write!(buf, r#"<c r="{name}{r}" s="{s}"><v>{}</v></c>"#, (x % 900_000_000) * 1_000);
                }
                3 => {
                    let _ = write!(buf, r#"<c r="{name}{r}" s="{s}"><v>{}</v></c>"#, 43_831 + x % 2_922);
                }
                _ => {
                    let _ = write!(buf, r#"<c r="{name}{r}" s="{s}"><v>{}</v></c>"#, (x % 1_000_000) as f64 / 999_983.0);
                }
            }
        }
        buf.push_str("</row>");
        if r % 64 == 0 {
            zip.write_all(buf.as_bytes()).map_err(|e| e.to_string())?;
            buf.clear();
        }
    }
    buf.push_str("</sheetData></worksheet>");
    zip.write_all(buf.as_bytes()).map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// `big-xls`: `sheets` sheets `Dữ liệu N` of `rows` rows under a bold header: A a code (SST),
/// B a date, C quantity, D unit price (`#,##0.000`), E `C*D`; a `SUM(E)` row at the bottom.
pub fn big_xls(sheets: usize, rows: u16) -> Result<Vec<u8>, String> {
    use amba_office::xls::test_writer::{formula, label_sst, number, sheet, sst, standard_globals, stream, B};
    const PLAIN: u16 = 15;
    const BOLD: u16 = 16;
    const DATE: u16 = 17;
    const THOUSANDS: u16 = 18;
    const REL_RC: u16 = 0xC000;
    if u32::from(rows) + 2 > 65_536 {
        return Err("big-xls: too many rows for BIFF8".into());
    }
    let header = ["Mã hàng", "Ngày", "Số lượng", "Đơn giá", "Thành tiền"];
    let codes: Vec<String> = (1..=200).map(|i| format!("MH-{i:04}")).collect();
    let mut all: Vec<&str> = header.to_vec();
    all.extend(codes.iter().map(String::as_str));
    let mut g = standard_globals();
    g.push(sst(&all));
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut out = Vec::new();
    for s in 0..sheets {
        let mut recs = Vec::with_capacity(rows as usize * 5 + 8);
        for (c, _) in header.iter().enumerate() {
            recs.push(label_sst(0, c as u16, BOLD, c as u32));
        }
        let mut total = 0.0;
        for r in 1..=rows {
            let qty = (rng.next() % 500 + 1) as f64;
            let price = (rng.next() % 9_000_000) as f64 / 1_000.0;
            total += qty * price;
            recs.push(label_sst(r, 0, PLAIN, header.len() as u32 + u32::from(r) % 200));
            recs.push(number(r, 1, DATE, 43_831.0 + f64::from(r % 2_922)));
            recs.push(number(r, 2, PLAIN, qty));
            recs.push(number(r, 3, THOUSANDS, price));
            // C{r} * D{r}: ptgRef, ptgRef, ptgMul.
            let rgce = [B::new().u8(0x24).u16(r).u16(2 | REL_RC).u8(0x24).u16(r).u16(3 | REL_RC).0, vec![0x05]].concat();
            recs.push(formula(r, 4, THOUSANDS, qty * price, &rgce));
        }
        // SUM(E2:E{rows+1}): ptgArea, tAttrSum.
        let sum = B::new().u8(0x25).u16(1).u16(rows).u16(4 | REL_RC).u16(4 | REL_RC).u8(0x19).u8(0x10).u16(0).0;
        recs.push(formula(rows + 1, 4, THOUSANDS, total, &sum));
        out.push(sheet(&format!("Dữ liệu {}", s + 1), recs));
    }
    let book = stream(&g, &out);
    let mut w = amba_office::cfb::Writer::new();
    w.stream("Workbook", book);
    w.finish().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use amba_office::xlsx::view::ViewWorkbook;

    #[test]
    fn small_ones_open_with_all_their_rows() {
        let path = std::env::temp_dir().join(format!("amba-qa-wide-{}.xlsx", std::process::id()));
        wide_xlsx(&path, 20, 12).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let last = |bytes: Vec<u8>, sheet| {
            let used = ViewWorkbook::from_bytes(bytes).unwrap().sheet_at(sheet).unwrap().used_range().unwrap();
            (used.last_row, used.last_col)
        };
        assert_eq!(last(bytes, 0), (19, 11));
        let xls = big_xls(2, 30).unwrap();
        let xlsx = amba_office::xls::to_xlsx(&xls).unwrap();
        assert_eq!(last(xlsx, 1), (31, 4));
    }
}
