//! Sheet state a binary save does not write: a guard against silent drops.
//!
//! The `.xls` and `.xlsb` saves write the cells, layout and objects the edit scope declares
//! and copy everything else. Some ops change state the scope does not model (sheet
//! visibility, tab colour) or that a format does not save yet (`.xls` hyperlinks, notes,
//! threaded comments, conditional formats and validations). Before anything is written the
//! save compares that state between the twin it started from and the edited twin; a
//! difference is refused with the format's `*_edit_unsupported` code, so an edit never
//! reports success while the saved file lacks it.

use std::collections::BTreeMap;

use crate::xls::SaveError;
use crate::xlsx::Workbook;

/// One kind of sheet state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    /// Hidden or shown (`state` on the workbook's `<sheet>`).
    Hidden,
    /// The tab colour (`sheetPr/tabColor`).
    TabColor,
    /// The hyperlinks (`<hyperlink>`, counted).
    Links,
    /// The notes (cell, author and text).
    Notes,
    /// The threaded comments (cell, replies and resolved flag).
    Threads,
    /// The conditional-format rules (counted).
    CondFormats,
    /// The data validations (counted).
    Validations,
    /// The sheet's own default row height (`customHeight`) and default column width
    /// (`sheetFormatPr`). Checked only against the base (`SIZES`), on sheets both have.
    DefaultSize,
}

impl Mark {
    fn what(self) -> &'static str {
        match self {
            Mark::Hidden => "hiding or showing a sheet",
            Mark::TabColor => "a tab colour",
            Mark::Links => "a hyperlink",
            Mark::Notes => "a note",
            Mark::Threads => "a comment thread",
            Mark::CondFormats => "a conditional format",
            Mark::Validations => "a data validation",
            Mark::DefaultSize => "a default row height or column width",
        }
    }
}

/// Everything `.xls` does not save from the twin.
pub(crate) const XLS: &[Mark] = &[
    Mark::Hidden,
    Mark::TabColor,
    Mark::Links,
    Mark::Notes,
    Mark::Threads,
    Mark::CondFormats,
    Mark::Validations,
];

/// Everything `.xlsb` does not save from the twin (links, notes and threads it does).
pub(crate) const XLSB: &[Mark] = &[
    Mark::Hidden,
    Mark::TabColor,
    Mark::CondFormats,
    Mark::Validations,
];

/// What neither binary save writes from the twin yet, checked against the base only.
pub(crate) const SIZES: &[Mark] = &[Mark::DefaultSize];

/// The sheet's own default sizes: `defaultRowHeight` when `customHeight` is on, and
/// `defaultColWidth`.
fn default_size(xml: &str) -> String {
    let Some(at) = xml.find("<sheetFormatPr") else {
        return String::new();
    };
    let rest = &xml[at..];
    let tag = &rest[..rest.find('>').map_or(rest.len(), |e| e + 1)];
    let attr = |k: &str| {
        let needle = format!(" {k}=\"");
        tag.find(&needle).map(|i| {
            let v = &tag[i + needle.len()..];
            v[..v.find('"').unwrap_or(v.len())].to_string()
        })
    };
    let custom = matches!(attr("customHeight").as_deref(), Some("1" | "true"));
    let height = if custom {
        attr("defaultRowHeight")
    } else {
        None
    };
    format!(
        "{}|{}",
        height.unwrap_or_default(),
        attr("defaultColWidth").unwrap_or_default()
    )
}

fn count(xml: &str, needles: &[&str]) -> usize {
    needles.iter().map(|n| xml.matches(n).count()).sum()
}

/// The `rgb`/`theme`/`indexed` attributes of the sheet's `<tabColor>`, as written.
fn tab_color(xml: &str) -> String {
    let Some(at) = xml.find("<tabColor") else {
        return String::new();
    };
    let rest = &xml[at..];
    rest[..rest.find('>').map_or(rest.len(), |e| e + 1)].to_string()
}

