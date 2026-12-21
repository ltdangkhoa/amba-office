//! Synthetic workbooks for the view reader's tests, its bench and the app's viewport parity
//! test. Generated in memory; no files.

use rust_xlsxwriter::{Format, Formula, Workbook as Writer};

/// Synthetic corpus: offset data, gaps, Unicode strings, booleans, formulas with cached
/// numeric results, merges, a hidden sheet.
pub fn parity_corpus() -> Vec<Vec<u8>> {
    let mut books = Vec::new();

    let mut wb = Writer::new();
    let ws = wb.add_worksheet().set_name("Dữ liệu").unwrap();
    for (c, h) in [
        "Mã KH",
        "Tên",
        "Số lượng",
        "Đơn giá",
        "Thành tiền",
        "Đã trả",
    ]
    .iter()
    .enumerate()
    {
        ws.write_string(2, c as u16 + 1, *h).unwrap();
    }
    for i in 0..60u32 {
        let r = i + 3;
        if i % 7 == 3 {
            continue; // an empty row inside the range
        }
        ws.write_string(r, 1, format!("KH-{i:04}")).unwrap();
        ws.write_string(r, 2, ["Ánh", "Bình", "Chí", "Đạt"][i as usize % 4])
            .unwrap();
        ws.write_number(r, 3, (i * 3) as f64).unwrap();
        ws.write_number(r, 4, 1250.5 + i as f64).unwrap();
        let result = ((i * 3) as f64 * (1250.5 + i as f64)).to_string();
        ws.write_formula(
            r,
            5,
            Formula::new(format!("=D{0}*E{0}", r + 1)).set_result(result),
        )
        .unwrap();
        ws.write_boolean(r, 6, i % 2 == 0).unwrap();
    }
    ws.merge_range(70, 1, 70, 4, "Ghi chú: số liệu tạm tính", &Format::new())
        .unwrap();
    let h = wb.add_worksheet().set_name("Ẩn").unwrap();
    h.set_hidden(true);
    h.write_string(0, 0, "bí mật").unwrap();
    books.push(wb.save_to_buffer().unwrap());

    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    for r in 0..300u32 {
        for c in 0..12u16 {
            if (r + c as u32).is_multiple_of(5) {
                continue;
            }
            if c % 3 == 0 {
                ws.write_string(r, c, format!("r{r}c{c} ổ")).unwrap();
            } else {
                ws.write_number(r, c, r as f64 * 0.5 - c as f64).unwrap();
            }
        }
    }
    books.push(wb.save_to_buffer().unwrap());
    books
}

pub fn big_book(rows: u32) -> Vec<u8> {
    let mut wb = Writer::new();
    let date = Format::new().set_num_format("dd/mm/yyyy");
    let ws = wb.add_worksheet().set_name("Sổ cái").unwrap();
    let headers = [
        "Mã",
        "Khách hàng",
        "Nhóm",
        "SL",
        "Đơn giá",
        "Thành tiền",
        "Thuế",
        "Ngày",
        "Ghi chú",
        "Kỳ",
    ];
    for (c, h) in headers.iter().enumerate() {
        ws.write_string(0, c as u16, *h).unwrap();
    }
    ws.set_freeze_panes(1, 0).unwrap();
    for i in 1..=rows {
        let qty = (i % 97) as f64;
        let price = 1000.0 + (i % 13) as f64 * 250.5;
        ws.write_string(i, 0, format!("HD-{i:06}")).unwrap();
        ws.write_string(i, 1, format!("Khách {}", i % 5000))
            .unwrap();
        ws.write_string(
            i,
            2,
            ["Bán lẻ", "Bán sỉ", "Đại lý", "Nội bộ"][i as usize % 4],
        )
        .unwrap();
        ws.write_number(i, 3, qty).unwrap();
        ws.write_number(i, 4, price).unwrap();
        let f = Formula::new(format!("=D{0}*E{0}", i + 1)).set_result((qty * price).to_string());
        ws.write_formula(i, 5, f).unwrap();
        ws.write_number(i, 6, qty * price * 0.1).unwrap();
        ws.write_number_with_format(i, 7, 45000.0 + (i % 365) as f64, &date)
            .unwrap();
        if i % 3 == 0 {
            ws.write_string(i, 8, "đã đối chiếu").unwrap();
        }
        ws.write_number(i, 9, (2024 + i % 3) as f64).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

type ZipOut = zip::ZipWriter<std::io::Cursor<Vec<u8>>>;

fn put(zip: &mut ZipOut, opts: zip::write::SimpleFileOptions, name: &str, body: &str) {
    use std::io::Write;
    zip.start_file(name, opts).unwrap();
    zip.write_all(body.as_bytes()).unwrap();
}

/// A zip writer holding the parts of a one-sheet package other than the styles, the shared
/// strings and the sheet (`xl/worksheets/sheet1.xml`, named "Large"), and the entry options.
fn package_start() -> (ZipOut, zip::write::SimpleFileOptions) {
    use zip::write::SimpleFileOptions;
    let opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1))
        .large_file(true);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    put(
        &mut zip,
        opts,
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#,
    );
    put(
        &mut zip,
        opts,
        "_rels/.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    );
    put(
        &mut zip,
        opts,
        "xl/workbook.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets><sheet name="Large" sheetId="1" r:id="rId1"/></sheets></workbook>"#
        ),
    );
    put(
        &mut zip,
        opts,
        "xl/_rels/workbook.xml.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdS" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rIdT" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
        ),
    );
    (zip, opts)
}

