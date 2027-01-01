//! Sizes and visibility the batch set: column widths and hidden columns, row heights and
//! hidden rows, hidden sheets and frozen panes, taken from the twin.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;

use quick_xml::events::Event;
use quick_xml::Reader;

use super::grid::{self, COLS, ROWS};
use super::settings_out;
use super::{fail, Book, SaveError};
use crate::xlsx::hide_lines::{cols_of, rows_of, to_the_end};
use crate::xlsx::ops::Op;
use crate::xlsx::read::{SheetState, Workbook};
use crate::xlsx::scope::{EditScope, Obj};

/// A row as the twin has it: height in points, fixed, hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct RowInfo {
    height: Option<f64>,
    custom: bool,
    hidden: bool,
}

/// The layout of one twin worksheet.
#[derive(Default)]
struct Layout {
    /// (first, last, width, hidden), 0-based.
    cols: Vec<(u32, u32, Option<f64>, bool)>,
    rows: HashMap<u32, RowInfo>,
    /// Frozen (columns, rows).
    frozen: Option<(u32, u32)>,
}

fn attr(e: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref().as_bytes() == name)
        .map(|a| a.value.to_string())
}

fn truthy(v: Option<String>) -> bool {
    matches!(v.as_deref(), Some("1" | "true"))
}

