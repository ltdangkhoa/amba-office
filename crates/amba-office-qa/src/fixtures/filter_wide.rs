//! AutoFilter over a sheet of styled blanks (`x-filter-wide`). Made-up
//! values only. One sheet `Kho`: a tall header
//! row (`ht="52.5"`), values in the first [`DATA_COLS`] columns (A..AM), every row then
//! written out to the last column with empty cells of a style that draws nothing (an export
//! that formatted whole rows), and `<autoFilter ref="A1:{last}{rows}">` keeping `Kho A` in
//! column G ([`FILTER_COL`]), the rows that fail it `hidden="1"`, with the
//! sheet's `_xlnm._FilterDatabase`. Kinds:
//! - `filter-blanks-wide`: [`WIDE_ROWS`] × [`WIDE_COLS`] (to XEY): the worksheet XML is past
//!   the 256 MB a whole-part read takes (the shape that lost its ▾ buttons). The zip is small
//!   (deflated repeats), the sheet is streamed row by row.
//! - `filter-blanks-tall`: [`TALL_ROWS`] × [`TALL_COLS`], the same shape, quick to open.

use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

pub const WIDE_ROWS: u32 = 900;
pub const WIDE_COLS: u32 = 16_379;
pub const TALL_ROWS: u32 = 60;
pub const TALL_COLS: u32 = 400;
/// Data columns (A..AM).
pub const DATA_COLS: u32 = 39;
/// The filtered column (G, 0-based).
pub const FILTER_COL: u32 = 6;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// Writes the fixture of `kind`; `None` when it is not one of these.
pub fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    Some(match kind {
        "filter-blanks-wide" => filter_blanks_xlsx(path, WIDE_ROWS, WIDE_COLS),
        "filter-blanks-tall" => filter_blanks_xlsx(path, TALL_ROWS, TALL_COLS),
        _ => return None,
    })
}

/// Whether data row `r` (1-based, 2..) keeps `Kho A`: one row in three does not (hidden).
pub fn passes(r: u32) -> bool {
    !r.is_multiple_of(3)
}

