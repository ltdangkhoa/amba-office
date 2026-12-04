//! A small BIFF12 writer for synthetic test workbooks: records are assembled by hand with
//! the same encoder a save uses (`records::put_record`) and zipped with the
//! package parts an `.xlsb` needs. `sample` is the two-sheet workbook the tests and the
//! debug app's QA scenarios open.
//!
//! Compiled for tests, with `test-support`, and in debug builds (the app's QA fixtures).

use std::io::Write as _;

use super::records::{put_record, rt};

/// One record: type, size and body.
pub fn rec(t: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    put_record(&mut out, t, body);
    out
}

/// A record with an empty body (BEGIN and END records).
pub fn mark(t: u16) -> Vec<u8> {
    rec(t, &[])
}

/// Little-endian body builder.
#[derive(Default, Clone)]
pub struct B(pub Vec<u8>);

impl B {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    pub fn u16(mut self, v: u16) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u32(mut self, v: u32) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn i32(mut self, v: i32) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn f64(mut self, v: f64) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn raw(mut self, v: &[u8]) -> Self {
        self.0.extend_from_slice(v);
        self
    }
    /// XLWideString.
    pub fn wide(self, s: &str) -> Self {
        let units: Vec<u16> = s.encode_utf16().collect();
        let mut b = self.u32(units.len() as u32);
        for u in units {
            b = b.u16(u);
        }
        b
    }
    /// BrtColor: automatic.
    pub fn auto_color(self) -> Self {
        self.raw(&[0; 8])
    }
    /// BrtColor: an RGB colour.
    pub fn rgb(self, rgb: u32) -> Self {
        let [_, r, g, b] = rgb.to_be_bytes();
        self.raw(&[0x05, 0, 0, 0, r, g, b, 0xFF])
    }
    /// BrtColor: a theme colour with a tint (-1..1).
    pub fn theme(self, index: u8, tint: f64) -> Self {
        let t = (tint * 32767.0).round() as i16;
        self.u8(0x07)
            .u8(index)
            .raw(&t.to_le_bytes())
            .raw(&[0, 0, 0, 0xFF])
    }
    /// BrtColor: a palette index.
    pub fn indexed(self, index: u8) -> Self {
        self.raw(&[0x03, index, 0, 0, 0, 0, 0, 0xFF])
    }
    /// The 8-byte Cell header: column and style.
    pub fn cell(self, col: u32, xf: u32) -> Self {
        self.u32(col).u32(xf & 0x00FF_FFFF)
    }
    /// CellParsedFormula: tokens and extra data.
    pub fn formula(self, rgce: &[u8], rgcb: &[u8]) -> Self {
        self.u32(rgce.len() as u32)
            .raw(rgce)
            .u32(rgcb.len() as u32)
            .raw(rgcb)
    }
    pub fn rfx(self, r1: u32, r2: u32, c1: u32, c2: u32) -> Self {
        self.u32(r1).u32(r2).u32(c1).u32(c2)
    }
}

/// Formula tokens ([MS-XLSB] 2.5.97), in RPN order.
pub mod ptg {
    use super::B;

