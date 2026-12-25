//! A synthetic "bloated" workbook with the shape of report files that were
//! saved through many versions of Excel: about 600 rows of data in a few columns, but every
//! row carries styled empty cells out to column XFB (two million `<c>` in all), the styles
//! part lists tens of thousands of named styles nobody uses, the first 7 columns and 2 rows
//! are frozen and the sheet was saved at 70 % zoom. Tests and the QA fixture build it in
//! memory; its values are made up.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// The big sheet's name and package part.
pub const BLOATED_SHEET: &str = "Big sheet";
pub const BLOATED_PART: &str = "xl/worksheets/sheet2.xml";

/// Shape of the generated workbook.
#[derive(Clone, Copy, Debug)]
pub struct Bloat {
    /// Rows of the big sheet.
    pub rows: u32,
    /// Columns of data (with values) from A.
    pub data_cols: u32,
    /// Styled empty cells per row after the data, ending with one at XFB.
    pub empty_per_row: u32,
    /// `cellStyleXfs` and `cellStyles` entries.
    pub named_styles: u32,
    /// `cellXfs` entries.
    pub cell_xfs: u32,
}

impl Bloat {
    /// The size of the reported file: 628 rows of data in A–BH, ~2M cells, 56,613 named styles, 1,101 xfs.
    pub const FULL: Bloat = Bloat { rows: 628, data_cols: 60, empty_per_row: 3_190, named_styles: 56_613, cell_xfs: 1_101 };
    /// A small one with the same features, for quick tests.
    pub const SMALL: Bloat = Bloat { rows: 40, data_cols: 10, empty_per_row: 60, named_styles: 300, cell_xfs: 40 };
}

/// The last column of the styled empty cells (XFB), 0-based.
pub const XFB: u32 = 16_381;

