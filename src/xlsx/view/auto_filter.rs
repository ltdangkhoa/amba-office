//! The AutoFilter of a worksheet as the viewer reads it: the `<autoFilter>`
//! element parsed from its bytes in the sheet XML ([`parse_auto_filter`]), and the
//! shown values of a column for the filter's checklist.

use quick_xml::events::Event;

use super::xml::xml_reader;
use super::ViewWorkbook;
use crate::verifier::xml::El;
use crate::xlsx::auto_filter::{filter_of, AutoFilter, FilterColumn};
use crate::xlsx::sort::Rect;
use crate::xlsx::EResult;

/// Most bytes of a filter whose criteria are read: some 100,000 values, where spreadsheets list 10,000.
/// A file can have gigabytes of them, and a tree of them takes ten times as much.
const MAX_FILTER_BYTES: usize = 4 << 20;

/// Where the `<autoFilter` element of a worksheet starts (its `<`), if there is one. It
/// follows `sheetData`, so the search runs from the end.
fn start_of(xml: &[u8]) -> Option<usize> {
    const NAME: &[u8] = b"autoFilter";
    let mut end = xml.len();
    while end >= NAME.len() {
        let at = xml[..end].windows(NAME.len()).rposition(|w| w == NAME)?;
        let mut i = at;
        // `<autoFilter` or `<x:autoFilter`.
        while i > 0
            && (xml[i - 1].is_ascii_alphanumeric() || xml[i - 1] == b':' || xml[i - 1] == b'_')
        {
            i -= 1;
        }
        let next = xml.get(at + NAME.len()).copied().unwrap_or(b'>');
        if i > 0 && xml[i - 1] == b'<' && matches!(next, b' ' | b'>' | b'/' | b'\t' | b'\r' | b'\n')
        {
            return Some(i - 1);
        }
        end = at;
    }
    None
}

/// A start tag of `xml` (`head`: from its `<` on) as an element without children.
fn head_of(start: &quick_xml::events::BytesStart<'_>) -> Option<El> {
    let mut xml = b"<".to_vec();
    xml.extend_from_slice(start.as_bytes());
    xml.extend_from_slice(b"/>");
    Some(crate::verifier::xml::parse(&xml).ok()?.root)
}

/// The filter of an element too large to be read whole: its range and which columns are
/// filtered, each by a criterion that is not told ([`FilterColumn::other`]).
fn outline_of(xml: &[u8]) -> Option<AutoFilter> {
    let mut reader = xml_reader(xml);
    let mut buf = Vec::new();
    let mut filter: Option<AutoFilter> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let name = e.local_name();
                match (&mut filter, name.as_ref().as_bytes()) {
                    (None, _) => {
                        let range = Rect::parse(head_of(&e)?.get("ref")?)?;
                        filter = Some(AutoFilter {
                            range,
                            columns: vec![],
                        });
                    }
                    (Some(f), b"filterColumn") => {
                        let id = head_of(&e)?.get("colId")?.parse::<u32>().ok()?;
                        f.columns.push(FilterColumn {
                            col: f.range.first_col.checked_add(id)?,
                            other: true,
                            ..Default::default()
                        });
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => return filter,
            Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}

/// The `<autoFilter>` of a worksheet part's XML, if it has one with a valid range. Only the
/// element's bytes are parsed into a DOM; the criteria are read as the engine reads them
/// ([`filter_of`]). Of a filter of more than 4 MB only the range and the filtered columns are
/// told ([`FilterColumn::other`]).
pub fn parse_auto_filter(xml: &[u8]) -> Option<AutoFilter> {
    let from = start_of(xml)?;
    let mut reader = xml_reader(&xml[from..]);
    let mut buf = Vec::new();
    let mut depth = 0usize;
    let end = loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(_)) => depth += 1,
            Ok(Event::Empty(_)) if depth == 0 => break reader.buffer_position() as usize,
            Ok(Event::End(_)) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break reader.buffer_position() as usize;
                }
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
        buf.clear();
    };
    if end > MAX_FILTER_BYTES {
        return outline_of(&xml[from..from + end]);
    }
    let doc = crate::verifier::xml::parse(&xml[from..from + end]).ok()?;
    filter_of(&doc.root)
}

impl ViewWorkbook {
    /// The AutoFilter of `sheet`, if it has one: the one the sheet's parse read (the sheet
    /// is parsed and kept on first use, as [`ViewWorkbook::sheet`] does). The worksheet XML is
    /// never held whole for it, so a sheet past the per-part size cap (a template of styled
    /// blanks out to the last column) still has its filter.
    pub fn auto_filter(&self, sheet: &str) -> EResult<Option<AutoFilter>> {
        let index = self
            .sheet_index(sheet)
            .ok_or_else(|| format!("no sheet named '{sheet}'"))?;
        if self
            .sheets
            .get(index)
            .and_then(|s| s.part.as_ref())
            .is_none()
        {
            return Ok(None);
        }
        Ok(self.loaded_sheet(index)?.auto_filter().cloned())
    }