    /// Column field: 14 bits plus the column- and row-relative flags.
    fn col(c: u16, row_rel: bool, col_rel: bool) -> u16 {
        (c & 0x3FFF) | (u16::from(col_rel) << 14) | (u16::from(row_rel) << 15)
    }
    /// `A1` (relative) or `$A$1` (absolute).
    pub fn cell(row: u32, c: u16, rel: bool) -> Vec<u8> {
        B::new().u8(0x24).u32(row).u16(col(c, rel, rel)).0
    }
    pub fn area(r1: u32, r2: u32, c1: u16, c2: u16, rel: bool) -> Vec<u8> {
        B::new()
            .u8(0x25)
            .u32(r1)
            .u32(r2)
            .u16(col(c1, rel, rel))
            .u16(col(c2, rel, rel))
            .0
    }
    /// A relative reference by offset (shared formulas).
    pub fn cell_n(drow: i32, dcol: i16) -> Vec<u8> {
        B::new()
            .u8(0x2C)
            .i32(drow)
            .u16(col(dcol as u16, true, true))
            .0
    }
    pub fn area_n(dr1: i32, dr2: i32, dc1: i16, dc2: i16) -> Vec<u8> {
        B::new()
            .u8(0x2D)
            .i32(dr1)
            .i32(dr2)
            .u16(col(dc1 as u16, true, true))
            .u16(col(dc2 as u16, true, true))
            .0
    }
    pub fn cell_3d(ixti: u16, row: u32, c: u16, rel: bool) -> Vec<u8> {
        B::new().u8(0x3A).u16(ixti).u32(row).u16(col(c, rel, rel)).0
    }
    pub fn area_3d(ixti: u16, r1: u32, r2: u32, c1: u16, c2: u16) -> Vec<u8> {
        B::new()
            .u8(0x3B)
            .u16(ixti)
            .u32(r1)
            .u32(r2)
            .u16(col(c1, false, false))
            .u16(col(c2, false, false))
            .0
    }
    pub fn int(v: u16) -> Vec<u8> {
        B::new().u8(0x1E).u16(v).0
    }
    pub fn num(v: f64) -> Vec<u8> {
        B::new().u8(0x1F).f64(v).0
    }
    pub fn str(s: &str) -> Vec<u8> {
        let units: Vec<u16> = s.encode_utf16().collect();
        let mut b = B::new().u8(0x17).u16(units.len() as u16);
        for u in units {
            b = b.u16(u);
        }
        b.0
    }
    pub fn name(index: u32) -> Vec<u8> {
        B::new().u8(0x23).u32(index).0
    }
    /// A fixed-argument function.
    pub fn func(index: u16) -> Vec<u8> {
        B::new().u8(0x21).u16(index).0
    }
    pub fn func_var(argc: u8, index: u16) -> Vec<u8> {
        B::new().u8(0x22).u8(argc).u16(index).0
    }
    /// A shared or array formula's cell: the anchor row here, its column in the extra data
    /// (see [`exp_extra`]).
    pub fn exp(row: u32) -> Vec<u8> {
        B::new().u8(0x01).u32(row).0
    }
    pub fn exp_extra(col: u32) -> Vec<u8> {
        col.to_le_bytes().to_vec()
    }
    pub const ADD: u8 = 0x03;
    pub const MUL: u8 = 0x05;
    pub const CONCAT: u8 = 0x08;
}

pub fn row_hdr(row: u32, height: u16, custom: bool, hidden: bool) -> Vec<u8> {
    let flags = u8::from(hidden) << 4 | u8::from(custom) << 5;
    rec(
        rt::ROW_HDR,
        &B::new()
            .u32(row)
            .u32(0)
            .u16(height)
            .u8(0)
            .u8(flags)
            .u8(0)
            .u32(0)
            .0,
    )
}
pub fn blank(col: u32, xf: u32) -> Vec<u8> {
    rec(rt::CELL_BLANK, &B::new().cell(col, xf).0)
}
pub fn real(col: u32, xf: u32, v: f64) -> Vec<u8> {
    rec(rt::CELL_REAL, &B::new().cell(col, xf).f64(v).0)
}
/// An integer as an RK number.
pub fn rk_int(col: u32, xf: u32, v: i32) -> Vec<u8> {
    rec(
        rt::CELL_RK,
        &B::new().cell(col, xf).u32((v << 2) as u32 | 2).0,
    )
}
pub fn isst(col: u32, xf: u32, index: u32) -> Vec<u8> {
    rec(rt::CELL_ISST, &B::new().cell(col, xf).u32(index).0)
}
pub fn st(col: u32, xf: u32, s: &str) -> Vec<u8> {
    rec(rt::CELL_ST, &B::new().cell(col, xf).wide(s).0)
}
pub fn boolean(col: u32, xf: u32, v: bool) -> Vec<u8> {
    rec(rt::CELL_BOOL, &B::new().cell(col, xf).u8(v.into()).0)
}
pub fn error(col: u32, xf: u32, code: u8) -> Vec<u8> {
    rec(rt::CELL_ERROR, &B::new().cell(col, xf).u8(code).0)
}
pub fn fmla_num(col: u32, xf: u32, v: f64, rgce: &[u8], rgcb: &[u8]) -> Vec<u8> {
    let body = B::new().cell(col, xf).f64(v).u16(0).formula(rgce, rgcb);
    rec(rt::FMLA_NUM, &body.0)
}
pub fn fmla_str(col: u32, xf: u32, v: &str, rgce: &[u8], rgcb: &[u8]) -> Vec<u8> {
    let body = B::new().cell(col, xf).wide(v).u16(0).formula(rgce, rgcb);
    rec(rt::FMLA_STRING, &body.0)
}
/// The shared formula of `r1..=r2` x `c1..=c2`, written after its first cell.
pub fn shr_fmla(range: (u32, u32, u32, u32), rgce: &[u8], rgcb: &[u8]) -> Vec<u8> {
    let (r1, r2, c1, c2) = range;
    let body = B::new().rfx(r1, r2, c1, c2).formula(rgce, rgcb);
    rec(rt::SHR_FMLA, &body.0)
}
/// The array formula of `r1..=r2` x `c1..=c2`, written after its first cell.
pub fn arr_fmla(range: (u32, u32, u32, u32), rgce: &[u8], rgcb: &[u8]) -> Vec<u8> {
    let (r1, r2, c1, c2) = range;
    let body = B::new().rfx(r1, r2, c1, c2).u8(0).formula(rgce, rgcb);
    rec(rt::ARR_FMLA, &body.0)
}
/// Column widths in 1/256 of a character.
pub fn col_info(first: u32, last: u32, width: u32, hidden: bool) -> Vec<u8> {
    let flags = 2 | u16::from(hidden);
    let body = B::new().u32(first).u32(last).u32(width).u32(0).u16(flags);
    rec(rt::COL_INFO, &body.0)
}

