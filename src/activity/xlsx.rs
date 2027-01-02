//! xlsx intent (from the op batch) and applied (from the gate's [`EditScope`]) targets.

use crate::verifier::refs::{Axis as RAxis, RefEdit};
use serde_json::Value;

use super::ranges::{self, Axis, Rect};
use super::{FileKind, SummaryKey as K, Target, TargetSet};
use crate::a1::{col_idx_to_letters, split_sheet_prefix};
use crate::xlsx::hide_lines::{cols_of, rows_of};
use crate::xlsx::ops::{Op, StyleSpec};
use crate::xlsx::scope::{EditScope, Obj, Step};

fn t(key: K) -> Target {
    Target::new(FileKind::Xlsx, key)
}

/// The running state of a batch: targets so far, in final coordinates as far as known.
#[derive(Default)]
struct Run {
    out: Vec<Target>,
    /// Sheet names the batch has seen, first spelling wins (Excel matches names
    /// case-insensitively).
    names: Vec<String>,
}

fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

impl Run {
    fn name(&mut self, s: &str) -> String {
        let s = &*crate::xml_chars::clean(s);
        if let Some(n) = self.names.iter().find(|n| same(n, s)) {
            return n.clone();
        }
        self.names.push(s.to_string());
        s.to_string()
    }

    fn on_sheet<'a>(&'a mut self, sheet: &'a str) -> impl Iterator<Item = &'a mut Target> {
        self.out
            .iter_mut()
            .filter(move |t| t.sheet.as_deref().is_some_and(|s| same(s, sheet)))
    }

    /// Moves earlier targets on `sheet` with an insert/delete of `n` at 1-based `at`.
    fn shift(&mut self, sheet: &str, axis: Axis, at: u32, n: u32, insert: bool) {
        let mut emptied = vec![];
        for (i, tg) in self.out.iter_mut().enumerate() {
            if !tg.sheet.as_deref().is_some_and(|s| same(s, sheet)) || tg.ranges.is_empty() {
                continue;
            }
            tg.ranges = tg
                .ranges
                .iter()
                .filter_map(|r| match ranges::parse(r) {
                    Some(x) => x.shift(axis, at, n, insert).map(|x| x.a1()),
                    None => Some(r.clone()),
                })
                .collect();
            if tg.ranges.is_empty() {
                emptied.push(i);
            }
        }
        // Everything the target pointed at was deleted later in the batch.
        for i in emptied.into_iter().rev() {
            self.out.remove(i);
        }
    }

    /// Earlier targets on `sheet` lose their ranges: a later op moved rows by an amount
    /// only the file knows.
    fn coarsen(&mut self, sheet: &str) {
        for tg in self.on_sheet(sheet) {
            tg.ranges.clear();
        }
    }

    fn rename(&mut self, from: &str, to: &str) {
        for tg in self.on_sheet(from) {
            tg.sheet = Some(to.to_string());
        }
        self.names.retain(|n| !same(n, from));
        self.names.push(to.to_string());
    }

    fn drop_sheet(&mut self, sheet: &str) {
        self.out
            .retain(|t| !t.sheet.as_deref().is_some_and(|s| same(s, sheet)));
    }

    fn push(&mut self, tg: Target) {
        self.out.push(tg);
    }

    fn done(self) -> TargetSet {
        let mut set = TargetSet {
            targets: self.out,
            collapsed: false,
        };
        set.normalize();
        set
    }
}

fn a1s(rs: &[Rect]) -> Vec<String> {
    rs.iter().map(Rect::a1).collect()
}

/// Class of an Excel number format code, for a summary (`accounting`, `percent`, …).
pub(crate) fn num_format_class(code: &str) -> &'static str {
    let first = code.split(';').next().unwrap_or("").trim();
    if first.is_empty() || first.eq_ignore_ascii_case("general") {
        return "general";
    }
    if first == "@" {
        return "text";
    }
    let has_currency = first.contains("[$") || first.contains(['$', '€', '£', '¥', '₫']);
    // Drop quoted text, escaped characters and [..] sections before looking at tokens.
    let mut plain = String::new();
    let (mut quoted, mut bracket, mut esc) = (false, false, false);
    for ch in first.chars() {
        match ch {
            _ if esc => esc = false,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '\\' | '_' => esc = true,
            '[' => bracket = true,
            ']' => bracket = false,
            _ if bracket => {}
            c => plain.push(c),
        }
    }
    if first.contains("_(") || first.contains("_-") || (plain.contains('*') && plain.contains('0'))
    {
        return "accounting";
    }
    if plain.contains('%') {
        return "percent";
    }
    if has_currency {
        return "currency";
    }
    let lower = plain.to_ascii_lowercase();
    if lower.contains(['d', 'm', 'y', 'h', 's']) && !lower.contains("e+") {
        return "date";
    }
    if plain.contains(['0', '#', '?']) {
        return "number";
    }
    "custom"
}