fn col_name(mut c: u32) -> String {
    let mut s = Vec::new();
    c += 1;
    while c > 0 {
        let r = (c - 1) % 26;
        s.push(b'A' + r as u8);
        c = (c - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// Column widths of A–G as in the report (about 110 characters together).
const FROZEN_WIDTHS: [f64; 7] = [14.453125, 11.54296875, 21.28125, 10.54296875, 11.54296875, 19.7265625, 21.57421875];

fn sheet_xml(b: Bloat) -> String {
    let mut s = String::with_capacity((b.rows as usize) * (b.empty_per_row as usize + b.data_cols as usize) * 22 + 4096);
    s.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    s.push_str("\r\n");
    s.push_str(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#);
    s.push_str(&format!(r#"<dimension ref="A1:XFB{}"/>"#, b.rows));
    s.push_str(r#"<sheetViews><sheetView showGridLines="0" tabSelected="1" zoomScale="70" zoomScaleNormal="70" workbookViewId="0"><pane xSplit="7" ySplit="2" topLeftCell="H3" activePane="bottomRight" state="frozen"/><selection pane="bottomRight" activeCell="H3" sqref="H3"/></sheetView></sheetViews>"#);
    s.push_str(r#"<sheetFormatPr defaultColWidth="18.54296875" defaultRowHeight="14.5"/><cols>"#);
    for (i, w) in FROZEN_WIDTHS.iter().enumerate() {
        s.push_str(&format!(r#"<col min="{0}" max="{0}" width="{w}" style="3" customWidth="1"/>"#, i + 1));
    }
    s.push_str(r#"<col min="8" max="16384" width="18.54296875" style="3"/></cols><sheetData>"#);
    for r in 1..=b.rows {
        if r % 7 == 0 {
            s.push_str(&format!(r#"<row r="{r}" spans="1:16382" s="3" customFormat="1" ht="18.649999999999999" customHeight="1">"#));
        } else {
            s.push_str(&format!(r#"<row r="{r}" spans="1:16382" s="3" customFormat="1">"#));
        }
        for c in 0..b.data_cols {
            let at = format!("{}{r}", col_name(c));
            if r <= 2 {
                s.push_str(&format!(r#"<c r="{at}" s="1" t="inlineStr"><is><t>Cột {} hàng {r}</t></is></c>"#, c + 1));
            } else if c % 3 == 0 {
                s.push_str(&format!(r#"<c r="{at}" s="2" t="inlineStr"><is><t>Mục {r}-{c}</t></is></c>"#));
            } else {
                s.push_str(&format!(r#"<c r="{at}" s="2"><v>{}</v></c>"#, r * 10 + c));
            }
        }
        // Styled empty cells drawing nothing (alignment and font only), the last at XFB.
        let n = b.empty_per_row.max(1);
        for k in 0..n {
            let c = if k + 1 == n { XFB } else { b.data_cols + k };
            let st = 3 + (r + k) % (b.cell_xfs - 3).max(1);
            s.push_str(&format!(r#"<c r="{}{r}" s="{st}"/>"#, col_name(c)));
        }
        s.push_str("</row>");
    }
    s.push_str(r#"</sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#);
    s
}

fn styles_xml(b: Bloat) -> String {
    let mut s = String::with_capacity(b.named_styles as usize * 220 + 65_536);
    s.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    s.push_str("\r\n");
    s.push_str(r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#);
    s.push_str(r##"<numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0"/></numFmts>"##);
    s.push_str(r#"<fonts count="3"><font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font><font><b/><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font><font><sz val="10"/><name val="Arial"/><family val="2"/></font></fonts>"#);
    s.push_str(r#"<fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/><bgColor indexed="64"/></patternFill></fill></fills>"#);
    s.push_str(r#"<borders count="2"><border><left/><right/><top/><bottom/><diagonal/></border><border><left style="thin"><color indexed="64"/></left><right style="thin"><color indexed="64"/></right><top style="thin"><color indexed="64"/></top><bottom style="thin"><color indexed="64"/></bottom><diagonal/></border></borders>"#);
    s.push_str(&format!(r#"<cellStyleXfs count="{}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>"#, b.named_styles));
    for i in 1..b.named_styles {
        s.push_str(&format!(r#"<xf numFmtId="{}" fontId="2" fillId="0" borderId="0" applyFont="0" applyFill="0" applyBorder="0" applyAlignment="0" applyProtection="0"/>"#, [0, 9, 43, 164][i as usize % 4]));
    }
    s.push_str("</cellStyleXfs>");
    s.push_str(&format!(r#"<cellXfs count="{}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#, b.cell_xfs));
    s.push_str(r#"<xf numFmtId="0" fontId="1" fillId="2" borderId="1" xfId="0" applyFont="1" applyFill="1" applyBorder="1"/>"#);
    s.push_str(r#"<xf numFmtId="164" fontId="0" fillId="0" borderId="1" xfId="0" applyNumberFormat="1" applyBorder="1"/>"#);
    for i in 3..b.cell_xfs {
        s.push_str(&format!(r#"<xf numFmtId="0" fontId="{}" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="center"/></xf>"#, i % 2));
    }
    s.push_str("</cellXfs>");
    s.push_str(&format!(r#"<cellStyles count="{}"><cellStyle name="Normal" xfId="0" builtinId="0"/>"#, b.named_styles));
    for i in 1..b.named_styles {
        s.push_str(&format!(r#"<cellStyle name="Kiểu cũ {i}" xfId="{i}"/>"#));
    }
    s.push_str(r#"</cellStyles><dxfs count="0"/><tableStyles count="0" defaultTableStyle="TableStyleMedium2" defaultPivotStyle="PivotStyleLight16"/></styleSheet>"#);
    s
}

/// The workbook: the bloated sheet ([`BLOATED_SHEET`], first tab, part `sheet2.xml`), then a small "Ghi chú" sheet.
pub fn bloated_workbook(b: Bloat) -> Vec<u8> {
    let parts: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>"#.into()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>"#.into()),
        ("docProps/app.xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Microsoft Excel</Application></Properties>"#.into()),
        ("xl/workbook.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><bookViews><workbookView activeTab="0"/></bookViews><sheets><sheet name="{BLOATED_SHEET}" sheetId="2" r:id="rId2"/><sheet name="Ghi chú" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="Kỳ">'Ghi chú'!$B$1</definedName></definedNames></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.into()),
        ("xl/worksheets/sheet1.xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:B1"/><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Kỳ báo cáo</t></is></c><c r="B1" t="inlineStr"><is><t>2022-06</t></is></c></row></sheetData></worksheet>"#.into()),
        (BLOATED_PART, sheet_xml(b)),
        ("xl/styles.xml", styles_xml(b)),
    ];
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    let o = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, body) in parts {
        w.start_file(name, o).expect("zip entry");
        w.write_all(body.as_bytes()).expect("zip write");
    }
    w.finish().expect("zip finish").into_inner()
}
