//! The xlsx parts written from the converter's model.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use super::a1;
use super::model::{Book, Font, Formula, Sheet, Value, Xf};
use super::styles::Border;
use crate::xlsx_pack::{esc, package_by, t_el, NS, REL_NS};

/// Excel's default column width in characters is 8.43; LibreOffice's 2.258 cm is this many.
const DEFAULT_COL_WIDTH: f64 = 11.47;
const ERRORS: [&str; 8] = [
    "#NULL!",
    "#DIV/0!",
    "#VALUE!",
    "#REF!",
    "#NAME?",
    "#NUM!",
    "#N/A",
    "#GETTING_DATA",
];

pub(super) fn package_of(
    book: &Book,
    method: zip::CompressionMethod,
) -> zip::result::ZipResult<Vec<u8>> {
    let mut strings = Strings::default();
    let sheets: Vec<String> = book
        .sheets
        .iter()
        .enumerate()
        .map(|(i, s)| worksheet(s, i == book.active, &mut strings))
        .collect();
    package_by(
        &workbook(book),
        &styles(book),
        &strings.xml(),
        &sheets,
        &Default::default(),
        method,
    )
}

#[derive(Default)]
struct Strings {
    list: Vec<String>,
    index: HashMap<String, usize>,
}

impl Strings {
    fn id(&mut self, text: &str) -> usize {
        if let Some(&i) = self.index.get(text) {
            return i;
        }
        self.list.push(text.to_string());
        self.index.insert(text.to_string(), self.list.len() - 1);
        self.list.len() - 1
    }

    fn xml(&self) -> String {
        let n = self.list.len();
        let mut s = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="{NS}" count="{n}" uniqueCount="{n}">"#
        );
        for t in &self.list {
            let _ = write!(s, "<si>{}</si>", t_el(t));
        }
        s.push_str("</sst>");
        s
    }
}

fn workbook(book: &Book) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{NS}" xmlns:r="{REL_NS}"><workbookPr{}/><bookViews><workbookView activeTab="{}"/></bookViews><sheets>"#,
        if book.date1904 {
            r#" date1904="1""#
        } else {
            ""
        },
        book.active,
    );
    for (i, sh) in book.sheets.iter().enumerate() {
        let state = if sh.hidden { r#" state="hidden""# } else { "" };
        let _ = write!(
            s,
            r#"<sheet name="{}" sheetId="{}"{state} r:id="rId{}"/>"#,
            esc(&sh.name),
            i + 1,
            i + 1
        );
    }
    s.push_str("</sheets>");
    if !book.names.is_empty() {
        s.push_str("<definedNames>");
        for n in &book.names {
            let _ = write!(
                s,
                r#"<definedName name="{}">{}</definedName>"#,
                esc(&n.name),
                esc(&n.reference)
            );
        }
        s.push_str("</definedNames>");
    }
    s.push_str("</workbook>");
    s
}