/// What a worksheet part holds.
#[derive(Default)]
pub struct SheetSpec {
    /// Used range (first row, last row, first col, last col).
    pub dim: (u32, u32, u32, u32),
    pub grid: bool,
    /// Frozen (columns, rows).
    pub frozen: Option<(u32, u32)>,
    /// Default row height in twips (BrtWsFmtInfo), if any.
    pub default_height: Option<u16>,
    /// BrtColInfo records.
    pub cols: Vec<Vec<u8>>,
    /// Row headers and cell records, in order.
    pub data: Vec<Vec<u8>>,
    /// (first row, last row, first col, last col).
    pub merges: Vec<(u32, u32, u32, u32)>,
    /// Records written between the cell table and the merges (protection, filter, ...).
    pub after_data: Vec<Vec<u8>>,
    /// Records written before BrtEndSheet (unknown records for ledger tests).
    pub tail: Vec<Vec<u8>>,
}

pub fn sheet_part(s: &SheetSpec) -> Vec<u8> {
    let mut out = mark(rt::BEGIN_SHEET);
    let (r1, r2, c1, c2) = s.dim;
    out.extend(rec(rt::WS_DIM, &B::new().rfx(r1, r2, c1, c2).0));
    out.extend(mark(rt::BEGIN_WS_VIEWS));
    let flags: u16 = 0x0318 | if s.grid { 0x04 } else { 0 };
    let view = B::new()
        .u16(flags)
        .raw(&[0; 12])
        .u8(0x40)
        .raw(&[0; 3])
        .u16(100)
        .raw(&[0; 6])
        .u32(0);
    out.extend(rec(rt::BEGIN_WS_VIEW, &view.0));
    if let Some((x, y)) = s.frozen {
        let pane = match (x > 0, y > 0) {
            (true, true) => 0,
            (false, true) => 2,
            _ => 1,
        };
        let body = B::new()
            .f64(x as f64)
            .f64(y as f64)
            .u32(y)
            .u32(x)
            .u32(pane)
            .u8(1);
        out.extend(rec(rt::PANE, &body.0));
    }
    out.extend(mark(rt::END_WS_VIEW));
    out.extend(mark(rt::END_WS_VIEWS));
    if let Some(h) = s.default_height {
        let body = B::new().u32(0xFFFF_FFFF).u16(8).u16(h).u16(0).u8(0).u8(0);
        out.extend(rec(rt::WS_FMT_INFO, &body.0));
    }
    if !s.cols.is_empty() {
        out.extend(mark(rt::BEGIN_COL_INFOS));
        s.cols.iter().for_each(|c| out.extend(c));
        out.extend(mark(rt::END_COL_INFOS));
    }
    out.extend(mark(rt::BEGIN_SHEET_DATA));
    s.data.iter().for_each(|r| out.extend(r));
    out.extend(mark(rt::END_SHEET_DATA));
    s.after_data.iter().for_each(|r| out.extend(r));
    if !s.merges.is_empty() {
        let n = s.merges.len() as u32;
        out.extend(rec(rt::BEGIN_MERGE_CELLS, &n.to_le_bytes()));
        for &(r1, r2, c1, c2) in &s.merges {
            out.extend(rec(rt::MERGE_CELL, &B::new().rfx(r1, r2, c1, c2).0));
        }
        out.extend(mark(rt::END_MERGE_CELLS));
    }
    s.tail.iter().for_each(|r| out.extend(r));
    out.extend(mark(rt::END_SHEET));
    out
}

/// A defined name: `itab` is the local sheet (`None` for the workbook).
pub fn name_rec(name: &str, itab: Option<u32>, flags: u32, rgce: &[u8]) -> Vec<u8> {
    let body = B::new()
        .u32(flags)
        .u8(0)
        .u32(itab.unwrap_or(u32::MAX))
        .wide(name)
        .formula(rgce, &[])
        .u32(u32::MAX);
    rec(rt::NAME, &body.0)
}

