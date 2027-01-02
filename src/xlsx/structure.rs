//! Insert / delete rows and columns with Excel reference semantics: cell formulas on every
//! sheet (shared groups re-checked), conditional-format / validation formulas and ranges,
//! defined names, chart series, pivot cache sources, table ranges, merged cells, column
//! widths, drawings (anchors), comments + their VML shapes, hyperlinks, panes, page breaks.

use crate::verifier::refs::{self, Axis, RefEdit, REF_ERR};
use crate::verifier::xml::{El, Node};

use super::cells::{read_cols, shift_cols, write_spans};
use super::{parse_range, shared, EResult, Workbook, WORKBOOK};

/// The old→new position map of an insert/delete on its own sheet.
pub(super) fn mover(edit: &RefEdit) -> impl Fn(u32, u32) -> Option<(u32, u32)> + '_ {
    let line = edit.line();
    move |r, c| match edit {
        // A shift of cells moves only the cells of its band, by its row/column rule.
        RefEdit::ShiftCells { .. } => match &line {
            Some(l) if edit.in_band(r, c) => mover(l)(r, c),
            _ => Some((r, c)),
        },
        RefEdit::Insert {
            axis: Axis::Row,
            at,
            n,
            ..
        } => Some((if r >= *at { r + n } else { r }, c)),
        RefEdit::Insert {
            axis: Axis::Col,
            at,
            n,
            ..
        } => Some((r, if c >= *at { c + n } else { c })),
        RefEdit::Delete {
            axis: Axis::Row,
            at,
            n,
            ..
        } => refs::delete_index(r, *at, *n).map(|r2| (r2, c)),
        RefEdit::Delete {
            axis: Axis::Col,
            at,
            n,
            ..
        } => refs::delete_index(c, *at, *n).map(|c2| (r, c2)),
        _ => Some((r, c)),
    }
}

/// New index of a 0-based row/col on the edit's axis (`None` = deleted).
pub(super) fn move_index(edit: &RefEdit, v: u32) -> Option<u32> {
    match edit {
        RefEdit::Insert { at, n, .. } => Some(if v >= *at { v + n } else { v }),
        RefEdit::Delete { at, n, .. } => refs::delete_index(v, *at, *n),
        _ => Some(v),
    }
}

pub(super) fn axis_of(edit: &RefEdit) -> Axis {
    match edit {
        RefEdit::Insert { axis, .. }
        | RefEdit::Delete { axis, .. }
        | RefEdit::ShiftCells { axis, .. } => *axis,
        _ => Axis::Row,
    }
}

/// Does `[lo, hi]` on the edit axis intersect the deleted band / straddle the insert point?
fn band_hits(edit: &RefEdit, lo: u32, hi: u32) -> bool {
    match edit {
        RefEdit::Insert { at, .. } => lo < *at && *at <= hi,
        RefEdit::Delete { at, n, .. } => lo < at + n && *at <= hi,
        _ => false,
    }
}

fn span(edit: &RefEdit, a: &refs::CellRef, b: &refs::CellRef) -> (u32, u32) {
    match axis_of(edit) {
        Axis::Row => (a.row, b.row),
        Axis::Col => (a.col, b.col),
    }
}

/// Recursively drop children that carry an `<…:sqref>` left empty by a deletion.
fn prune_empty_sqref(e: &mut El) {
    e.children.retain(|n| match n {
        Node::El(c) => !c.child("sqref").is_some_and(|s| s.text().trim().is_empty()),
        _ => true,
    });
    for c in e.els_mut() {
        prune_empty_sqref(c);
    }
}

