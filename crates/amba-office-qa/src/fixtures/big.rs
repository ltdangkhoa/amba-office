//! Big sheets, each streamed into its zip entry row by row at a fast deflate level, so its XML is
//! never whole in memory, and the parts an app's own big workbooks are made with.

use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

pub const BIG_XLSX_10_ROWS: u32 = 200_000;
pub const STYLED_BLANK_ROWS: u32 = 900;
pub const STYLED_BLANK_COLS: u32 = 4_096;

/// A small deterministic generator (xorshift): the same file on every run.
pub struct Rng(pub u64);

impl Rng {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// `cents` as a decimal with two places (`-12.05`), exact.
fn money(out: &mut String, cents: i64) {
    let sign = if cents < 0 { "-" } else { "" };
    let a = cents.unsigned_abs();
    let _ = write!(out, "{sign}{}.{:02}", a / 100, a % 100);
}

/// Column letters of 0-based `col`.
pub fn col_name(col: u32) -> String {
    let mut n = col + 1;
    let mut s = Vec::new();
    while n > 0 {
        let r = (n - 1) % 26;
        s.push(b'A' + r as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The parts of a one-sheet workbook around its sheet: written before the sheet entry.
pub fn xlsx_head(zip: &mut ZipWriter<std::fs::File>, opts: SimpleFileOptions, sheet: &str, styles: &str, strings: &[String], refs: usize) -> Result<(), String> {
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#;
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let workbook = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets><sheet name="{}" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        esc(sheet)
    );
    let wb_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rId3" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
    );
    let mut sst = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="{MAIN}" count="{refs}" uniqueCount="{}">"#, strings.len());
    for s in strings {
        let _ = write!(sst, "<si><t>{}</t></si>", esc(s));
    }
    sst.push_str("</sst>");
    for (name, body) in [
        ("[Content_Types].xml", types.to_string()),
        ("_rels/.rels", rels),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", wb_rels),
        ("xl/styles.xml", styles.to_string()),
        ("xl/sharedStrings.xml", sst),
    ] {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Deflated at a fast level.
pub fn zip_opts() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(1))
}

/// Rows buffered before each write into the zip entry.
const CHUNK_ROWS: u32 = 512;

const LONG_HEADER: [&str; 8] = ["Ngày", "Mã KH", "Số lượng", "Đơn giá", "Thuế", "Phí", "Chiết khấu", "Thành tiền"];
pub const LONG_CODES: u32 = 2_000;

/// `Số liệu`: a bold, filled, bordered header (frozen) and `rows` rows: A a date
/// (`dd/mm/yyyy`), B one of [`LONG_CODES`] codes, C–G amounts (`#,##0.00`), H `SUM(C:G)` with
/// its cached value.
pub fn long_xlsx(path: &Path, rows: u32) -> Result<(), String> {
    long_with(path, rows, "")
}

/// [`long_xlsx`] with two `stop` lists: J2:J20 over the 10,500 codes of B2:B10501, more than a
/// dropdown offers, and K2:K20 over the first 1,000.
pub fn long_lists_xlsx(path: &Path, rows: u32) -> Result<(), String> {
    let rule = |at: &str, last: u32| format!(r#"<dataValidation type="list" allowBlank="1" showErrorMessage="1" error="Not a code" sqref="{at}"><formula1>$B$2:$B${last}</formula1></dataValidation>"#);
    let rules = format!(r#"<dataValidations count="2">{}{}</dataValidations>"#, rule("J2:J20", 10_501), rule("K2:K20", 1_001));
    long_with(path, rows, &rules)
}

/// `rules` goes between the cells and the page margins.
fn long_with(path: &Path, rows: u32, rules: &str) -> Result<(), String> {
    let styles = format!(
        r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><numFmts count="2"><numFmt numFmtId="164" formatCode="dd/mm/yyyy"/><numFmt numFmtId="165" formatCode="#,##0.00"/></numFmts><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><color rgb="FFFFFFFF"/><name val="Calibri"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF1F4E78"/></patternFill></fill></fills><borders count="2"><border/><border><bottom style="medium"><color rgb="FF000000"/></bottom></border></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="4"><xf/><xf fontId="1" fillId="2" borderId="1" applyFont="1" applyFill="1" applyBorder="1"/><xf numFmtId="164" applyNumberFormat="1"/><xf numFmtId="165" applyNumberFormat="1"/></cellXfs></styleSheet>"##
    );
    let mut strings: Vec<String> = LONG_HEADER.iter().map(|s| s.to_string()).collect();
    strings.extend((1..=LONG_CODES).map(|i| format!("KH-{i:05}")));
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = zip_opts();
    xlsx_head(&mut zip, opts, "Số liệu", &styles, &strings, LONG_HEADER.len() + rows as usize)?;
    zip.start_file("xl/worksheets/sheet1.xml", opts).map_err(|e| e.to_string())?;
    let last = rows + 1;
    let mut buf = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:H{last}"/><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="12" customWidth="1"/><col min="2" max="2" width="11" customWidth="1"/><col min="3" max="8" width="15" customWidth="1"/></cols><sheetData><row r="1">"#
    );
    for (c, _) in LONG_HEADER.iter().enumerate() {
        let _ = write!(buf, r#"<c r="{}1" s="1" t="s"><v>{c}</v></c>"#, col_name(c as u32));
    }
    buf.push_str("</row>");
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for r in 2..=last {
        let date = 45_292 + (r % 1_461);
        let code = LONG_HEADER.len() as u32 + (r.wrapping_mul(7_919) % LONG_CODES);
        let _ = write!(buf, r#"<row r="{r}"><c r="A{r}" s="2"><v>{date}</v></c><c r="B{r}" t="s"><v>{code}</v></c>"#);
        let mut sum = 0i64;
        // Quantity, unit price, tax (8 %), a fee from a short list, a discount: values shaped
        // like a sales export (about 10 MB at 200,000 rows), not white noise.
        let x = rng.next();
        let qty = (x % 999 + 1) as i64;
        let price = ((x >> 10) % 2_000 + 1) as i64 * 50_000;
        let tax = (qty * price * 8).div_euclid(100);
        let fee = [0i64, 1_500_000, 2_500_000, 5_000_000][((x >> 22) % 4) as usize];
        let discount = -(((x >> 24) % 6) as i64) * 1_000_000;
        for (c, cents) in [("C", qty * 100), ("D", price), ("E", tax), ("F", fee), ("G", discount)] {
            sum += cents;
            let _ = write!(buf, r#"<c r="{c}{r}" s="3"><v>"#);
            money(&mut buf, cents);
            buf.push_str("</v></c>");
        }
        let _ = write!(buf, r#"<c r="H{r}" s="3"><f>SUM(C{r}:G{r})</f><v>"#);
        money(&mut buf, sum);
        buf.push_str("</v></c></row>");
        if r % CHUNK_ROWS == 0 {
            zip.write_all(buf.as_bytes()).map_err(|e| e.to_string())?;
            buf.clear();
        }
    }
    buf.push_str("</sheetData>");
    buf.push_str(rules);
    buf.push_str(r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#);
    zip.write_all(buf.as_bytes()).map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// `Tóm tắt` with 5 rows × 3 values, `Chi tiết` with `rows` rows of values in A–F (A = 1000 + row)
/// and styled blank cells (a fill and a border) out to `cols`, as in an export that formatted
/// whole rows: little data, but millions of cells to read, so the sheet is slow to open.
pub fn styled_blank_xlsx(path: &Path, rows: u32, cols: u32) -> Result<(), String> {
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#;
    let rels = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#);
    let workbook = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets><sheet name="Tóm tắt" sheetId="1" r:id="rId1"/><sheet name="Chi tiết" sheetId="2" r:id="rId2"/></sheets></workbook>"#);
    let wb_rels = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#);
    let styles = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFFFF"/></patternFill></fill></fills><borders count="2"><border/><border><left style="thin"><color rgb="FFD9D9D9"/></left><right style="thin"><color rgb="FFD9D9D9"/></right></border></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf/><xf fillId="2" borderId="1" applyFill="1" applyBorder="1"/></cellXfs></styleSheet>"#);
    let mut summary = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}"><dimension ref="A1:C5"/><sheetData>"#);
    for r in 1..=5u32 {
        let _ = write!(summary, r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c><c r="B{r}"><v>{}</v></c><c r="C{r}"><f>A{r}*B{r}</f><v>{}</v></c></row>"#, r * 10, r * r * 10);
    }
    summary.push_str("</sheetData></worksheet>");

    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = zip_opts();
    for (name, body) in [
        ("[Content_Types].xml", types.to_string()),
        ("_rels/.rels", rels),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", wb_rels),
        ("xl/styles.xml", styles),
        ("xl/worksheets/sheet1.xml", summary),
    ] {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    }
    zip.start_file("xl/worksheets/sheet2.xml", opts).map_err(|e| e.to_string())?;
    let names: Vec<String> = (0..cols).map(col_name).collect();
    let last = &names[cols as usize - 1];
    let mut buf = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}"><dimension ref="A1:{last}{rows}"/><sheetData>"#);
    let mut rng = Rng(0xA5A5_1234_5678_9ABC);
    for r in 1..=rows {
        let _ = write!(buf, r#"<row r="{r}">"#);
        for (c, name) in names.iter().enumerate() {
            if c == 0 {
                let _ = write!(buf, r#"<c r="A{r}" s="1"><v>{}</v></c>"#, 1_000 + r);
            } else if c < 6 {
                let _ = write!(buf, r#"<c r="{name}{r}" s="1"><v>{}</v></c>"#, rng.next() % 100_000);
            } else {
                let _ = write!(buf, r#"<c r="{name}{r}" s="1"/>"#);
            }
        }
        buf.push_str("</row>");
        if r % 16 == 0 {
            zip.write_all(buf.as_bytes()).map_err(|e| e.to_string())?;
            buf.clear();
        }
    }
    buf.push_str("</sheetData></worksheet>");
    zip.write_all(buf.as_bytes()).map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}