/// What the workbook part holds.
#[derive(Default)]
pub struct BookSpec {
    /// (name, visibility 0/1/2) per sheet; sheet `i` is relationship `rId{i+1}`.
    pub sheets: Vec<(String, u32)>,
    pub date1904: bool,
    /// The active sheet, written as a BrtBookView when set.
    pub active: Option<u32>,
    /// External-sheet entries (supporting book, first sheet, last sheet); one BrtSupSelf.
    pub xti: Vec<(u32, i32, i32)>,
    /// BrtName records.
    pub names: Vec<Vec<u8>>,
}

pub fn workbook_part(b: &BookSpec) -> Vec<u8> {
    let mut out = mark(rt::BEGIN_BOOK);
    let prop = B::new().u32(u32::from(b.date1904)).u32(0).wide("");
    out.extend(rec(rt::WB_PROP, &prop.0));
    if let Some(active) = b.active {
        out.extend(mark(rt::BEGIN_BOOK_VIEWS));
        let view = B::new().raw(&[0; 20]).u32(0).u32(active).u8(0x38);
        out.extend(rec(rt::BOOK_VIEW, &view.0));
        out.extend(mark(rt::END_BOOK_VIEWS));
    }
    out.extend(mark(rt::BEGIN_BUNDLE_SHS));
    for (i, (name, state)) in b.sheets.iter().enumerate() {
        let body = B::new()
            .u32(*state)
            .u32(i as u32 + 1)
            .wide(&format!("rId{}", i + 1))
            .wide(name);
        out.extend(rec(rt::BUNDLE_SH, &body.0));
    }
    out.extend(mark(rt::END_BUNDLE_SHS));
    if !b.xti.is_empty() {
        out.extend(mark(rt::BEGIN_EXTERNALS));
        out.extend(mark(rt::SUP_SELF));
        let mut body = B::new().u32(b.xti.len() as u32);
        for &(sup, first, last) in &b.xti {
            body = body.u32(sup).i32(first).i32(last);
        }
        out.extend(rec(rt::EXTERN_SHEET, &body.0));
        out.extend(mark(rt::END_EXTERNALS));
    }
    b.names.iter().for_each(|n| out.extend(n));
    out.extend(rec(rt::CALC_PROP, &B::new().u32(0).u32(1).0));
    out.extend(mark(rt::END_BOOK));
    out
}

pub fn sst_part(strings: &[&str]) -> Vec<u8> {
    let n = strings.len() as u32;
    let mut out = rec(rt::BEGIN_SST, &B::new().u32(n).u32(n).0);
    for s in strings {
        out.extend(rec(rt::SST_ITEM, &B::new().u8(0).wide(s).0));
    }
    out.extend(mark(rt::END_SST));
    out
}

/// A BrtFont: size in twips, bold, colour (a BrtColor body) and family name.
pub fn font(height: u16, bold: bool, color: B, name: &str) -> Vec<u8> {
    let body = B::new()
        .u16(height)
        .u16(0)
        .u16(if bold { 700 } else { 400 })
        .u16(0)
        .u8(0)
        .u8(2)
        .u8(0)
        .u8(0)
        .raw(&color.0)
        .u8(0)
        .wide(name);
    rec(rt::FONT, &body.0)
}

/// A BrtFill with a pattern (1 solid) and foreground colour.
pub fn fill(pattern: u32, fg: B) -> Vec<u8> {
    let body = B::new()
        .u32(pattern)
        .raw(&fg.0)
        .indexed(64)
        .u32(0)
        .raw(&[0; 40])
        .u32(0);
    rec(rt::FILL, &body.0)
}

/// A BrtBorder with a bottom line of `style` (0 none, 1 thin, 2 medium) in `color`.
pub fn border(bottom: u8, color: B) -> Vec<u8> {
    let none = || B::new().u8(0).u8(0).auto_color();
    let body = B::new()
        .raw(&[0])
        .raw(&none().0)
        .u8(bottom)
        .u8(0)
        .raw(&color.0)
        .raw(&none().0)
        .raw(&none().0)
        .raw(&none().0);
    rec(rt::BORDER, &body.0)
}

/// A BrtXF: number format, font, fill, border and the alignment/protection flags.
pub fn xf(fmt: u16, font: u16, fill: u16, border: u16, flags: u16) -> Vec<u8> {
    let body = B::new()
        .u16(0)
        .u16(fmt)
        .u16(font)
        .u16(fill)
        .u16(border)
        .u8(0)
        .u8(0)
        .u16(flags)
        .u8(0)
        .u8(0);
    rec(rt::XF, &body.0)
}

/// What the styles part holds (whole records from the builders above).
#[derive(Default)]
pub struct StylesSpec {
    pub formats: Vec<(u16, String)>,
    pub fonts: Vec<Vec<u8>>,
    pub fills: Vec<Vec<u8>>,
    pub borders: Vec<Vec<u8>>,
    pub xfs: Vec<Vec<u8>>,
}

