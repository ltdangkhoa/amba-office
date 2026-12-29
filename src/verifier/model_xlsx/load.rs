use super::*;

fn rels(parts: &Parts, part: &str) -> BTreeMap<String, (String, String)> {
    let mut out = BTreeMap::new();
    if let Some(b) = parts.get(&rels_path(part)) {
        if let Ok(d) = xml::parse(b) {
            for r in d.root.els() {
                let target = r.get("Target").unwrap_or("");
                let resolved = if r.get("TargetMode") == Some("External") {
                    target.to_string()
                } else {
                    resolve_target(part, target)
                };
                out.insert(
                    r.get("Id").unwrap_or("").to_string(),
                    (
                        r.get("Type")
                            .unwrap_or("")
                            .rsplit('/')
                            .next()
                            .unwrap_or("")
                            .to_string(),
                        resolved,
                    ),
                );
            }
        }
    }
    out
}

fn shared_strings(parts: &Parts) -> Vec<String> {
    let Some(b) = parts.get("xl/sharedStrings.xml") else {
        return vec![];
    };
    texts_of(&xml::parse(b).expect("sharedStrings"))
}

/// Whether every shared string of `orig` has the same text at the same place in `out`, which may have
/// more behind them. A cell that is the same in both has the same text then.
pub(crate) fn keeps_texts(orig: &Parts, out: &Parts) -> bool {
    let texts = |parts: &Parts| parts.get("xl/sharedStrings.xml").map(|b| xml::parse(b));
    match (
        orig.get("xl/sharedStrings.xml"),
        out.get("xl/sharedStrings.xml"),
    ) {
        (a, b) if a == b => true,
        (None, _) => true,
        _ => match (texts(orig), texts(out)) {
            (Some(Ok(a)), Some(Ok(b))) => texts_of(&b).starts_with(&texts_of(&a)),
            _ => false,
        },
    }
}

fn texts_of(d: &xml::Doc) -> Vec<String> {
    d.root
        .els()
        .map(|si| {
            // Text of t elements excluding phonetic runs
            let mut s = String::new();
            for c in si.els() {
                match c.local() {
                    "t" => s.push_str(&c.text()),
                    "r" => s.push_str(&c.child("t").map(|t| t.text()).unwrap_or_default()),
                    _ => {}
                }
            }
            s
        })
        .collect()
}
fn chart_model(parts: &Parts, part: &str) -> ChartModel {
    let mut m = ChartModel::default();
    let Some(b) = parts.get(part) else { return m };
    let Ok(d) = xml::parse(b) else { return m };
    if let Some(pa) = d.root.find_all("plotArea").first() {
        for ch in pa.els() {
            let l = ch.local();
            if l.ends_with("Chart") {
                let bar_dir = ch.child("barDir").and_then(|x| x.get("val")).unwrap_or("");
                m.types.push(format!(
                    "{l}{}",
                    if bar_dir.is_empty() {
                        String::new()
                    } else {
                        format!(":{bar_dir}")
                    }
                ));
                for s in ch.els().filter(|e| e.local() == "ser") {
                    let f = |n: &str| {
                        s.child(n)
                            .and_then(|x| x.find_all("f").first().map(|f| norm_formula(&f.text())))
                            .unwrap_or_default()
                    };
                    m.series.push((f("tx"), f("cat"), f("val")));
                }
            }
        }
    }
    if let Some(t) = d.root.child("chart").and_then(|c| c.child("title")) {
        m.title = t
            .find_all("t")
            .iter()
            .map(|x| x.text())
            .collect::<Vec<_>>()
            .join("");
    }
    m
}

pub fn load(parts: &Parts) -> Result<Workbook, String> {
    load_skipping(parts, &BTreeSet::new())
}

/// Each `<sheet>` of the workbook in order: its name and its resolved worksheet part (empty
/// when the relationship is missing). This is the mapping [`load`] reads sheets by.
pub(crate) fn sheet_parts(parts: &Parts) -> Result<Vec<(String, String)>, String> {
    let wb_doc = xml::parse(parts.get("xl/workbook.xml").ok_or("no workbook.xml")?)?;
    let wb_rels = rels(parts, "xl/workbook.xml");
    Ok(sheet_list(&wb_doc.root, &wb_rels))
}

