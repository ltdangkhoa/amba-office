//! Pivot tables of a BIFF8 workbook (X2P-P3), kept as they are and moved by row and column
//! edits. Refreshing or creating a pivot in BIFF is out of scope: that goes through a
//! conversion to xlsx.
//!
//! A pivot table is a view on its sheet ([MS-XLS] SxView and the records after it) plus a
//! cache: the globals hold `SXStreamID` (one per cache, in cache order), `SXVS` and the
//! source (`DConRef` for a range, `DConName`/`DConBin` for a defined name), and the cached
//! records live in the `_SX_DB_CUR` storage, which a cell edit never touches.
//!
//! Only two records hold cell positions: SxView (the table's area, header and data rows)
//! and DConRef (the source range). [`move_view`] and [`move_source`] move them; every
//! other pivot record (SXVD, SXVI, SXIVD, SXLI, SXDI, SXEx, QsiSXTag, ...) refers to fields
//! and items by index and is copied byte for byte. An edit that inserts or deletes rows or
//! columns inside a pivot's area (its page fields included) is refused ([`blocks`]), as the
//! xlsx path refuses it.
//!
//! The twin carries the pivots as `xl/legacyPivots.xml` ([`twin_xml`], read back by
//! [`from_twin`]): the xlsx edit path moves it by the same rules, `inspect` lists it, and
//! the binary gate compares it with the pivots read back from the saved file.

use crate::verifier::refs::{self, Axis, RefEdit};
use crate::verifier::xml::El;

use super::save::{substream, Raw};
use super::XlsError;

pub(crate) const SXVIEW: u16 = 0x00B0;
const SXSTREAMID: u16 = 0x00D5;
const SXDI: u16 = 0x00C5;
pub(crate) const DCONREF: u16 = 0x0051;
const DCONNAME: u16 = 0x0052;
const DCONBIN: u16 = 0x01B5;
const BOUNDSHEET: u16 = 0x0085;

/// The records of a pivot view after its SxView. None holds a cell position: they name
/// fields, items, formats and selections by index ([MS-XLS] 2.1.7.20.5 PIVOTVIEW).
pub(crate) const VIEW_RECORDS: &[u16] = &[
    0x00B1, // Sxvd
    0x00B2, // SXVI
    0x00B4, // SxIvd
    0x00B5, // SXLI
    0x00B6, // SXPI
    SXDI,   // SXDI
    0x00F0, // SXRule
    0x00F1, // SXEx
    0x00F2, // SxFilt
    0x00F4, // SxDXF
    0x00F5, // SxItm
    0x00F6, // SxName
    0x00F7, // SxSelect
    0x00F8, // SXPair
    0x00F9, // SxFmla
    0x00FB, // SxFormat
    0x0100, // SXVDEx
    0x0103, // SXFormula
    0x00CD, // SXString
    0x0802, // QsiSXTag
    0x080C, // SXViewEx
    0x080D, // SXTH
    0x080E, // SXPIEx
    0x080F, // SXVDTEx
    0x0810, // SXViewEx9
    0x0812, // ContinueFrt
    0x0864, // SXAddl
];

/// The XML namespace of the twin's pivot list.
const NS: &str = "urn:amba-office:legacy-pivots";
/// The twin part that lists the pivots of a binary workbook.
pub(crate) const TWIN_PART: &str = "xl/legacyPivots.xml";

/// A pivot table as the twin lists it: positions as A1 text, so the xls reader, the twin
/// and the gate compare the same thing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    /// The sheet that holds the table.
    pub sheet: String,
    /// The table's name.
    pub name: String,
    /// The table's area (`A3:C9`), without its page fields.
    pub location: String,
    /// Page (filter) fields: they sit in the rows above the area, one blank row between.
    pub pages: u16,
    /// Row, column and data field counts.
    pub fields: [u16; 3],
    /// Data field captions when the file stores them (`Sum of Sales`).
    pub values: Vec<String>,
    /// The source sheet and range, a defined name, or `None` for another kind of source.
    pub source: Source,
}