fn list(out: &mut Vec<u8>, begin: u16, end: u16, items: &[Vec<u8>]) {
    out.extend(rec(begin, &(items.len() as u32).to_le_bytes()));
    items.iter().for_each(|i| out.extend(i));
    out.extend(mark(end));
}

pub fn styles_part(s: &StylesSpec) -> Vec<u8> {
    let mut out = mark(rt::BEGIN_STYLE_SHEET);
    let fmts: Vec<Vec<u8>> = s
        .formats
        .iter()
        .map(|(id, code)| rec(rt::FMT, &B::new().u16(*id).wide(code).0))
        .collect();
    list(&mut out, rt::BEGIN_FMTS, rt::END_FMTS, &fmts);
    list(&mut out, rt::BEGIN_FONTS, rt::END_FONTS, &s.fonts);
    list(&mut out, rt::BEGIN_FILLS, rt::END_FILLS, &s.fills);
    list(&mut out, rt::BEGIN_BORDERS, rt::END_BORDERS, &s.borders);
    // The cell style XF: its fields must not be read as a cell XF.
    let style_xf = [xf(0, 0, 0, 0, 0x1010)];
    list(
        &mut out,
        rt::BEGIN_CELL_STYLE_XFS,
        rt::END_CELL_STYLE_XFS,
        &style_xf,
    );
    list(&mut out, rt::BEGIN_CELL_XFS, rt::END_CELL_XFS, &s.xfs);
    let normal = rec(
        rt::STYLE,
        &B::new().u32(0).u16(1).u8(0).u8(0).wide("Normal").0,
    );
    list(&mut out, rt::BEGIN_STYLES, rt::END_STYLES, &[normal]);
    out.extend(mark(rt::END_STYLE_SHEET));
    out
}

const CT_MAIN: &str = "application/vnd.ms-excel.sheet.binary.macroEnabled.main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Zips the parts into an `.xlsb` package; `sheets` become `xl/worksheets/sheetN.bin`.
pub fn package(workbook: &[u8], styles: &[u8], sst: Option<&[u8]>, sheets: &[Vec<u8>]) -> Vec<u8> {
    let mut types = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#,
    );
    types.push_str(&format!(
        r#"<Override PartName="/xl/workbook.bin" ContentType="{CT_MAIN}"/><Override PartName="/xl/styles.bin" ContentType="application/vnd.ms-excel.styles"/>"#
    ));
    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for i in 1..=sheets.len() {
        types.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{i}.bin" ContentType="application/vnd.ms-excel.worksheet"/>"#));
        rels.push_str(&format!(
            r#"<Relationship Id="rId{i}" Type="{REL}/worksheet" Target="worksheets/sheet{i}.bin"/>"#
        ));
    }
    let n = sheets.len();
    rels.push_str(&format!(
        r#"<Relationship Id="rId{}" Type="{REL}/styles" Target="styles.bin"/>"#,
        n + 1
    ));
    if sst.is_some() {
        types.push_str(r#"<Override PartName="/xl/sharedStrings.bin" ContentType="application/vnd.ms-excel.sharedStrings"/>"#);
        rels.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="{REL}/sharedStrings" Target="sharedStrings.bin"/>"#,
            n + 2
        ));
    }
    types.push_str("</Types>");
    rels.push_str("</Relationships>");
    let root = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.bin"/></Relationships>"#
    );
    let mut parts: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), types.into_bytes()),
        ("_rels/.rels".into(), root.into_bytes()),
        ("xl/workbook.bin".into(), workbook.to_vec()),
        ("xl/_rels/workbook.bin.rels".into(), rels.into_bytes()),
        ("xl/styles.bin".into(), styles.to_vec()),
    ];
    if let Some(sst) = sst {
        parts.push(("xl/sharedStrings.bin".into(), sst.to_vec()));
    }
    for (i, s) in sheets.iter().enumerate() {
        parts.push((format!("xl/worksheets/sheet{}.bin", i + 1), s.clone()));
    }
    zip_parts(&parts)
}

/// A zip of (name, bytes) entries, deflated, with fixed timestamps.
pub fn zip_parts(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        // A fixed time, so the same parts always give the same bytes (fuzz seeds).
        .last_modified_time(zip::DateTime::default());
    for (name, bytes) in parts {
        zip.start_file(name.as_str(), opts).expect("zip entry");
        zip.write_all(bytes).expect("zip write");
    }
    zip.finish().expect("zip finish").into_inner()
}

/// Shared strings of [`sample`].
pub const SAMPLE_STRINGS: [&str; 3] = ["Doanh thu tháng 1", "Tổng cộng", "Ghi chú"];

