//! The synthetic xlsx input of the benches: long sheets of dates, codes and amounts.

use std::fmt::Write as _;
use std::io::{Cursor, Write};

use zip::ZipWriter;

use super::{put, zip_opts, Rng, MAIN, PKG_REL, REL};

const CODES: u32 = 2_000;

fn money(out: &mut String, cents: i64) {
    let sign = if cents < 0 { "-" } else { "" };
    let a = cents.unsigned_abs();
    let _ = write!(out, "{sign}{}.{:02}", a / 100, a % 100);
}

/// One sheet of `rows` data rows × 8 columns under a styled, frozen header: A a date, B one
/// of 2 000 shared-string codes, C–G amounts, H `SUM(C:G)` with its cached value. The sheet
/// part is streamed into the zip entry.
pub(crate) fn long_xlsx(rows: u32) -> Vec<u8> {
    long_xlsx_sheets(rows, 1)
}

/// `sheets` worksheets of `rows` data rows each, the same cells in every sheet.
pub(crate) fn long_xlsx_sheets(rows: u32, sheets: u32) -> Vec<u8> {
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
<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets>{}</sheets></workbook>"#,
            (1..=sheets)
                .map(|i| match i {
                    1 => r#"<sheet name="Data" sheetId="1" r:id="rId1"/>"#.to_string(),
                    _ => format!(r#"<sheet name="Data{i}" sheetId="{i}" r:id="rId{i}"/>"#),
                })
                .collect::<String>()
        ),
    );
    put(
        &mut zip,
        "xl/_rels/workbook.xml.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}">{}<Relationship Id="rIdS" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rIdT" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#,
            (1..=sheets)
                .map(|i| format!(r#"<Relationship Id="rId{i}" Type="{REL}/worksheet" Target="worksheets/sheet{i}.xml"/>"#))
                .collect::<String>()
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

    for i in 1..=sheets {
        write_long_sheet(&mut zip, i, rows);
    }
    zip.finish().unwrap().into_inner()
}

fn write_long_sheet(zip: &mut ZipWriter<Cursor<Vec<u8>>>, index: u32, rows: u32) {
    let header_len = 8;
    zip.start_file(format!("xl/worksheets/sheet{index}.xml"), zip_opts())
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
        let code = header_len + (r.wrapping_mul(7_919) % CODES);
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
}