fn style_args(mut tg: Target, style: Option<&StyleSpec>, from: Option<&str>) -> Target {
    let mut kinds: Vec<&str> = vec![];
    if let Some(s) = style {
        let flags: [(&str, bool); 15] = [
            ("bold", s.bold.is_some()),
            ("italic", s.italic.is_some()),
            ("strike", s.strike.is_some()),
            ("underline", s.underline.is_some()),
            ("fontSize", s.size.is_some()),
            ("font", s.font.is_some()),
            ("fontColor", s.font_color.is_some()),
            ("fill", s.fill.is_some()),
            ("numFormat", s.num_format.is_some()),
            ("align", s.align.is_some()),
            ("valign", s.valign.is_some()),
            ("wrap", s.wrap.is_some()),
            ("border", s.border.is_some() || s.border_edges.is_some()),
            ("cellStyle", s.cell_style.is_some()),
            ("replace", s.replace),
        ];
        kinds.extend(flags.iter().filter(|(_, on)| *on).map(|(k, _)| *k));
        if let Some(f) = &s.num_format {
            tg = tg.arg("numFormat", num_format_class(f));
        }
    }
    if from.is_some() {
        kinds.push("copy");
    }
    tg.arg("kinds", kinds)
}

fn col_at(letters: &str) -> Option<u32> {
    ranges::parse(&format!("{letters}:{letters}")).map(|r| r.c1)
}

/// Where an xlsx op batch will land. See the [module docs](super) for the conventions.
pub fn intent_xlsx(ops: &[Op]) -> TargetSet {
    let mut run = Run::default();
    for op in ops {
        intent_one(&mut run, op);
    }
    run.done()
}

