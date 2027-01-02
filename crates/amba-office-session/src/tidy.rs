//! [`Session::tidy`]: a workbook without what makes it heavy, looking the same.
//!
//! Files that went through many programs and many years can carry millions of empty cells that
//! only have a format, and tens of thousands of named styles nobody uses. What goes
//! ([`amba_office::xlsx::tidy`]):
//!
//! - empty cells (no value, no formula) outside the content of a sheet whose format draws
//!   nothing, in rows and columns whose format draws nothing either. Those formatted like their
//!   row or column always go. Those with a format of their own go only when that is asked for:
//!   what is typed there later takes the format of the row or column instead;
//! - named cell styles that no cell format uses; the built-in ones stay.
//!
//! Everything else stays as it is, byte for byte: values, formulas, names, rules, sizes, macros,
//! comments, pivot tables. Before the file is written the result passes the usual check, with
//! the removed cells declared, and then every sheet is compared with the one before: the same
//! cells, values, formulas and formats, the same layout.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use amba_office::gate::verify_xlsx_edit;
use amba_office::xlsx::scope::EditScope;
use amba_office::xlsx::style_table::{BorderStyle, CellStyle, StyleTable};
use amba_office::xlsx::tidy::{named_style_counts, tidy_sheet_xml, tidy_styles_xml};
use amba_office::xlsx::view::{sheet_layout, SheetKind, ViewSheet, ViewWorkbook};
use serde::Serialize;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::edit::Format;
use crate::error::read_error;
use crate::held::there;
use crate::reads::go_on;
use crate::sheet::unreadable;
use crate::write::{port, same_version, Made};
use crate::{
    unlock, Precondition, Session, SessionError, Stage, Target, Version, WriteMeta, WriteOutcome,
};

/// A workbook is worth cleaning from this many removable cells ...
pub const BLOATED_CELLS: u64 = 100_000;
/// ... or this many named styles.
pub const BLOATED_STYLES: u64 = 10_000;

/// What [`Session::tidy`] would remove from a workbook.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TidyInfo {
    /// Empty cells that may go, all sheets: `same_format_cells + own_format_cells`.
    pub removable_cells: u64,
    /// Of those, cells formatted exactly like their row or column. They always go.
    pub same_format_cells: u64,
    /// Cells with a format of their own that draws nothing. They go when that is asked for.
    pub own_format_cells: u64,
    /// Named cell styles in the file.
    pub named_styles: u64,
    /// Those that no cell format uses.
    pub unused_named_styles: u64,
    /// Worth offering ([`BLOATED_CELLS`], [`BLOATED_STYLES`]).
    pub bloated: bool,
}

/// A step of [`Session::tidy`], in order.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum TidyPhase {
    /// Looking for what may go.
    Scanning,
    /// Taking it out of a copy.
    Removing,
    /// Checking that the copy looks the same.
    Verifying,
    /// Keeping the old file for undo, and writing the new one.
    Writing,
}

/// A cleaned workbook.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TidyOutcome {
    /// The write.
    pub write: WriteOutcome,
    /// Empty cells removed.
    pub removed_cells: u64,
    /// Named styles removed.
    pub removed_styles: u64,
    /// The size of the file before. [`WriteOutcome::bytes_written`] is the size after.
    pub bytes_before: u64,
}

/// What may become of an empty cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Inside the content, or the sheet would look different without it.
    Keep,
    /// Formatted exactly like its row or column: without it nothing changes at all.
    Same,
    /// Its own format draws nothing, but what is typed there later would look different.
    Own,
}

fn draws(s: &CellStyle) -> bool {
    let b = &s.border;
    s.fill.color.is_some()
        || [b.left.style, b.right.style, b.top.style, b.bottom.style]
            .iter()
            .any(|e| *e != BorderStyle::None)
        || (b.diagonal.style != BorderStyle::None && (b.diagonal_up || b.diagonal_down))
}

/// Which empty cells of one sheet may go.
struct Rule {
    last_row: u32,
    last_col: u32,
    row_style: HashMap<u32, u32>,
    col_style: Vec<(u32, u32, u32)>,
    draws: Vec<bool>,
    styles: Vec<CellStyle>,
}

