//! Saving an edit back into the original `.ods`, keeping everything else as it was.
//!
//! The edit runs on the converted xlsx twin with the usual ops, recalculation and gate
//! ([`crate::edit::edit_ods_bytes`]); this module then carries what the edit declared into
//! the package:
//!
//! - **`content.xml`** is read into a tree that keeps every byte it does not change; its
//!   rows stay unparsed source until an edit lands on them, and a repeated row or cell is
//!   split only there. Edited cells get the twin's value, formula (written as OpenFormula,
//!   with the cached result) and format (an existing style that shows it, or a new
//!   automatic style). Structural steps (insert or delete rows and columns, add, rename,
//!   delete and move sheets) are replayed on the tables, and every reference that follows
//!   them is moved or becomes `#REF!` as in the xlsx path: formulas, named ranges and
//!   expressions, validations, conditional formats, database ranges, print ranges and the
//!   anchors of drawing frames. Merged cells are rewritten to the twin's merges where they
//!   differ. Column widths, row heights, hidden rows and columns and hidden sheets set by
//!   the batch are written as automatic styles.
//! - **`settings.xml`** gets frozen panes, renamed and deleted sheets.
//! - **Chart objects** (`Object N/content.xml`): after row, column and sheet edits the cell
//!   ranges of their plot area, series, labels, categories and error bars move like the
//!   references of `content.xml` (as do the `draw:notify-on-update-of-ranges` of their
//!   frames); a range deleted whole becomes `#REF!`.
//! - **Every other part** (styles, meta, manifest, pictures, chart parts without a moved
//!   range, macros, thumbnails) is copied raw, compressed bytes included; `mimetype` stays
//!   the first entry, stored. A large rewritten part is deflated on several threads.
//!
//! Anything the save cannot carry is refused with a stable code before anything is
//! written: an op the ODS save does not do (`ods_edit_unsupported`), a structural step it
//! cannot replay (`ods_structure_unsupported`), a formula without an OpenFormula form
//! (`ods_formula_unsupported`), a format without an exact ODF form
//! (`ods_style_unsupported`), and the converter's own refusals (`ods_encrypted`, ...).
//!
//! The output is then checked by [`super::verify_save`].

mod cells;
pub(crate) use cells::date_text;
pub(in crate::ods) mod charts;
mod grid;
mod layout;
pub(in crate::ods) mod of;
mod pack;
mod settings_out;
mod structure;
mod styles_out;

use std::collections::{BTreeMap, BTreeSet};

use super::twin::TwinView;
use super::xtree::{self, XDoc, XEl, XNode};
use super::OdsError;
use crate::xlsx::ops::Op;
use crate::xlsx::scope::{EditScope, Obj};

pub(in crate::ods) use styles_out::norm;

/// Why a save was refused. Nothing is written then.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveError {
    /// `ods_edit_unsupported`, `ods_formula_unsupported`, `gate_ods_rejected`, ...
    pub code: &'static str,
    /// What was refused, in English, for logs and the agent.
    pub reason: String,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.reason)
    }
}

impl std::error::Error for SaveError {}

impl From<OdsError> for SaveError {
    fn from(e: OdsError) -> Self {
        fail(e.code(), e.to_string())
    }
}

pub(super) fn fail(code: &'static str, reason: impl Into<String>) -> SaveError {
    SaveError {
        code,
        reason: reason.into(),
    }
}

/// What a save wrote.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveReport {
    /// Cells written from the edit scope.
    pub cells_written: usize,
    /// Formulas outside the edit whose cached result was refreshed from the recalculation.
    pub formulas_recached: usize,
    /// Automatic styles added (cell, data, column, row and table styles).
    pub styles_added: usize,
    /// Structural steps replayed (rows, columns, sheets).
    pub structure_steps: usize,
    /// Parts rewritten; every other part was copied raw.
    pub parts_rewritten: Vec<String>,
}

/// The saved `.ods`.
pub struct Saved {
    /// The package bytes.
    pub bytes: Vec<u8>,
    /// What was written.
    pub report: SaveReport,
}

/// Refuses, before any work, an op the `.ods` save does not carry.
pub fn check_ops(ops: &[Op]) -> Result<(), SaveError> {
    let mut layout = false;
    let mut structural = false;
    for op in ops {
        match op {
            Op::SetCells { .. }
            | Op::SetRange { .. }
            | Op::ClearCells { .. }
            | Op::SetFormat { .. }
            | Op::CopyFormat { .. }
            | Op::SetCellXf { .. }
            | Op::MergeCells { .. }
            | Op::UnmergeCells { .. }
            | Op::SortRange { .. } => {}
            Op::InsertRows { .. }
            | Op::DeleteRows { .. }
            | Op::InsertCols { .. }
            | Op::DeleteCols { .. }
            | Op::AddSheet { .. }
            | Op::RenameSheet { .. }
            | Op::DeleteSheet { .. }
            | Op::MoveSheet { .. } => structural = true,
            Op::SetColWidth { .. }
            | Op::SetRowHeight { .. }
            | Op::GrowRowHeight { .. }
            | Op::SetSheetHidden { .. }
            | Op::SetFreeze { .. }
            | Op::SetLinesHidden { .. } => layout = true,
            other => {
                return Err(fail(
                    "ods_edit_unsupported",
                    format!("{} is not saved to .ods yet", op_name(other)),
                ))
            }
        }
    }
    if layout && structural {
        return Err(fail(
            "ods_edit_unsupported",
            "save row, column or sheet sizes and visibility apart from row, column or sheet edits in .ods",
        ));
    }
    Ok(())
}

