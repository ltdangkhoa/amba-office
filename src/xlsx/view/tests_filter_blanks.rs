//! The sheet's AutoFilter is read by the worksheet parse: a sheet of styled blanks out to the
//! last column, whose XML is past the per-part cap of a whole-part read, still has its filter,
//! its funnel column and its hidden rows; a custom view's filter is not the sheet's.

use std::io::Write;

use super::{sheet_layout, ViewWorkbook};
use crate::zip_limits::{read_entry_limited, Limits};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// Data columns of [`filter_blanks_book`] (A..AM); column G holds the filtered value.
const DATA_COLS: u32 = 39;
/// The filtered column (G).
const FILTER_COL: u32 = 6;

fn letters(mut n: u32) -> String {
    let mut s = Vec::new();
    n += 1;
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

fn put(
    zip: &mut zip::ZipWriter<std::io::Cursor<Vec<u8>>>,
    opts: zip::write::SimpleFileOptions,
    name: &str,
    body: &str,
) {
    zip.start_file(name, opts).unwrap();
    zip.write_all(body.as_bytes()).unwrap();
}

/// Whether data row `r` (1-based, 2..) passes the filter `G = "Kho A"`: one row in three fails.
fn passes(r: u32) -> bool {
    !r.is_multiple_of(3)
}

/// A one-sheet book ("Sheet"): `rows` rows, values in the first [`DATA_COLS`] columns, every
/// row then written out to column `cols` (1-based) with empty cells of a style that draws
/// nothing (a font only), `<autoFilter ref="A1:{last}{rows}">` filtering column G on one value
/// with the rows that fail it `hidden="1"`, as Excel writes them, and the sheet's
/// `_xlnm._FilterDatabase` over the same range. `extra` goes after the filter (custom views).
fn filter_blanks_book(rows: u32, cols: u32, extra: &str) -> Vec<u8> {
    use zip::write::SimpleFileOptions;
    let opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1))
        .large_file(true);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let last = letters(cols - 1);
    put(
        &mut zip,
        opts,
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#,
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
<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets><sheet name="Sheet" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">'Sheet'!$A$1:${last}${rows}</definedName></definedNames></workbook>"#
        ),
    );
    put(
        &mut zip,
        opts,
        "xl/_rels/workbook.xml.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdS" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#
        ),
    );
    put(
        &mut zip,
        opts,
        "xl/styles.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{MAIN}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><i/><sz val="10"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf/><xf fontId="1" applyFont="1"/></cellXfs></styleSheet>"#
        ),
    );

    let names: Vec<String> = (0..cols).map(letters).collect();
    zip.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
    let mut buf = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:{last}{rows}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData>"#
    );
    for r in 1..=rows {
        let hidden = if r > 1 && !passes(r) {
            r#" hidden="1""#
        } else {
            ""
        };
        let ht = if r == 1 {
            r#" ht="52.5" customHeight="1""#
        } else {
            ""
        };
        buf.push_str(&format!(r#"<row r="{r}" spans="1:{cols}"{ht}{hidden}>"#));
        for (c, l) in names.iter().enumerate() {
            let c = c as u32;
            if c >= DATA_COLS {
                buf.push_str(&format!(r#"<c r="{l}{r}" s="1"/>"#));
            } else if r == 1 {
                buf.push_str(&format!(
                    r#"<c r="{l}{r}" t="inlineStr"><is><t>H{c}</t></is></c>"#
                ));
            } else if c == FILTER_COL {
                let v = if passes(r) { "Kho A" } else { "Kho B" };
                buf.push_str(&format!(
                    r#"<c r="{l}{r}" t="inlineStr"><is><t>{v}</t></is></c>"#
                ));
            } else {
                buf.push_str(&format!(r#"<c r="{l}{r}"><v>{}</v></c>"#, r * 100 + c));
            }
        }
        buf.push_str("</row>");
        if buf.len() > 1 << 16 {
            zip.write_all(buf.as_bytes()).unwrap();
            buf.clear();
        }
    }
    buf.push_str(&format!(
        r#"</sheetData><autoFilter ref="A1:{last}{rows}"><filterColumn colId="{FILTER_COL}"><filters><filter val="Kho A"/></filters></filterColumn></autoFilter>{extra}</worksheet>"#
    ));
    zip.write_all(buf.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

/// The checks every size shares: the filter's range and column, its hidden rows, the layout's
/// extent at the data.
fn check(wb: &ViewWorkbook, rows: u32, cols: u32) {
    let f = wb
        .auto_filter("Sheet")
        .unwrap()
        .expect("the sheet's filter");
    assert_eq!((f.range.first_row, f.range.first_col), (0, 0));
    assert_eq!((f.range.last_row, f.range.last_col), (rows - 1, cols - 1));
    assert_eq!(f.columns.len(), 1);
    assert_eq!(f.columns[0].col, FILTER_COL);
    assert_eq!(f.columns[0].values, vec!["Kho A".to_string()]);
    let sheet = wb.sheet("Sheet").unwrap();
    assert_eq!(sheet.auto_filter(), Some(&f));
    for r in 1..rows {
        assert_eq!(sheet.row_hidden(r), !passes(r + 1), "row {}", r + 1);
    }
    assert!(!sheet.row_hidden(0));
    // The styled blanks draw nothing: the extent stops at the data, far inside the filter.
    let layout = sheet_layout(&sheet);
    assert_eq!(layout.last_col, Some(DATA_COLS - 1));
}

#[test]
fn a_filter_over_styled_blanks_is_read_by_the_parse() {
    let wb = ViewWorkbook::from_bytes(filter_blanks_book(60, 400, "")).unwrap();
    check(&wb, 60, 400);
}

#[test]
fn a_custom_view_filter_is_not_the_sheets() {
    let view = r#"<customSheetViews><customSheetView guid="{00000000-0000-0000-0000-000000000001}"><autoFilter ref="B1:C5"/></customSheetView></customSheetViews>"#;
    let wb = ViewWorkbook::from_bytes(filter_blanks_book(20, 60, view)).unwrap();
    check(&wb, 20, 60);
}

/// The shape that lost the buttons: 900 rows × 16 379 columns (to XEY), its worksheet XML
/// past the 256 MB cap a whole-part read has, so the filter must come from the parse.
#[test]
fn a_filter_on_a_sheet_past_the_part_cap_keeps_its_buttons_and_hidden_rows() {
    let (rows, cols) = (900, 16_379);
    let bytes = filter_blanks_book(rows, cols, "");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let size = zip.by_name("xl/worksheets/sheet1.xml").unwrap().size();
    assert!(
        size > Limits::DEFAULT.max_part_bytes,
        "the sheet XML ({size} bytes) is past the part cap"
    );
    // A whole-part read, as the filter read was before, refuses it.
    let mut f = zip.by_name("xl/worksheets/sheet1.xml").unwrap();
    assert!(read_entry_limited(&mut f, &Limits::default(), &mut 0).is_err());
    drop(f);
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    check(&wb, rows, cols);
    assert_eq!(letters(cols - 1), "XEY");
}