/// Reads the columns, the rows in `want` and the pane of a twin worksheet part.
fn read_layout(xlsx: &[u8], part: &str, want: &BTreeSet<u32>) -> Result<Layout, SaveError> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(xlsx))
        .map_err(|e| fail("ods_edit_failed", e.to_string()))?;
    let mut xml = Vec::new();
    zip.by_name(part)
        .map_err(|e| fail("ods_edit_failed", e.to_string()))?
        .read_to_end(&mut xml)
        .map_err(|e| fail("ods_edit_failed", e.to_string()))?;
    let mut out = Layout::default();
    let mut reader = Reader::from_reader(&xml[..]);
    loop {
        match reader
            .read_event()
            .map_err(|e| fail("ods_edit_failed", e.to_string()))?
        {
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref().as_bytes() {
                b"col" => {
                    let n = |k: &[u8]| attr(&e, k).and_then(|v| v.parse::<u32>().ok());
                    if let (Some(a), Some(b)) = (n(b"min"), n(b"max")) {
                        out.cols.push((
                            a.saturating_sub(1),
                            b.saturating_sub(1),
                            attr(&e, b"width").and_then(|v| v.parse().ok()),
                            truthy(attr(&e, b"hidden")),
                        ));
                    }
                }
                b"row" => {
                    let Some(r) = attr(&e, b"r").and_then(|v| v.parse::<u32>().ok()) else {
                        continue;
                    };
                    if want.contains(&(r - 1)) {
                        out.rows.insert(
                            r - 1,
                            RowInfo {
                                height: attr(&e, b"ht").and_then(|v| v.parse().ok()),
                                custom: truthy(attr(&e, b"customHeight")),
                                hidden: truthy(attr(&e, b"hidden")),
                            },
                        );
                    }
                }
                b"pane" if attr(&e, b"state").as_deref() == Some("frozen") => {
                    let n = |k: &[u8]| {
                        attr(&e, k)
                            .and_then(|v| v.parse::<f64>().ok())
                            .unwrap_or(0.0) as u32
                    };
                    out.frozen = Some((n(b"xSplit"), n(b"ySplit")));
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

fn letters(col: &str) -> Result<u32, SaveError> {
    crate::verifier::refs::letters_to_col(col)
        .ok_or_else(|| fail("ods_edit_failed", format!("column {col}")))
}

/// Applies the batch's sizes and visibility; returns whether `settings.xml` changed.
pub(super) fn apply(
    book: &mut Book,
    twin: &Workbook,
    xlsx: &[u8],
    scope: &EditScope,
    ops: &[Op],
) -> Result<bool, SaveError> {
    let mut cols: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let mut rows: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let mut hidden_sheets: BTreeSet<String> = BTreeSet::new();
    let canonical = |s: &str| {
        twin.sheet_names()
            .into_iter()
            .find(|n| n.eq_ignore_ascii_case(s))
            .unwrap_or_else(|| s.to_string())
    };
    for op in ops {
        match op {
            Op::SetColWidth { sheet, cols: c } => {
                let set = cols.entry(canonical(sheet)).or_default();
                for k in c.keys() {
                    set.insert(letters(k)?);
                }
            }
            Op::SetRowHeight { sheet, rows: r } => {
                rows.entry(canonical(sheet))
                    .or_default()
                    .extend(r.keys().map(|k| k.saturating_sub(1)));
            }
            Op::GrowRowHeight { sheet, rows: r } => {
                rows.entry(canonical(sheet))
                    .or_default()
                    .extend(r.keys().map(|k| k.saturating_sub(1)));
            }
            Op::SetLinesHidden {
                sheet,
                rows: r,
                cols: c,
                ..
            } => {
                let bad = |e: String| fail("ods_edit_failed", e);
                if let Some(c) = c {
                    let set = cols.entry(canonical(sheet)).or_default();
                    set.extend(cols_of(c).map_err(bad)?);
                }
                if let Some(r) = r {
                    let r = rows_of(r).map_err(bad)?;
                    if to_the_end(&r) {
                        let why = "rows down to the end of the sheet cannot be hidden in .ods yet";
                        return Err(fail("ods_edit_unsupported", why.to_string()));
                    }
                    rows.entry(canonical(sheet)).or_default().extend(r);
                }
            }
            Op::SetSheetHidden { name, .. } => {
                hidden_sheets.insert(canonical(name));
            }
            _ => {}
        }
    }
    let frozen: BTreeSet<String> = scope
        .objects
        .iter()
        .filter(|(_, o)| *o == Obj::FreezePane)
        .map(|(s, _)| s.clone())
        .collect();
    let mut settings = false;
    let sheets: BTreeSet<&String> = cols
        .keys()
        .chain(rows.keys())
        .chain(frozen.iter())
        .collect();
    for name in sheets {
        let part = twin
            .sheets()
            .iter()
            .find(|s| &s.name == name)
            .and_then(|s| s.part.clone())
            .ok_or_else(|| fail("ods_edit_failed", format!("no sheet named {name}")))?;
        let want = rows.get(name).cloned().unwrap_or_default();
        let layout = read_layout(xlsx, &part, &want)?;
        if let Some(set) = cols.get(name) {
            let Book {
                content, styles, ..
            } = &mut *book;
            let (root, src) = (&mut content.root, &content.src[..]);
            let table = table_of(root, name)?;
            grid::edit_slots(table, src, COLS, set, &mut |c, col| {
                let found = layout.cols.iter().find(|x| x.0 <= c && c <= x.1);
                let (width, hidden) = found.map_or((None, false), |x| (x.2, x.3));
                match styles.column(width)? {
                    Some(n) => col.set("table:style-name", &n),
                    None => col.remove("table:style-name"),
                }
                if hidden {
                    col.set("table:visibility", "collapse");
                } else {
                    col.remove("table:visibility");
                }
                Ok(())
            })?;
        }
        if !want.is_empty() {
            let Book {
                content, styles, ..
            } = &mut *book;
            let (root, src) = (&mut content.root, &content.src[..]);
            let table = table_of(root, name)?;
            grid::edit_slots(table, src, ROWS, &want, &mut |r, row| {
                let info = layout.rows.get(&r).copied().unwrap_or_default();
                match info.height {
                    Some(h) => row.set("table:style-name", &styles.row(Some(h), info.custom)?),
                    None => {
                        if styles
                            .row_height(row.attr("table:style-name").as_deref())
                            .is_some()
                        {
                            row.set("table:style-name", &styles.row(None, false)?);
                        }
                    }
                }
                if info.hidden {
                    row.set("table:visibility", "collapse");
                } else {
                    row.remove("table:visibility");
                }
                Ok(())
            })?;
        }
        if frozen.contains(name) {
            let (c, r) = layout.frozen.unwrap_or((0, 0));
            let doc = book.settings.get_or_insert_with(settings_out::empty);
            settings_out::freeze(doc, name, c, r);
            settings = true;
        }
    }
    for name in hidden_sheets {
        let hidden = twin
            .sheets()
            .iter()
            .find(|s| s.name == name)
            .is_some_and(|s| s.state != SheetState::Visible);
        let Book {
            content, styles, ..
        } = &mut *book;
        let table = table_of(&mut content.root, &name)?;
        if styles.table_hidden(table.attr("table:style-name").as_deref()) != hidden {
            let style = styles.table(hidden)?;
            table.set("table:style-name", &style);
        }
    }
    Ok(settings)
}

fn table_of<'a>(
    root: &'a mut super::super::xtree::XEl,
    name: &str,
) -> Result<&'a mut super::super::xtree::XEl, SaveError> {
    Book::spreadsheet(root)?
        .elements_mut()
        .find(|e| e.name == "table:table" && e.attr("table:name").as_deref() == Some(name))
        .ok_or_else(|| fail("ods_corrupt", format!("no sheet named {name}")))
}
