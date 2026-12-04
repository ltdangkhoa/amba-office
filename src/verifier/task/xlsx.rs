//! xlsx expectations + fidelity diff (expected model = original + declared edit).

use std::collections::BTreeMap;
use std::io::Cursor;

use calamine::{open_workbook_from_rs, Reader, Xlsx};
use serde_json::Value;

use super::xlsx_assert::{
    cached_value_assertions, generic_assertions, norm_cf_prefix, same_font_fill,
};
use super::TaskResult;
use crate::verifier::model_xlsx::{self, Cell};
use crate::verifier::refs::{self, Axis, RefEdit};

pub(super) fn parse_ref(r: &str) -> (u32, u32) {
    let c = refs::parse_cell(r).unwrap_or_else(|| panic!("bad ref {r}"));
    (c.row, c.col)
}

pub(super) fn verify_xlsx(
    orig: &BTreeMap<String, Vec<u8>>,
    out: &BTreeMap<String, Vec<u8>>,
    out_bytes: &[u8],
    spec: &Value,
    r: &mut TaskResult,
) {
    // 1. Opens with an independent reader (calamine) and every sheet is readable.
    let mut cal = match open_workbook_from_rs::<Xlsx<_>, _>(Cursor::new(out_bytes.to_vec())) {
        Ok(mut wb) => {
            for name in wb.sheet_names().to_vec() {
                if let Err(e) = wb.worksheet_range(&name) {
                    r.expectation_failures
                        .push(format!("calamine cannot read sheet {name}: {e}"));
                }
                if let Err(e) = wb.worksheet_formula(&name) {
                    r.expectation_failures
                        .push(format!("calamine cannot read formulas of {name}: {e}"));
                }
            }
            wb
        }
        Err(e) => {
            r.expectation_failures
                .push(format!("does not open (calamine): {e}"));
            return;
        }
    };
    let o = match model_xlsx::load(orig) {
        Ok(m) => m,
        Err(e) => {
            r.notes
                .push(format!("original does not load as a workbook model: {e}"));
            return;
        }
    };
    let a = match model_xlsx::load(out) {
        Ok(m) => m,
        Err(e) => {
            r.expectation_failures.push(format!("model load: {e}"));
            return;
        }
    };
    let ex = &spec["expect"];
    // Generation tasks (TASK-414): the output is a whole new workbook, so nothing of the
    // (blank) input is expected to survive; every sheet must be declared in `new_sheets`.
    let mut expected = if ex["replace_workbook"].as_bool() == Some(true) {
        model_xlsx::Workbook {
            default_style: o.default_style.clone(),
            ..Default::default()
        }
    } else {
        o.clone()
    };
    if let Some(edits) = ex["edits"].as_array() {
        for e in edits {
            if let Some(i) = e.get("insert") {
                let axis = if i["axis"] == "col" {
                    Axis::Col
                } else {
                    Axis::Row
                };
                let at = match axis {
                    Axis::Col => refs::letters_to_col(i["at"].as_str().unwrap()).unwrap(),
                    Axis::Row => i["at"].as_u64().unwrap() as u32 - 1,
                };
                expected.apply_edit(&RefEdit::Insert {
                    sheet: i["sheet"].as_str().unwrap().into(),
                    axis,
                    at,
                    n: i["n"].as_u64().unwrap() as u32,
                });
            }
            // `append_rows` (TASK-443): areas ending at the old last row grow with the rows.
            if let Some(x) = e.get("extend") {
                let axis = if x["axis"] == "col" {
                    Axis::Col
                } else {
                    Axis::Row
                };
                let last = match axis {
                    Axis::Col => refs::letters_to_col(x["last"].as_str().unwrap()).unwrap(),
                    Axis::Row => x["last"].as_u64().unwrap() as u32 - 1,
                };
                expected.apply_edit(&RefEdit::Extend {
                    sheet: x["sheet"].as_str().unwrap().into(),
                    axis,
                    last,
                    n: x["n"].as_u64().unwrap() as u32,
                });
            }
            if let Some(rn) = e.get("rename") {
                expected.apply_edit(&RefEdit::Rename {
                    from: rn["from"].as_str().unwrap().into(),
                    to: rn["to"].as_str().unwrap().into(),
                });
            }
        }
    }
    // Rows the task creates (every expected cell of the row is new): blank cells formatted
    // there, e.g. a bold totals row over its empty columns, change no content (TASK-572).
    let new_rows: std::collections::BTreeSet<(String, u32)> = ex["cells"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some((
                c["sheet"].as_str()?.to_string(),
                parse_ref(c["ref"].as_str()?).0,
            ))
        })
        .filter(|(sheet, row)| {
            expected
                .sheet(sheet)
                .is_some_and(|s| !s.cells.keys().any(|(r, _)| r == row))
        })
        .collect();
    // Opt-in (agent eval, M117), off for the corpus: `style_from_match: "font_fill"` holds a
    // `style_from` cell to the font and fill of its source only, with any numeric number format
    // (a model may format a money column its own way).
    let font_fill = ex["style_from_match"] == "font_fill";
    // Explicit cell expectations (independent of the shifter).
    if let Some(cells) = ex["cells"].as_array() {
        for c in cells {
            let sheet = c["sheet"].as_str().unwrap();
            let pos = parse_ref(c["ref"].as_str().unwrap());
            let style = match c.get("style_from").and_then(|v| v.as_str()) {
                Some(sf) => expected
                    .sheet(sheet)
                    .and_then(|s| s.cells.get(&parse_ref(sf)))
                    .map(|c| c.style.clone()),
                None => expected
                    .sheet(sheet)
                    .and_then(|s| s.cells.get(&pos))
                    .map(|c| c.style.clone()),
            }
            .unwrap_or_else(|| expected.default_style.clone());
            let style = match a.sheet(sheet).and_then(|s| s.cells.get(&pos)) {
                Some(got)
                    if font_fill
                        && c.get("style_from").is_some()
                        && c.get("style_contains").is_none()
                        && same_font_fill(&style, &got.style) =>
                {
                    got.style.clone()
                }
                _ => style,
            };
            // `style_contains`: the cell gets a format derived from its current one (bold,
            // number format, ...); accept the output's style when it has every listed token.
            let style = match c.get("style_contains").and_then(|v| v.as_array()) {
                Some(want) => {
                    let got = a
                        .sheet(sheet)
                        .and_then(|s| s.cells.get(&pos))
                        .map(|c| c.style.clone())
                        .unwrap_or_default();
                    let missing: Vec<&str> = want
                        .iter()
                        .filter_map(|w| w.as_str())
                        .filter(|w| !got.contains(w))
                        .collect();
                    if missing.is_empty() {
                        got
                    } else {
                        r.expectation_failures.push(format!(
                            "{sheet}!{}: style lacks {missing:?}",
                            c["ref"].as_str().unwrap()
                        ));
                        style
                    }
                }
                None => style,
            };
            let cell = match c.get("formula").and_then(|v| v.as_str()) {
                Some(f) => Cell {
                    kind: "formula".into(),
                    value: String::new(),
                    formula: Some(model_xlsx::norm_formula(f)),
                    style,
                },
                // A formatted cell without contents (e.g. an appended row's unknown cost).
                None if c.get("blank").and_then(|b| b.as_bool()) == Some(true) => Cell {
                    kind: a
                        .sheet(sheet)
                        .and_then(|s| s.cells.get(&pos))
                        .map(|x| x.kind.clone())
                        .unwrap_or_else(|| "n".into()),
                    value: String::new(),
                    formula: None,
                    style,
                },
                None => {
                    let v = c["value"].as_str().unwrap().to_string();
                    let is_num = v.parse::<f64>().is_ok();
                    Cell {
                        kind: if is_num { "n".into() } else { "string".into() },
                        value: v,
                        formula: None,
                        style,
                    }
                }
            };
            // independent assertion on the actual output
            match a.sheet(sheet).and_then(|s| s.cells.get(&pos)) {
                Some(ac)
                    if ac.formula == cell.formula
                        && (cell.formula.is_some() || ac.value == cell.value) =>
                {
                    if ac.style != cell.style {
                        r.expectation_failures.push(format!(
                            "{sheet}!{}: value ok but style differs from expected",
                            c["ref"].as_str().unwrap()
                        ));
                    }
                }
                Some(ac) => r.expectation_failures.push(format!(
                    "{sheet}!{}: expected {:?}/{} got {:?}/{}",
                    c["ref"].as_str().unwrap(),
                    cell.formula,
                    cell.value,
                    ac.formula,
                    ac.value
                )),
                None => r
                    .expectation_failures
                    .push(format!("{sheet}!{}: missing", c["ref"].as_str().unwrap())),
            }
            if let Some(s) = expected.sheet_mut(sheet) {
                s.cells.insert(pos, cell);
            }
        }
    }
    if let Some(m) = ex["merges"].as_object() {
        for (sheet, list) in m {
            let set: std::collections::BTreeSet<String> = list
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            if a.sheet(sheet).map(|s| s.merges != set).unwrap_or(true) {
                r.expectation_failures.push(format!(
                    "{sheet}: merges expected {set:?} got {:?}",
                    a.sheet(sheet).map(|s| &s.merges)
                ));
            }
            if let Some(s) = expected.sheet_mut(sheet) {
                s.merges = set;
            }
        }
    }
    // Opt-in (agent eval, M117), off for the corpus: `new_row_merges: "ignore"` accepts merged
    // areas that lie only in rows the task creates (a "TỔNG" label merged over A22:C22).
    if ex["new_row_merges"] == "ignore" {
        for (sheet, row) in &new_rows {
            let inside = |m: &String| {
                let mut ends = m.split(':').filter_map(refs::parse_cell);
                matches!((ends.next(), ends.next()), (Some(x), Some(y)) if x.row == *row && y.row == *row)
            };
            let added: Vec<String> = a
                .sheet(sheet)
                .map(|s| s.merges.iter().filter(|m| inside(m)).cloned().collect())
                .unwrap_or_default();
            if let Some(s) = expected.sheet_mut(sheet) {
                s.merges.extend(added);
            }
        }
    }
    if let Some(m) = ex["cf_sqref"].as_object() {
        for (sheet, pairs) in m {
            for p in pairs.as_array().unwrap() {
                let (from, to) = (p[0].as_str().unwrap(), p[1].as_str().unwrap());
                if let Some(s) = expected.sheet_mut(sheet) {
                    for c in s.cond_formats.iter_mut() {
                        if c.starts_with(&format!("{from} ")) {
                            *c = c.replacen(from, to, 1);
                        }
                    }
                }
                if !a
                    .sheet(sheet)
                    .map(|s| {
                        s.cond_formats
                            .iter()
                            .any(|c| c.starts_with(&format!("{to} ")))
                    })
                    .unwrap_or(false)
                {
                    r.expectation_failures
                        .push(format!("{sheet}: conditional format range {to} not found"));
                }
            }
        }
    }
    // Conditional formats added to an existing sheet: each prefix must match a rule in the
    // output; matched rules join the expected model (in the listed order, after the original ones).
    // A rule written another way passes when the added rules highlight the same rows
    // (`xlsx_cf`, TASK-572).
    if let Some(m) = ex["cf_added"].as_object() {
        for (sheet, list) in m {
            let wants: Vec<String> = list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .map(norm_cf_prefix)
                .collect();
            let literal: Vec<Option<&String>> = wants
                .iter()
                .map(|w| {
                    a.sheet(sheet)
                        .and_then(|s| s.cond_formats.iter().find(|c| c.starts_with(w.as_str())))
                })
                .collect();
            let accepted: Vec<String> = if literal.iter().all(Option::is_some) {
                literal.into_iter().flatten().cloned().collect()
            } else {
                let before: Vec<String> = expected
                    .sheet(sheet)
                    .map(|s| s.cond_formats.clone())
                    .unwrap_or_default();
                let added: Vec<&String> = a
                    .sheet(sheet)
                    .map(|s| {
                        s.cond_formats
                            .iter()
                            .filter(|c| !c.starts_with("ext:") && !before.contains(c))
                            .collect()
                    })
                    .unwrap_or_default();
                let values = cal.worksheet_range(sheet).ok();
                match super::xlsx_cf::equivalent(&wants, &added, values.as_ref()) {
                    Ok(rules) => rules.into_iter().cloned().collect(),
                    Err(why) => {
                        for (w, found) in wants.iter().zip(&literal) {
                            if found.is_none() {
                                r.expectation_failures.push(format!(
                                    "{sheet}: conditional format '{w}' not found (got {:?}; {why})",
                                    a.sheet(sheet).map(|s| &s.cond_formats)
                                ));
                            }
                        }
                        literal.into_iter().flatten().cloned().collect()
                    }
                }
            };
            if let Some(s) = expected.sheet_mut(sheet) {
                for found in accepted {
                    if !s.cond_formats.contains(&found) {
                        s.cond_formats.push(found);
                    }
                }
            }
        }
    }
    if let Some(m) = ex["col_widths"].as_object() {
        for (sheet, cols) in m {
            for (col, w) in cols.as_object().unwrap() {
                let c = refs::letters_to_col(col).unwrap();
                // `{"min": w}` (TASK-572): any width from `w` up is right, e.g. a new column
                // that inherited the width of its left neighbour, as Excel's insert does.
                if let Some(min) = w.get("min").and_then(|m| m.as_f64()) {
                    let got = a.sheet(sheet).and_then(|s| s.col_widths.get(&c)).cloned();
                    let width = got
                        .as_deref()
                        .and_then(|g| g.split_whitespace().next())
                        .and_then(|g| g.parse::<f64>().ok());
                    let keep = match (got, width) {
                        (Some(g), Some(x)) if x >= min => g,
                        (g, _) => {
                            r.expectation_failures
                                .push(format!("{sheet}: column {col} width {g:?} is below {min}"));
                            model_xlsx::norm_width(&min.to_string())
                        }
                    };
                    if let Some(s) = expected.sheet_mut(sheet) {
                        s.col_widths.insert(c, keep);
                    }
                    continue;
                }
                if let Some(s) = expected.sheet_mut(sheet) {
                    let w = match w {
                        serde_json::Value::Number(n) => n.to_string(),
                        other => other.as_str().unwrap_or_default().to_string(),
                    };
                    s.col_widths.insert(c, model_xlsx::norm_width(&w));
                }
            }
        }
    }
    if let Some(m) = ex["anchors"].as_object() {
        for (sheet, list) in m {
            if let Some(s) = expected.sheet_mut(sheet) {
                for (i, v) in list.as_array().unwrap().iter().enumerate() {
                    if let Some(an) = s.anchors.get_mut(i) {
                        an.from = v.as_str().unwrap().to_string();
                    }
                }
            }
        }
    }
    if let Some(m) = ex["defined_names"].as_object() {
        for (k, v) in m {
            let want = model_xlsx::norm_formula(v.as_str().unwrap());
            if a.defined_names.get(k) != Some(&want) {
                r.expectation_failures.push(format!(
                    "defined name {k}: expected {want} got {:?}",
                    a.defined_names.get(k)
                ));
            }
            expected.defined_names.insert(k.clone(), want);
        }
    }
    let mut ignore_sheets = vec![];
    if let Some(ns) = ex["new_sheets"].as_array() {
        for n in ns {
            let name = n["name"].as_str().unwrap();
            ignore_sheets.push(name.to_string());
            let Some(s) = a.sheet(name) else {
                r.expectation_failures
                    .push(format!("new sheet {name} missing"));
                continue;
            };
            for c in n["cells"].as_array().unwrap() {
                let pos = parse_ref(c["ref"].as_str().unwrap());
                let got = s.cells.get(&pos);
                let ok = match (c.get("formula").and_then(|v| v.as_str()), got) {
                    (Some(f), Some(g)) => {
                        g.formula.as_deref() == Some(model_xlsx::norm_formula(f).as_str())
                    }
                    (None, Some(g)) => g.value == c["value"].as_str().unwrap(),
                    _ => false,
                };
                if !ok {
                    r.expectation_failures.push(format!(
                        "{name}!{}: expected {} got {:?}",
                        c["ref"].as_str().unwrap(),
                        c,
                        got.map(|g| (&g.formula, &g.value))
                    ));
                }
            }
            for st in n["styles"].as_array().unwrap_or(&vec![]) {
                let pos = parse_ref(st["ref"].as_str().unwrap());
                let want = st["contains"].as_str().unwrap();
                if !s
                    .cells
                    .get(&pos)
                    .map(|c| c.style.contains(want))
                    .unwrap_or(false)
                {
                    r.expectation_failures.push(format!(
                        "{name}!{}: style lacks {want}",
                        st["ref"].as_str().unwrap()
                    ));
                }
            }
            if s.charts.len() as u64 != n["charts"].as_u64().unwrap_or(0) {
                r.expectation_failures.push(format!(
                    "{name}: expected {} chart(s), got {}",
                    n["charts"],
                    s.charts.len()
                ));
            }
            for want in n["chart_series_contains"].as_array().unwrap_or(&vec![]) {
                let w = want.as_str().unwrap();
                if !s.charts.iter().any(|c| c.series.iter().any(|x| x.2 == w)) {
                    r.expectation_failures.push(format!(
                        "{name}: no chart series with values {w} (got {:?})",
                        s.charts
                    ));
                }
            }
            for want in n["chart_types_contains"].as_array().unwrap_or(&vec![]) {
                let w = want.as_str().unwrap();
                if !s.charts.iter().any(|c| c.types.iter().any(|t| t == w)) {
                    r.expectation_failures.push(format!(
                        "{name}: no chart of type {w} (got {:?})",
                        s.charts.iter().map(|c| &c.types).collect::<Vec<_>>()
                    ));
                }
            }
            for want in n["chart_titles"].as_array().unwrap_or(&vec![]) {
                let w = want.as_str().unwrap();
                if !s.charts.iter().any(|c| c.title == w) {
                    r.expectation_failures
                        .push(format!("{name}: no chart titled '{w}'"));
                }
            }
            for want in n["dv_contains"].as_array().unwrap_or(&vec![]) {
                let w = want.as_str().unwrap();
                if !s.validations.iter().any(|v| v.contains(w)) {
                    r.expectation_failures.push(format!(
                        "{name}: data validation '{w}' not found (got {:?})",
                        s.validations
                    ));
                }
            }
            for want in n["ext_contains"].as_array().unwrap_or(&vec![]) {
                let w = want.as_str().unwrap();
                if !s.ext_refs.iter().any(|(k, _, _)| k == w) {
                    r.expectation_failures.push(format!(
                        "{name}: x14 object '{w}' not found (got {:?})",
                        s.ext_refs
                    ));
                }
            }
            if let Some(p) = n["pane"].as_str() {
                if s.pane != p {
                    r.expectation_failures.push(format!(
                        "{name}: freeze pane expected '{p}' got '{}'",
                        s.pane
                    ));
                }
            }
            for want in n["cf_contains"].as_array().unwrap_or(&vec![]) {
                let w = norm_cf_prefix(want.as_str().unwrap());
                let w = w.as_str();
                if !s.cond_formats.iter().any(|c| c.starts_with(w)) {
                    r.expectation_failures.push(format!(
                        "{name}: conditional format '{w}' not found (got {:?})",
                        s.cond_formats
                    ));
                }
            }
            for c in s.cells.values() {
                if let Some(f) = &c.formula {
                    if let Err(e) = refs::formula_looks_valid(f) {
                        r.expectation_failures
                            .push(format!("{name}: invalid formula {f}: {e}"));
                    }
                    for sn in refs::referenced_sheets(f) {
                        if a.sheet(&sn).is_none() {
                            r.expectation_failures
                                .push(format!("{name}: formula {f} references missing sheet {sn}"));
                        }
                    }
                }
            }
        }
    }
    // Formula sanity everywhere + forbidden text.
    let forbid: Vec<String> = ex["forbid_text"]
        .as_array()
        .map(|v| v.iter().map(|x| x.as_str().unwrap().to_string()).collect())
        .unwrap_or_default();
    for s in &a.sheets {
        for c in s.cells.values() {
            if let Some(f) = &c.formula {
                if let Err(e) = refs::formula_looks_valid(f) {
                    r.expectation_failures
                        .push(format!("{}: invalid formula {f}: {e}", s.name));
                }
                for sn in refs::referenced_sheets(f) {
                    if a.sheet(&sn).is_none() {
                        r.expectation_failures.push(format!(
                            "{}: formula {f} references missing sheet '{sn}'",
                            s.name
                        ));
                    }
                }
                for fb in &forbid {
                    if f.contains(fb.as_str()) {
                        r.expectation_failures
                            .push(format!("{}: formula still contains {fb}: {f}", s.name));
                    }
                }
            }
        }
        for ch in &s.charts {
            for ser in &ch.series {
                for fb in &forbid {
                    if ser.2.contains(fb.as_str()) || ser.1.contains(fb.as_str()) {
                        r.expectation_failures
                            .push(format!("{}: chart series still references {fb}", s.name));
                    }
                }
            }
        }
    }
    for (k, v) in &a.defined_names {
        for fb in &forbid {
            if v.contains(fb.as_str()) {
                r.expectation_failures
                    .push(format!("defined name {k} still references {fb}"));
            }
        }
    }
    for (sheet, row) in &new_rows {
        let blanks: Vec<((u32, u32), Cell)> = a
            .sheet(sheet)
            .map(|s| {
                s.cells
                    .iter()
                    .filter(|((r, _), c)| r == row && c.value.is_empty() && c.formula.is_none())
                    .map(|(k, c)| (*k, c.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(s) = expected.sheet_mut(sheet) {
            for (k, c) in blanks {
                s.cells.entry(k).or_insert(c);
            }
        }
    }
    generic_assertions(ex, &a, r);
    cached_value_assertions(ex, &mut cal, r);
    r.fidelity_diffs = model_xlsx::diff(&expected, &a, &ignore_sheets, &[]);
    if a.formula_cells > 0 {
        r.notes.push(format!(
            "formula cells with cached values: {}/{} (original {}/{}); fullCalcOnLoad={}",
            a.cached_formula_values,
            a.formula_cells,
            o.cached_formula_values,
            o.formula_cells,
            a.full_calc_on_load
        ));
    }
}
