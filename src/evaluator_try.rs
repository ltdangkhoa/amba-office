//! Formulas tried in tests: a few cells, a formula, and what it shows.

use super::{format_formula_result, CellEntry, SheetGrid, Val};

/// A sheet of cells as they are typed: `1`, `TRUE`, `=A1`, `!#N/A` for an error that the file has, `'1`
/// for a text that would be something else.
pub(super) fn grid(cells: &[(&str, &str)]) -> SheetGrid {
    let mut g = SheetGrid::named("S");
    for (at, v) in cells {
        let (c, r) = crate::a1::parse_cell_ref(at).unwrap();
        if let Some(e) = v.strip_prefix('!') {
            g.set_error(r, c, e);
        } else if let Some(t) = v.strip_prefix('\'') {
            g.set_text(r, c, t.into());
        } else if *v == "TRUE" || *v == "FALSE" {
            g.set_bool(r, c, *v == "TRUE");
        } else if v.starts_with('=') {
            g.set_formula(r, c, v.to_string(), None);
        } else if let Ok(n) = v.parse::<f64>() {
            g.set_number(r, c, n);
        } else {
            g.set_text(r, c, v.to_string());
        }
    }
    g.evaluate_all();
    g
}

/// What a cell shows. An error that is sure is as it is, `#N/A ?` is one that is not, `#N/A ??` one that
/// may be a value in a spreadsheet; `-` is no value.
pub(super) fn show(g: &SheetGrid, at: &str) -> String {
    let (c, r) = crate::a1::parse_cell_ref(at).unwrap();
    if let Some(e) = g.formula_error(r, c) {
        return match (g.sure_error(r, c), g.gap_errors.contains(&(r, c))) {
            (Some(_), _) => e.to_string(),
            (None, false) => format!("{e} ?"),
            (None, true) => format!("{e} ??"),
        };
    }
    let value = match g.cells.get(&(r, c)) {
        Some(CellEntry::Number(n)) => Some(Val::Num(*n)),
        Some(CellEntry::Text(t)) => Some(Val::Text(t.clone())),
        Some(CellEntry::Bool(b)) => Some(Val::Bool(*b)),
        Some(CellEntry::Formula { .. }) => g.formula_value(r, c),
        _ => Some(Val::Empty),
    };
    match value {
        Some(Val::Num(n)) => format_formula_result(n),
        Some(Val::Text(t)) => t,
        Some(Val::Bool(b)) => if b { "TRUE" } else { "FALSE" }.into(),
        Some(Val::Empty) => String::new(),
        None => "-".into(),
    }
}

/// What `formula` shows in Z50 over the cells.
pub(super) fn eval(cells: &[(&str, &str)], formula: &str) -> String {
    let mut all = cells.to_vec();
    all.push(("Z50", formula));
    show(&grid(&all), "Z50")
}

/// Every formula with what it shows.
#[track_caller]
pub(super) fn check(cells: &[(&str, &str)], cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .map(|(f, want)| (f, want, eval(cells, f)))
        .filter(|(_, want, got)| *want != got)
        .map(|(f, want, got)| format!("{f}: {got}, not {want}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What a formula that spills down from C1 shows in its first `rows` cells.
pub(super) fn column(cells: &[(&str, &str)], formula: &str, rows: usize) -> Vec<String> {
    let mut all = cells.to_vec();
    all.push(("C1", formula));
    let g = grid(&all);
    (1..=rows).map(|r| show(&g, &format!("C{r}"))).collect()
}