impl Rule {
    fn of(sheet: &ViewSheet, table: &StyleTable) -> Rule {
        let l = sheet_layout(sheet);
        let (mut last_row, mut last_col) = (l.last_row.unwrap_or(0), l.last_col.unwrap_or(0));
        for cf in sheet.conditional_formats() {
            for r in &cf.ranges {
                last_row = last_row.max(r.last_row);
                last_col = last_col.max(r.last_col);
            }
        }
        Rule {
            last_row,
            last_col,
            row_style: sheet
                .row_metas()
                .iter()
                .filter_map(|(r, m)| m.style.map(|s| (*r, s)))
                .collect(),
            col_style: sheet
                .col_spans()
                .iter()
                .filter_map(|c| c.style.map(|s| (c.min, c.max, s)))
                .collect(),
            draws: table.styles.iter().map(draws).collect(),
            styles: table.styles.clone(),
        }
    }

    fn draws(&self, style: u32) -> bool {
        // An index past `cellXfs` shows as style 0.
        self.draws
            .get(style as usize)
            .or_else(|| self.draws.first())
            .copied()
            .unwrap_or(false)
    }

    fn style(&self, i: u32) -> Option<&CellStyle> {
        self.styles.get(i as usize).or_else(|| self.styles.first())
    }

    fn kind(&self, row: u32, col: u32, style: u32) -> Kind {
        if row <= self.last_row && col <= self.last_col {
            return Kind::Keep;
        }
        let fallback = self
            .row_style
            .get(&row)
            .copied()
            .or_else(|| {
                self.col_style
                    .iter()
                    .find(|(a, b, _)| *a <= col && col <= *b)
                    .map(|c| c.2)
            })
            .unwrap_or(0);
        if self.draws(style) || self.draws(fallback) {
            Kind::Keep
        } else if style == fallback || self.style(style) == self.style(fallback) {
            Kind::Same
        } else {
            Kind::Own
        }
    }

    fn removes(&self, row: u32, col: u32, style: u32, own: bool) -> bool {
        match self.kind(row, col, style) {
            Kind::Keep => false,
            Kind::Same => true,
            Kind::Own => own,
        }
    }
}

/// The worksheets of `wb`: index, name and part.
fn worksheets(wb: &ViewWorkbook) -> Vec<(usize, String, String)> {
    wb.sheets()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == SheetKind::Worksheet)
        .filter_map(|(i, s)| s.part.clone().map(|p| (i, s.name.clone(), p)))
        .collect()
}

/// The index and the bytes of the entry `name`.
fn read_entry(
    a: &mut ZipArchive<Cursor<&[u8]>>,
    name: &str,
) -> Result<Option<(usize, Vec<u8>)>, String> {
    let Some(i) = a.index_for_name(name.trim_start_matches('/')) else {
        return Ok(None);
    };
    let mut f = a.by_index(i).map_err(|e| e.to_string())?;
    let mut v = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok(Some((i, v)))
}

const STYLES_PART: &str = "xl/styles.xml";

/// The package with the entries in `replace` (by index) rewritten and the others copied raw.
fn repackage(bytes: &[u8], replace: &HashMap<usize, Vec<u8>>) -> Result<Vec<u8>, String> {
    let mut a = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut w = ZipWriter::new(Cursor::new(Vec::with_capacity(bytes.len())));
    w.set_raw_comment(a.comment().to_vec().into_boxed_slice())
        .map_err(|e| e.to_string())?;
    for i in 0..a.len() {
        let f = a.by_index_raw(i).map_err(|e| e.to_string())?;
        match replace.get(&i) {
            Some(body) => {
                let name = f.name().map_err(|e| e.to_string())?.to_string();
                let mut o =
                    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
                if let Some(t) = f.last_modified() {
                    o = o.last_modified_time(t);
                }
                drop(f);
                w.start_file(name, o).map_err(|e| e.to_string())?;
                w.write_all(body).map_err(|e| e.to_string())?;
            }
            None => w.raw_copy_file(f).map_err(|e| e.to_string())?,
        }
    }
    Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
}