    /// The Excel tables of `sheet`, in relationship order.
    pub fn tables(&self, sheet: &str) -> EResult<Vec<SheetTable>> {
        let index = self
            .sheet_index(sheet)
            .ok_or_else(|| format!("no sheet named '{sheet}'"))?;
        let Some(part) = self.sheets.get(index).and_then(|s| s.part.clone()) else {
            return Ok(vec![]);
        };
        let mut archive = self.archive.clone();
        let rels = super::read_rels(&mut archive, &super::rels_part_of(&part))?;
        let mut out = vec![];
        for r in rels.iter().filter(|r| r.ty.ends_with("/table")) {
            if let Some(t) = super::read_part(&mut archive, &r.target)?
                .as_deref()
                .and_then(parse_table)
            {
                out.push(t);
            }
        }
        Ok(out)
    }

    /// The table of `sheet` that holds cell (`row`, `col`), if any.
    pub fn table_at(&self, sheet: &str, row: u32, col: u32) -> EResult<Option<SheetTable>> {
        Ok(self
            .tables(sheet)?
            .into_iter()
            .find(|t| t.contains(row, col)))
    }
}

/// An Excel table (ListObject) of a worksheet as the filter and sort see it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetTable {
    /// The display name formulas use (`Table1`).
    pub name: String,
    /// The whole table, header and totals rows included.
    pub range: Rect,
    /// Header rows (0 or 1).
    pub header_rows: u32,
    /// Totals rows (0 or 1).
    pub totals_rows: u32,
    /// The table's own filter, when its filter buttons are on.
    pub filter: Option<AutoFilter>,
}

impl SheetTable {
    /// The rows a filter of the table covers: header and data, no totals.
    pub fn filter_range(&self) -> Rect {
        let mut r = self.range;
        r.last_row = r.last_row.saturating_sub(self.totals_rows).max(r.first_row);
        r
    }

    /// The data rows (no header, no totals); `None` for a table without data rows.
    pub fn data_range(&self) -> Option<Rect> {
        let mut r = self.filter_range();
        r.first_row += self.header_rows;
        (r.first_row <= r.last_row).then_some(r)
    }

    /// Whether cell (`row`, `col`) is inside the table.
    pub fn contains(&self, row: u32, col: u32) -> bool {
        (self.range.first_row..=self.range.last_row).contains(&row)
            && (self.range.first_col..=self.range.last_col).contains(&col)
    }
}

/// The root element of `xml` without its children.
fn first_tag(xml: &[u8]) -> Option<El> {
    let mut reader = xml_reader(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => return head_of(&e),
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}

/// A table part's XML read as a [`SheetTable`].
fn parse_table(xml: &[u8]) -> Option<SheetTable> {
    let (root, filter) = if xml.len() > MAX_FILTER_BYTES {
        (first_tag(xml)?, parse_auto_filter(xml))
    } else {
        let root = crate::verifier::xml::parse(xml).ok()?.root;
        let filter = root.child("autoFilter").and_then(filter_of);
        (root, filter)
    };
    let t = &root;
    let num = |k: &str, d: u32| t.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
    Some(SheetTable {
        name: t.get("displayName").or(t.get("name"))?.to_string(),
        range: Rect::parse(t.get("ref")?)?,
        header_rows: num("headerRowCount", 1).min(1),
        totals_rows: num("totalsRowCount", 0).min(1),
        filter,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_with_a_filter_of_very_many_values_is_read() {
        let table = |n: usize| {
            let values: String = (0..n)
                .map(|i| format!(r#"<filter val="value {i}"/>"#))
                .collect();
            format!(
                r#"<?xml version="1.0"?><table name="T" displayName="T_1" ref="A1:B9" totalsRowCount="1"><autoFilter ref="A1:B8"><filterColumn colId="1"><filters>{values}</filters></filterColumn></autoFilter><tableColumns count="2"><tableColumn id="1" name="autoFilter"/><tableColumn id="2" name="b"/></tableColumns></table>"#
            )
        };
        let few = parse_table(table(3).as_bytes()).unwrap();
        let many = parse_table(table(200_000).as_bytes()).unwrap();
        let told = |t: &SheetTable| {
            let f = t.filter.clone().unwrap();
            (
                f.range,
                f.columns[0].col,
                f.columns[0].other,
                f.columns[0].values.len(),
            )
        };
        assert_eq!(told(&few).3, 3);
        assert_eq!(told(&many), (told(&few).0, told(&few).1, true, 0));
        let (mut a, mut b) = (few, many);
        (a.filter, b.filter) = (None, None);
        assert_eq!(a, b);
    }
}