/// The styles of [`sample`]: XF 1 is bold red on yellow with a thin bottom border,
/// centred; XF 2 has the number format 164 `#,##0.00 "đ"`.
pub fn sample_styles() -> StylesSpec {
    StylesSpec {
        formats: vec![(164, "#,##0.00 \"đ\"".into())],
        fonts: vec![
            font(220, false, B::new().theme(1, 0.0), "Calibri"),
            font(240, true, B::new().rgb(0xFF0000), "Arial"),
        ],
        fills: vec![
            fill(0, B::new().auto_color()),
            fill(17, B::new().auto_color()),
            fill(1, B::new().rgb(0xFFFF00)),
        ],
        borders: vec![
            border(0, B::new().auto_color()),
            border(1, B::new().rgb(0x0000FF)),
        ],
        xfs: vec![
            xf(0, 0, 0, 0, 0x1010),
            xf(0, 1, 2, 1, 0x1012),
            xf(164, 0, 0, 0, 0x1010),
        ],
    }
}

/// The first sheet of [`sample`], "Doanh thu": numbers in B2:B4, a shared formula
/// `B2*2` in C2:C4, an array formula, a SUM, a cross-sheet reference and a defined name in
/// row 5; A1:C1 merged; column A wide, column F hidden; row 1 tall, row 6 hidden; the first
/// row frozen.
pub fn sample_sheet1() -> SheetSpec {
    use ptg::*;
    let shared = [cell_n(0, -1), int(2), vec![MUL]].concat();
    // Absolute, as calamine's decoder ignores the relative flags of areas.
    let sum = [area(1, 3, 1, 1, false), func_var(1, 4)].concat();
    let array = [area(1, 3, 1, 1, true), int(2), vec![MUL], func_var(1, 4)].concat();
    let cross = [cell_3d(1, 0, 0, false), int(1), vec![ADD]].concat();
    let named = [name(1), func_var(1, 4)].concat();
    let label = [cell(4, 0, true), str("!"), vec![CONCAT]].concat();
    let data = vec![
        row_hdr(0, 600, true, false),
        isst(0, 1, 0),
        row_hdr(1, 300, false, false),
        st(0, 0, "Tháng"),
        real(1, 2, 1500.5),
        fmla_num(2, 0, 3001.0, &exp(1), &exp_extra(2)),
        shr_fmla((1, 3, 2, 2), &shared, &[]),
        row_hdr(2, 300, false, false),
        rk_int(1, 0, 200),
        fmla_num(2, 0, 400.0, &exp(1), &exp_extra(2)),
        row_hdr(3, 300, false, false),
        real(1, 0, -3.25),
        fmla_num(2, 0, -6.5, &exp(1), &exp_extra(2)),
        boolean(3, 0, true),
        error(4, 0, 0x07),
        row_hdr(4, 300, false, false),
        isst(0, 1, 1),
        fmla_num(1, 0, 1697.25, &sum, &[]),
        fmla_num(2, 0, 3394.5, &exp(4), &exp_extra(2)),
        arr_fmla((4, 4, 2, 2), &array, &[]),
        fmla_num(3, 0, 8.0, &cross, &[]),
        fmla_num(4, 0, 1697.25, &named, &[]),
        fmla_str(5, 0, "Tổng cộng!", &label, &[]),
        row_hdr(5, 300, false, true),
        blank(0, 2),
    ];
    SheetSpec {
        dim: (0, 5, 0, 5),
        grid: true,
        frozen: Some((0, 1)),
        default_height: Some(300),
        cols: vec![
            col_info(0, 0, 25 * 256, false),
            col_info(5, 5, 9 * 256, true),
        ],
        data,
        merges: vec![(0, 0, 0, 2)],
        after_data: Vec::new(),
        tail: Vec::new(),
    }
}

/// The second sheet of [`sample`], "Chi tiết": 7 in A1 and a note in A2.
pub fn sample_sheet2() -> SheetSpec {
    SheetSpec {
        dim: (0, 1, 0, 0),
        grid: false,
        data: vec![
            row_hdr(0, 300, false, false),
            real(0, 0, 7.0),
            row_hdr(1, 300, false, false),
            isst(0, 0, 2),
        ],
        ..SheetSpec::default()
    }
}

/// The workbook part of [`sample`]: two sheets and the name `TongDoanhThu`
/// (`'Doanh thu'!$B$2:$B$4`).
pub fn sample_book() -> BookSpec {
    BookSpec {
        sheets: vec![("Doanh thu".into(), 0), ("Chi tiết".into(), 0)],
        xti: vec![(0, 0, 0), (0, 1, 1)],
        names: vec![name_rec(
            "TongDoanhThu",
            None,
            0,
            &ptg::area_3d(0, 1, 3, 1, 1),
        )],
        ..BookSpec::default()
    }
}

