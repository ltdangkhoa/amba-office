use super::*;

// ---------------- expected-model transforms (from a task spec) ----------------

impl Workbook {
    pub fn sheet(&self, name: &str) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.name == name)
    }
    pub fn sheet_mut(&mut self, name: &str) -> Option<&mut Sheet> {
        self.sheets.iter_mut().find(|s| s.name == name)
    }

    /// Apply a structural edit (insert/delete rows or cols, rename or delete a sheet) to
    /// the whole model, mirroring what a spreadsheet application does.
    pub fn apply_edit(&mut self, edit: &RefEdit) {
        let cut = move_cut::plan(self, edit);
        self.apply_edit_refs(edit);
        if let Some(p) = cut {
            move_cut::apply(self, p);
        }
    }

    fn apply_edit_refs(&mut self, edit: &RefEdit) {
        let edited_sheet = edit.edited_sheet().map(String::from);
        for v in self.defined_names.values_mut() {
            *v = refs::edit_formula(v, edit, None);
        }
        // Pivot cache sources follow renames and row/column edits on their source sheet.
        for pc in self.pivot_caches.iter_mut() {
            let Some((head, rest)) = pc.split_once(" src=") else {
                continue;
            };
            let Some((src, tail)) = rest.split_once(" fields=") else {
                continue;
            };
            let Some((sheet, area)) = src.rsplit_once('!') else {
                continue;
            };
            let (sheet2, area2) = match edit {
                RefEdit::Rename { from, to } if sheet == from => (to.clone(), area.to_string()),
                _ if edit.edited_sheet() == Some(sheet) => {
                    (sheet.to_string(), refs::edit_area(area, edit, true))
                }
                _ => (sheet.to_string(), area.to_string()),
            };
            *pc = format!("{head} src={sheet2}!{area2} fields={tail}");
        }
        if let RefEdit::Rename { from, to } = edit {
            let keys: Vec<String> = self
                .defined_names
                .keys()
                .filter(|k| k.starts_with(&format!("{from}!")))
                .cloned()
                .collect();
            for k in keys {
                let v = self.defined_names.remove(&k).unwrap();
                self.defined_names
                    .insert(k.replacen(from.as_str(), to, 1), v);
            }
        }
        if let RefEdit::DeleteSheet { name } = edit {
            self.sheets.retain(|s| &s.name != name);
            self.defined_names
                .retain(|k, _| !k.starts_with(&format!("{name}!")));
        }
        // New position of a 0-based (row, col) on the edited sheet; `None` = deleted.
        let line = edit.line();
        let move_pos = |r: u32, c: u32| -> Option<(u32, u32)> {
            let edit = match &line {
                // A shift of cells moves its band's cells by the row/column rule.
                Some(l) if edit.in_band(r, c) => l,
                Some(_) => return Some((r, c)),
                None => edit,
            };
            match edit {
                RefEdit::Insert { axis, at, n, .. } => Some(match axis {
                    refs::Axis::Row if r >= *at => (r + n, c),
                    refs::Axis::Col if c >= *at => (r, c + n),
                    _ => (r, c),
                }),
                RefEdit::Delete { axis, at, n, .. } => match axis {
                    refs::Axis::Row => refs::delete_index(r, *at, *n).map(|r2| (r2, c)),
                    refs::Axis::Col => refs::delete_index(c, *at, *n).map(|c2| (r, c2)),
                },
                _ => Some((r, c)),
            }
        };
        for sh in self.sheets.iter_mut() {
            if let RefEdit::Rename { from, to } = edit {
                if &sh.name == from {
                    sh.name = to.clone();
                }
            }
            let on = edited_sheet.as_deref() == Some(sh.name.as_str());
            let ctx = sh.name.clone();
            // Formulas anchored to a range (x14 objects, conditional formats, validations).
            let anchored = edit.anchored();
            for x in sh.ext_refs.iter_mut() {
                x.1 = if x.0.starts_with("cf:") || x.0 == "dataValidation" {
                    refs::edit_anchored_formula(&x.1, &x.2, edit, &ctx)
                } else {
                    refs::edit_formula(&x.1, &anchored, Some(&ctx))
                };
            }
            // Conditional-format and validation formulas on every sheet follow a renamed or
            // deleted sheet, inserted or deleted rows and columns, and the absolute
            // references a cut and paste moves, as Excel rewrites them.
            if matches!(
                edit,
                RefEdit::Rename { .. }
                    | RefEdit::DeleteSheet { .. }
                    | RefEdit::Move { .. }
                    | RefEdit::Insert { .. }
                    | RefEdit::Delete { .. }
                    | RefEdit::ShiftCells { .. }
            ) {
                for c in sh
                    .cond_formats
                    .iter_mut()
                    .filter(|c| !c.starts_with("ext:"))
                {
                    let sq = c
                        .split_once(" type=")
                        .map(|x| x.0.to_string())
                        .unwrap_or_default();
                    *c = edit_cf_formulas(c, &|f: &str| {
                        norm_formula(&refs::edit_anchored_formula(f, &sq, edit, &ctx))
                    });
                }
                for v in sh.validations.iter_mut() {
                    let sq = v
                        .split_once(' ')
                        .map(|x| x.0.to_string())
                        .unwrap_or_default();
                    *v = edit_dv_formulas(v, &|f: &str| {
                        norm_formula(&refs::edit_anchored_formula(f, &sq, edit, &ctx))
                    });
                }
            }
            let mut cells = BTreeMap::new();
            for ((r, c), mut cell) in std::mem::take(&mut sh.cells) {
                if let Some(f) = &cell.formula {
                    cell.formula = Some(refs::edit_formula(f, edit, Some(&ctx)));
                }
                let pos = if on { move_pos(r, c) } else { Some((r, c)) };
                if let Some(p) = pos {
                    cells.insert(p, cell);
                }
            }
            sh.cells = cells;
            for ch in sh.charts.iter_mut() {
                for s in ch.series.iter_mut() {
                    s.0 = refs::edit_formula(&s.0, edit, None);
                    s.1 = refs::edit_formula(&s.1, edit, None);
                    s.2 = refs::edit_formula(&s.2, edit, None);
                }
            }
            if on {
                let area = |a: &str| refs::edit_area(a, edit, true);
                // Appended rows (`Extend`) never join a merged area.
                if !matches!(edit, RefEdit::Extend { .. }) {
                    sh.merges = sh
                        .merges
                        .iter()
                        .map(|m| area(m))
                        .filter(|m| m != refs::REF_ERR && m.contains(':'))
                        .collect();
                }
                sh.cond_formats = sh
                    .cond_formats
                    .iter()
                    .filter_map(|c| match c.split_once(" type=") {
                        Some((sq, rest)) if !c.starts_with("ext:") => {
                            let sq = refs::edit_sqref(sq, edit, true);
                            (!sq.is_empty()).then(|| format!("{sq} type={rest}"))
                        }
                        _ => Some(c.clone()),
                    })
                    .collect();
                sh.validations = sh
                    .validations
                    .iter()
                    .filter_map(|c| match c.split_once(' ') {
                        Some((sq, rest)) => {
                            let sq = refs::edit_sqref(sq, edit, true);
                            (!sq.is_empty()).then(|| format!("{sq} {rest}"))
                        }
                        None => Some(c.clone()),
                    })
                    .collect();
                if matches!(
                    edit,
                    RefEdit::Insert {
                        axis: refs::Axis::Col,
                        ..
                    } | RefEdit::Delete {
                        axis: refs::Axis::Col,
                        ..
                    }
                ) {
                    let mut w = BTreeMap::new();
                    for (c, v) in std::mem::take(&mut sh.col_widths) {
                        if let Some((_, c2)) = move_pos(0, c) {
                            w.insert(c2, v);
                        }
                    }
                    sh.col_widths = w;
                }
                sh.comments = sh
                    .comments
                    .iter()
                    .filter_map(|c| match c.split_once(": ") {
                        Some((r, t)) => {
                            let r = area(r);
                            (r != refs::REF_ERR).then(|| format!("{r}: {t}"))
                        }
                        None => Some(c.clone()),
                    })
                    .collect();
                for x in sh.ext_refs.iter_mut() {
                    x.2 = refs::edit_sqref(&x.2, edit, true);
                }
                // An x14 object whose range was deleted goes, and so does an extension left
                // without any object (the writer never keeps an empty one).
                let before = sh.ext_refs.len();
                sh.ext_refs.retain(|x| !x.2.trim().is_empty());
                if sh.ext_refs.len() != before {
                    let kinds: Vec<&str> = sh.ext_refs.iter().map(|x| x.0.as_str()).collect();
                    sh.cond_formats.retain(|c| {
                        match c.strip_prefix("ext:").and_then(ext_uri_kind) {
                            Some(k) => kinds.iter().any(|x| x.starts_with(k)),
                            None => true,
                        }
                    });
                }
                for t in sh.tables.iter_mut() {
                    if let Some((head, rest)) = t.split_once(" ref=") {
                        if let Some((a, tail)) = rest.split_once(' ') {
                            *t = format!("{head} ref={} {tail}", area(a));
                        }
                    }
                }
                // Pivot tables move with inserted or deleted rows and columns; appended source
                // rows never grow them (a pivot refreshes instead).
                for p in sh
                    .pivots
                    .iter_mut()
                    .filter(|_| !matches!(edit, RefEdit::Extend { .. }))
                {
                    if let Some((head, rest)) = p.split_once(" loc=") {
                        if let Some((a, tail)) = rest.split_once(' ') {
                            *p = format!("{head} loc={} {tail}", area(a));
                        }
                    }
                }
                for an in sh.anchors.iter_mut() {
                    let Some((r, c)) = an.from.strip_prefix('r').and_then(|x| x.split_once('c'))
                    else {
                        continue;
                    };
                    let (Ok(r), Ok(c)) = (r.parse::<u32>(), c.parse::<u32>()) else {
                        continue;
                    };
                    let (r2, c2) = match edit {
                        // A shift of cells moves the objects whose top-left cell it moves
                        // (one in deleted cells to the first cell after them), except those
                        // that do not move with cells.
                        RefEdit::ShiftCells { .. } if an.fixed => (r, c),
                        RefEdit::ShiftCells { axis, at, .. } => {
                            move_pos(r, c).unwrap_or(match axis {
                                refs::Axis::Row => (*at, c),
                                refs::Axis::Col => (r, *at),
                            })
                        }
                        // An anchor in a deleted band moves to the first row/col after it.
                        RefEdit::Delete { axis, at, .. } => move_pos(r, c).unwrap_or(match axis {
                            refs::Axis::Row => (*at, c),
                            refs::Axis::Col => (r, *at),
                        }),
                        _ => move_pos(r, c).unwrap_or((r, c)),
                    };
                    an.from = format!("r{r2}c{c2}");
                }
            }
        }
    }
}