fn sheet_list(wb: &xml::El, wb_rels: &BTreeMap<String, (String, String)>) -> Vec<(String, String)> {
    wb.child("sheets")
        .map(|s| {
            s.els()
                .map(|s| {
                    let name = s.get("name").unwrap_or("").to_string();
                    let rid = s
                        .attrs
                        .iter()
                        .find(|(k, _)| xml::local(k) == "id" && k.contains(':'))
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default();
                    let part = wb_rels.get(&rid).map(|r| r.1.clone()).unwrap_or_default();
                    (name, part)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether an element finished with `up` as its ancestors lies inside the worksheet's first
/// `sheetData`, at `depth` below it (1: a row, 2: what a row holds).
fn in_sheet_data(up: &[xml::El], depth: usize) -> bool {
    up.len() == 2 + depth
        && up[2].local() == "sheetData"
        && up[0].els().next().is_none()
        && !up[1].els().any(|e| e.local() == "sheetData")
}

/// [`load`] without the cells of the worksheet parts in `skip`: those sheets come out with
/// an empty cell map and everything else as [`load`] reads it.
pub(crate) fn load_skipping(parts: &Parts, skip: &BTreeSet<String>) -> Result<Workbook, String> {
    let wb_doc = xml::parse(parts.get("xl/workbook.xml").ok_or("no workbook.xml")?)?;
    let wb_rels = rels(parts, "xl/workbook.xml");
    let styles = parse_styles(parts.get("xl/styles.xml"));
    let sst = shared_strings(parts);
    let mut out = Workbook {
        default_style: styles.xf_keys.first().cloned().unwrap_or_default(),
        ..Default::default()
    };
    out.full_calc_on_load = wb_doc
        .root
        .child("calcPr")
        .and_then(|c| c.get("fullCalcOnLoad"))
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);
    let sheet_names: Vec<String> = wb_doc
        .root
        .child("sheets")
        .map(|s| {
            s.els()
                .map(|e| e.get("name").unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default();
    if let Some(dn) = wb_doc.root.child("definedNames") {
        for d in dn.els() {
            let scope = d
                .get("localSheetId")
                .and_then(|i| i.parse::<usize>().ok())
                .and_then(|i| sheet_names.get(i).cloned());
            let key = match scope {
                Some(s) => format!("{s}!{}", d.get("name").unwrap_or("")),
                None => d.get("name").unwrap_or("").to_string(),
            };
            out.defined_names.insert(key, norm_formula(&d.text()));
        }
    }
    for (name, part) in sheet_list(&wb_doc.root, &wb_rels) {
        let mut sh = Sheet {
            name: name.clone(),
            part: part.clone(),
            ..Default::default()
        };
        let Some(bytes) = parts.get(&part) else {
            out.sheets.push(sh);
            continue;
        };
        let srels = rels(parts, &part);
        let mut shared_masters: BTreeMap<String, (u32, u32, String)> = BTreeMap::new();
        // Ranges of dynamic arrays (an anchor with `cm`): the cells below the anchor are its result.
        let mut spill_refs: Vec<String> = Vec::new();
        let skip_cells = skip.contains(&part);
        let mut cell = |c: &xml::El| {
            let Some(r) = c.get("r").and_then(refs::parse_cell) else {
                return;
            };
            let kind = c.get("t").unwrap_or("n").to_string();
            let style = c
                .get("s")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            let v = c.child("v").map(|v| v.text()).unwrap_or_default();
            let mut formula = None;
            if let Some(f) = c.child("f") {
                let t = f.text();
                if f.get("t") == Some("shared") {
                    let si = f.get("si").unwrap_or("").to_string();
                    if !t.is_empty() {
                        shared_masters.insert(si, (r.row, r.col, t.clone()));
                        formula = Some(norm_formula(&t));
                    } else if let Some((mr, mc, mt)) = shared_masters.get(&si) {
                        let tr = refs::edit_formula(
                            mt,
                            &RefEdit::Translate {
                                drow: r.row as i64 - *mr as i64,
                                dcol: r.col as i64 - *mc as i64,
                            },
                            None,
                        );
                        formula = Some(norm_formula(&tr));
                    }
                } else if f.get("t") == Some("array") {
                    if c.get("cm").is_some() {
                        spill_refs.extend(f.get("ref").map(str::to_string));
                    }
                    formula = Some(format!(
                        "{}{{array,{}}}",
                        norm_formula(&t),
                        f.get("ref").unwrap_or("")
                    ));
                } else {
                    formula = Some(norm_formula(&t));
                }
            }
            if formula.is_some() {
                out.formula_cells += 1;
                if !v.is_empty() {
                    out.cached_formula_values += 1;
                }
            }
            let value = match kind.as_str() {
                "s" => v
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| sst.get(i).cloned())
                    .unwrap_or_default(),
                "inlineStr" => c
                    .child("is")
                    .map(|x| x.find_all("t").iter().map(|t| t.text()).collect::<String>())
                    .unwrap_or_default(),
                _ if formula.is_some() => String::new(), // cached values are not compared
                _ => v.parse::<f64>().map(|n| format!("{n}")).unwrap_or(v),
            };
            let kind = match kind.as_str() {
                "s" | "inlineStr" | "str" => "string".to_string(),
                k => k.to_string(),
            };
            let kind = if formula.is_some() {
                "formula".to_string()
            } else {
                kind
            };
            // Empty, unstyled cells carry no information.
            if value.is_empty() && formula.is_none() && style == 0 {
                return;
            }
            sh.cells.insert(
                (r.row, r.col),
                Cell {
                    kind,
                    value,
                    formula,
                    style: styles
                        .xf_keys
                        .get(style)
                        .cloned()
                        .unwrap_or_else(|| format!("xf#{style}")),
                },
            );
        };
        // The cells of the first `sheetData` are read as the parser finishes each one and are
        // not kept in the tree: the same cells in the same order as walking the full tree. The
        // rows are dropped too once read; nothing else looks at them.
        let d = xml::parse_split(bytes, &mut |up, el| {
            if in_sheet_data(up, 2) && el.local() == "c" {
                if !skip_cells {
                    cell(&el);
                }
                return None;
            }
            (!in_sheet_data(up, 1)).then_some(el)
        })?;
        // A spilled value is a formula result like the anchor's cached value: not compared; an
        // unformatted spilled cell does not exist as far as the model is concerned.
        for r in &spill_refs {
            let (a, b) = r.split_once(':').unwrap_or((r, r));
            let (Some(a), Some(b)) = (refs::parse_cell(a), refs::parse_cell(b)) else {
                continue;
            };
            for row in a.row..=b.row {
                for col in a.col..=b.col {
                    if (row, col) == (a.row, a.col) {
                        continue;
                    }
                    let plain = sh
                        .cells
                        .get(&(row, col))
                        .is_some_and(|c| c.formula.is_none());
                    if !plain {
                        continue;
                    }
                    if sh.cells.get(&(row, col)).is_some_and(|c| {
                        c.style == styles.xf_keys.first().cloned().unwrap_or_default()
                    }) {
                        sh.cells.remove(&(row, col));
                    } else if let Some(c) = sh.cells.get_mut(&(row, col)) {
                        c.kind = "spill".to_string();
                        c.value.clear();
                    }
                }
            }
        }
        if let Some(m) = d.root.child("mergeCells") {
            for mc in m.els() {
                sh.merges.insert(mc.get("ref").unwrap_or("").to_string());
            }
        }
        // Inside a merged range only the anchor cell's format is rendered, except borders.
        for m in &sh.merges {
            let Some((a, b)) = m.split_once(':') else {
                continue;
            };
            let (Some(a), Some(b)) = (refs::parse_cell(a), refs::parse_cell(b)) else {
                continue;
            };
            for r in a.row..=b.row {
                for c in a.col..=b.col {
                    if (r, c) == (a.row, a.col) {
                        continue;
                    }
                    let drop = match sh.cells.get_mut(&(r, c)) {
                        Some(cell) if cell.value.is_empty() && cell.formula.is_none() => {
                            let border = cell
                                .style
                                .split('§')
                                .find(|p| p.starts_with("border="))
                                .unwrap_or("")
                                .to_string();
                            cell.style = border.clone();
                            border == "border=border[][]" || border.is_empty()
                        }
                        _ => false,
                    };
                    if drop {
                        sh.cells.remove(&(r, c));
                    }
                }
            }
        }
        let mut cf = Vec::new();
        for c in d
            .root
            .els()
            .filter(|e| e.local() == "conditionalFormatting")
        {
            for rule in c.els() {
                let dxf = rule
                    .get("dxfId")
                    .and_then(|i| i.parse::<usize>().ok())
                    .and_then(|i| styles.dxf_keys.get(i).cloned())
                    .unwrap_or_default();
                let formulas: Vec<String> = rule
                    .els()
                    .filter(|e| e.local() == "formula")
                    .map(|f| norm_operand(&norm_formula(&f.text())))
                    .collect();
                let detail: Vec<String> = rule
                    .els()
                    .filter(|e| e.local() != "formula" && e.local() != "extLst")
                    .map(|e| format!("{}:{}", e.local(), norm_style_el(e)))
                    .collect();
                cf.push(format!(
                    "{} type={} op={} f={} dxf={dxf} {}",
                    c.get("sqref").unwrap_or(""),
                    rule.get("type").unwrap_or(""),
                    rule.get("operator").unwrap_or(""),
                    json_list(&formulas),
                    detail.join(";")
                ));
            }
        }
        // x14 extensions (data bar fills, etc.) live in extLst; record their presence.
        if let Some(ext) = d.root.child("extLst") {
            for e in ext.els() {
                cf.push(format!("ext:{}", e.get("uri").unwrap_or("")));
            }
            ext.walk(&mut |e| {
                if let Some(sq) = e.child("sqref") {
                    let f: Vec<String> = e
                        .els()
                        .filter(|c| c.local() == "f")
                        .map(|c| norm_formula(&c.text()))
                        .collect();
                    let mut kind = e.local().to_string();
                    if kind == "conditionalFormatting" {
                        kind = format!(
                            "cf:{}",
                            e.find_all("cfRule")
                                .first()
                                .and_then(|r| r.get("type"))
                                .unwrap_or("")
                        );
                    }
                    sh.ext_refs.push((kind, f.join(","), sq.text()));
                }
            });
        }
        sh.cond_formats = cf;
        if let Some(dvs) = d.root.child("dataValidations") {
            for dv in dvs.els() {
                let mut a: Vec<(String, String)> = dv
                    .attrs
                    .iter()
                    .filter(|(k, v)| {
                        k != "sqref"
                            && v != "0"
                            && v != "false"
                            && !(k == "operator" && v == "between")
                            && !(k == "errorStyle" && v == "stop")
                    })
                    .cloned()
                    .collect();
                a.sort();
                let f: Vec<String> = dv
                    .els()
                    .map(|e| format!("{}={}", e.local(), norm_formula(&e.text())))
                    .collect();
                sh.validations.push(format!(
                    "{} {:?} {}",
                    dv.get("sqref").unwrap_or(""),
                    a,
                    json_list(&f)
                ));
            }
        }
        if let Some(cols) = d.root.child("cols") {
            for c in cols.els() {
                let min: u32 = c.get("min").and_then(|v| v.parse().ok()).unwrap_or(1);
                // Bounded: a default style to XFD is one span of 16,384 columns. Loaded up to
                // `COL_MODEL_LIMIT`, compared below `COL_COMPARE_LIMIT` so a column insert or
                // delete (≤ 64) never shows the truncation edge as a difference.
                let max: u32 = c
                    .get("max")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(min)
                    .min(COL_MODEL_LIMIT);
                let w = c
                    .get("width")
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|w| format!("{w:.2}"))
                    .unwrap_or_default();
                let hidden = c
                    .get("hidden")
                    .map(|h| h == "1" || h == "true")
                    .unwrap_or(false);
                for i in min..=max {
                    sh.col_widths
                        .insert(i - 1, format!("{w}{}", if hidden { " hidden" } else { "" }));
                }
            }
        }
        if let Some(p) = d
            .root
            .child("sheetViews")
            .and_then(|v| v.child("sheetView"))
            .and_then(|v| v.child("pane"))
        {
            sh.pane = format!(
                "x={} y={} tl={} state={}",
                p.get("xSplit").unwrap_or("0"),
                p.get("ySplit").unwrap_or("0"),
                p.get("topLeftCell").unwrap_or(""),
                p.get("state").unwrap_or("")
            );
        }
        if let Some(h) = d.root.child("headerFooter") {
            sh.header_footer = h
                .els()
                .filter(|e| !e.text().is_empty())
                .map(|e| format!("{}={}", e.local(), e.text()))
                .collect::<Vec<_>>()
                .join("|");
        }
        if let Some(p) = d.root.child("pageSetup") {
            sh.page_setup = format!("orientation={}", p.get("orientation").unwrap_or("default"));
        }
        // Drawings: charts + pictures
        for drawing in d.root.els().filter(|e| e.local() == "drawing") {
            let rid = drawing
                .attrs
                .iter()
                .find(|(k, _)| xml::local(k) == "id")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            let Some((_, dpart)) = srels.get(&rid) else {
                continue;
            };
            let drels = rels(parts, dpart);
            let Some(db) = parts.get(dpart) else { continue };
            let dd = xml::parse(db)?;
            for anchor in dd.root.els() {
                let from = anchor
                    .child("from")
                    .map(|f| {
                        format!(
                            "r{}c{}",
                            f.child("row").map(|x| x.text()).unwrap_or_default(),
                            f.child("col").map(|x| x.text()).unwrap_or_default()
                        )
                    })
                    .unwrap_or_else(|| "abs".into());
                let mut a = Anchor {
                    from,
                    fixed: anchor.local() == "twoCellAnchor"
                        && anchor.get("editAs") == Some("absolute"),
                    ..Default::default()
                };
                anchor.walk(&mut |e| {
                    if e.local() == "chart" {
                        if let Some((_, cp)) = e
                            .attrs
                            .iter()
                            .find(|(k, _)| xml::local(k) == "id")
                            .and_then(|(_, v)| drels.get(v))
                        {
                            a.kind = "chart".into();
                            a.detail = cp.clone();
                        }
                    }
                    if e.local() == "blip" {
                        if let Some((_, mp)) = e
                            .attrs
                            .iter()
                            .find(|(k, _)| xml::local(k) == "embed")
                            .and_then(|(_, v)| drels.get(v))
                        {
                            a.kind = "picture".into();
                            a.detail = parts
                                .get(mp)
                                .map(|b| hex(&Sha256::digest(b))[..16].to_string())
                                .unwrap_or_else(|| "missing-media".into());
                        }
                    }
                });
                if a.kind == "chart" {
                    sh.charts.push(chart_model(parts, &a.detail));
                    a.detail = String::new();
                }
                if a.kind.is_empty() {
                    a.kind = "shape".into();
                }
                sh.anchors.push(a);
            }
        }
        for tp in d
            .root
            .child("tableParts")
            .map(|t| t.els().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            let rid = tp
                .attrs
                .iter()
                .find(|(k, _)| xml::local(k) == "id")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            if let Some((_, tpart)) = srels.get(&rid) {
                if let Some(tb) = parts.get(tpart) {
                    let t = xml::parse(tb)?;
                    let cols: Vec<String> = t
                        .root
                        .child("tableColumns")
                        .map(|c| {
                            c.els()
                                .map(|x| {
                                    format!(
                                        "{}{}",
                                        x.get("name").unwrap_or(""),
                                        x.child("calculatedColumnFormula")
                                            .map(|f| format!("={}", f.text()))
                                            .unwrap_or_default()
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    sh.tables.push(format!(
                        "{} ref={} totals={} style={} cols={:?}",
                        t.root.get("name").unwrap_or(""),
                        t.root.get("ref").unwrap_or(""),
                        t.root.get("totalsRowCount").unwrap_or("0"),
                        t.root
                            .child("tableStyleInfo")
                            .and_then(|s| s.get("name"))
                            .unwrap_or(""),
                        cols
                    ));
                }
            }
        }
        for (ty, target) in srels.values() {
            if ty == "comments" {
                if let Some(cb) = parts.get(target) {
                    let c = xml::parse(cb)?;
                    for cm in c.root.find_all("comment") {
                        sh.comments.push(format!(
                            "{}: {}",
                            cm.get("ref").unwrap_or(""),
                            cm.child("text").map(|t| t.text()).unwrap_or_default()
                        ));
                    }
                }
            }
        }
        for (ty, target) in srels.values() {
            if ty == "pivotTable" {
                if let Some(pb) = parts.get(target) {
                    let p = xml::parse(pb)?;
                    let fields: Vec<String> = p
                        .root
                        .child("rowFields")
                        .map(|r| {
                            r.els()
                                .map(|f| f.get("x").unwrap_or("").to_string())
                                .collect()
                        })
                        .unwrap_or_default();
                    let data: Vec<String> = p
                        .root
                        .child("dataFields")
                        .map(|r| {
                            r.els()
                                .map(|f| {
                                    format!(
                                        "{}:{}",
                                        f.get("name").unwrap_or(""),
                                        f.get("subtotal").unwrap_or("sum")
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    sh.pivots.push(format!(
                        "{} loc={} cache={} rows={fields:?} data={data:?}",
                        p.root.get("name").unwrap_or(""),
                        p.root
                            .child("location")
                            .and_then(|l| l.get("ref"))
                            .unwrap_or(""),
                        p.root.get("cacheId").unwrap_or("")
                    ));
                }
            }
        }
        out.sheets.push(sh);
    }
    if let Some(pcs) = wb_doc.root.child("pivotCaches") {
        for pc in pcs.els() {
            let rid = pc
                .attrs
                .iter()
                .find(|(k, _)| xml::local(k) == "id" && k.contains(':'))
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            let Some((_, part)) = wb_rels.get(&rid) else {
                out.pivot_caches.push(format!(
                    "cache {} -> missing relationship",
                    pc.get("cacheId").unwrap_or("")
                ));
                continue;
            };
            let Some(b) = parts.get(part) else {
                out.pivot_caches.push(format!(
                    "cache {} -> missing part {part}",
                    pc.get("cacheId").unwrap_or("")
                ));
                continue;
            };
            let d = xml::parse(b)?;
            let src = d
                .root
                .find_all("worksheetSource")
                .first()
                .map(|w| {
                    format!(
                        "{}!{}",
                        w.get("sheet").unwrap_or(""),
                        w.get("ref").unwrap_or("")
                    )
                })
                .unwrap_or_default();
            let fields: Vec<String> = d
                .root
                .child("cacheFields")
                .map(|c| {
                    c.els()
                        .map(|f| f.get("name").unwrap_or("").to_string())
                        .collect()
                })
                .unwrap_or_default();
            let records = rels(parts, part)
                .values()
                .find(|(t, _)| t == "pivotCacheRecords")
                .and_then(|(_, p)| parts.get(p))
                .and_then(|b| xml::parse(b).ok())
                .map(|r| r.root.els().count())
                .unwrap_or(0);
            out.pivot_caches.push(format!(
                "cache {} src={src} fields={fields:?} records={records}",
                pc.get("cacheId").unwrap_or("")
            ));
        }
    }
    Ok(out)
}