/// A two-sheet `.xlsb` with numbers, Vietnamese text, formulas (SUM, a cross-sheet
/// reference, a shared and an array formula, a defined name), merges, styles, sizes and a
/// frozen row.
pub fn sample() -> Vec<u8> {
    package(
        &workbook_part(&sample_book()),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&sample_sheet1()), sheet_part(&sample_sheet2())],
    )
}

/// A conditional format on `range` whose rule's formula is `rgce`.
pub fn cond_format(range: (u32, u32, u32, u32), rgce: &[u8]) -> Vec<Vec<u8>> {
    let (r1, r2, c1, c2) = range;
    let begin = B::new().u32(1).u32(0).u32(1).rfx(r1, r2, c1, c2);
    let fmla = B::new().formula(rgce, &[]).0;
    let rule = B::new()
        .u32(1)
        .u32(0)
        .u32(0)
        .u32(1)
        .u32(0)
        .u32(0)
        .u32(0)
        .u16(0)
        .u32(fmla.len() as u32)
        .u32(0)
        .u32(0)
        .u32(u32::MAX)
        .raw(&fmla);
    vec![
        rec(0x01CD, &begin.0),
        rec(0x01CF, &rule.0),
        mark(0x01D0),
        mark(0x01CE),
    ]
}

/// A comments part with one author and a note on `at` (row, col).
pub fn comments_part(author: &str, at: (u32, u32), text: &str) -> Vec<u8> {
    use super::notes::{BEGIN_COMMENT, COMMENT_AUTHOR, COMMENT_TEXT};
    [
        mark(0x0274),
        mark(0x0276),
        rec(COMMENT_AUTHOR, &B::new().wide(author).0),
        mark(0x0277),
        mark(0x0279),
        rec(
            BEGIN_COMMENT,
            &B::new().u32(0).rfx(at.0, at.0, at.1, at.1).raw(&[0; 16]).0,
        ),
        rec(COMMENT_TEXT, &B::new().u8(0).wide(text).0),
        mark(0x027C),
        mark(0x027A),
        mark(0x0275),
    ]
    .concat()
}

/// The sheet relationships part with `rels` (id, type suffix, target, external).
fn sheet_rels(rels: &[(&str, &str, &str, bool)]) -> Vec<u8> {
    let mut out = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for (id, kind, target, external) in rels {
        let mode = if *external {
            r#" TargetMode="External""#
        } else {
            ""
        };
        out.push_str(&format!(
            r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"{mode}/>"#
        ));
    }
    out.push_str("</Relationships>");
    out.into_bytes()
}

/// [`sample`] with rich sheets (BIN17c QA): "Chi tiết" has a filter on A1:C4, a
/// conditional format on A1:B4 and a link on C1 to `https://ambadesk.com/`; "Doanh thu" has a
/// note on A1.
pub fn rich() -> Vec<u8> {
    let mut s2 = sample_sheet2();
    s2.after_data = vec![rec(0x00A1, &B::new().rfx(0, 3, 0, 2).0), mark(0x00A2)];
    s2.tail = cond_format((0, 3, 0, 1), &ptg::int(5));
    let link = B::new()
        .rfx(0, 0, 2, 2)
        .wide("rId1")
        .wide("")
        .wide("")
        .wide("");
    s2.tail.push(rec(rt::HLINK, &link.0));
    let mut s1 = sample_sheet1();
    let mut rels1 = vec![(
        "rId1".to_string(),
        format!("{REL}/comments"),
        "../comments1.bin".to_string(),
    )];
    let objects = objects(&mut s1, &mut rels1);
    let base = package(
        &workbook_part(&sample_book()),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&s1), sheet_part(&s2)],
    );
    let mut parts = super::save::entries(&base).expect("the sample package");
    object_types(&mut parts[0].1, "");
    parts.extend(objects);
    parts.extend([
        (
            "xl/worksheets/_rels/sheet1.bin.rels".to_string(),
            rels_part(&rels1),
        ),
        (
            "xl/comments1.bin".to_string(),
            comments_part("Kế toán", (0, 0), "Số liệu tạm"),
        ),
        (
            "xl/worksheets/_rels/sheet2.bin.rels".to_string(),
            sheet_rels(&[("rId1", "hyperlink", "https://ambadesk.com/", true)]),
        ),
    ]);
    zip_parts(&parts)
}

/// A chart frame whose chart is the drawing's relationship `rId1`.
pub const FRAME: &str = "<xdr:graphicFrame><a:graphic><a:graphicData><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId1\"/></a:graphicData></a:graphic></xdr:graphicFrame>";