/// The op's JSON name (`set_tab_color`).
fn op_name(op: &Op) -> String {
    let dbg = format!("{op:?}");
    let name = dbg.split([' ', '{', '(']).next().unwrap_or("op");
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Object edits the `.ods` save carries.
fn check_scope(scope: &EditScope) -> Result<(), SaveError> {
    if let Some((sheet, obj)) = scope
        .objects
        .iter()
        .find(|(_, o)| !matches!(o, Obj::ColWidths | Obj::FreezePane | Obj::Merges))
    {
        return Err(fail(
            "ods_edit_unsupported",
            format!("{obj:?} on `{sheet}` is not saved to .ods yet"),
        ));
    }
    if !scope.names.is_empty() || scope.pivot_caches {
        return Err(fail(
            "ods_edit_unsupported",
            "defined names and pivot caches are not saved to .ods yet",
        ));
    }
    Ok(())
}

/// The package being edited: `content.xml`, `settings.xml` and the styles.
struct Book {
    pub content: XDoc,
    pub settings: Option<XDoc>,
    pub styles: styles_out::Styles,
    pub date1904: bool,
}

impl Book {
    /// `office:body/office:spreadsheet`.
    pub fn spreadsheet(root: &mut XEl) -> Result<&mut XEl, SaveError> {
        root.child_mut("office:body")
            .and_then(|b| b.child_mut("office:spreadsheet"))
            .ok_or_else(|| fail("ods_corrupt", "content.xml has no office:spreadsheet"))
    }

    pub fn table_names(&self) -> Vec<String> {
        self.content
            .root
            .child("office:body")
            .and_then(|b| b.child("office:spreadsheet"))
            .map(|s| {
                s.elements()
                    .filter(|e| e.name == "table:table")
                    .map(|e| e.attr("table:name").unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The table named `name` and the part's source bytes.
    pub fn table(&mut self, name: &str) -> Result<(&mut XEl, &[u8]), SaveError> {
        let XDoc { src, root, .. } = &mut self.content;
        let sp = Self::spreadsheet(root)?;
        let t = sp
            .elements_mut()
            .find(|e| e.name == "table:table" && e.attr("table:name").as_deref() == Some(name))
            .ok_or_else(|| fail("ods_corrupt", format!("no sheet named {name}")))?;
        Ok((t, src))
    }
}

/// Saves the edit `edited_xlsx`/`scope` (made by `ops`) into `original`.
pub fn save(
    original: &[u8],
    edited_xlsx: &[u8],
    scope: &EditScope,
    ops: &[Op],
) -> Result<Saved, SaveError> {
    let twin = TwinView::open(edited_xlsx).map_err(|e| fail("ods_edit_failed", e))?;
    save_twin(original, &twin, scope, ops, Recache::All)
}

/// Which cached formula results outside the edit [`save_twin`] refreshes from the twin.
pub(crate) enum Recache<'a> {
    /// None: the recalculation changed none.
    No,
    /// Every formula whose twin result differs.
    All,
    /// Only these cells, by sheet (the formulas the cell splice recalculated).
    Only(&'a BTreeMap<String, BTreeSet<(u32, u32)>>),
}

/// The original package read for a save: `content.xml` as a tree (rows left as source),
/// the styles and `settings.xml`. It needs nothing from the edit, so the edit flow reads it
/// beside the conversion and the twin edit.
pub(crate) struct Prepared<'a> {
    pkg: pack::Package<'a>,
    content: XDoc,
    styles: styles_out::Styles,
    settings: Option<XDoc>,
}

/// Reads `original` for [`save_prepared`].
pub(crate) fn prepare(original: &[u8]) -> Result<Prepared<'_>, SaveError> {
    let pkg = pack::Package::open(original)?;
    let content = xtree::parse(pkg.part("content.xml")?.ok_or(OdsError::NoContent)?, true)
        .map_err(|e| fail("ods_corrupt", format!("content.xml: {e}")))?;
    let mut sections = Vec::new();
    for name in ["office:font-face-decls", "office:automatic-styles"] {
        if let Some(e) = content.root.child(name) {
            sections.push(e.to_xml(&content.src));
        }
    }
    let styles_xml = pkg.part("styles.xml")?;
    let styles = styles_out::Styles::new(styles_xml.as_deref(), &sections)?;
    let settings = match pkg.part("settings.xml")? {
        Some(b) => Some(
            xtree::parse(b, false)
                .map_err(|e| fail("ods_corrupt", format!("settings.xml: {e}")))?,
        ),
        None => None,
    };
    Ok(Prepared {
        pkg,
        content,
        styles,
        settings,
    })
}

/// [`save`] from the parsed twin; `recache` says which cached formula results outside the
/// edit are refreshed.
pub(crate) fn save_twin(
    original: &[u8],
    twin: &TwinView<'_>,
    scope: &EditScope,
    ops: &[Op],
    recache: Recache<'_>,
) -> Result<Saved, SaveError> {
    check_ops(ops)?;
    check_scope(scope)?;
    save_prepared(prepare(original)?, twin, scope, ops, recache)
}

/// [`save_twin`] from the package read by [`prepare`].
pub(crate) fn save_prepared(
    prepared: Prepared<'_>,
    twin: &TwinView<'_>,
    scope: &EditScope,
    ops: &[Op],
    recache: Recache<'_>,
) -> Result<Saved, SaveError> {
    check_ops(ops)?;
    check_scope(scope)?;
    let Prepared {
        pkg,
        content,
        styles,
        settings,
    } = prepared;
    let date1904 = twin.wb.date1904();
    let mut book = Book {
        content,
        settings,
        styles,
        date1904,
    };
    let mut report = SaveReport::default();
    let mut settings_dirty = false;

    let structural = !scope.steps.is_empty() || !scope.new_sheets.is_empty() || scope.sheets_moved;
    if structural {
        settings_dirty |= structure::replay(&mut book, scope, &mut report)?;
        structure::order(&mut book, &twin.wb.sheet_names())?;
    }
    if book.table_names() != twin.wb.sheet_names() {
        return Err(fail(
            "ods_structure_unsupported",
            "the sheets of the saved file would not match the edit",
        ));
    }
    let mut merge_sheets: BTreeSet<String> = scope
        .objects
        .iter()
        .filter(|(_, o)| *o == Obj::Merges)
        .map(|(s, _)| s.clone())
        .collect();
    if structural {
        merge_sheets.extend(twin.wb.sheet_names());
    }
    for name in &merge_sheets {
        cells::merges(&mut book, twin, name)?;
    }
    report.cells_written = cells::write(&mut book, twin, scope)?;
    let only = match (&recache, structural) {
        (_, true) | (Recache::All, _) => Some(None),
        (Recache::Only(cells), false) => Some(Some(*cells)),
        (Recache::No, false) => None,
    };
    if let Some(only) = only {
        report.formulas_recached = cells::recache(&mut book, twin, scope, only)?;
    }
    settings_dirty |= layout::apply(&mut book, &twin.wb, twin.bytes, scope, ops)?;

    // New automatic styles go at the end of office:automatic-styles.
    let added = std::mem::take(&mut book.styles.added);
    report.styles_added = added.len();
    if !added.is_empty() {
        let root = &mut book.content.root;
        if root.child("office:automatic-styles").is_none() {
            let at = root
                .children
                .iter()
                .position(|c| matches!(c, XNode::El(e) if e.name == "office:body"))
                .unwrap_or(root.children.len());
            root.children
                .insert(at, XNode::El(XEl::new("office:automatic-styles")));
        }
        let auto = root
            .child_mut("office:automatic-styles")
            .expect("automatic styles");
        for e in added {
            auto.push(e);
        }
    }

    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    if structural {
        parts.extend(charts::shift_objects(&pkg, scope)?);
    }
    parts.insert("content.xml".into(), book.content.to_bytes());
    let mut added_parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    if settings_dirty {
        if let Some(s) = &book.settings {
            let bytes = s.to_bytes();
            if pkg.has("settings.xml") {
                parts.insert("settings.xml".into(), bytes);
            } else {
                added_parts.insert("settings.xml".into(), bytes);
            }
        }
    }
    if !added_parts.is_empty() {
        if let Some(m) = pkg.manifest_with(added_parts.keys())? {
            parts.insert("META-INF/manifest.xml".into(), m);
        }
    }
    report.parts_rewritten = parts.keys().chain(added_parts.keys()).cloned().collect();
    let bytes = pkg.write(&parts, &added_parts)?;
    Ok(Saved { bytes, report })
}

#[cfg(test)]
mod tests_op_name {
    #[test]
    fn op_names_are_snake_case() {
        let op = crate::xlsx::ops::Op::SetTabColor {
            name: "S".into(),
            color: None,
        };
        assert_eq!(super::op_name(&op), "set_tab_color");
    }
}