fn intent_one(run: &mut Run, op: &Op) {
    match op {
        Op::SetCells {
            sheet,
            cells,
            style,
            style_from,
        } => {
            let sheet = run.name(sheet);
            let mut pts: Vec<(u32, u32)> =
                cells.iter().filter_map(|c| ranges::cell(&c.cell)).collect();
            pts.sort_unstable();
            pts.dedup();
            let formulas = cells.iter().filter(|c| c.formula.is_some()).count();
            let mut tg = t(K::FillCells).sheet(&sheet).arg("n", cells.len());
            if formulas > 0 {
                tg = tg.arg("formulas", formulas);
            }
            tg.ranges = a1s(&ranges::compress(pts));
            let styled = style.is_some() || style_from.is_some();
            let fmt_ranges = tg.ranges.clone();
            run.push(tg);
            if styled {
                let mut f = style_args(
                    t(K::FormatCells).sheet(&sheet),
                    style.as_ref(),
                    style_from.as_deref(),
                );
                f.ranges = fmt_ranges;
                run.push(f);
            }
        }
        Op::SetRange {
            sheet,
            start,
            rows,
            style,
            style_from,
        } => {
            let sheet = run.name(sheet);
            let first = start.split(':').next().unwrap_or("A1");
            let width = rows.iter().map(Vec::len).max().unwrap_or(0) as u32;
            let n: usize = rows.iter().flatten().filter(|v| !v.is_null()).count();
            let formulas = rows
                .iter()
                .flatten()
                .filter(|v| {
                    v.as_str()
                        .is_some_and(|s| s.starts_with('=') && s.len() > 1)
                        || v.get("formula").is_some()
                })
                .count();
            let mut tg = t(K::FillCells).sheet(&sheet).arg("n", n);
            if formulas > 0 {
                tg = tg.arg("formulas", formulas);
            }
            if let (Some((r, c)), true) = (ranges::cell(first), width > 0 && !rows.is_empty()) {
                let r2 = (r + rows.len() as u32 - 1).min(ranges::MAX_ROW);
                let c2 = (c + width - 1).min(ranges::MAX_COL);
                tg.ranges = vec![Rect::new(r, c, r2, c2).a1()];
            }
            let fmt_ranges = tg.ranges.clone();
            run.push(tg);
            if style.is_some() || style_from.is_some() {
                let mut f = style_args(
                    t(K::FormatCells).sheet(&sheet),
                    style.as_ref(),
                    style_from.as_deref(),
                );
                f.ranges = fmt_ranges;
                run.push(f);
            }
        }
        Op::ClearCells { sheet, range } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::ClearCells).sheet(&sheet);
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::SetFormat {
            sheet,
            range,
            style,
            style_from,
        } => {
            let sheet = run.name(sheet);
            let mut tg = style_args(
                t(K::FormatCells).sheet(&sheet),
                style.as_ref(),
                style_from.as_deref(),
            );
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::SetCellXf { sheet, cells } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::FormatCells).sheet(&sheet);
            tg.ranges = cells.iter().map(|c| c.cell.to_ascii_uppercase()).collect();
            run.push(tg);
        }
        Op::CopyFormat { sheet, from, to } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::FormatCells)
                .sheet(&sheet)
                .arg("kinds", vec!["copy"])
                .arg("from", ranges::normalize_list(from).join(" "));
            tg.ranges = ranges::normalize_list(to);
            run.push(tg);
        }
        Op::InsertRows {
            sheet,
            before,
            count,
        } => {
            let sheet = run.name(sheet);
            run.shift(&sheet, Axis::Row, *before, *count, true);
            let mut tg = t(K::InsertRows)
                .sheet(&sheet)
                .arg("at", *before)
                .arg("n", *count);
            tg.ranges = vec![Rect::rows(*before, before + count.max(&1) - 1).a1()];
            run.push(tg);
        }
        Op::DeleteRows {
            sheet, from, count, ..
        } => {
            let sheet = run.name(sheet);
            run.shift(&sheet, Axis::Row, *from, *count, false);
            let mut tg = t(K::DeleteRows)
                .sheet(&sheet)
                .arg("at", *from)
                .arg("n", *count);
            tg.ranges = vec![Rect::rows(*from, from + count.max(&1) - 1).a1()];
            run.push(tg);
        }
        Op::InsertCols {
            sheet,
            before,
            count,
        }
        | Op::DeleteCols {
            sheet,
            from: before,
            count,
            ..
        } => {
            let sheet = run.name(sheet);
            let insert = matches!(op, Op::InsertCols { .. });
            let key = if insert { K::InsertCols } else { K::DeleteCols };
            let mut tg = t(key)
                .sheet(&sheet)
                .arg("at", before.to_ascii_uppercase())
                .arg("n", *count);
            match col_at(before) {
                Some(c) => {
                    run.shift(&sheet, Axis::Col, c, *count, insert);
                    tg.ranges = vec![Rect::cols(c, c + count.max(&1) - 1).a1()];
                }
                None => run.coarsen(&sheet),
            }
            run.push(tg);
        }
        Op::AppendRows {
            sheet,
            after_last_row_of,
            rows,
            ..
        } => {
            let sheet = run.name(sheet);
            let n = rows.len() as u32;
            let mut tg = t(K::AppendRows)
                .sheet(&sheet)
                .arg("n", n)
                .arg("block", after_last_row_of.clone());
            match ranges::parse(after_last_row_of)
                .filter(|_| !after_last_row_of.eq_ignore_ascii_case("used"))
            {
                Some(b) if n > 0 => {
                    let at = b.r2 + 1;
                    run.shift(&sheet, Axis::Row, at, n, true);
                    tg.ranges =
                        vec![Rect::new(at, b.c1, (at + n - 1).min(ranges::MAX_ROW), b.c2).a1()];
                }
                // `used` or a table name: where the rows go is in the file.
                _ => run.coarsen(&sheet),
            }
            run.push(tg);
        }
        Op::AddSheet { name } => {
            let name = run.name(name);
            run.push(t(K::AddSheet).sheet(&name).arg("name", name.clone()));
        }
        Op::RenameSheet { from, to } => {
            let from = run.name(from);
            let to = &crate::xlsx::sheets::clean_sheet_name(to);
            run.rename(&from, to);
            run.push(
                t(K::RenameSheet)
                    .sheet(to)
                    .arg("from", from)
                    .arg("to", to.clone()),
            );
        }
        Op::DeleteSheet { name, .. } => {
            let name = run.name(name);
            run.drop_sheet(&name);
            run.push(t(K::DeleteSheet).sheet(&name).arg("name", name.clone()));
        }
        Op::CopySheet { from, name } => {
            let from = run.name(from);
            let name = run.name(name);
            run.push(
                t(K::CopySheet)
                    .sheet(&name)
                    .arg("from", from)
                    .arg("name", name.clone()),
            );
        }
        Op::MoveSheet { name, to } => {
            let name = run.name(name);
            run.push(t(K::MoveSheet).sheet(&name).arg("position", to + 1));
        }
        Op::SetSheetHidden { name, hidden } => {
            let name = run.name(name);
            run.push(t(K::HideSheet).sheet(&name).arg("hidden", *hidden));
        }
        Op::SetTabColor { name, color } => {
            let name = run.name(name);
            run.push(t(K::TabColor).sheet(&name).arg("color", color.clone()));
        }
        Op::SetColWidth { sheet, cols } => {
            let sheet = run.name(sheet);
            let idx: Vec<u32> = cols.keys().filter_map(|c| col_at(c)).collect();
            let mut tg = t(K::ColWidth).sheet(&sheet).arg("n", cols.len());
            tg.ranges = a1s(&ranges::lines(Axis::Col, idx));
            run.push(tg);
        }
        Op::SetRowHeight { sheet, rows } => {
            let sheet = run.name(sheet);
            row_heights(run, &sheet, rows.keys().copied().collect());
        }
        Op::SetDefaultSize {
            sheet,
            row_height,
            col_width,
        } => {
            let sheet = run.name(sheet);
            if row_height.is_some() {
                run.push(t(K::RowHeight).sheet(&sheet).arg("n", 1_048_576));
            }
            if col_width.is_some() {
                run.push(t(K::ColWidth).sheet(&sheet).arg("n", 16_384));
            }
        }
        Op::GrowRowHeight { sheet, rows } => {
            let sheet = run.name(sheet);
            row_heights(run, &sheet, rows.keys().copied().collect());
        }
        Op::SortRange { sheet, range, .. } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::ChangedCells).sheet(&sheet);
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::SetAutoFilter {
            sheet, hide, show, ..
        } => {
            let sheet = run.name(sheet);
            row_heights(run, &sheet, hide.iter().chain(show).copied().collect());
        }
        Op::SetLinesHidden {
            sheet, rows, cols, ..
        } => {
            let sheet = run.name(sheet);
            if let Some(Ok(rows)) = rows.as_deref().map(rows_of) {
                let mut tg = t(K::RowHeight).sheet(&sheet).arg("n", rows.clone().count());
                tg.ranges = vec![format!("{}:{}", rows.start() + 1, rows.end() + 1)];
                run.push(tg);
            }
            if let Some(Ok(cols)) = cols.as_deref().map(cols_of) {
                let mut tg = t(K::ColWidth).sheet(&sheet).arg("n", cols.clone().count());
                tg.ranges = a1s(&ranges::lines(Axis::Col, cols.collect()));
                run.push(tg);
            }
        }
        Op::SetFreeze { .. } | Op::IgnoreNumberText { .. } | Op::Calculate {} => {}
        Op::SetComment { .. }
        | Op::DeleteComment { .. }
        | Op::ReplyComment(_)
        | Op::ResolveComment(_)
        | Op::SetHyperlink { .. }
        | Op::DeleteHyperlink { .. }
        | Op::MoveReferences { .. }
        | Op::InsertCells { .. }
        | Op::DeleteCells { .. } => {}
        Op::SetPageSetup { sheet, .. } => {
            let sheet = run.name(sheet);
            run.push(t(K::PageSetup).sheet(&sheet));
        }
        Op::MergeCells { sheet, range } | Op::UnmergeCells { sheet, range } => {
            let sheet = run.name(sheet);
            let key = if matches!(op, Op::MergeCells { .. }) {
                K::MergeCells
            } else {
                K::UnmergeCells
            };
            let mut tg = t(key).sheet(&sheet);
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::AddConditionalFormat {
            sheet, range, kind, ..
        } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::ConditionalFormat)
                .sheet(&sheet)
                .arg("type", kind.clone());
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::EditConditionalFormats { sheet, change } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::ConditionalFormat).sheet(&sheet);
            tg.ranges = ranges::normalize_list(change.range().unwrap_or_default());
            run.push(tg);
        }
        Op::SetCfRange { sheet, from, to } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::ConditionalFormat).sheet(&sheet).arg("moved", true);
            tg.ranges = ranges::normalize_list(from);
            for r in ranges::normalize_list(to) {
                if !tg.ranges.contains(&r) {
                    tg.ranges.push(r);
                }
            }
            run.push(tg);
        }
        Op::SetDataValidation { sheet, range, rule } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::DataValidation).sheet(&sheet);
            if let Some(r) = rule {
                tg = tg.arg("type", r.kind.name());
            }
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::AddDataValidation {
            sheet, range, kind, ..
        } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::DataValidation).sheet(&sheet).arg("type", kind.clone());
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::SetDefinedName {
            name,
            refers_to,
            sheet,
        } => {
            let mut tg = t(K::DefinedName).arg("name", name.clone());
            let target = refers_to.trim().trim_start_matches('=');
            let (ref_sheet, rest) = split_sheet_prefix(target);
            tg.sheet = ref_sheet.or_else(|| sheet.clone()).map(|s| run.name(&s));
            if tg.sheet.is_some() {
                tg.ranges = ranges::parse(rest)
                    .map(|r| vec![r.a1()])
                    .unwrap_or_default();
            }
            run.push(tg);
        }
        Op::RenameDefinedName { name, to, sheet } => {
            let mut tg = t(K::DefinedName)
                .arg("name", name.clone())
                .arg("to", to.clone());
            tg.sheet = sheet.as_deref().map(|s| run.name(s));
            run.push(tg);
        }
        Op::DeleteDefinedName { name, sheet } => {
            let mut tg = t(K::DefinedName)
                .arg("name", name.clone())
                .arg("deleted", true);
            tg.sheet = sheet.as_deref().map(|s| run.name(s));
            run.push(tg);
        }
        Op::ResizeTable { table, range } => {
            let mut tg = t(K::Table)
                .arg("action", "resize")
                .arg("name", table.clone());
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::AddTableRow { table } => {
            run.push(
                t(K::Table)
                    .arg("action", "add_row")
                    .arg("name", table.clone()),
            );
        }
        Op::ExpandTable { table, cell } => {
            let mut tg = t(K::Table)
                .arg("action", "expand")
                .arg("name", table.clone());
            tg.ranges = ranges::normalize_list(cell);
            run.push(tg);
        }
        Op::FillTableColumn { table, cell, .. } => {
            let mut tg = t(K::Table)
                .arg("action", "calculated_column")
                .arg("name", table.clone());
            tg.ranges = ranges::normalize_list(cell);
            run.push(tg);
        }
        Op::InsertTableRows {
            table,
            at,
            count,
            below,
        } => {
            let mut tg = t(K::Table)
                .arg(
                    "action",
                    if *below {
                        "insert_rows_below"
                    } else {
                        "insert_rows_above"
                    },
                )
                .arg("name", table.clone())
                .arg("n", count.unwrap_or(1));
            tg.ranges = ranges::normalize_list(at);
            run.push(tg);
        }
        Op::DeleteTableRows { table, range } => {
            let mut tg = t(K::Table)
                .arg("action", "delete_rows")
                .arg("name", table.clone());
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::InsertTableColumns {
            table,
            at,
            count,
            right,
        } => {
            let mut tg = t(K::Table)
                .arg(
                    "action",
                    if *right {
                        "insert_columns_right"
                    } else {
                        "insert_columns_left"
                    },
                )
                .arg("name", table.clone())
                .arg("n", count.unwrap_or(1));
            tg.ranges = ranges::normalize_list(at);
            run.push(tg);
        }
        Op::DeleteTableColumns { table, range, .. } => {
            let mut tg = t(K::Table)
                .arg("action", "delete_columns")
                .arg("name", table.clone());
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::SetTableOptions { table, .. } => {
            run.push(
                t(K::Table)
                    .arg("action", "options")
                    .arg("name", table.clone()),
            );
        }
        Op::RefreshPivot { sheet, name } => {
            let mut tg = t(K::Table).arg("action", "refresh_pivot");
            if let Some(s) = sheet {
                let s = run.name(s);
                tg = tg.sheet(&s);
            }
            if let Some(n) = name {
                tg = tg.arg("name", n.clone());
            }
            run.push(tg);
        }
        Op::CreatePivot(crate::xlsx::pivot::PivotOp::Create(spec)) => {
            let tg = t(K::Table)
                .arg("action", "create_pivot")
                .arg("source", spec.source.clone());
            run.push(tg);
        }
        Op::CreatePivot(crate::xlsx::pivot::PivotOp::Edit(e)) => {
            let tg = t(K::Table)
                .arg("action", "edit_pivot")
                .arg("name", e.name.clone().unwrap_or_default());
            run.push(tg);
        }
        Op::ConvertTableToRange { table } => {
            run.push(
                t(K::Table)
                    .arg("action", "convert_to_range")
                    .arg("name", table.clone()),
            );
        }
        Op::CreateTable {
            sheet, range, name, ..
        } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::Table).sheet(&sheet).arg("action", "create");
            if let Some(n) = name {
                tg = tg.arg("name", n.clone());
            }
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::AddTable {
            sheet, range, name, ..
        } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::Table).sheet(&sheet).arg("action", "add");
            if let Some(n) = name {
                tg = tg.arg("name", n.clone());
            }
            tg.ranges = ranges::normalize_list(range);
            run.push(tg);
        }
        Op::AddChart {
            sheet,
            kind,
            title,
            anchor,
            size,
            ..
        } => {
            let sheet = run.name(sheet);
            let mut tg = t(K::Chart).sheet(&sheet).arg("type", kind.clone());
            if !title.is_empty() {
                tg = tg.arg("title", super::clip(title));
            }
            if let Some((r, c)) = ranges::cell(anchor.split(':').next().unwrap_or("")) {
                let (w, h) = size.unwrap_or((8, 15));
                let r2 = (r + h.max(1) - 1).min(ranges::MAX_ROW);
                let c2 = (c + w.max(1) - 1).min(ranges::MAX_COL);
                tg.ranges = vec![Rect::new(r, c, r2, c2).a1()];
            }
            run.push(tg);
        }
        Op::SetChartTitle {
            sheet,
            anchor,
            text,
        } => {
            let tg = chart_edit(run, sheet, *anchor, "title");
            run.push(match text {
                Some(x) => tg.arg("title", super::clip(x)),
                None => tg,
            });
        }
        Op::SetChartType {
            sheet,
            anchor,
            kind,
        } => {
            let tg = chart_edit(run, sheet, *anchor, "type").arg("type", kind.clone());
            run.push(tg);
        }
        Op::SetChartSeriesRange { sheet, anchor, .. } => {
            let tg = chart_edit(run, sheet, *anchor, "series");
            run.push(tg);
        }
        Op::SetChartLegend { sheet, anchor, .. } => {
            let tg = chart_edit(run, sheet, *anchor, "legend");
            run.push(tg);
        }
        Op::SetAxisTitle { sheet, anchor, .. } => {
            let tg = chart_edit(run, sheet, *anchor, "axis_title");
            run.push(tg);
        }
    }
}