/// Where a pivot cache reads its data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// A range on a sheet of this workbook.
    Range { sheet: String, area: String },
    /// A defined name (it moves with the names).
    Name(String),
    /// External data, another workbook, a consolidation, or nothing the reader knows.
    #[default]
    Other,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

/// An `XLUnicodeStringNoCch` of `cch` characters at `at`; its end too.
fn string_no_cch(b: &[u8], at: usize, cch: usize) -> Option<(String, usize)> {
    let wide = *b.get(at)? & 1 != 0;
    let start = at + 1;
    if wide {
        let end = start + 2 * cch;
        let units: Vec<u16> = b
            .get(start..end)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        Some((String::from_utf16_lossy(&units), end))
    } else {
        let end = start + cch;
        Some((b.get(start..end)?.iter().map(|&c| c as char).collect(), end))
    }
}

/// `r0..=r1`, `c0..=c1` (0-based) as `A1:B2`.
pub(crate) fn area_text(r0: u32, r1: u32, c0: u32, c1: u32) -> String {
    format!(
        "{}{}:{}{}",
        refs::col_to_letters(c0),
        r0 + 1,
        refs::col_to_letters(c1),
        r1 + 1
    )
}

/// `A1:B2` as (r0, r1, c0, c1).
pub(crate) fn parse_area(text: &str) -> Option<[u32; 4]> {
    let (a, b) = text.split_once(':').unwrap_or((text, text));
    let (a, b) = (refs::parse_cell(a)?, refs::parse_cell(b)?);
    Some([a.row, b.row, a.col, b.col])
}

/// The area a row or column edit must not cut: the table plus its page fields above it.
pub(crate) fn guarded(area: [u32; 4], pages: u16) -> [u32; 4] {
    let mut a = area;
    if pages > 0 {
        a[0] = a[0].saturating_sub(pages as u32 + 1);
    }
    a
}

/// Does the edit insert or delete rows or columns inside `area`? Inserting right before
/// it or right after it moves or leaves it whole; the xlsx path uses the same rule.
pub(crate) fn blocks(area: [u32; 4], axis: Axis, at: u32, n: u32, insert: bool) -> bool {
    let (lo, hi) = match axis {
        Axis::Row => (area[0], area[1]),
        Axis::Col => (area[2], area[3]),
    };
    if insert {
        lo < at && at <= hi
    } else {
        lo < at + n && at <= hi
    }
}

/// The refusal for an edit inside a pivot table (or between it and its page fields), in
/// the user's words.
pub(crate) fn refusal(
    sheet: &str,
    name: &str,
    area: [u32; 4],
    pages: u16,
    edit: (bool, Axis),
) -> String {
    let what = match edit {
        (true, Axis::Row) => "Chèn hàng",
        (true, Axis::Col) => "Chèn cột",
        (false, Axis::Row) => "Xóa hàng",
        (false, Axis::Col) => "Xóa cột",
    };
    let g = guarded(area, pages);
    let place = area_text(g[0], g[1], g[2], g[3]);
    let filters = if pages > 0 {
        format!(" (gồm {pages} ô lọc phía trên bảng)")
    } else {
        String::new()
    };
    format!(
        "{what} cắt ngang bảng tổng hợp (pivot) `{name}` ở `{sheet}`!{place}{filters}; hãy chèn \
         hoặc xóa ở ngoài vùng này, hoặc chuyển tệp sang .xlsx để làm mới bảng"
    )
}

/// The view header of an SxView body: area, header and data rows, cache, field counts, name.
struct View {
    area: [u32; 4],
    cache: u16,
    fields: [u16; 3],
    pages: u16,
    name: String,
}

