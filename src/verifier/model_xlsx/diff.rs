use super::*;

/// Human-readable differences between expected and actual models.
pub fn diff(
    expected: &Workbook,
    actual: &Workbook,
    ignore_sheets: &[String],
    ignore: &[String],
) -> Vec<String> {
    let mut d = Vec::new();
    let en: Vec<&str> = expected.sheets.iter().map(|s| s.name.as_str()).collect();
    let an: Vec<&str> = actual
        .sheets
        .iter()
        .filter(|s| !ignore_sheets.contains(&s.name))
        .map(|s| s.name.as_str())
        .collect();
    if en != an {
        d.push(format!("sheet list: expected {en:?}, got {an:?}"));
    }
    for (k, v) in &expected.defined_names {
        match actual.defined_names.get(k) {
            Some(a) if a == v => {}
            Some(a) => d.push(format!("defined name {k}: expected {v}, got {a}")),
            None => d.push(format!("defined name {k} missing")),
        }
    }
    for k in actual.defined_names.keys() {
        if !expected.defined_names.contains_key(k)
            && !ignore.iter().any(|i| i == &format!("dn:{k}"))
        {
            d.push(format!("defined name {k} added"));
        }
    }
    if expected.pivot_caches != actual.pivot_caches {
        d.push(format!(
            "pivot caches: expected {:?} got {:?}",
            expected.pivot_caches, actual.pivot_caches
        ));
    }
    for es in &expected.sheets {
        let Some(asheet) = actual.sheet(&es.name) else {
            continue;
        };
        let n = &es.name;
        let mut cell_diffs = 0;
        for (pos, ec) in &es.cells {
            let r = refs::fmt_cell(&refs::CellRef {
                col: pos.1,
                row: pos.0,
                abs_col: false,
                abs_row: false,
            });
            match asheet.cells.get(pos) {
                None => {
                    cell_diffs += 1;
                    if cell_diffs <= 6 {
                        d.push(format!(
                            "{n}!{r}: cell missing (expected {:?} {})",
                            ec.formula, ec.value
                        ));
                    }
                }
                Some(ac) => {
                    let mut why = vec![];
                    if ec.formula != ac.formula {
                        why.push(format!("formula {:?} -> {:?}", ec.formula, ac.formula));
                    }
                    if ec.formula.is_none() && ec.value != ac.value {
                        why.push(format!("value {:?} -> {:?}", ec.value, ac.value));
                    }
                    if ec.style != ac.style {
                        let parts: Vec<String> = ec
                            .style
                            .split('§')
                            .zip(ac.style.split('§'))
                            .filter(|(x, y)| x != y)
                            .map(|(x, y)| {
                                if std::env::var("VERIFY_DEBUG").is_ok() {
                                    format!("{x} => {y}")
                                } else {
                                    x.split('=').next().unwrap_or("").to_string()
                                }
                            })
                            .collect();
                        why.push(format!("style changed ({})", parts.join(",")));
                    }
                    if !why.is_empty() {
                        cell_diffs += 1;
                        if cell_diffs <= 6 {
                            d.push(format!("{n}!{r}: {}", why.join("; ")));
                        }
                    }
                }
            }
        }
        // A merge whose top-left column/row was deleted gets a new anchor: the cell there was
        // an empty covered cell (dropped from the model) and now shows its format.
        let anchors: BTreeSet<(u32, u32)> = es
            .merges
            .iter()
            .filter_map(|m| refs::parse_cell(m.split(':').next()?))
            .map(|c| (c.row, c.col))
            .collect();
        for (pos, ac) in &asheet.cells {
            let empty_anchor = ac.value.is_empty() && ac.formula.is_none() && anchors.contains(pos);
            if !es.cells.contains_key(pos) && !empty_anchor {
                cell_diffs += 1;
                if cell_diffs <= 6 {
                    let r = refs::fmt_cell(&refs::CellRef {
                        col: pos.1,
                        row: pos.0,
                        abs_col: false,
                        abs_row: false,
                    });
                    d.push(format!("{n}!{r}: unexpected cell"));
                }
            }
        }
        if cell_diffs > 6 {
            d.push(format!("{n}: … {} more cell differences", cell_diffs - 6));
        }
        let cmp = |what: &str, e: String, a: String, d: &mut Vec<String>| {
            if e != a
                && !ignore
                    .iter()
                    .any(|i| i == what || i == &format!("{n}:{what}"))
            {
                d.push(format!("{n} {what}: expected {e} got {a}"));
            }
        };
        cmp(
            "merges",
            format!("{:?}", es.merges),
            format!("{:?}", asheet.merges),
            &mut d,
        );
        cmp(
            "conditional formats",
            format!("{:?}", es.cond_formats),
            format!("{:?}", asheet.cond_formats),
            &mut d,
        );
        cmp(
            "data validations",
            format!("{:?}", es.validations),
            format!("{:?}", asheet.validations),
            &mut d,
        );
        let widths = |m: &BTreeMap<u32, String>| {
            format!("{:?}", m.range(..COL_COMPARE_LIMIT).collect::<Vec<_>>())
        };
        cmp(
            "column widths",
            widths(&es.col_widths),
            widths(&asheet.col_widths),
            &mut d,
        );
        cmp("freeze pane", es.pane.clone(), asheet.pane.clone(), &mut d);
        cmp(
            "header/footer",
            es.header_footer.clone(),
            asheet.header_footer.clone(),
            &mut d,
        );
        cmp(
            "page setup",
            es.page_setup.clone(),
            asheet.page_setup.clone(),
            &mut d,
        );
        cmp(
            "charts",
            format!("{:?}", es.charts),
            format!("{:?}", asheet.charts),
            &mut d,
        );
        cmp(
            "drawing objects",
            format!(
                "{:?}",
                es.anchors
                    .iter()
                    .map(|a| (&a.kind, &a.detail))
                    .collect::<Vec<_>>()
            ),
            format!(
                "{:?}",
                asheet
                    .anchors
                    .iter()
                    .map(|a| (&a.kind, &a.detail))
                    .collect::<Vec<_>>()
            ),
            &mut d,
        );
        cmp(
            "anchors",
            format!(
                "{:?}",
                es.anchors.iter().map(|a| &a.from).collect::<Vec<_>>()
            ),
            format!(
                "{:?}",
                asheet.anchors.iter().map(|a| &a.from).collect::<Vec<_>>()
            ),
            &mut d,
        );
        cmp(
            "tables",
            format!("{:?}", es.tables),
            format!("{:?}", asheet.tables),
            &mut d,
        );
        cmp(
            "comments",
            format!("{:?}", es.comments),
            format!("{:?}", asheet.comments),
            &mut d,
        );
        cmp(
            "x14 extension objects (sparklines etc.)",
            format!("{:?}", es.ext_refs),
            format!("{:?}", asheet.ext_refs),
            &mut d,
        );
        cmp(
            "pivot tables",
            format!("{:?}", es.pivots),
            format!("{:?}", asheet.pivots),
            &mut d,
        );
    }
    d
}