/// What the sheets of `after` show differently than those of `before`: the cells of the content
/// with their values, formulas and formats; sizes, merges, frozen panes.
#[doc(hidden)]
pub fn visible_diff(before: &[u8], after: &[u8]) -> Result<Vec<String>, String> {
    let a = ViewWorkbook::from_bytes(before.to_vec())?;
    let b = ViewWorkbook::from_bytes(after.to_vec())?;
    let (ta, tb) = (
        a.style_table(Default::default())?,
        b.style_table(Default::default())?,
    );
    let mut out = Vec::new();
    if a.sheet_names() != b.sheet_names() || a.defined_names() != b.defined_names() {
        out.push("the sheets or defined names changed".to_string());
        return Ok(out);
    }
    for (i, name, _) in worksheets(&a) {
        let (sa, sb) = (a.sheet_at(i)?, b.sheet_at(i)?);
        let (la, lb) = (sheet_layout(&sa), sheet_layout(&sb));
        if la != lb {
            out.push(format!("{name}: the layout changed"));
            continue;
        }
        let rows = 0..la.last_row.map_or(0, |r| r + 1);
        let cols = 0..la.last_col.map_or(0, |c| c + 1);
        let mut xs = sa.cells_in(rows.clone(), cols.clone());
        let mut ys = sb.cells_in(rows, cols);
        loop {
            match (xs.next(), ys.next()) {
                (None, None) => break,
                (Some(x), Some(y))
                    if (x.row, x.col, &x.value, &x.formula)
                        == (y.row, y.col, &y.value, &y.formula)
                        && ta.style(x.style) == tb.style(y.style) => {}
                (x, y) => {
                    let at = x.as_ref().or(y.as_ref()).map(|c| (c.row + 1, c.col + 1));
                    out.push(format!("{name}: the cell at {at:?} changed"));
                    break;
                }
            }
        }
        if sa.conditional_formats().len() != sb.conditional_formats().len() {
            out.push(format!("{name}: conditional formats changed"));
        }
    }
    Ok(out)
}

/// The rules of every worksheet: its name, its part, and which cells may go.
type Rules = Vec<(String, String, Rule)>;

fn rules_of(wb: &ViewWorkbook) -> Result<Rules, SessionError> {
    let table = wb.style_table(Default::default()).map_err(unreadable)?;
    let mut rules = Vec::new();
    for (i, name, part) in worksheets(wb) {
        let s = wb.sheet_at(i).map_err(unreadable)?;
        rules.push((name, part, Rule::of(&s, &table)));
    }
    Ok(rules)
}

/// A package that could not be worked on.
fn not_made(message: String) -> SessionError {
    SessionError::failed(Stage::Write, message)
}

/// A cleaned copy, not checked yet.
struct Cleaned {
    bytes: Vec<u8>,
    /// The cells taken out.
    scope: EditScope,
    cells: u64,
    styles: u64,
}

fn clean(input: &[u8], rules: &Rules, own: bool) -> Result<Cleaned, SessionError> {
    let mut a = ZipArchive::new(Cursor::new(input)).map_err(|e| not_made(e.to_string()))?;
    let mut replace = HashMap::new();
    let mut scope = EditScope::default();
    let mut cells = 0;
    for (name, part, rule) in rules {
        let Some((i, xml)) = read_entry(&mut a, part).map_err(not_made)? else {
            continue;
        };
        let tidied = tidy_sheet_xml(&xml, |r, c, s| rule.removes(r, c, s, own));
        let Some(t) = tidied.map_err(not_made)? else {
            continue;
        };
        cells += t.removed.len() as u64;
        for (r, c) in &t.removed {
            scope.cell(name, *r, *c);
        }
        replace.insert(i, t.xml);
    }
    let mut styles = 0;
    if let Some((i, xml)) = read_entry(&mut a, STYLES_PART).map_err(not_made)? {
        if let Some(s) = tidy_styles_xml(&xml).map_err(not_made)? {
            styles = s.removed_styles as u64;
            replace.insert(i, s.xml);
        }
    }
    drop(a);
    if replace.is_empty() {
        return Err(SessionError::invalid(
            "nothing_to_clean",
            "nothing to clean in this file",
        ));
    }
    Ok(Cleaned {
        bytes: repackage(input, &replace).map_err(not_made)?,
        scope,
        cells,
        styles,
    })
}

/// Refuses `after` when anything but the cells of `scope` changed, or a sheet looks different.
fn check_unchanged(before: &[u8], after: &[u8], scope: &EditScope) -> Result<(), SessionError> {
    let refuse = |what: &str, why: &[String]| {
        Err(SessionError::invalid(
            "verification",
            format!("{what}, nothing was written: {}", why.join("; ")),
        ))
    };
    let gate = verify_xlsx_edit(before, after, scope);
    if !gate.ok {
        return refuse("verification failed", &gate.problems);
    }
    let diff = visible_diff(before, after).map_err(not_made)?;
    if !diff.is_empty() {
        return refuse("the cleaned file would look different", &diff);
    }
    Ok(())
}