/// The target of an edit of the chart at `anchor` of `sheet`'s drawing.
fn chart_edit(run: &mut Run, sheet: &str, anchor: u32, action: &str) -> Target {
    let sheet = run.name(sheet);
    t(K::Chart)
        .sheet(&sheet)
        .arg("action", action)
        .arg("anchor", anchor)
}

fn row_heights(run: &mut Run, sheet: &str, rows: Vec<u32>) {
    let mut tg = t(K::RowHeight).sheet(sheet).arg("n", rows.len());
    tg.ranges = a1s(&ranges::lines(Axis::Row, rows));
    run.push(tg);
}

fn obj_name(o: Obj) -> &'static str {
    match o {
        Obj::CondFormats => "condFormats",
        Obj::Validations => "validations",
        Obj::Merges => "merges",
        Obj::ColWidths => "colWidths",
        Obj::Charts => "charts",
        Obj::Tables => "tables",
        Obj::PageSetup => "pageSetup",
        Obj::Comments => "comments",
        Obj::FreezePane => "freezePane",
        Obj::Pivots => "pivots",
        Obj::AxisFormats => "axisFormats",
        Obj::IgnoredErrors => "ignoredErrors",
    }
}

/// Where an xlsx edit landed, from the [`EditScope`] the engine filled for the gate.
///
/// Structural steps (inserted/deleted rows and columns, sheets added, renamed or deleted)
/// come first, moved on by later steps; then the changed cells per sheet (exact, in the
/// written file's coordinates), the changed objects per sheet, defined names and a tab
/// reorder. Objects are reported per sheet without ranges: the scope records the family
/// (charts, merges, …), not where on the sheet it is.
pub fn applied_xlsx(scope: &EditScope) -> TargetSet {
    let mut run = Run::default();
    for step in &scope.steps {
        match step {
            Step::AddSheet(name) => run.push(t(K::AddSheet).sheet(name).arg("name", name.clone())),
            Step::Edit(e) => applied_edit(&mut run, e),
        }
    }
    for (sheet, cells) in &scope.cells {
        if cells.is_empty() {
            continue;
        }
        let mut tg = t(K::ChangedCells).sheet(sheet).arg("n", cells.len());
        tg.ranges = a1s(&ranges::compress(
            cells.iter().map(|&(r, c)| (r + 1, c + 1)),
        ));
        run.push(tg);
    }
    let mut per_sheet: Vec<(String, Vec<&str>)> = vec![];
    for (sheet, o) in &scope.objects {
        match per_sheet.iter_mut().find(|(s, _)| s == sheet) {
            Some((_, v)) => v.push(obj_name(*o)),
            None => per_sheet.push((sheet.clone(), vec![obj_name(*o)])),
        }
    }
    for (sheet, objs) in per_sheet {
        run.push(t(K::ChangedObjects).sheet(&sheet).arg("objects", objs));
    }
    if !scope.names.is_empty() {
        let names: Vec<&String> = scope.names.iter().collect();
        run.push(t(K::DefinedName).arg("names", serde_json::to_value(names).unwrap_or_default()));
    }
    if scope.sheets_moved {
        run.push(t(K::MoveSheet));
    }
    if scope.pivot_caches {
        run.push(t(K::ChangedObjects).arg("objects", vec!["pivotCaches"]));
    }
    run.done()
}