fn view(b: &[u8]) -> Option<View> {
    if b.len() < 44 {
        return None;
    }
    let cch = u16_at(b, 40) as usize;
    let name = if cch == 0 {
        String::new()
    } else {
        string_no_cch(b, 44, cch)?.0
    };
    Some(View {
        area: [
            u16_at(b, 0) as u32,
            u16_at(b, 2) as u32,
            u16_at(b, 4) as u32,
            u16_at(b, 6) as u32,
        ],
        cache: u16_at(b, 14),
        fields: [u16_at(b, 24), u16_at(b, 26), u16_at(b, 30)],
        pages: u16_at(b, 28),
        name,
    })
}

/// The caption of an SXDI body, when it has one.
fn data_caption(b: &[u8]) -> Option<String> {
    let cch = u16_at(b, 12);
    (b.len() > 14 && cch != 0xFFFF && cch > 0)
        .then(|| string_no_cch(b, 14, cch as usize).map(|s| s.0))
        .flatten()
}

/// The own-workbook sheet a DConRef's `stFile` names: a virtual path starting with 0x02
/// ("this workbook"), then the sheet name.
fn dconref_sheet(b: &[u8]) -> Option<(String, usize)> {
    let cch = u16_at(b, 6) as usize;
    if cch == 0 {
        return None;
    }
    let (path, end) = string_no_cch(b, 8, cch)?;
    let rest = path.strip_prefix('\u{2}')?;
    (!rest.is_empty() && !rest.contains(['\u{1}', '\u{3}'])).then(|| (rest.to_string(), end))
}

fn dconref_area(b: &[u8]) -> [u32; 4] {
    [
        u16_at(b, 0) as u32,
        u16_at(b, 2) as u32,
        b.get(4).copied().unwrap_or(0) as u32,
        b.get(5).copied().unwrap_or(0) as u32,
    ]
}

/// The source of a cache from its DConRef/DConName/DConBin body.
fn source(id: u16, b: &[u8]) -> Source {
    match id {
        DCONREF => match dconref_sheet(b) {
            Some((sheet, _)) => {
                let a = dconref_area(b);
                Source::Range {
                    sheet,
                    area: area_text(a[0], a[1], a[2], a[3]),
                }
            }
            None => Source::Other,
        },
        // DConName: an XLUnicodeString name, then the file (none for this workbook).
        DCONNAME => {
            let cch = u16_at(b, 0) as usize;
            match string_no_cch(b, 2, cch) {
                Some((name, end)) if u16_at(b, end) == 0 => Source::Name(name),
                _ => Source::Other,
            }
        }
        DCONBIN => Source::Other,
        _ => Source::Other,
    }
}

/// The sources of the caches in the globals, in cache (SXStreamID) order.
fn sources(s: &[u8], globals: &[Raw]) -> Vec<Source> {
    let mut out: Vec<Source> = Vec::new();
    for r in globals {
        match r.id {
            SXSTREAMID => out.push(Source::Other),
            DCONREF | DCONNAME | DCONBIN => {
                if let Some(last) = out.last_mut() {
                    *last = source(r.id, r.body(s));
                }
            }
            _ => {}
        }
    }
    out
}