/// The worksheet's x14 extensions after a deletion pruned their objects: containers left
/// without objects go (Excel rejects an empty `x14:conditionalFormattings`), then empty
/// `ext` elements and an empty `extLst`. Counts follow.
pub(super) fn prune_empty_ext(root: &mut El) {
    fn prune(e: &mut El) {
        for c in e.els_mut() {
            prune(c);
        }
        e.children.retain(|n| match n {
            Node::El(c) => match c.local() {
                "conditionalFormattings" | "dataValidations" | "sparklineGroups" | "sparklines" => {
                    c.els().next().is_some()
                }
                "sparklineGroup" => c.child("sparklines").is_some(),
                _ => true,
            },
            _ => true,
        });
        if e.local() == "dataValidations" && e.get("count").is_some() {
            let n = e.els().filter(|c| c.local() == "dataValidation").count();
            e.set("count", &n.to_string());
        }
    }
    let Some(ext) = root.child_mut("extLst") else {
        return;
    };
    for x in ext.els_mut() {
        prune(x);
    }
    ext.children
        .retain(|n| !matches!(n, Node::El(x) if x.local() == "ext" && x.els().next().is_none()));
    root.children
        .retain(|n| !matches!(n, Node::El(x) if x.local() == "extLst" && x.els().next().is_none()));
}

/// Formulas outside the cell grid (conditional formats, validations, their x14 copies,
/// sparklines) after `edit`. Those inside a conditional format or validation are anchored
/// to its range (`sqref`, an attribute or an `xm:sqref` child), the others follow `edit`.
fn rewrite_object_formulas(e: &mut El, edit: &RefEdit, ctx: &str, sqref: Option<&str>) -> bool {
    let own;
    let sqref = if matches!(e.local(), "conditionalFormatting" | "dataValidation") {
        own = e
            .get("sqref")
            .map(String::from)
            .or_else(|| e.child("sqref").map(|s| s.text()));
        own.as_deref().or(sqref)
    } else {
        sqref
    };
    let mut changed = false;
    if matches!(e.local(), "formula" | "formula1" | "formula2" | "f") {
        let t = e.text();
        let n = match sqref {
            Some(sq) => refs::edit_anchored_formula(&t, sq, edit, ctx),
            None => refs::edit_formula(&t, &edit.anchored(), Some(ctx)),
        };
        if n != t {
            e.set_text(&n);
            changed = true;
        }
    }
    for c in e.els_mut() {
        changed |= rewrite_object_formulas(c, edit, ctx, sqref);
    }
    changed
}

impl Workbook {
    /// Inserts `n` (1–10,000) rows or columns before 0-based index `at` on `sheet`, shifting
    /// cells and every reference to them across the workbook.
    pub fn insert(&mut self, sheet: &str, axis: Axis, at: u32, n: u32) -> EResult<()> {
        if n == 0 || n > 10_000 {
            return Err(format!("insert count {n} out of range 1–10000"));
        }
        let name = self.sheet(sheet)?.name;
        self.structural(
            &RefEdit::Insert {
                sheet: name,
                axis,
                at,
                n,
            },
            true,
        )
    }

    /// Excel's "Format Same As Left / Above" for an `insert_cols` / `insert_rows` op:
    /// the new cells take the format of the column to the left (with its width and column
    /// style) or of the row above (with the row's own style); values are not copied. One
    /// guard: when the figures on the other side (the column that moved right, the row that
    /// moved down) have another number format, the new cells get General instead of the
    /// neighbour's (a count column inserted after a % column must not show 800000.0%).
    /// Nothing is inherited at column A or row 1. Returns the cells it formatted.
    pub fn inherit_insert_format(
        &mut self,
        sheet: &str,
        axis: Axis,
        at: u32,
        n: u32,
    ) -> EResult<Vec<(u32, u32)>> {
        self.inherit_format_in(sheet, axis, at, n, None)
    }