impl Session {
    /// What [`tidy`](Session::tidy) would remove from the workbook at `path`, and whether that
    /// is worth it.
    pub fn tidy_info(&self, path: &Path) -> Result<TidyInfo, SessionError> {
        self.reading(path).run(|| self.look_for_tidy(path))
    }

    fn look_for_tidy(&self, path: &Path) -> Result<TidyInfo, SessionError> {
        let wb = self.views().get(path)?;
        let (mut same, mut own) = (0u64, 0u64);
        let table = wb.style_table(Default::default()).map_err(unreadable)?;
        for (i, _, _) in worksheets(&wb) {
            let s = wb.sheet_at(i).map_err(unreadable)?;
            go_on()?;
            let rule = Rule::of(&s, &table);
            for c in s.cells_in(0..u32::MAX, 0..16_384) {
                if !c.value.is_empty() || c.formula.is_some() {
                    continue;
                }
                match rule.kind(c.row, c.col, c.style) {
                    Kind::Same => same += 1,
                    Kind::Own => own += 1,
                    Kind::Keep => {}
                }
            }
        }
        let bytes = unlock::package(there(|| std::fs::read(path)).map_err(read_error)?)?;
        let mut a = ZipArchive::new(Cursor::new(bytes.as_slice()))
            .map_err(|e| unreadable(e.to_string()))?;
        let (named, unused) = match read_entry(&mut a, STYLES_PART).map_err(unreadable)? {
            Some((_, xml)) => {
                let (_, all, unused) = named_style_counts(&xml).map_err(unreadable)?;
                (all as u64, unused as u64)
            }
            None => (0, 0),
        };
        Ok(TidyInfo {
            removable_cells: same + own,
            same_format_cells: same,
            own_format_cells: own,
            named_styles: named,
            unused_named_styles: unused,
            bloated: same + own >= BLOATED_CELLS || named >= BLOATED_STYLES,
        })
    }

    /// Removes the empty cells and the named styles that make the workbook heavy, as one step
    /// to undo. `own` also removes the empty cells with a format of their own.
    ///
    /// Nothing is written when any sheet would look different, or when there is nothing to
    /// remove. `progress` hears each phase and must not write through the session. Large files
    /// take seconds: do not call this on the thread that draws.
    pub fn tidy(
        &self,
        t: &Target,
        own: bool,
        base: &Version,
        m: &WriteMeta<'_>,
        progress: &dyn Fn(TidyPhase),
    ) -> Result<TidyOutcome, SessionError> {
        let phase = |p| port(|| progress(p));
        phase(TidyPhase::Scanning);
        Format::of(&t.path)?;
        self.check_size(&t.path)?;
        let views = self.views();
        // Every sheet is read before the lock is taken, not to keep others out for so long. What
        // was found counts only when the file was `base` before and after, and still is under
        // the lock. What is wrong with the file is said below, once the version is known.
        let is_base = || Version::of_file(&t.path).ok().as_ref() == Some(base);
        let scan = || {
            let wb = views.get(&t.path)?;
            rules_of(&wb)
        };
        let found = is_base().then(scan).filter(|_| is_base());

        let mut w = self.begin(t, &Precondition::Version(base.clone()), m)?;
        let rules = match found {
            Some(found) => found?,
            None => {
                let rules = scan()?;
                // Another program takes no lock: the view just read may be of a newer file.
                same_version(&Version::of_file(&w.file).map_err(read_error)?, base)?;
                rules
            }
        };
        w.intent_whole();
        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        phase(TidyPhase::Removing);
        let done = clean(now, &rules, own)?;
        phase(TidyPhase::Verifying);
        check_unchanged(now, &done.bytes, &done.scope)?;
        phase(TidyPhase::Writing);
        let bytes_before = w.size();
        let (cells, styles) = (done.cells, done.styles);
        let summary =
            format!("cleaned the file ({cells} empty cells, {styles} unused cell styles)");
        let made = Made {
            stamp: true,
            ..Made::whole(&t.path, done.bytes, summary)
        };
        let write = w.finish(made, |_, _, _, _| {})?;
        Ok(TidyOutcome {
            write,
            removed_cells: cells,
            removed_styles: styles,
            bytes_before,
        })
    }
}

#[cfg(test)]
#[path = "tidy_tests.rs"]
mod tests;