/// What [`large_book`] fills its sheet with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LargeMode {
    /// Numbers only (two decimals), one header row of shared strings.
    Numeric,
    /// Shared strings only, about 3 unique strings in 10 cells (capped at 3M unique): the
    /// shared strings part is large and read at open.
    SstHeavy,
    /// Per column: shared strings from a small set, numbers, formulas with cached values,
    /// dates, a wrapped text column; every 50th row a larger-font section title merged
    /// across four columns (automatic row heights and merges at load).
    Mixed,
    /// Numbers and shared strings under an `autoFilter`, two rows in three hidden.
    Filtered,
}

/// A large single-sheet workbook for the large-file benches: a header row plus `rows` data
/// rows × `cols` columns (`cols` ≥ 1, at most 16 384) of `mode`. The package is written in
/// memory and the worksheet XML is streamed into the zip writer in chunks, so the only big
/// buffer is the compressed result (about 150 MB for 1M × 20 numeric); nothing is written
/// to disk. Deterministic: the same arguments give the same bytes.
pub fn large_book(rows: u32, cols: u32, mode: LargeMode) -> Vec<u8> {
    use std::fmt::Write as _;
    use std::io::Write;

    const SMALL_SET: u64 = 5_000;

    let cols = cols.clamp(1, 16_384);
    let (mut zip, opts) = package_start();
    // Styles: 0 default, 1 date, 2 section title (14 pt bold), 3 wrapped text, 4 header fill.
    put(
        &mut zip,
        opts,
        "xl/styles.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="14"/><name val="Calibri"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFDDEBF7"/></patternFill></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="5"><xf/><xf numFmtId="14" applyNumberFormat="1"/><xf fontId="1" applyFont="1"/><xf applyAlignment="1"><alignment wrapText="1"/></xf><xf fillId="2" applyFill="1"/></cellXfs></styleSheet>"#
        ),
    );

    // Shared strings: the headers (0..cols), then the mode's strings.
    let cells = rows as u64 * cols as u64;
    let uniques: u64 = match mode {
        LargeMode::SstHeavy => (cells * 3 / 10).clamp(1, 3_000_000),
        LargeMode::Mixed | LargeMode::Filtered => SMALL_SET,
        LargeMode::Numeric => 0,
    };
    zip.start_file("xl/sharedStrings.xml", opts).unwrap();
    let mut buf = String::with_capacity(1 << 17);
    let _ = write!(
        buf,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="{MAIN}" uniqueCount="{}">"#,
        cols as u64 + uniques
    );
    for c in 0..cols {
        let _ = write!(buf, "<si><t>Cột {}</t></si>", c + 1);
    }
    for i in 0..uniques {
        let _ = write!(buf, "<si><t>Mục {i:07} ổn</t></si>");
        if buf.len() > 1 << 16 {
            zip.write_all(buf.as_bytes()).unwrap();
            buf.clear();
        }
    }
    buf.push_str("</sst>");
    zip.write_all(buf.as_bytes()).unwrap();
    buf.clear();

    // The worksheet, streamed.
    let letters: Vec<String> = (1..=cols as usize).map(col_letters).collect();
    let last_row = rows + 1;
    zip.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
    let _ = write!(
        buf,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:{}{last_row}"/><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="{cols}" width="13" customWidth="1"/></cols><sheetData><row r="1">"#,
        letters[cols as usize - 1]
    );
    for (c, l) in letters.iter().enumerate() {
        let _ = write!(buf, r#"<c r="{l}1" s="4" t="s"><v>{c}</v></c>"#);
    }
    buf.push_str("</row>");
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let base = cols as u64;
    let mut merges = Vec::new();
    for r in 2..=last_row {
        let section = mode == LargeMode::Mixed && r % 50 == 0;
        let hidden = mode == LargeMode::Filtered && r % 3 != 0;
        if hidden {
            let _ = write!(buf, r#"<row r="{r}" hidden="1">"#);
        } else {
            let _ = write!(buf, r#"<row r="{r}">"#);
        }
        if section {
            let _ = write!(
                buf,
                r#"<c r="A{r}" s="2" t="inlineStr"><is><t>Phần {}</t></is></c>"#,
                r / 50
            );
            if cols >= 4 {
                merges.push(format!("A{r}:{}{r}", letters[3]));
            }
            buf.push_str("</row>");
            continue;
        }
        for (c, l) in letters.iter().enumerate() {
            let v = next();
            let i = (r as u64 - 2) * cols as u64 + c as u64;
            match mode {
                LargeMode::Numeric => {
                    let _ = write!(
                        buf,
                        r#"<c r="{l}{r}"><v>{}.{:02}</v></c>"#,
                        v % 100_000,
                        v % 100
                    );
                }
                LargeMode::SstHeavy => {
                    let id = base + (i.wrapping_mul(2_654_435_761) % uniques);
                    let _ = write!(buf, r#"<c r="{l}{r}" t="s"><v>{id}</v></c>"#);
                }
                LargeMode::Filtered => {
                    if c % 2 == 0 {
                        let id = base + v % SMALL_SET;
                        let _ = write!(buf, r#"<c r="{l}{r}" t="s"><v>{id}</v></c>"#);
                    } else {
                        let _ = write!(buf, r#"<c r="{l}{r}"><v>{}</v></c>"#, v % 10_000);
                    }
                }
                LargeMode::Mixed => match c % 6 {
                    0 => {
                        let id = base + v % SMALL_SET;
                        let _ = write!(buf, r#"<c r="{l}{r}" t="s"><v>{id}</v></c>"#);
                    }
                    1 => {
                        let _ = write!(buf, r#"<c r="{l}{r}"><v>{}.5</v></c>"#, v % 1_000);
                    }
                    2 if c >= 1 => {
                        let prev = &letters[c - 1];
                        let n = (v % 1_000) as f64 + 0.5;
                        let _ = write!(
                            buf,
                            r#"<c r="{l}{r}"><f>{prev}{r}*2</f><v>{}</v></c>"#,
                            n * 2.0
                        );
                    }
                    3 => {
                        let _ = write!(
                            buf,
                            r#"<c r="{l}{r}" s="1"><v>{}</v></c>"#,
                            45_000 + v % 1_000
                        );
                    }
                    4 => {
                        let _ = write!(
                            buf,
                            r#"<c r="{l}{r}" s="3" t="s"><v>{}</v></c>"#,
                            base + v % 64
                        );
                    }
                    _ => {
                        let _ = write!(buf, r#"<c r="{l}{r}" t="b"><v>{}</v></c>"#, v % 2);
                    }
                },
            }
        }
        buf.push_str("</row>");
        if buf.len() > 1 << 16 {
            zip.write_all(buf.as_bytes()).unwrap();
            buf.clear();
        }
    }
    buf.push_str("</sheetData>");
    if mode == LargeMode::Filtered {
        let _ = write!(
            buf,
            r#"<autoFilter ref="A1:{}{last_row}"/>"#,
            letters[cols as usize - 1]
        );
    }
    if !merges.is_empty() {
        let _ = write!(buf, r#"<mergeCells count="{}">"#, merges.len());
        for m in &merges {
            let _ = write!(buf, r#"<mergeCell ref="{m}"/>"#);
        }
        buf.push_str("</mergeCells>");
    }
    buf.push_str("</worksheet>");
    zip.write_all(buf.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

/// Value columns of [`styled_blanks_book`]: its data sits in these first columns.
pub const STYLED_BLANKS_VALUE_COLS: u32 = 23;

/// A sheet that is mostly styled empty cells, the shape of a template copied out to the last
/// columns: `rows` rows, each writing every one of its `cols` cells (`cols` ≥ 24, at most
/// 16 384), of which only the first [`STYLED_BLANKS_VALUE_COLS`] hold data (about one in
/// forty of them left blank), and the rest are `<c r=".." s="N"/>`. `<dimension>` spans the
/// whole width. Styles: 0 default, 1 date, 4 header fill, 5 thin border, 6 a font only
/// (draws nothing), 7 light fill. Past the data, row cells take style 6, except:
/// - columns 24 to `cols` default to style 5 in `<cols>`, and every 5th row writes its blanks
///   with that style (a visible format equal to the column default);
/// - every 50th row is formatted as a whole (`<row s="7" customFormat="1">`) and writes its
///   blanks with style 7 (equal to the row default);
/// - row 10 (1-based) has a border box of style 5 blanks in columns 24..=40 under a
///   column default of 6 for column 40 (a visible format past the data);
/// - a few formulas with cached values and two merges.
///
/// The worksheet XML (about 280 MB for 900 × 16 379) is streamed into the zip writer.
/// Deterministic.
pub fn styled_blanks_book(rows: u32, cols: u32) -> Vec<u8> {
    use std::fmt::Write as _;
    use std::io::Write;

    let cols = cols.clamp(STYLED_BLANKS_VALUE_COLS + 1, 16_384);
    let (mut zip, opts) = package_start();
    put(
        &mut zip,
        opts,
        "xl/styles.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><i/><sz val="10"/><name val="Calibri"/></font></fonts><fills count="4"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFDDEBF7"/></patternFill></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFF2CC"/></patternFill></fill></fills><borders count="2"><border/><border><left style="thin"/><right style="thin"/><top style="thin"/><bottom style="thin"/></border></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="8"><xf/><xf numFmtId="14" applyNumberFormat="1"/><xf/><xf/><xf fillId="2" applyFill="1"/><xf borderId="1" applyBorder="1"/><xf fontId="1" applyFont="1"/><xf fillId="3" applyFill="1"/></cellXfs></styleSheet>"#
        ),
    );
    let names = ["Mã", "Tên", "Nhóm", "Kho", "Ghi chú", "Đơn vị", "Mục", "Kỳ"];
    zip.start_file("xl/sharedStrings.xml", opts).unwrap();
    let mut buf = String::with_capacity(1 << 17);
    let _ = write!(
        buf,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="{MAIN}" uniqueCount="{}">"#,
        names.len() + 200
    );
    for n in names {
        let _ = write!(buf, "<si><t>{n}</t></si>");
    }
    for i in 0..200 {
        let _ = write!(buf, "<si><t>Mục {i:04} ổn</t></si>");
    }
    buf.push_str("</sst>");
    zip.write_all(buf.as_bytes()).unwrap();
    buf.clear();

    let letters: Vec<String> = (1..=cols as usize).map(col_letters).collect();
    let v = STYLED_BLANKS_VALUE_COLS as usize;
    zip.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
    let _ = write!(
        buf,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:{}{rows}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="{v}" width="12" customWidth="1"/><col min="{}" max="39" width="9" customWidth="1" style="5"/><col min="40" max="40" width="9" customWidth="1" style="6"/><col min="41" max="{cols}" width="9" customWidth="1" style="5"/></cols><sheetData>"#,
        letters[cols as usize - 1],
        v + 1,
    );
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for r in 1..=rows {
        let whole_row = r % 50 == 0;
        let blank_style = if whole_row {
            7
        } else if r % 5 == 0 {
            5
        } else {
            6
        };
        if whole_row {
            let _ = write!(
                buf,
                r#"<row r="{r}" spans="1:{cols}" s="7" customFormat="1">"#
            );
        } else {
            let _ = write!(buf, r#"<row r="{r}" spans="1:{cols}">"#);
        }
        for (c, l) in letters.iter().enumerate() {
            let n = next();
            if c >= v {
                let s = if r == 10 && c < 40 { 5 } else { blank_style };
                let _ = write!(buf, r#"<c r="{l}{r}" s="{s}"/>"#);
                continue;
            }
            if r == 1 {
                let s = 4;
                let _ = write!(
                    buf,
                    r#"<c r="{l}{r}" s="{s}" t="s"><v>{}</v></c>"#,
                    c % names.len()
                );
                continue;
            }
            if n % 40 == 0 {
                let _ = write!(buf, r#"<c r="{l}{r}" s="{blank_style}"/>"#);
                continue;
            }
            match c % 4 {
                0 => {
                    let id = names.len() as u64 + n % 200;
                    let _ = write!(buf, r#"<c r="{l}{r}" t="s"><v>{id}</v></c>"#);
                }
                1 => {
                    let _ = write!(buf, r#"<c r="{l}{r}"><v>{}.25</v></c>"#, n % 10_000);
                }
                2 => {
                    let _ = write!(
                        buf,
                        r#"<c r="{l}{r}" s="1"><v>{}</v></c>"#,
                        45_000 + n % 1_000
                    );
                }
                _ if (r == 2 || r == 3 || r == rows) && c == 3 => {
                    let _ = write!(buf, r#"<c r="{l}{r}"><f>B{r}*2</f><v>{}</v></c>"#, n % 100);
                }
                _ => {
                    let _ = write!(buf, r#"<c r="{l}{r}"><v>{}</v></c>"#, n % 1_000);
                }
            }
        }
        buf.push_str("</row>");
        if buf.len() > 1 << 16 {
            zip.write_all(buf.as_bytes()).unwrap();
            buf.clear();
        }
    }
    buf.push_str(
        r#"</sheetData><mergeCells count="2"><mergeCell ref="A1:B1"/><mergeCell ref="E4:F5"/></mergeCells></worksheet>"#,
    );
    zip.write_all(buf.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

/// The letters of 1-based column `n` (`1` → `A`).
fn col_letters(mut n: usize) -> String {
    let mut s = Vec::new();
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}