fn col_name(col: u32) -> String {
    let mut n = col + 1;
    let mut s = Vec::new();
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// The header text of data column `c`.
pub fn header(c: u32) -> String {
    match c {
        0 => "Mã hàng".into(),
        FILTER_COL => "Kho".into(),
        _ => format!("Cột {}", c + 1),
    }
}

pub fn filter_blanks_xlsx(path: &Path, rows: u32, cols: u32) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    let z = |e: zip::result::ZipError| e.to_string();
    let file = std::fs::File::create(path).map_err(e)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(1));
    let last = col_name(cols - 1);
    let parts = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.to_string()),
        ("_rels/.rels", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#)),
        ("xl/workbook.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets><sheet name="Kho" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Kho!$A$1:${last}${rows}</definedName></definedNames></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdS" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#)),
        // xf 1: a font only (draws nothing on a blank); xf 2: the bold, wrapped header.
        ("xl/styles.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><fonts count="3"><font><sz val="11"/><name val="Calibri"/></font><font><i/><sz val="10"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="3"><xf/><xf fontId="1" applyFont="1"/><xf fontId="2" applyFont="1" applyAlignment="1"><alignment vertical="center" wrapText="1"/></xf></cellXfs></styleSheet>"#)),
    ];
    for (name, body) in parts {
        zip.start_file(name, opts).map_err(z)?;
        zip.write_all(body.as_bytes()).map_err(e)?;
    }
    let names: Vec<String> = (0..cols).map(col_name).collect();
    zip.start_file("xl/worksheets/sheet1.xml", opts).map_err(z)?;
    let mut buf = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:{last}{rows}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="{DATA_COLS}" width="12" customWidth="1"/></cols><sheetData>"#
    );
    for r in 1..=rows {
        let hidden = if r > 1 && !passes(r) { r#" hidden="1""# } else { "" };
        let ht = if r == 1 { r#" ht="52.5" customHeight="1""# } else { "" };
        let _ = write!(buf, r#"<row r="{r}" spans="1:{cols}"{ht}{hidden}>"#);
        for (c, l) in names.iter().enumerate() {
            let c = c as u32;
            if c >= DATA_COLS {
                let _ = write!(buf, r#"<c r="{l}{r}" s="1"/>"#);
            } else if r == 1 {
                let _ = write!(buf, r#"<c r="{l}{r}" s="2" t="inlineStr"><is><t>{}</t></is></c>"#, header(c));
            } else if c == 0 {
                let _ = write!(buf, r#"<c r="{l}{r}" t="inlineStr"><is><t>MH-{r:04}</t></is></c>"#);
            } else if c == FILTER_COL {
                let v = if passes(r) { "Kho A" } else { "Kho B" };
                let _ = write!(buf, r#"<c r="{l}{r}" t="inlineStr"><is><t>{v}</t></is></c>"#);
            } else {
                let _ = write!(buf, r#"<c r="{l}{r}"><v>{}</v></c>"#, r * 100 + c);
            }
        }
        buf.push_str("</row>");
        if buf.len() > 1 << 20 {
            zip.write_all(buf.as_bytes()).map_err(e)?;
            buf.clear();
        }
    }
    let _ = write!(
        buf,
        r#"</sheetData><autoFilter ref="A1:{last}{rows}"><filterColumn colId="{FILTER_COL}"><filters><filter val="Kho A"/></filters></filterColumn></autoFilter><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#
    );
    zip.write_all(buf.as_bytes()).map_err(e)?;
    zip.finish().map_err(z)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use amba_office::xlsx::view::ViewWorkbook;

    fn check(path: &Path, rows: u32, cols: u32) {
        let wb = ViewWorkbook::open(path).unwrap();
        let f = wb.auto_filter("Kho").unwrap().expect("the sheet's filter");
        assert_eq!((f.range.last_row, f.range.last_col), (rows - 1, cols - 1));
        assert_eq!(f.columns.len(), 1);
        assert_eq!(f.columns[0].col, FILTER_COL);
        let s = wb.sheet("Kho").unwrap();
        for r in 1..rows {
            assert_eq!(s.row_hidden(r), !passes(r + 1), "row {}", r + 1);
        }
        assert_eq!(s.row_height(0), 52.5);
    }

    #[test]
    fn the_tall_header_book_has_its_filter_and_hidden_rows() {
        let dir = std::env::temp_dir().join(format!("amba-qa-filter-tall-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("k.xlsx");
        write("filter-blanks-tall", &p).unwrap().unwrap();
        check(&p, TALL_ROWS, TALL_COLS);
        assert_eq!(col_name(WIDE_COLS - 1), "XEY");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The full size: the sheet XML is past the 256 MB part cap; the file stays small.
    /// `cargo test -p amba-office-qa filter_wide -- --ignored --nocapture`
    #[test]
    #[ignore = "writes and parses a 280 MB sheet XML"]
    fn the_wide_book_is_past_the_part_cap_and_keeps_its_filter() {
        let dir = std::env::temp_dir().join(format!("amba-qa-filter-wide-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("k.xlsx");
        let t = std::time::Instant::now();
        write("filter-blanks-wide", &p).unwrap().unwrap();
        let file = std::fs::metadata(&p).unwrap().len();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&p).unwrap()).unwrap();
        let part = zip.by_name("xl/worksheets/sheet1.xml").unwrap().size();
        eprintln!("filter-blanks-wide: {file} B file, {part} B sheet XML, written in {:?}", t.elapsed());
        assert!(part > 256 * 1024 * 1024, "{part}");
        assert!(file < 100 * 1024 * 1024, "{file}");
        let t = std::time::Instant::now();
        check(&p, WIDE_ROWS, WIDE_COLS);
        eprintln!("filter-blanks-wide: parsed in {:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