/// A two-cell anchor on columns D:G from row `r0` to row `r1` holding `body`.
pub fn anchor(r0: u32, r1: u32, body: &str) -> String {
    format!(
        "<xdr:twoCellAnchor editAs=\"oneCell\"><xdr:from><xdr:col>3</xdr:col><xdr:colOff>12700</xdr:colOff><xdr:row>{r0}</xdr:row><xdr:rowOff>25400</xdr:rowOff></xdr:from><xdr:to><xdr:col>6</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{r1}</xdr:row><xdr:rowOff>9525</xdr:rowOff></xdr:to>{body}<xdr:clientData/></xdr:twoCellAnchor>"
    )
}

/// A drawing part with `anchors`.
pub fn drawing(anchors: &[String]) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">{}</xdr:wsDr>",
        anchors.concat()
    )
}

/// A bar chart part whose one series is `f`.
pub fn chart(f: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart><c:plotArea><c:barChart><c:ser><c:val><c:numRef><c:f>{f}</c:f><c:numCache><c:ptCount val=\"3\"/></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"
    )
}

/// A table on `range` with a header row.
pub fn table(range: (u32, u32, u32, u32)) -> Vec<u8> {
    let (r1, r2, c1, c2) = range;
    let list = B::new()
        .rfx(r1, r2, c1, c2)
        .u32(0)
        .u32(1)
        .u32(1)
        .u32(0)
        .u32(0)
        .raw(&[0xFF; 16]);
    let col = |id: u32, name: &str| {
        let b = B::new()
            .u32(id)
            .u32(0)
            .raw(&[0xFF; 12])
            .u32(0)
            .u32(u32::MAX)
            .wide(name);
        [rec(0x015B, &b.0), mark(0x015C)].concat()
    };
    [
        rec(0x0157, &list.0),
        rec(0x00A1, &B::new().rfx(r1, r2, c1, c2).0),
        mark(0x00A2),
        rec(0x0159, &B::new().u32(2).0),
        col(1, "Tháng"),
        col(2, "Tiền"),
        mark(0x015A),
        mark(0x0158),
    ]
    .concat()
}

/// A relationships part of (id, type, target).
pub fn rels_part(list: &[(String, String, String)]) -> Vec<u8> {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for (id, kind, target) in list {
        out.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\"/>"
        ));
    }
    out.push_str("</Relationships>");
    out.into_bytes()
}

/// Gives the first sheet `s1` a picture on D2:G5, a chart on D7:G12 whose series is
/// `'Doanh thu'!$B$2:$B$4` and a table on A1:B4 (BIN32): its records, its relationships
/// (appended to `rels`) and the parts to add. The content types: [`object_types`].
pub fn objects(
    s1: &mut SheetSpec,
    rels: &mut Vec<(String, String, String)>,
) -> Vec<(String, Vec<u8>)> {
    let (drawing_id, table_id) = (
        format!("rId{}", rels.len() + 1),
        format!("rId{}", rels.len() + 2),
    );
    s1.tail.push(rec(0x0226, &B::new().wide(&drawing_id).0));
    s1.tail.extend([
        rec(0x0294, &B::new().u32(1).0),
        rec(0x0295, &B::new().wide(&table_id).0),
        mark(0x0296),
    ]);
    rels.push((
        drawing_id,
        format!("{REL}/drawing"),
        "../drawings/drawing1.xml".into(),
    ));
    rels.push((
        table_id,
        format!("{REL}/table"),
        "../tables/table1.bin".into(),
    ));
    let chart_rel = [(
        "rId1".into(),
        format!("{REL}/chart"),
        "../charts/chart1.xml".into(),
    )];
    vec![
        (
            "xl/drawings/drawing1.xml".into(),
            drawing(&[anchor(1, 4, "<xdr:pic/>"), anchor(6, 11, FRAME)]).into_bytes(),
        ),
        (
            "xl/drawings/_rels/drawing1.xml.rels".into(),
            rels_part(&chart_rel),
        ),
        (
            "xl/charts/chart1.xml".into(),
            chart("'Doanh thu'!$B$2:$B$4").into_bytes(),
        ),
        ("xl/tables/table1.bin".into(), table((0, 3, 0, 1))),
    ]
}

/// Adds the content types of [`objects`] and `more` to a `[Content_Types].xml`.
pub fn object_types(types: &mut Vec<u8>, more: &str) {
    let t = String::from_utf8(types.clone()).expect("UTF-8 content types").replace(
        "</Types>",
        &format!("<Override PartName=\"/xl/drawings/drawing1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawing+xml\"/><Override PartName=\"/xl/charts/chart1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/><Override PartName=\"/xl/tables/table1.bin\" ContentType=\"application/vnd.ms-excel.table\"/>{more}</Types>"),
    );
    *types = t.into_bytes();
}