/// Per sheet name, the value of each mark in `marks`.
fn read(xlsx: &[u8], marks: &[Mark]) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut wb = Workbook::open(xlsx.to_vec())?;
    let mut out = BTreeMap::new();
    for s in wb.sheets()? {
        let has_part = !s.part.is_empty() && wb.has_part(&s.part);
        let xml = if has_part {
            String::from_utf8_lossy(&wb.read_raw(&s.part)?).into_owned()
        } else {
            String::new()
        };
        let mut values = Vec::with_capacity(marks.len());
        for m in marks {
            let v = match m {
                Mark::Hidden => s.hidden.to_string(),
                Mark::TabColor => tab_color(&xml),
                Mark::DefaultSize => default_size(&xml),
                Mark::Links => count(&xml, &["<hyperlink "]).to_string(),
                Mark::CondFormats => count(&xml, &["<cfRule ", "<x14:cfRule "]).to_string(),
                Mark::Validations => {
                    count(&xml, &["<dataValidation ", "<x14:dataValidation "]).to_string()
                }
                Mark::Notes if has_part => wb
                    .read_legacy_notes(&s.part)?
                    .comments
                    .iter()
                    .map(|c| format!("{},{} {}: {}", c.row, c.col, c.author, c.text))
                    .collect::<Vec<_>>()
                    .join("\n"),
                Mark::Threads if has_part => wb
                    .read_threads(&s.part)?
                    .iter()
                    .map(|t| format!("{},{} {} {}", t.row, t.col, t.entries.len(), t.done))
                    .collect::<Vec<_>>()
                    .join("\n"),
                Mark::Notes | Mark::Threads => String::new(),
            };
            values.push(v);
        }
        out.insert(s.name, values);
    }
    Ok(out)
}

/// The first of `marks` that differs between `before` and `after` on a sheet of `after`
/// (a sheet `before` lacks counts as new and empty): the mark and the sheet.
pub(crate) fn first_change(
    before: &[u8],
    after: &[u8],
    marks: &[Mark],
) -> Result<Option<(Mark, String)>, String> {
    let was_all = read(before, marks)?;
    let empty = read_defaults(marks);
    for (sheet, values) in read(after, marks)? {
        let new = !was_all.contains_key(&sheet);
        let was = was_all.get(&sheet).unwrap_or(&empty);
        // A new sheet (added or copied) takes its sizes from where it came.
        if let Some(k) = (0..marks.len())
            .find(|&k| values[k] != was[k] && !(new && marks[k] == Mark::DefaultSize))
        {
            return Ok(Some((marks[k], sheet)));
        }
    }
    Ok(None)
}

/// Refuses the edit when `edited` changed one of `marks` against `base` on a sheet both
/// have, or set one on a sheet the edit added. `format` names the file type in the reason.
pub(crate) fn refuse_changes(
    base: &[u8],
    edited: &[u8],
    marks: &[Mark],
    code: &'static str,
    format: &str,
) -> Result<(), SaveError> {
    match first_change(base, edited, marks) {
        Ok(None) => Ok(()),
        Ok(Some((mark, sheet))) => Err(SaveError {
            code,
            reason: format!("{} on `{sheet}` is not saved to {format} yet", mark.what()),
        }),
        Err(e) => Err(SaveError {
            code,
            reason: format!("cannot read the edit's sheets: {e}"),
        }),
    }
}

/// The binary gate's check: the saved file converted again (`converted`) shows the same
/// `marks` as the edited twin, so a save cannot drop them silently.
pub(crate) fn round_trip(converted: &[u8], edited: &[u8], marks: &[Mark]) -> Option<String> {
    match first_change(converted, edited, marks) {
        Ok(None) => None,
        Ok(Some((mark, sheet))) => Some(format!(
            "round trip: {} on {sheet} differs from the edit",
            mark.what()
        )),
        Err(e) => Some(format!("round trip: cannot read the sheets: {e}")),
    }
}

/// The values of a new, empty sheet.
fn read_defaults(marks: &[Mark]) -> Vec<String> {
    marks
        .iter()
        .map(|m| match m {
            Mark::Hidden => "false".into(),
            Mark::Links | Mark::CondFormats | Mark::Validations => "0".into(),
            Mark::TabColor | Mark::Notes | Mark::Threads => String::new(),
            Mark::DefaultSize => "|".into(),
        })
        .collect()
}