/// Every pivot table of a `Workbook` stream, sheet by sheet.
pub(crate) fn read(s: &[u8]) -> Result<Vec<Listed>, XlsError> {
    let globals = substream(s, 0)?;
    let caches = sources(s, &globals);
    let mut out = Vec::new();
    for b in globals.iter().filter(|r| r.id == BOUNDSHEET) {
        let body = b.body(s);
        let at = u32::from_le_bytes(body[..4].try_into().unwrap_or([0; 4])) as usize;
        let sheet = super::sheet_name(body).unwrap_or_default();
        let Ok(recs) = substream(s, at) else {
            continue;
        };
        for r in recs.iter().filter(|r| r.depth == 1) {
            match r.id {
                SXVIEW => {
                    let Some(v) = view(r.body(s)) else {
                        continue;
                    };
                    out.push(Listed {
                        sheet: sheet.clone(),
                        name: v.name,
                        location: area_text(v.area[0], v.area[1], v.area[2], v.area[3]),
                        pages: v.pages,
                        fields: v.fields,
                        values: Vec::new(),
                        source: caches.get(v.cache as usize).cloned().unwrap_or_default(),
                    });
                }
                SXDI => {
                    if let (Some(p), Some(c)) = (out.last_mut(), data_caption(r.body(s))) {
                        if p.sheet == sheet {
                            p.values.push(c);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

/// A row or column edit as the xlsx path's [`RefEdit`] (the sheet name does not matter on
/// the edited sheet).
pub(crate) fn ref_edit(axis: Axis, at: u32, n: u32, insert: bool) -> RefEdit {
    let sheet = String::new();
    if insert {
        RefEdit::Insert { sheet, axis, at, n }
    } else {
        RefEdit::Delete { sheet, axis, at, n }
    }
}

/// Moves an SxView body for a row or column edit on its sheet: the area and the header
/// and data rows (or the first data column). Refused when the edit cuts the table.
pub(crate) fn move_view(
    b: &mut [u8],
    sheet: &str,
    axis: Axis,
    index: &dyn Fn(u32) -> Option<u32>,
    (at, n, insert): (u32, u32, bool),
) -> Result<(), String> {
    let Some(v) = view(b) else {
        return Err(format!(
            "`{sheet}` has a pivot table record that cannot be read"
        ));
    };
    if blocks(guarded(v.area, v.pages), axis, at, n, insert) {
        return Err(refusal(sheet, &v.name, v.area, v.pages, (insert, axis)));
    }
    // rwFirst, rwLast, rwFirstHead, rwFirstData; or colFirst, colLast, colFirstData.
    let fields: &[usize] = match axis {
        Axis::Row => &[0, 2, 8, 10],
        Axis::Col => &[4, 6, 12],
    };
    for &f in fields {
        let new = index(u16_at(b, f) as u32)
            .ok_or_else(|| format!("the pivot table `{}` would leave the grid", v.name))?;
        b[f..f + 2].copy_from_slice(&(new as u16).to_le_bytes());
    }
    Ok(())
}

/// The area after `edit` by the xlsx path's rule (grow on an insert inside, shrink on a
/// delete), on the 65536 × 256 grid; `None` when the edit deletes all of it. A whole
/// column or row on the edited axis stays, as Excel 97-2003 keeps it.
pub(crate) fn moved_area(a: [u32; 4], edit: &RefEdit, axis: Axis) -> Option<[u32; 4]> {
    let whole = match axis {
        Axis::Row => a[0] == 0 && a[1] >= 65_535,
        Axis::Col => a[2] == 0 && a[3] >= 255,
    };
    if whole {
        return Some(a);
    }
    let text = refs::edit_area(&area_text(a[0], a[1], a[2], a[3]), edit, true);
    let m = parse_area(&text)?;
    (m[0] <= 65_535 && m[2] <= 255).then(|| [m[0], m[1].min(65_535), m[2], m[3].min(255)])
}

/// Moves a DConRef source range on the edited sheet `sheet`. `Ok(false)` when the source
/// is elsewhere; refused when the edit deletes the whole source.
pub(crate) fn move_source(
    b: &mut [u8],
    sheet: &str,
    axis: Axis,
    (at, n, insert): (u32, u32, bool),
) -> Result<bool, String> {
    if b.len() < 6 || dconref_sheet(b).is_none_or(|(s, _)| s != sheet) {
        return Ok(false);
    }
    let a = dconref_area(b);
    let m = moved_area(a, &ref_edit(axis, at, n, insert), axis).ok_or_else(|| {
        format!(
            "Thao tác xóa hết vùng dữ liệu nguồn `{sheet}`!{} của một bảng tổng hợp (pivot); \
             hãy giữ lại ít nhất một hàng và một cột của vùng nguồn",
            area_text(a[0], a[1], a[2], a[3])
        )
    })?;
    if m == a {
        return Ok(false);
    }
    b[0..2].copy_from_slice(&(m[0] as u16).to_le_bytes());
    b[2..4].copy_from_slice(&(m[1] as u16).to_le_bytes());
    b[4] = m[2] as u8;
    b[5] = m[3] as u8;
    Ok(true)
}

/// A DConRef body whose source sheet `from` is renamed `to`; `None` when it names another.
pub(crate) fn renamed_source(b: &[u8], from: &str, to: &str) -> Option<Vec<u8>> {
    let (sheet, end) = dconref_sheet(b)?;
    if sheet != from {
        return None;
    }
    let path: Vec<u16> = std::iter::once(2u16).chain(to.encode_utf16()).collect();
    let mut out = b[..6].to_vec();
    out.extend((path.len() as u16).to_le_bytes());
    if path.iter().all(|&u| u <= 0xFF) {
        out.push(0);
        out.extend(path.iter().map(|&u| u as u8));
    } else {
        out.push(1);
        out.extend(path.iter().flat_map(|u| u.to_le_bytes()));
    }
    out.extend_from_slice(&b[end..]);
    Some(out)
}

fn esc(s: &str) -> String {
    crate::xlsx_pack::esc(s).replace('"', "&quot;")
}

/// The twin part listing `pivots`, or `None` when there are none.
pub(crate) fn twin_xml(pivots: &[Listed]) -> Option<String> {
    if pivots.is_empty() {
        return None;
    }
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<legacyPivots xmlns="{NS}">"#
    );
    for p in pivots {
        s.push_str(&format!(
            r#"<pivot sheet="{}" name="{}" ref="{}" pages="{}" rows="{}" cols="{}" data="{}""#,
            esc(&p.sheet),
            esc(&p.name),
            p.location,
            p.pages,
            p.fields[0],
            p.fields[1],
            p.fields[2]
        ));
        match &p.source {
            Source::Range { sheet, area } => s.push_str(&format!(
                r#" sourceSheet="{}" sourceRef="{area}""#,
                esc(sheet)
            )),
            Source::Name(n) => s.push_str(&format!(r#" sourceName="{}""#, esc(n))),
            Source::Other => {}
        }
        s.push('>');
        for v in &p.values {
            s.push_str(&format!(r#"<value name="{}"/>"#, esc(v)));
        }
        s.push_str("</pivot>");
    }
    s.push_str("</legacyPivots>");
    Some(s)
}

/// The pivots of a twin part's root element.
pub(crate) fn from_twin(root: &El) -> Vec<Listed> {
    root.els()
        .filter(|e| e.local() == "pivot")
        .map(|e| {
            let num = |k: &str| e.get(k).and_then(|v| v.parse().ok()).unwrap_or(0);
            let source = match (
                e.get("sourceSheet"),
                e.get("sourceRef"),
                e.get("sourceName"),
            ) {
                (Some(sheet), Some(area), _) => Source::Range {
                    sheet: sheet.into(),
                    area: area.into(),
                },
                (_, _, Some(n)) => Source::Name(n.into()),
                _ => Source::Other,
            };
            Listed {
                sheet: e.get("sheet").unwrap_or("").into(),
                name: e.get("name").unwrap_or("").into(),
                location: e.get("ref").unwrap_or("").into(),
                pages: num("pages"),
                fields: [num("rows"), num("cols"), num("data")],
                values: e
                    .els()
                    .filter_map(|v| v.get("name").map(String::from))
                    .collect(),
                source,
            }
        })
        .collect()
}

/// The pivots listed in a twin package (empty when it has none).
pub(crate) fn of_twin(xlsx: &[u8]) -> Vec<Listed> {
    let Ok(parts) = crate::verifier::package::read_all(xlsx) else {
        return Vec::new();
    };
    parts
        .get(TWIN_PART)
        .and_then(|b| crate::verifier::xml::parse(b).ok())
        .map(|d| from_twin(&d.root))
        .unwrap_or_default()
}
