//! The xlsx package written from a decoded BIFF8 workbook. Every BIFF XF becomes the cellXfs
//! entry with the same index, and fonts keep their BIFF order, so cell style indexes carry
//! over unchanged.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use super::globals::{Book, Font, NameOut, RichText, Xf};
use super::sheet::{Formula, Sheet, Value};
use super::xf_ext::{self, ExtColor};
use super::{a1, col_name, formula};
use crate::xlsx_pack::{esc, package_with as pack, t_el, NS, REL_NS};

pub fn package(
    book: &Book,
    sheets: &[Sheet],
    names: &[NameOut],
    media: &[super::pictures::Media],
    pivots: Option<String>,
) -> zip::result::ZipResult<Vec<u8>> {
    let mut strings = SharedStrings {
        extra: Vec::new(),
        base: book.sst.len(),
    };
    let mut dxfs = super::cond_formats::Dxfs::default();
    let sheet_xml: Vec<String> = sheets
        .iter()
        .enumerate()
        .map(|(i, s)| worksheet(s, i == book.active_sheet as usize, &mut strings, &mut dxfs))
        .collect();
    let mut extras = super::pictures_out::parts(sheets, media, &book.palette);
    if let Some(xml) = pivots {
        extras
            .parts
            .push((super::pivots::TWIN_PART.into(), xml.into_bytes()));
    }
    pack(
        &workbook(book, names),
        &styles(book, &dxfs.list),
        &shared_strings(book, &strings.extra),
        &sheet_xml,
        &extras,
    )
}

/// Inline LABEL strings go after the BIFF shared strings.
struct SharedStrings {
    extra: Vec<String>,
    base: usize,
}