    /// [`Self::inherit_insert_format`] limited to `band` (0-based, across the axis) when it is
    /// given: the cells of an `insert_cells` take the format of the cell above (shift down) or
    /// to the left (shift right), with the same General guard; the column widths and the row
    /// style stay, since no entire row or column was inserted.
    pub(super) fn inherit_format_in(
        &mut self,
        sheet: &str,
        axis: Axis,
        at: u32,
        n: u32,
        band: Option<[u32; 2]>,
    ) -> EResult<Vec<(u32, u32)>> {
        let in_band = |r: u32, c: u32| {
            band.is_none_or(|[lo, hi]| {
                let x = if axis == Axis::Row { c } else { r };
                lo <= x && x <= hi
            })
        };
        if at == 0 || n == 0 {
            return Ok(vec![]);
        }
        let part = self.sheet_part(sheet)?;
        let d = self.doc(&part)?;
        let (src, other) = (at - 1, at + n);
        // (row, col) → (style, holds a number or formula), for the source and the other side.
        let mut seen: std::collections::HashMap<(u32, u32), (u32, bool)> = Default::default();
        let mut row_attrs: Vec<(String, String)> = vec![];
        if let Some(sd) = d.root.child("sheetData") {
            for row in sd.els() {
                let Some(r) = row
                    .get("r")
                    .and_then(|v| v.parse::<u32>().ok())
                    .map(|r| r - 1)
                else {
                    continue;
                };
                if axis == Axis::Row && r != src && r != other {
                    continue;
                }
                if axis == Axis::Row && r == src && band.is_none() {
                    row_attrs = ["s", "customFormat"]
                        .iter()
                        .filter_map(|k| row.get(k).map(|v| (k.to_string(), v.to_string())))
                        .collect();
                }
                for c in row.els() {
                    let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                        continue;
                    };
                    if axis == Axis::Col && p.col != src && p.col != other {
                        continue;
                    }
                    if !in_band(p.row, p.col) {
                        continue;
                    }
                    let s = c.get("s").and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
                    let figure = (c.child("v").is_some() || c.child("f").is_some())
                        && !matches!(c.get("t"), Some("s" | "str" | "inlineStr" | "b" | "e"));
                    seen.insert((p.row, p.col), (s, figure));
                }
            }
        }
        let mut sources: Vec<((u32, u32), u32)> = seen
            .iter()
            .filter(|((r, c), (s, _))| {
                *s != 0
                    && if axis == Axis::Col {
                        *c == src
                    } else {
                        *r == src
                    }
            })
            .map(|(k, (s, _))| (*k, *s))
            .collect();
        sources.sort();
        let mut general: std::collections::HashMap<(u32, u32), u32> = Default::default();
        let mut styles: Vec<(u32, u32, u32)> = vec![];
        for ((r, c), s) in sources {
            let across = if axis == Axis::Col {
                (r, other)
            } else {
                (other, c)
            };
            let s = match seen.get(&across) {
                Some((o, true)) if self.num_format_of(*o)? != self.num_format_of(s)? => {
                    match general.get(&(s, *o)) {
                        Some(g) => *g,
                        None => {
                            let change = super::styles::StyleChange {
                                num_format: Some("General".into()),
                                ..Default::default()
                            };
                            let g = self.derive_style(s, &change)?;
                            general.insert((s, *o), g);
                            g
                        }
                    }
                }
                _ => s,
            };
            match axis {
                Axis::Col => styles.extend((at..at + n).map(|c2| (r, c2, s))),
                Axis::Row => styles.extend((at..at + n).map(|r2| (r2, c, s))),
            }
        }
        if axis == Axis::Col && band.is_none() {
            let d = self.doc(&part)?;
            let mut cols = read_cols(&d.root);
            if let Some(left) = super::cells::col_at(&cols, at).cloned() {
                for c in at + 1..=at + n {
                    super::cells::set_col(&mut cols, c, |e| *e = left.clone());
                }
                write_spans(&mut d.root, cols);
            }
        }
        if !styles.is_empty() {
            self.set_styles(&part, &styles)?;
        }
        if !row_attrs.is_empty() {
            let d = self.doc(&part)?;
            if let Some(sd) = d.root.child_mut("sheetData") {
                for row in sd.els_mut() {
                    let r = row
                        .get("r")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(0);
                    if r > at && r <= at + n {
                        for (k, v) in &row_attrs {
                            row.set(k, v);
                        }
                    }
                }
            }
        }
        self.touch(&part);
        Ok(styles.into_iter().map(|(r, c, _)| (r, c)).collect())
    }

    /// Deletes rows/cols. References into the deleted band become `#REF!`; unless
    /// `allow_ref_errors`, an edit that creates new `#REF!` errors is refused.
    pub fn delete(
        &mut self,
        sheet: &str,
        axis: Axis,
        at: u32,
        n: u32,
        allow_ref_errors: bool,
    ) -> EResult<()> {
        if n == 0 || n > 100_000 {
            return Err(format!("delete count {n} out of range 1–100000"));
        }
        let name = self.sheet(sheet)?.name;
        self.structural(
            &RefEdit::Delete {
                sheet: name,
                axis,
                at,
                n,
            },
            allow_ref_errors,
        )
    }

    fn preflight(&mut self, part: &str, edit: &RefEdit) -> EResult<()> {
        if matches!(edit, RefEdit::ShiftCells { .. }) {
            // Checked before by `shift_cells` (its own rules: tables, pivots, arrays, merges).
            return self.preflight_shift(part, edit);
        }
        let what = if matches!(edit, RefEdit::Insert { .. }) {
            "inserting"
        } else {
            "deleting"
        };
        let axis_word = if axis_of(edit) == Axis::Row {
            "rows"
        } else {
            "columns"
        };
        for rel in self.rels_of(part)? {
            match rel.kind.as_str() {
                "table" => {
                    let d = self.doc(&rel.target)?;
                    let tname = d
                        .root
                        .get("displayName")
                        .or(d.root.get("name"))
                        .unwrap_or("")
                        .to_string();
                    let (a, b) = parse_range(d.root.get("ref").unwrap_or("A1"))?;
                    // Columns through a table are handled by `edit_table_columns`.
                    let (lo, _) = span(edit, &a, &b);
                    let header_hit = matches!(edit, RefEdit::Delete { at, n, .. } if axis_of(edit) == Axis::Row && lo >= *at && lo < at + n);
                    if header_hit {
                        return Err(format!("{what} {axis_word} through the header or columns of table '{tname}' ({}) is not supported", d.root.get("ref").unwrap_or("")));
                    }
                }
                "pivotTable" => {
                    let d = self.doc(&rel.target)?;
                    if let Some(loc) = d
                        .root
                        .child("location")
                        .and_then(|l| l.get("ref"))
                        .map(String::from)
                    {
                        let (a, b) = parse_range(&loc)?;
                        let (lo, hi) = span(edit, &a, &b);
                        if band_hits(edit, lo, hi)
                            || matches!(edit, RefEdit::Delete { at, n, .. } if lo >= *at && hi < at + n)
                        {
                            return Err(format!("{what} {axis_word} inside the pivot table at {loc} is not supported (refresh the pivot in Excel instead)"));
                        }
                    }
                }
                _ => {}
            }
        }
        if let RefEdit::Extend { axis, last, .. } = edit {
            let d = self.doc(part)?;
            for c in d.root.find_all("f") {
                if matches!(c.get("t"), Some("array") | Some("dataTable")) {
                    if let Some(r) = c.get("ref") {
                        let (a, b) = parse_range(r)?;
                        let (lo, hi) = if *axis == Axis::Row {
                            (a.row, b.row)
                        } else {
                            (a.col, b.col)
                        };
                        if hi == *last && lo < hi {
                            return Err(format!("appending below the array formula {r} is not supported (it would have to grow); add the rows with insert_rows and re-enter the array formula"));
                        }
                    }
                }
            }
        }
        if let RefEdit::Delete { .. } = edit {
            let d = self.doc(part)?;
            for c in d.root.find_all("f") {
                if matches!(c.get("t"), Some("array") | Some("dataTable")) {
                    if let Some(r) = c.get("ref") {
                        let (a, b) = parse_range(r)?;
                        let (lo, hi) = span(edit, &a, &b);
                        let all = matches!(edit, RefEdit::Delete { at, n, .. } if lo >= *at && hi < at + n);
                        if band_hits(edit, lo, hi) && !all {
                            return Err(format!("deleting {axis_word} through part of the array formula {r} is not supported"));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Number of formulas (cells, names, charts) containing `#REF!`.
    pub(crate) fn ref_error_count(&mut self) -> EResult<usize> {
        let mut n = 0;
        for s in self.sheets()? {
            if s.part.is_empty() || !self.has_part(&s.part) {
                continue;
            }
            let d = self.doc(&s.part)?;
            n += shared::expanded_formulas(&d.root)
                .values()
                .filter(|f| f.contains(REF_ERR))
                .count();
        }
        let wb = self.doc(WORKBOOK)?;
        n += wb
            .root
            .child("definedNames")
            .map(|d| d.els().filter(|e| e.text().contains(REF_ERR)).count())
            .unwrap_or(0);
        for part in self
            .part_names()
            .into_iter()
            .filter(|p| p.starts_with("xl/charts/chart"))
        {
            n += self
                .doc(&part)?
                .root
                .find_all("f")
                .iter()
                .filter(|f| f.text().contains(REF_ERR))
                .count();
        }
        Ok(n)
    }

    pub(crate) fn structural(&mut self, edit: &RefEdit, allow_ref_errors: bool) -> EResult<()> {
        let sheet = edit.edited_sheet().map(String::from);
        let part = match &sheet {
            Some(s) => Some(self.sheet_part(s)?),
            None => None,
        };
        if let Some(p) = &part {
            self.preflight(p, edit)?;
        }
        let errors_before = if allow_ref_errors {
            0
        } else {
            self.ref_error_count()?
        };
        if let Some(p) = &part {
            self.edit_table_columns(p, edit)?;
        }
        self.rewrite_references(edit)?;
        if let (Some(p), Some(_)) = (&part, &sheet) {
            self.move_sheet_contents(p, edit)?;
            self.move_related_parts(p, edit)?;
            self.write_table_headers()?;
        }
        self.formulas_changed = true;
        if !allow_ref_errors {
            let after = self.ref_error_count()?;
            if after > errors_before {
                return Err(format!(
                    "this edit would turn {} formula(s) into #REF! errors (they reference deleted cells or a deleted sheet); fix those formulas first, or repeat with allow_ref_errors: true",
                    after - errors_before
                ));
            }
        }
        Ok(())
    }

    /// Formulas and references on every sheet and in every workbook-level part.
    pub(crate) fn rewrite_references(&mut self, edit: &RefEdit) -> EResult<()> {
        let edited = edit.edited_sheet().map(String::from);
        let identity = |r: u32, c: u32| Some((r, c));
        let mv = mover(edit);
        // Conditional-format, validation and table-column formulas are anchored to a range.
        let anchored = edit.anchored();
        for s in self.sheets()? {
            if s.part.is_empty() || !self.has_part(&s.part) {
                continue;
            }
            let on = edited.as_deref() == Some(s.name.as_str());
            let d = self.doc(&s.part)?;
            let mut changed = shared::rewrite_formulas(
                &mut d.root,
                edit,
                &s.name,
                on,
                if on { &mv } else { &identity },
            );
            let ctx = s.name.clone();
            for e in d.root.els_mut().filter(|e| e.local() != "sheetData") {
                changed |= rewrite_object_formulas(e, edit, &ctx, None);
                if matches!(e.local(), "controls" | "oleObjects" | "AlternateContent") {
                    let follow = |t: &str| refs::edit_formula(t, edit, Some(&ctx));
                    changed |= super::linked::rewrite(e, &follow);
                }
                e.walk_mut(&mut |x| {
                    if x.local() == "hyperlink" {
                        if let Some(loc) = x.get("location").map(String::from) {
                            let n = refs::edit_formula(&loc, edit, Some(&ctx));
                            if n != loc {
                                x.set("location", &n);
                                changed = true;
                            }
                        }
                    }
                });
            }
            if changed {
                self.touch(&s.part);
            }
            // Calculated columns and totals formulas of this sheet's tables.
            for rel in self
                .rels_of(&s.part)?
                .into_iter()
                .filter(|r| r.kind == "table")
            {
                let d = self.doc(&rel.target)?;
                let mut changed = false;
                d.root.walk_mut(&mut |x| {
                    if matches!(x.local(), "calculatedColumnFormula" | "totalsRowFormula") {
                        let t = x.text();
                        let n = refs::edit_formula(&t, &anchored, Some(&ctx));
                        if n != t {
                            x.set_text(&n);
                            changed = true;
                        }
                    }
                });
                if changed {
                    self.touch(&rel.target);
                }
            }
        }
        let d = self.doc(WORKBOOK)?;
        let mut changed = false;
        if let Some(dn) = d.root.child_mut("definedNames") {
            for n in dn.els_mut() {
                let t = n.text();
                let nt = refs::edit_formula(&t, edit, None);
                if nt != t {
                    n.set_text(&nt);
                    changed = true;
                }
            }
        }
        if changed {
            self.touch(WORKBOOK);
        }
        for part in self
            .part_names()
            .into_iter()
            .filter(|p| p.starts_with("xl/charts/chart") && p.ends_with(".xml"))
        {
            let d = self.doc(&part)?;
            let mut changed = false;
            d.root.walk_mut(&mut |e| {
                if e.local() == "f" {
                    let t = e.text();
                    let n = refs::edit_formula(&t, edit, None);
                    if n != t {
                        e.set_text(&n);
                        changed = true;
                    }
                }
            });
            if changed {
                self.touch(&part);
            }
        }
        self.move_links(edit)?;
        self.rewrite_pivot_sources(edit)?;
        self.move_legacy_pivots(edit)
    }

    /// `<worksheetSource ref sheet>` of every pivot cache follows the edit.
    fn rewrite_pivot_sources(&mut self, edit: &RefEdit) -> EResult<()> {
        for rel in self
            .rels_of(WORKBOOK)?
            .into_iter()
            .filter(|r| r.kind == "pivotCacheDefinition")
        {
            let d = self.doc(&rel.target)?;
            let mut changed = false;
            d.root.walk_mut(&mut |e| {
                if e.local() != "worksheetSource" {
                    return;
                }
                let sheet = e.get("sheet").unwrap_or("").to_string();
                match edit {
                    RefEdit::Rename { from, to } if &sheet == from => {
                        e.set("sheet", to);
                        changed = true;
                    }
                    _ if edit.edited_sheet() == Some(sheet.as_str()) => {
                        if let Some(r) = e.get("ref").map(String::from) {
                            let n = refs::edit_area(&r, edit, true);
                            if n != r {
                                e.set("ref", &n);
                                changed = true;
                            }
                        }
                    }
                    _ => {}
                }
            });
            if changed {
                // The cached records no longer match the source: Excel refreshes on open.
                if edit.edited_sheet().is_some() {
                    d.root.set("refreshOnLoad", "1");
                }
                self.touch(&rel.target);
            }
        }
        Ok(())
    }

    fn move_sheet_contents(&mut self, part: &str, edit: &RefEdit) -> EResult<()> {
        let axis = axis_of(edit);
        let mv = mover(edit);
        // A shift of cells moves cells, not rows or columns: rows keep their numbers, heights
        // and breaks; the panes and the selection stay.
        let shift = matches!(edit, RefEdit::ShiftCells { .. });
        let d = self.doc(part)?;
        let root = &mut d.root;
        if shift {
            super::shift_cells::move_band_cells(root, edit);
        } else if let Some(sd) = root.child_mut("sheetData") {
            sd.children.retain_mut(|node| {
                let Node::El(row) = node else { return true };
                if axis == Axis::Row {
                    if let Some(rn) = row.get("r").and_then(|v| v.parse::<u32>().ok()) {
                        match move_index(edit, rn - 1) {
                            Some(r2) => row.set("r", &(r2 + 1).to_string()),
                            None => return false,
                        }
                    }
                } else {
                    row.remove("spans");
                }
                row.children.retain_mut(|cn| {
                    let Node::El(c) = cn else { return true };
                    let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                        return true;
                    };
                    match mv(p.row, p.col) {
                        Some((r2, c2)) => {
                            c.set("r", &super::cell_name(r2, c2));
                            true
                        }
                        None => false,
                    }
                });
                true
            });
        }
        let area = |v: &str| refs::edit_area(v, edit, true);
        let sq = |v: &str| refs::edit_sqref(v, edit, true);
        // Areas that a deletion removes entirely are marked #REF! and dropped below.
        // Appended rows (`Extend`) never join a merged area.
        let extend = matches!(edit, RefEdit::Extend { .. });
        root.walk_mut(&mut |e| match e.local() {
            "mergeCell" if extend => {}
            "selection" | "pane" | "rowBreaks" | "colBreaks" if shift => {}
            "mergeCell"
            | "hyperlink"
            | "autoFilter"
            | "protectedRange"
            | "ignoredError"
            | "conditionalFormatting"
            | "dataValidation"
            | "selection" => {
                for a in ["ref", "sqref"] {
                    if let Some(v) = e.get(a).map(String::from) {
                        let n = sq(&v);
                        e.set(a, if n.is_empty() { REF_ERR } else { &n });
                    }
                }
                if let Some(v) = e.get("activeCell").map(String::from) {
                    let n = area(&v);
                    e.set("activeCell", if n == REF_ERR { "A1" } else { &n });
                }
            }
            "pane" => {
                // A frozen pane's split is a row/column count, not a cell: inserting or
                // deleting below it keeps the first unfrozen cell where it is.
                let frozen = matches!(e.get("state"), Some("frozen" | "frozenSplit"));
                if let Some(v) = e.get("topLeftCell").filter(|_| !frozen).map(String::from) {
                    let n = area(&v);
                    e.set("topLeftCell", if n == REF_ERR { "A1" } else { &n });
                }
            }
            "sqref" => {
                let t = e.text();
                e.set_text(&sq(&t));
            }
            "rowBreaks" | "colBreaks" => {
                let on = (e.local() == "rowBreaks") == (axis == Axis::Row);
                if on {
                    e.children.retain_mut(|b| {
                        let Node::El(b) = b else { return true };
                        // A break id is the 1-based row (0-based index + 1) after which the page breaks.
                        match b
                            .get("id")
                            .and_then(|v| v.parse::<u32>().ok())
                            .map(|id| move_index(edit, id))
                        {
                            Some(Some(n)) => {
                                b.set("id", &n.to_string());
                                true
                            }
                            Some(None) => false,
                            None => true,
                        }
                    });
                    let n = e.els().count();
                    e.set("count", &n.to_string());
                    e.set("manualBreakCount", &n.to_string());
                }
            }
            _ => {}
        });
        // Remove elements whose range vanished; empty containers go too.
        for (container, item) in [
            ("mergeCells", "mergeCell"),
            ("dataValidations", "dataValidation"),
            ("hyperlinks", "hyperlink"),
        ] {
            if let Some(c) = root.child_mut(container) {
                c.children.retain(|n| !matches!(n, Node::El(e) if e.local() == item && (e.get("ref") == Some(REF_ERR) || e.get("sqref") == Some(REF_ERR) || (item == "mergeCell" && !e.get("ref").is_some_and(|r| r.contains(':'))))));
                let n = c.els().count();
                if c.get("count").is_some() {
                    c.set("count", &n.to_string());
                }
            }
            root.children.retain(
                |n| !matches!(n, Node::El(e) if e.local() == container && e.els().next().is_none()),
            );
        }
        root.children.retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "conditionalFormatting" | "autoFilter" | "protectedRanges") && e.get("sqref").or(e.get("ref")) == Some(REF_ERR)));
        if let Some(sv) = root.child_mut("sheetViews") {
            sv.walk_mut(&mut |e| {
                if e.local() == "selection" && e.get("sqref") == Some(REF_ERR) {
                    e.set("sqref", "A1");
                }
            });
        }
        prune_empty_sqref(root);
        prune_empty_ext(root);
        match edit {
            RefEdit::Insert {
                axis: Axis::Col,
                at,
                n,
                ..
            }
            | RefEdit::Delete {
                axis: Axis::Col,
                at,
                n,
                ..
            } if root.child("cols").is_some() => {
                let insert = matches!(edit, RefEdit::Insert { .. });
                write_spans(root, shift_cols(read_cols(root), insert, at + 1, *n));
            }
            _ => {}
        }
        self.touch(part);
        Ok(())
    }
}