/// A formula list in the model's entries. Written and read back as JSON, so an entry
/// rebuilt after a sheet rename (`edit_cf_formulas`, `edit_dv_formulas`) is byte-equal to one
/// read from the file, whatever characters the sheet name holds.
pub(super) fn json_list(items: &[String]) -> String {
    serde_json::to_string(items).unwrap_or_default()
}

/// A conditional-format entry (`… f=["…"] dxf=…`) with `ed` applied to its formulas; as is
/// when the list does not parse.
pub(super) fn edit_cf_formulas(c: &str, ed: &dyn Fn(&str) -> String) -> String {
    let Some((head, rest)) = c.split_once(" f=") else {
        return c.to_string();
    };
    let Some((list, tail)) = rest.split_once(" dxf=") else {
        return c.to_string();
    };
    match serde_json::from_str::<Vec<String>>(list) {
        Ok(fs) => format!(
            "{head} f={} dxf={tail}",
            json_list(&fs.iter().map(|f| ed(f)).collect::<Vec<_>>())
        ),
        Err(_) => c.to_string(),
    }
}

/// The x14 object kind (a prefix of an `ext_refs` kind) an extension `uri` holds, for the
/// extensions that hold only objects anchored to a range.
pub(super) fn ext_uri_kind(uri: &str) -> Option<&'static str> {
    match uri.to_ascii_uppercase().as_str() {
        "{78C0D931-6437-407D-A8EE-F0AAD7539E65}" => Some("cf:"),
        "{CCE6A557-97BC-4B89-ADB6-D9C93CAAB3DF}" => Some("dataValidation"),
        "{05C60535-1F16-4FD2-B633-F4F36F0B64E0}" => Some("sparkline"),
        _ => None,
    }
}

/// A validation entry (`sqref [attrs] ["formula1=…"]`) with `ed` applied to its formulas.
pub(super) fn edit_dv_formulas(v: &str, ed: &dyn Fn(&str) -> String) -> String {
    for (i, _) in v.rmatch_indices(" [") {
        if let Ok(fs) = serde_json::from_str::<Vec<String>>(&v[i + 1..]) {
            let fs: Vec<String> = fs
                .iter()
                .map(|e| match e.split_once('=') {
                    Some((k, f)) => format!("{k}={}", ed(f)),
                    None => e.clone(),
                })
                .collect();
            return format!("{} {}", &v[..i], json_list(&fs));
        }
    }
    v.to_string()
}