fn workbook(book: &Book, names: &[NameOut]) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{NS}" xmlns:r="{REL_NS}"><workbookPr{}/><bookViews><workbookView activeTab="{}"/></bookViews><sheets>"#,
        if book.date1904 {
            r#" date1904="1""#
        } else {
            ""
        },
        book.active_sheet,
    );
    for (i, sh) in book.sheets.iter().enumerate() {
        let state = match sh.state {
            1 => r#" state="hidden""#,
            2 => r#" state="veryHidden""#,
            _ => "",
        };
        let _ = write!(
            s,
            r#"<sheet name="{}" sheetId="{}"{state} r:id="rId{}"/>"#,
            esc(&sh.name),
            i + 1,
            i + 1
        );
    }
    s.push_str("</sheets>");
    if !names.is_empty() {
        s.push_str("<definedNames>");
        for n in names {
            let _ = write!(s, r#"<definedName name="{}""#, esc(&n.name));
            if let Some(local) = n.local_sheet {
                let _ = write!(s, r#" localSheetId="{local}""#);
            }
            if n.hidden {
                s.push_str(r#" hidden="1""#);
            }
            let _ = write!(s, ">{}</definedName>", esc(&n.formula));
        }
        s.push_str("</definedNames>");
    }
    s.push_str("</workbook>");
    s
}

fn color(book: &Book, icv: u16) -> Option<String> {
    book.rgb(icv).map(|rgb| format!(r#"rgb="FF{rgb:06X}""#))
}

/// The XFExt colour when the XF has one, else palette colour `icv`.
fn ext_color(book: &Book, ext: Option<ExtColor>, icv: u16) -> Option<String> {
    match ext.and_then(|c| xf_ext::resolve(book, c)) {
        Some(rgb) => Some(format!(r#"rgb="FF{rgb:06X}""#)),
        None => color(book, icv),
    }
}

/// Font properties; `rgb` (an XFExt text colour) replaces the font's palette colour.
fn font_props(book: &Book, f: &Font, rgb: Option<u32>, run: bool, out: &mut String) {
    if run {
        let _ = write!(out, r#"<rFont val="{}"/>"#, esc(&f.name));
    }
    if f.weight >= 700 {
        out.push_str("<b/>");
    }
    if f.italic {
        out.push_str("<i/>");
    }
    if f.strike {
        out.push_str("<strike/>");
    }
    match f.underline {
        1 => out.push_str("<u/>"),
        2 => out.push_str(r#"<u val="double"/>"#),
        0x21 => out.push_str(r#"<u val="singleAccounting"/>"#),
        0x22 => out.push_str(r#"<u val="doubleAccounting"/>"#),
        _ => {}
    }
    match f.script {
        1 => out.push_str(r#"<vertAlign val="superscript"/>"#),
        2 => out.push_str(r#"<vertAlign val="subscript"/>"#),
        _ => {}
    }
    let _ = write!(out, r#"<sz val="{}"/>"#, f.height as f64 / 20.0);
    let c = rgb.map(|rgb| format!(r#"rgb="FF{rgb:06X}""#));
    if let Some(c) = c.or_else(|| color(book, f.color)) {
        let _ = write!(out, "<color {c}/>");
    }
    if !run {
        let _ = write!(out, r#"<name val="{}"/>"#, esc(&f.name));
    }
    if f.family > 0 {
        let _ = write!(out, r#"<family val="{}"/>"#, f.family);
    }
    if f.charset > 0 {
        let _ = write!(out, r#"<charset val="{}"/>"#, f.charset);
    }
}

const PATTERNS: [&str; 19] = [
    "none",
    "solid",
    "mediumGray",
    "darkGray",
    "lightGray",
    "darkHorizontal",
    "darkVertical",
    "darkDown",
    "darkUp",
    "darkGrid",
    "darkTrellis",
    "lightHorizontal",
    "lightVertical",
    "lightDown",
    "lightUp",
    "lightGrid",
    "lightTrellis",
    "gray125",
    "gray0625",
];

const LINES: [&str; 14] = [
    "",
    "thin",
    "medium",
    "dashed",
    "dotted",
    "thick",
    "double",
    "hair",
    "mediumDashed",
    "dashDot",
    "mediumDashDot",
    "dashDotDot",
    "mediumDashDotDot",
    "slantDashDot",
];

const H_ALIGN: [&str; 8] = [
    "general",
    "left",
    "center",
    "right",
    "fill",
    "justify",
    "centerContinuous",
    "distributed",
];
const V_ALIGN: [&str; 5] = ["top", "center", "bottom", "justify", "distributed"];

fn fill_xml(book: &Book, xf: &Xf) -> String {
    let pattern = PATTERNS
        .get(xf.pattern as usize)
        .copied()
        .unwrap_or("solid");
    let mut s = format!(r#"<fill><patternFill patternType="{pattern}">"#);
    if let Some(c) = ext_color(book, xf.ext.fg, xf.fg) {
        let _ = write!(s, "<fgColor {c}/>");
    }
    match ext_color(book, xf.ext.bg, xf.bg) {
        Some(c) => {
            let _ = write!(s, "<bgColor {c}/>");
        }
        None => s.push_str(r#"<bgColor indexed="64"/>"#),
    }
    s.push_str("</patternFill></fill>");
    s
}

fn border_xml(book: &Book, xf: &Xf) -> String {
    let mut s = String::from("<border");
    if xf.diagonal & 2 != 0 {
        s.push_str(r#" diagonalUp="1""#);
    }
    if xf.diagonal & 1 != 0 {
        s.push_str(r#" diagonalDown="1""#);
    }
    s.push('>');
    for ((tag, (style, icv)), ext) in ["left", "right", "top", "bottom", "diagonal"]
        .iter()
        .zip(xf.borders)
        .zip(xf.ext.borders)
    {
        let line = LINES.get(style as usize).copied().unwrap_or("");
        if line.is_empty() || (*tag == "diagonal" && xf.diagonal == 0) {
            let _ = write!(s, "<{tag}/>");
            continue;
        }
        let _ = write!(s, r#"<{tag} style="{line}">"#);
        match ext_color(book, ext, icv) {
            Some(c) => {
                let _ = write!(s, "<color {c}/>");
            }
            None => s.push_str(r#"<color auto="1"/>"#),
        }
        let _ = write!(s, "</{tag}>");
    }
    s.push_str("</border>");
    s
}

fn styles(book: &Book, dxfs: &[String]) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="{NS}">"#
    );
    if !book.formats.is_empty() {
        let _ = write!(s, r#"<numFmts count="{}">"#, book.formats.len());
        for (id, code) in &book.formats {
            let _ = write!(s, r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#, esc(code));
        }
        s.push_str("</numFmts>");
    }
    let default_font = Font {
        height: 200,
        italic: false,
        strike: false,
        color: 0x7FFF,
        weight: 400,
        script: 0,
        underline: 0,
        family: 0,
        charset: 0,
        name: "Arial".into(),
    };
    let fonts: Vec<&Font> = if book.fonts.is_empty() {
        vec![&default_font]
    } else {
        book.fonts.iter().collect()
    };
    // An XFExt text colour makes a copy of the XF's font in that colour.
    let mut font_ids: Vec<usize> = Vec::with_capacity(book.xfs.len());
    let mut recoloured: Vec<Font> = Vec::new();
    let mut recolour_ix: HashMap<(usize, u32), usize> = HashMap::new();
    for xf in &book.xfs {
        let slot = Book::font_slot(xf.font).min(fonts.len() - 1);
        let rgb = xf.ext.text.and_then(|c| xf_ext::resolve(book, c));
        font_ids.push(match rgb {
            Some(rgb) => *recolour_ix.entry((slot, rgb)).or_insert_with(|| {
                recoloured.push(fonts[slot].clone());
                fonts.len() + recoloured.len() - 1
            }),
            None => slot,
        });
    }
    let recoloured_rgb: HashMap<usize, u32> = recolour_ix
        .iter()
        .map(|(&(_, rgb), &id)| (id, rgb))
        .collect();
    let _ = write!(s, r#"<fonts count="{}">"#, fonts.len() + recoloured.len());
    for (id, f) in fonts.iter().copied().chain(recoloured.iter()).enumerate() {
        s.push_str("<font>");
        font_props(book, f, recoloured_rgb.get(&id).copied(), false, &mut s);
        s.push_str("</font>");
    }
    s.push_str("</fonts>");

    let mut fills = vec![
        r#"<fill><patternFill patternType="none"/></fill>"#.to_string(),
        r#"<fill><patternFill patternType="gray125"/></fill>"#.to_string(),
    ];
    let mut borders =
        vec!["<border><left/><right/><top/><bottom/><diagonal/></border>".to_string()];
    let mut ids: Vec<(usize, usize)> = Vec::with_capacity(book.xfs.len());
    let mut fill_ix: HashMap<String, usize> = HashMap::new();
    let mut border_ix: HashMap<String, usize> = HashMap::new();
    for xf in &book.xfs {
        let fill = if xf.pattern == 0 {
            0
        } else {
            let x = fill_xml(book, xf);
            *fill_ix.entry(x.clone()).or_insert_with(|| {
                fills.push(x);
                fills.len() - 1
            })
        };
        let b = border_xml(book, xf);
        let border = if b == borders[0] {
            0
        } else {
            *border_ix.entry(b.clone()).or_insert_with(|| {
                borders.push(b);
                borders.len() - 1
            })
        };
        ids.push((fill, border));
    }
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
    let xfs: Vec<Xf> = if book.xfs.is_empty() {
        vec![Xf {
            locked: true,
            v_align: 2,
            ..Xf::default()
        }]
    } else {
        book.xfs.clone()
    };
    let _ = write!(s, r#"<cellXfs count="{}">"#, xfs.len());
    for (i, xf) in xfs.iter().enumerate() {
        let (fill, border) = ids.get(i).copied().unwrap_or((0, 0));
        let font = font_ids
            .get(i)
            .copied()
            .unwrap_or_else(|| Book::font_slot(xf.font).min(fonts.len() - 1));
        let _ = write!(
            s,
            r#"<xf numFmtId="{}" fontId="{font}" fillId="{fill}" borderId="{border}" xfId="0" applyNumberFormat="1" applyFont="1" applyFill="1" applyBorder="1" applyAlignment="1" applyProtection="1">"#,
            xf.fmt
        );
        s.push_str("<alignment");
        if xf.h_align != 0 {
            let _ = write!(s, r#" horizontal="{}""#, H_ALIGN[xf.h_align as usize & 7]);
        }
        if let Some(v) = V_ALIGN.get(xf.v_align as usize).filter(|v| **v != "bottom") {
            let _ = write!(s, r#" vertical="{v}""#);
        }
        if xf.rotation != 0 {
            let _ = write!(s, r#" textRotation="{}""#, xf.rotation);
        }
        if xf.wrap {
            s.push_str(r#" wrapText="1""#);
        }
        if xf.indent != 0 {
            let _ = write!(s, r#" indent="{}""#, xf.indent);
        }
        if xf.shrink {
            s.push_str(r#" shrinkToFit="1""#);
        }
        if xf.reading_order != 0 {
            let _ = write!(s, r#" readingOrder="{}""#, xf.reading_order);
        }
        s.push_str("/>");
        let _ = write!(
            s,
            r#"<protection locked="{}" hidden="{}"/></xf>"#,
            xf.locked as u8, xf.hidden as u8
        );
    }
    s.push_str(r#"</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>"#);
    if !dxfs.is_empty() {
        let _ = write!(s, r#"<dxfs count="{}">"#, dxfs.len());
        for d in dxfs {
            let _ = write!(s, "<dxf>{d}</dxf>");
        }
        s.push_str("</dxfs>");
    }
    s.push_str("</styleSheet>");
    s
}

fn shared_strings(book: &Book, extra: &[String]) -> String {
    let total = book.sst.len() + extra.len();
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="{NS}" count="{total}" uniqueCount="{total}">"#
    );
    for rt in &book.sst {
        rich_si(book, rt, &mut s);
    }
    for t in extra {
        let _ = write!(s, "<si>{}</si>", t_el(t));
    }
    s.push_str("</sst>");
    s
}

fn rich_si(book: &Book, rt: &RichText, out: &mut String) {
    if rt.runs.is_empty() {
        let _ = write!(out, "<si>{}</si>", t_el(&rt.text));
        return;
    }
    let units: Vec<u16> = rt.text.encode_utf16().collect();
    out.push_str("<si>");
    let first = rt.runs[0].0 as usize;
    if first > 0 {
        let _ = write!(
            out,
            "<r>{}</r>",
            t_el(&String::from_utf16_lossy(&units[..first.min(units.len())]))
        );
    }
    for (i, &(start, font)) in rt.runs.iter().enumerate() {
        let start = (start as usize).min(units.len());
        let end = rt
            .runs
            .get(i + 1)
            .map(|r| r.0 as usize)
            .unwrap_or(units.len())
            .clamp(start, units.len());
        if start == end {
            continue;
        }
        out.push_str("<r>");
        if let Some(f) = book.fonts.get(Book::font_slot(font)) {
            out.push_str("<rPr>");
            font_props(book, f, None, true, out);
            out.push_str("</rPr>");
        }
        let _ = write!(
            out,
            "{}</r>",
            t_el(&String::from_utf16_lossy(&units[start..end]))
        );
    }
    out.push_str("</si>");
}

fn worksheet(
    sheet: &Sheet,
    selected: bool,
    strings: &mut SharedStrings,
    dxfs: &mut super::cond_formats::Dxfs,
) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{NS}" xmlns:r="{REL_NS}">"#
    );
    if let (Some(first), Some(last)) = (sheet.cells.keys().next(), sheet.cells.keys().next_back()) {
        let max_col = sheet.cells.keys().map(|k| k.1).max().unwrap_or(0);
        let min_col = sheet.cells.keys().map(|k| k.1).min().unwrap_or(0);
        let _ = write!(
            s,
            r#"<dimension ref="{}:{}"/>"#,
            a1(first.0, min_col as u32),
            a1(last.0, max_col as u32)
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
            s.push('>');
            let _ = write!(s, r#"<pane"#);
            if cols > 0 {
                let _ = write!(s, r#" xSplit="{cols}""#);
            }
            if rows > 0 {
                let _ = write!(s, r#" ySplit="{rows}""#);
            }
            let _ = write!(
                s,
                r#" topLeftCell="{}" activePane="{pane}" state="frozen"/></sheetView>"#,
                a1(rows as u32, cols as u32)
            );
        }
        None => s.push_str("/>"),
    }
    s.push_str("</sheetViews>");
    let height = sheet
        .default_row_height
        .map(|h| h as f64 / 20.0)
        .unwrap_or(12.75);
    s.push_str("<sheetFormatPr");
    if let Some(w) = sheet.default_col_width {
        let _ = write!(s, r#" baseColWidth="{w}""#);
    }
    if let Some(w) = sheet.standard_width {
        let _ = write!(s, r#" defaultColWidth="{}""#, w as f64 / 256.0);
    }
    let _ = write!(s, r#" defaultRowHeight="{height}""#);
    if sheet.default_row_custom {
        s.push_str(r#" customHeight="1""#);
    }
    s.push_str("/>");
    if !sheet.cols.is_empty() {
        s.push_str("<cols>");
        for c in &sheet.cols {
            let _ = write!(
                s,
                r#"<col min="{}" max="{}" width="{}" style="{}" customWidth="1"{}/>"#,
                c.first + 1,
                c.last + 1,
                c.width as f64 / 256.0,
                c.xf,
                if c.hidden { r#" hidden="1""# } else { "" }
            );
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
    for (n, r) in rows.into_iter().enumerate() {
        // A preview's deadline or cancel (`crate::preview`) cuts the sheet short; the
        // preview discards the result.
        if crate::preview::guard::expired_every(n, 1024) {
            break;
        }
        let _ = write!(s, r#"<row r="{}""#, r + 1);
        if let Some(info) = sheet.rows.get(&r) {
            if let Some(xf) = info.xf {
                let _ = write!(s, r#" s="{xf}" customFormat="1""#);
            }
            if info.custom
                || info.hidden
                || sheet.default_row_height.is_some_and(|d| d != info.height)
            {
                let _ = write!(s, r#" ht="{}" customHeight="1""#, info.height as f64 / 20.0);
            }
            if info.hidden {
                s.push_str(r#" hidden="1""#);
            }
        }
        s.push('>');
        while let Some(((_, col), cell)) = cells.next_if(|((row, _), _)| *row == r) {
            let at = format!("{}{}", col_name(*col as u32), r + 1);
            let (t, v) = match &cell.value {
                Value::Blank => ("", None),
                Value::Number(n) => ("", Some(format!("{n}"))),
                Value::Shared(i) => ("s", Some(i.to_string())),
                Value::Text(text) if cell.formula.is_some() => ("str", Some(esc(text))),
                Value::Text(text) => {
                    strings.extra.push(text.clone());
                    (
                        "s",
                        Some((strings.base + strings.extra.len() - 1).to_string()),
                    )
                }
                Value::Bool(b) => ("b", Some((*b as u8).to_string())),
                Value::Error(e) => ("e", Some(formula::error_text(*e).to_string())),
            };
            let _ = write!(s, r#"<c r="{at}" s="{}""#, cell.xf);
            if !t.is_empty() {
                let _ = write!(s, r#" t="{t}""#);
            }
            if v.is_none() && cell.formula.is_none() {
                s.push_str("/>");
                continue;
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
        s.push_str("</row>");
    }
    s.push_str("</sheetData>");
    if !sheet.merges.is_empty() {
        let _ = write!(s, r#"<mergeCells count="{}">"#, sheet.merges.len());
        for &(r1, r2, c1, c2) in &sheet.merges {
            let _ = write!(
                s,
                r#"<mergeCell ref="{}:{}"/>"#,
                a1(r1, c1 as u32),
                a1(r2, c2 as u32)
            );
        }
        s.push_str("</mergeCells>");
    }
    s.push_str(&super::cond_formats::xml(&sheet.cond_formats, dxfs));
    if !sheet.pictures.is_empty() {
        s.push_str(r#"<drawing r:id="rId1"/>"#);
    }
    s.push_str("</worksheet>");
    s
}