fn applied_edit(run: &mut Run, e: &RefEdit) {
    match e {
        RefEdit::Insert { sheet, axis, at, n } | RefEdit::Delete { sheet, axis, at, n } => {
            let insert = matches!(e, RefEdit::Insert { .. });
            let at1 = at + 1;
            let (ax, key, rect, at_arg): (Axis, K, Rect, Value) = match (axis, insert) {
                (RAxis::Row, true) => (
                    Axis::Row,
                    K::InsertRows,
                    Rect::rows(at1, at1 + n - 1),
                    at1.into(),
                ),
                (RAxis::Row, false) => (
                    Axis::Row,
                    K::DeleteRows,
                    Rect::rows(at1, at1 + n - 1),
                    at1.into(),
                ),
                (RAxis::Col, ins) => (
                    Axis::Col,
                    if ins { K::InsertCols } else { K::DeleteCols },
                    Rect::cols(at1, at1 + n - 1),
                    col_idx_to_letters(at1 as usize).into(),
                ),
            };
            run.shift(sheet, ax, at1, *n, insert);
            let mut tg = t(key).sheet(sheet).arg("at", at_arg).arg("n", *n);
            tg.ranges = vec![rect.a1()];
            run.push(tg);
        }
        RefEdit::Rename { from, to } => {
            run.rename(from, to);
            run.push(
                t(K::RenameSheet)
                    .sheet(to)
                    .arg("from", from.clone())
                    .arg("to", to.clone()),
            );
        }
        RefEdit::DeleteSheet { name } => {
            run.drop_sheet(name);
            run.push(t(K::DeleteSheet).sheet(name).arg("name", name.clone()));
        }
        RefEdit::ShiftCells {
            sheet,
            axis,
            at,
            n,
            band,
            ..
        } => {
            // The shifted cells: the range inserted or deleted.
            let (r0, r1, c0, c1) = match axis {
                RAxis::Row => (*at, at + n - 1, band[0], band[1]),
                RAxis::Col => (band[0], band[1], *at, at + n - 1),
            };
            let mut tg = t(K::ChangedCells).sheet(sheet);
            tg.ranges = vec![Rect::new(r0 + 1, c0 + 1, r1 + 1, c1 + 1).a1()];
            run.push(tg);
        }
        RefEdit::Translate { .. } | RefEdit::Extend { .. } | RefEdit::Move { .. } => {}
    }
}
