//! Dynamic-array spill ranges of a worksheet (F-spill): the grid outlines the range of the
//! selected spill and shows the anchor's formula, dimmed, for the cells it spilled into.
//! Excel stores a spill as an anchor `<c cm="1"><f t="array" ref="A1:A3">…</f></c>`; the other
//! cells of the range are plain values, so the ranges come from a scan of the sheet part
//! (skipped when the part holds no `cm=`), not from the cell model.

use quick_xml::events::Event;
use serde::Serialize;

use super::sheet::CellRange;
use super::xml::{attr, xml_reader};
use super::ViewWorkbook;
use crate::xlsx::EResult;

/// Most ranges one sheet reports.
pub const MAX_SPILL_RANGES: usize = 20_000;

/// One spill: its range (0-based, inclusive) and the anchor's formula.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SpillRange {
    /// First row (the anchor's), 0-based.
    pub first_row: u32,
    /// First column (the anchor's), 0-based.
    pub first_col: u32,
    /// Last row, inclusive.
    pub last_row: u32,
    /// Last column, inclusive.
    pub last_col: u32,
    /// The anchor's formula without `=` and without `_xlfn.` prefixes.
    pub formula: String,
}

/// The spills of a worksheet part.
pub fn parse_spill_ranges(xml: &[u8]) -> Vec<SpillRange> {
    scan_arrays(xml, true)
        .into_iter()
        .filter(|s| s.first_row != s.last_row || s.first_col != s.last_col)
        .collect()
}

/// Every array formula of a worksheet part (legacy and dynamic, single cells too): a cut
/// carries them whole.
pub fn parse_array_ranges(xml: &[u8]) -> Vec<SpillRange> {
    scan_arrays(xml, false)
}

fn scan_arrays(xml: &[u8], dynamic_only: bool) -> Vec<SpillRange> {
    let mut reader = xml_reader(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    // The `cm` of the open `<c>`: only dynamic arrays carry one.
    let mut dynamic_cell = false;
    let mut open: Option<CellRange> = None;
    let mut text = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref().as_bytes() == b"c" => {
                dynamic_cell = !dynamic_only || attr(&e, b"cm").is_some();
            }
            Ok(Event::Start(e)) if dynamic_cell && e.local_name().as_ref().as_bytes() == b"f" => {
                if attr(&e, b"t").as_deref() == Some("array") {
                    open = attr(&e, b"ref").and_then(|r| CellRange::parse(&r));
                    text.clear();
                }
            }
            Ok(Event::Text(t)) if open.is_some() => text.push_str(&t),
            Ok(Event::GeneralRef(r)) if open.is_some() => {
                if let Ok(v) = crate::xml_ref::ref_text(&r) {
                    text.push_str(&v);
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref().as_bytes() == b"f" => {
                if let Some(r) = open.take() {
                    if out.len() < MAX_SPILL_RANGES {
                        out.push(SpillRange {
                            first_row: r.first_row,
                            first_col: r.first_col,
                            last_row: r.last_row,
                            last_col: r.last_col,
                            formula: text
                                .replace("_xlfn.", "")
                                .replace("_xlws.", "")
                                .trim()
                                .to_string(),
                        });
                    }
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref().as_bytes() == b"c" => {
                dynamic_cell = !dynamic_only
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

impl ViewWorkbook {
    /// The array formulas of `sheet` (legacy and dynamic), in file order.
    pub fn array_ranges(&self, sheet: &str) -> EResult<Vec<SpillRange>> {
        let index = self
            .sheet_index(sheet)
            .ok_or_else(|| format!("no sheet named '{sheet}'"))?;
        let Some(part) = self.sheets.get(index).and_then(|s| s.part.as_ref()) else {
            return Ok(Vec::new());
        };
        let mut archive = self.archive.clone();
        Ok(match super::read_part(&mut archive, part)? {
            Some(xml) if xml.windows(9).any(|w| w == b"t=\"array\"") => parse_array_ranges(&xml),
            _ => Vec::new(),
        })
    }

    /// The dynamic-array spill ranges of `sheet`, in file order.
    pub fn spill_ranges(&self, sheet: &str) -> EResult<Vec<SpillRange>> {
        let index = self
            .sheet_index(sheet)
            .ok_or_else(|| format!("no sheet named '{sheet}'"))?;
        let Some(part) = self.sheets.get(index).and_then(|s| s.part.as_ref()) else {
            return Ok(Vec::new());
        };
        let mut archive = self.archive.clone();
        Ok(match super::read_part(&mut archive, part)? {
            Some(xml) if xml.windows(4).any(|w| w == b"cm=\"") => parse_spill_ranges(&xml),
            _ => Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::raw_book;
    use super::*;

    #[test]
    fn anchors_of_dynamic_arrays_give_their_ranges() {
        let body = r#"<sheetData><row r="1">
            <c r="A1" cm="1"><f t="array" ref="A1:A3">_xlfn.SEQUENCE(3)</f><v>1</v></c>
            <c r="C1" cm="1"><f t="array" ref="C1:D2">_xlfn._xlws.SORT(F1:G2)</f><v>1</v></c>
            <c r="E1"><f t="array" ref="E1:E2">A1:A2</f><v>1</v></c>
            <c r="F5" cm="1"><f t="array" ref="F5">1+1</f><v>2</v></c>
            </row><row r="2"><c r="A2"><v>2</v></c></row></sheetData>"#;
        let wb = ViewWorkbook::from_bytes(raw_book(&["S"], &[body], |w| w)).unwrap();
        let got = wb.spill_ranges("S").unwrap();
        assert_eq!(
            got,
            vec![
                SpillRange {
                    first_row: 0,
                    first_col: 0,
                    last_row: 2,
                    last_col: 0,
                    formula: "SEQUENCE(3)".into()
                },
                SpillRange {
                    first_row: 0,
                    first_col: 2,
                    last_row: 1,
                    last_col: 3,
                    formula: "SORT(F1:G2)".into()
                },
            ],
            "a legacy CSE array (no cm) and a one-cell array are no spill"
        );
        assert!(wb.spill_ranges("Nope").is_err());
    }

    #[test]
    fn a_sheet_without_spills_reads_empty() {
        let wb = ViewWorkbook::from_bytes(raw_book(&["S"], &["<sheetData/>"], |w| w)).unwrap();
        assert!(wb.spill_ranges("S").unwrap().is_empty());
    }
}