fn rgb(color: &str) -> String {
    format!(r#"rgb="FF{color}""#)
}

fn font_xml(f: &Font) -> String {
    let mut s = String::from("<font>");
    if f.bold {
        s.push_str("<b/>");
    }
    if f.italic {
        s.push_str("<i/>");
    }
    if f.strike {
        s.push_str("<strike/>");
    }
    if f.underline {
        s.push_str("<u/>");
    }
    let _ = write!(s, r#"<sz val="{}"/>"#, f.size as f64 / 100.0);
    match &f.color {
        Some(c) => {
            let _ = write!(s, "<color {}/>", rgb(c));
        }
        None => s.push_str(r#"<color auto="1"/>"#),
    }
    let _ = write!(s, r#"<name val="{}"/></font>"#, esc(&f.name));
    s
}

fn border_xml(b: &[Border; 4]) -> String {
    let mut s = String::from("<border>");
    for (tag, side) in ["left", "right", "top", "bottom"].iter().zip(b) {
        if side.style.is_empty() {
            let _ = write!(s, "<{tag}/>");
            continue;
        }
        let _ = write!(s, r#"<{tag} style="{}">"#, side.style);
        match &side.color {
            Some(c) => {
                let _ = write!(s, "<color {}/>", rgb(c));
            }
            None => s.push_str(r#"<color auto="1"/>"#),
        }
        let _ = write!(s, "</{tag}>");
    }
    s.push_str("<diagonal/></border>");
    s
}

/// Index of `item` in `list`, appended when new.
fn intern<T: PartialEq + Clone>(list: &mut Vec<T>, item: &T) -> usize {
    list.iter().position(|x| x == item).unwrap_or_else(|| {
        list.push(item.clone());
        list.len() - 1
    })
}

fn styles(book: &Book) -> String {
    styles_of(&book.xfs.xfs)
}

/// `xl/styles.xml` of the cell formats `xfs`.
pub(super) fn styles_of(xfs: &[Xf]) -> String {
    let mut fonts: Vec<Font> = Vec::new();
    let mut fills: Vec<String> = vec![
        r#"<fill><patternFill patternType="none"/></fill>"#.into(),
        r#"<fill><patternFill patternType="gray125"/></fill>"#.into(),
    ];
    let mut borders: Vec<String> = vec![border_xml(&Default::default())];
    let mut formats: Vec<String> = Vec::new();
    let mut cell_xfs = String::new();
    for xf in xfs {
        let font = intern(&mut fonts, &xf.font);
        let fill = xf.fill.as_ref().map_or(0, |c| {
            intern(&mut fills, &format!(r#"<fill><patternFill patternType="solid"><fgColor {}/><bgColor indexed="64"/></patternFill></fill>"#, rgb(c)))
        });
        let border = intern(&mut borders, &border_xml(&xf.borders));
        let fmt = xf
            .format
            .as_ref()
            .map_or(0, |code| 164 + intern(&mut formats, code));
        let _ = write!(
            cell_xfs,
            r#"<xf numFmtId="{fmt}" fontId="{font}" fillId="{fill}" borderId="{border}" xfId="0" applyNumberFormat="1" applyFont="1" applyFill="1" applyBorder="1" applyAlignment="1"><alignment"#
        );
        if let Some(h) = xf.h_align {
            let _ = write!(cell_xfs, r#" horizontal="{h}""#);
        }
        if let Some(v) = xf.v_align {
            let _ = write!(cell_xfs, r#" vertical="{v}""#);
        }
        if xf.rotation != 0 {
            let _ = write!(
                cell_xfs,
                r#" textRotation="{}""#,
                xf.rotation.rem_euclid(360)
            );
        }
        if xf.wrap {
            cell_xfs.push_str(r#" wrapText="1""#);
        }
        cell_xfs.push_str("/></xf>");
    }
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{NS}">"#
    );
    if !formats.is_empty() {
        let _ = write!(s, r#"<numFmts count="{}">"#, formats.len());
        for (i, code) in formats.iter().enumerate() {
            let _ = write!(
                s,
                r#"<numFmt numFmtId="{}" formatCode="{}"/>"#,
                164 + i,
                esc(code)
            );
        }
        s.push_str("</numFmts>");
    }
    let _ = write!(
        s,
        r#"<fonts count="{}">{}</fonts>"#,
        fonts.len(),
        fonts.iter().map(font_xml).collect::<String>()
    );
    let _ = write!(
        s,
        r#"<fills count="{}">{}</fills>"#,
        fills.len(),
        fills.concat()
    );
    let _ = write!(
        s,
        r#"<borders count="{}">{}</borders>"#,
        borders.len(),
        borders.concat()
    );
    s.push_str(r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#);
    let _ = write!(s, r#"<cellXfs count="{}">{cell_xfs}</cellXfs>"#, xfs.len());
    s.push_str(r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#);
    s
}

fn worksheet(sheet: &Sheet, selected: bool, strings: &mut Strings) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{NS}" xmlns:r="{REL_NS}">"#
    );
    if let (Some(first), Some(last)) = (sheet.cells.keys().next(), sheet.cells.keys().next_back()) {
        let min_col = sheet.cells.keys().map(|k| k.1).min().unwrap_or(0);
        let max_col = sheet.cells.keys().map(|k| k.1).max().unwrap_or(0);
        let _ = write!(
            s,
            r#"<dimension ref="{}:{}"/>"#,
            a1(first.0, min_col),
            a1(last.0, max_col)
        );
    }
    s.push_str(r#"<sheetViews><sheetView workbookViewId="0""#);
    if !sheet.show_grid {
        s.push_str(r#" showGridLines="0""#);
    }
    if selected {
        s.push_str(r#" tabSelected="1""#);
    }
    match sheet.frozen {
        Some((cols, rows)) => {
            let pane = match (cols > 0, rows > 0) {
                (true, true) => "bottomRight",
                (false, true) => "bottomLeft",
                _ => "topRight",
            };
            s.push_str("><pane");
            if cols > 0 {
                let _ = write!(s, r#" xSplit="{cols}""#);
            }
            if rows > 0 {
                let _ = write!(s, r#" ySplit="{rows}""#);
            }
            let _ = write!(
                s,
                r#" topLeftCell="{}" activePane="{pane}" state="frozen"/></sheetView>"#,
                a1(rows, cols)
            );
        }
        None => s.push_str("/>"),
    }
    s.push_str("</sheetViews>");
    let _ = write!(
        s,
        r#"<sheetFormatPr defaultColWidth="{DEFAULT_COL_WIDTH}" defaultRowHeight="12.8"/>"#
    );
    if !sheet.cols.is_empty() {
        s.push_str("<cols>");
        for c in &sheet.cols {
            let _ = write!(
                s,
                r#"<col min="{}" max="{}" width="{}" style="{}""#,
                c.first + 1,
                c.last + 1,
                c.width.unwrap_or(DEFAULT_COL_WIDTH),
                c.xf
            );
            if c.width.is_some() {
                s.push_str(r#" customWidth="1""#);
            }
            if c.hidden {
                s.push_str(r#" hidden="1""#);
            }
            s.push_str("/>");
        }
        s.push_str("</cols>");
    }
    s.push_str("<sheetData>");
    let rows: BTreeSet<u32> = sheet
        .cells
        .keys()
        .map(|k| k.0)
        .chain(sheet.rows.keys().copied())
        .collect();
    let mut cells = sheet.cells.iter().peekable();
    for r in rows {
        let _ = write!(s, r#"<row r="{}""#, r + 1);
        if let Some(info) = sheet.rows.get(&r) {
            if let Some(h) = info.height {
                let _ = write!(
                    s,
                    r#" ht="{}"{}"#,
                    (h * 100.0).round() / 100.0,
                    if info.custom {
                        r#" customHeight="1""#
                    } else {
                        ""
                    }
                );
            }
            if info.hidden {
                s.push_str(r#" hidden="1""#);
            }
        }
        s.push('>');
        while let Some(((_, col), cell)) = cells.next_if(|((row, _), _)| *row == r) {
            write_cell(&mut s, &a1(r, *col), cell, strings);
        }
        s.push_str("</row>");
    }
    s.push_str("</sheetData>");
    if !sheet.merges.is_empty() {
        let _ = write!(s, r#"<mergeCells count="{}">"#, sheet.merges.len());
        for &(r1, c1, r2, c2) in &sheet.merges {
            let _ = write!(s, r#"<mergeCell ref="{}:{}"/>"#, a1(r1, c1), a1(r2, c2));
        }
        s.push_str("</mergeCells>");
    }
    s.push_str("</worksheet>");
    s
}

fn write_cell(s: &mut String, at: &str, cell: &super::model::Cell, strings: &mut Strings) {
    let (t, v) = match &cell.value {
        Value::Blank => ("", None),
        Value::Number(n) => ("", Some(format!("{n}"))),
        Value::Text(text) if cell.formula.is_some() => ("str", Some(esc(text))),
        Value::Text(text) => ("s", Some(strings.id(text).to_string())),
        Value::Bool(b) => ("b", Some((*b as u8).to_string())),
        Value::Error(e) if ERRORS.contains(&e.as_str()) => ("e", Some(esc(e))),
        // LibreOffice's own codes (`Err:508`) have no xlsx equivalent.
        Value::Error(e) if cell.formula.is_some() => ("str", Some(esc(e))),
        Value::Error(e) => ("s", Some(strings.id(e).to_string())),
    };
    let _ = write!(s, r#"<c r="{at}" s="{}""#, cell.xf);
    if !t.is_empty() {
        let _ = write!(s, r#" t="{t}""#);
    }
    if v.is_none() && cell.formula.is_none() {
        s.push_str("/>");
        return;
    }
    s.push('>');
    match &cell.formula {
        Some(Formula::Plain(f)) => {
            let _ = write!(s, "<f>{}</f>", esc(f));
        }
        Some(Formula::Array(f, range)) => {
            let _ = write!(s, r#"<f t="array" ref="{range}">{}</f>"#, esc(f));
        }
        None => {}
    }
    if let Some(v) = v {
        let _ = write!(s, "<v>{v}</v>");
    }
    s.push_str("</c>");
}
