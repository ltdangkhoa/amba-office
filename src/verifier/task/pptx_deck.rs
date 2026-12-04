//! pptx task expectations beyond single-run edits (TASK-460): the expected slide sequence
//! (`deck`: keep / reorder / duplicate / delete original slides, insert new ones anywhere),
//! text replacement keeping run formatting, chart series and data-label edits (with the
//! embedded workbook kept in sync), new slides from layouts (placeholders, table, chart,
//! picture, notes), leftover prompt text and sample slides.
//!
//! Spec (all optional, inside `expect`):
//! - `deck`: `[{"from": 0}, {"new": {...}}, ...]` — 0-based indexes into the original deck;
//!   without it the original slides are kept in order and `add_slides` are appended;
//! - `replace_text`: `[{"find", "replace", "slide"?, "ph"?, "shape"?, "min"?}]` — text-level
//!   replacement in shape paragraphs; every resulting run must reuse a run format of that
//!   paragraph in the original;
//! - `charts`: `[{"slide", "shape", "series": [{"index", "name"?, "cats"?, "vals"?}],
//!   "data_labels": {"showVal": "1", "dLblPos": "outEnd", "numFmt": "0.0"}, "workbook_synced": true}]`;
//! - `no_placeholder_text`: `true` | `["extra prompt", ..]` | `{"extra": [..], "ignore": [..]}`;
//! - `no_sample_slides`: no output slide may carry the text of an original slide;
//! - `set_notes`: `[{"slide", "text"}]` — speaker notes of an original slide;
//! - `no_orphan_parts` (any format, `verify/mod.rs`): nothing left unreachable (deleted slide media);
//! - `no_empty_placeholders`: new slides may not keep an empty text placeholder
//!   (date / footer / slide number excluded).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::TaskResult;
use crate::verifier::integrity;
use crate::verifier::model_chart::norm_num;
use crate::verifier::model_doc::{PptxModel, Shape, SlideModel};
use crate::verifier::package::read_all;

type Parts = BTreeMap<String, Vec<u8>>;

pub(super) enum Entry<'a> {
    From(usize),
    New(&'a Value),
}

/// Expected text per (original slide, shape index, paragraph index) + the run formats allowed.
#[derive(Default)]
pub(super) struct Edits {
    pub text: BTreeMap<(usize, usize, usize), (String, BTreeSet<String>)>,
    /// (original slide, shape index) of edited charts
    pub charts: BTreeMap<(usize, usize), Value>,
    /// Speaker notes set on original slides
    pub notes: BTreeMap<usize, String>,
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .unwrap_or_else(|| x.to_string())
        })
        .collect()
}

pub(super) fn para_text(p: &[(String, String)]) -> String {
    p.iter().map(|r| r.1.as_str()).collect()
}

fn shape_matches(sh: &Shape, sel: &Value) -> bool {
    sel["ph"].as_str().map(|p| sh.ph == p).unwrap_or(true)
        && sel["shape"].as_str().map(|n| sh.name == n).unwrap_or(true)
        && sel["shape_id"].as_str().map(|n| sh.id == n).unwrap_or(true)
}

/// Identity of a slide for ordering checks: layout part + shape ids/names (text may be edited).
pub(super) fn signature(s: &SlideModel) -> (String, Vec<(String, String)>) {
    (
        s.layout_part.clone(),
        s.shapes
            .iter()
            .map(|x| (x.id.clone(), x.name.clone()))
            .collect(),
    )
}

pub(super) fn label(s: &SlideModel) -> String {
    let t = s
        .shapes
        .iter()
        .flat_map(|x| x.paras.iter().map(|p| para_text(p)))
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    format!("{}: {:?}", s.layout, t.chars().take(40).collect::<String>())
}

pub(super) fn sequence<'a>(o: &PptxModel, ex: &'a Value) -> Vec<Entry<'a>> {
    if let Some(d) = ex["deck"].as_array() {
        return d
            .iter()
            .map(|e| match e.get("new") {
                Some(n) => Entry::New(n),
                None => Entry::From(e["from"].as_u64().unwrap_or(0) as usize),
            })
            .collect();
    }
    let mut v: Vec<Entry> = (0..o.slides.len()).map(Entry::From).collect();
    v.extend(
        ex["add_slides"]
            .as_array()
            .into_iter()
            .flatten()
            .map(Entry::New),
    );
    v
}

pub(super) fn text_edits(o: &PptxModel, ex: &Value, edits: &mut Edits, r: &mut TaskResult) {
    for t in ex["replace_text"].as_array().into_iter().flatten() {
        let find = t["find"].as_str().unwrap_or_default();
        let repl = t["replace"].as_str().unwrap_or_default();
        let slides: Vec<usize> = match (&t["slide"], &t["slides"]) {
            (Value::Number(n), _) => vec![n.as_u64().unwrap_or(0) as usize],
            (_, Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_u64().map(|x| x as usize))
                .collect(),
            _ => (0..o.slides.len()).collect(),
        };
        let mut hits = 0;
        for k in slides {
            let Some(s) = o.slides.get(k) else { continue };
            for (si, sh) in s
                .shapes
                .iter()
                .enumerate()
                .filter(|(_, sh)| shape_matches(sh, t))
            {
                for (pi, p) in sh.paras.iter().enumerate() {
                    let entry = edits
                        .text
                        .entry((k, si, pi))
                        .or_insert_with(|| (para_text(p), p.iter().map(|x| x.0.clone()).collect()));
                    let n = entry.0.matches(find).count();
                    if n > 0 && !find.is_empty() {
                        hits += n;
                        entry.0 = entry.0.replace(find, repl);
                    }
                }
            }
        }
        edits
            .text
            .retain(|&(k, si, pi), (txt, _)| *txt != para_text(&o.slides[k].shapes[si].paras[pi]));
        if hits == 0 {
            r.expectation_failures.push(format!(
                "task spec: {find:?} not found in the original deck"
            ));
        } else if let Some(min) = t["min"].as_u64() {
            if (hits as u64) < min {
                r.expectation_failures.push(format!(
                    "task spec: {find:?} found {hits} time(s), expected ≥ {min}"
                ));
            }
        }
    }
}

/// `set_notes: [{"slide": k, "text": "…"}]` — replace the speaker notes of an original slide.
pub(super) fn notes_edits(
    o: &PptxModel,
    ex: &Value,
    base: &mut [SlideModel],
    edits: &mut Edits,
    r: &mut TaskResult,
) {
    for n in ex["set_notes"].as_array().into_iter().flatten() {
        let k = n["slide"].as_u64().unwrap_or(0) as usize;
        if k >= o.slides.len() {
            r.expectation_failures
                .push(format!("task spec: slide {k} not in the original"));
            continue;
        }
        let t = n["text"].as_str().unwrap_or_default().to_string();
        base[k].notes = t.clone();
        edits.notes.insert(k, t);
    }
}

pub(super) fn chart_edits(
    o: &PptxModel,
    ex: &Value,
    base: &mut [SlideModel],
    edits: &mut Edits,
    r: &mut TaskResult,
) {
    for c in ex["charts"].as_array().into_iter().flatten() {
        let k = c["slide"].as_u64().unwrap_or(0) as usize;
        let Some(si) = o.slides.get(k).and_then(|s| {
            s.shapes
                .iter()
                .position(|sh| sh.chart.is_some() && shape_matches(sh, c))
        }) else {
            r.expectation_failures.push(format!(
                "task spec: no chart {:?} on slide {}",
                c["shape"],
                k + 1
            ));
            continue;
        };
        let ch = base[k].shapes[si].chart.as_mut().expect("chart");
        for s in c["series"].as_array().into_iter().flatten() {
            let Some(ser) = ch.series.get_mut(s["index"].as_u64().unwrap_or(0) as usize) else {
                r.expectation_failures
                    .push(format!("task spec: series {} not in the chart", s["index"]));
                continue;
            };
            if let Some(n) = s["name"].as_str() {
                ser.name = n.to_string();
            }
            if s.get("cats").is_some() {
                ser.cats = strs(&s["cats"]).iter().map(|x| norm_num(x)).collect();
            }
            if s.get("vals").is_some() {
                ser.vals = strs(&s["vals"]).iter().map(|x| norm_num(x)).collect();
            }
        }
        if let Some(l) = c["data_labels"].as_object() {
            for ser in ch.series.iter_mut() {
                for (key, v) in l {
                    ser.labels.insert(
                        key.clone(),
                        v.as_str()
                            .map(String::from)
                            .unwrap_or_else(|| v.to_string()),
                    );
                }
            }
        }
        edits.charts.insert((k, si), c.clone());
    }
}

/// Checks the requested edits on one kept slide and folds the accepted output into the
/// expected model, so the generic comparison afterwards only reports collateral changes.
pub(super) fn settle(
    k: usize,
    e: &mut SlideModel,
    g: &SlideModel,
    out: &Parts,
    edits: &Edits,
    slide_no: usize,
    r: &mut TaskResult,
) {
    if let Some(n) = edits.notes.get(&k) {
        if g.notes.trim() != n.trim() {
            r.expectation_failures.push(format!(
                "slide {slide_no}: notes {:?} expected {n:?}",
                g.notes
            ));
        } else {
            e.notes = g.notes.clone();
        }
    }
    for (&(_, si, pi), (want, allowed)) in edits.text.range((k, 0, 0)..(k + 1, 0, 0)) {
        let got = g.shapes.get(si).and_then(|s| s.paras.get(pi));
        let Some(got) = got else {
            r.expectation_failures.push(format!(
                "slide {slide_no}: edited paragraph {pi} of shape {si} missing"
            ));
            continue;
        };
        if para_text(got) != *want {
            r.expectation_failures.push(format!(
                "slide {slide_no} shape '{}': text {:?} expected {want:?}",
                e.shapes[si].name,
                para_text(got)
            ));
            continue;
        }
        let foreign: Vec<&String> = got
            .iter()
            .map(|x| &x.0)
            .filter(|f| !allowed.contains(*f))
            .collect();
        if !allowed.is_empty() && !foreign.is_empty() {
            r.expectation_failures.push(format!(
                "slide {slide_no} shape '{}': run formatting not kept ({} new run format(s))",
                e.shapes[si].name,
                foreign.len()
            ));
            continue;
        }
        e.shapes[si].paras[pi] = got.clone();
    }
    for (&(_, si), spec) in edits.charts.range((k, 0)..(k + 1, 0)) {
        let (Some(want), Some(got)) = (
            e.shapes[si].chart.clone(),
            g.shapes.get(si).and_then(|s| s.chart.clone()),
        ) else {
            r.expectation_failures.push(format!(
                "slide {slide_no}: chart '{}' missing",
                e.shapes[si].name
            ));
            continue;
        };
        let mut ok = true;
        for s in spec["series"].as_array().into_iter().flatten() {
            let i = s["index"].as_u64().unwrap_or(0) as usize;
            let (w, gs) = (
                &want.series[i.min(want.series.len().saturating_sub(1))],
                got.series.get(i),
            );
            match gs {
                Some(gs) if gs.name == w.name && gs.cats == w.cats && gs.vals == w.vals => {}
                Some(gs) => {
                    ok = false;
                    r.expectation_failures.push(format!(
                        "slide {slide_no} chart series {i}: got {:?} {:?} {:?}, expected {:?} {:?} {:?}",
                        gs.name, gs.cats, gs.vals, w.name, w.cats, w.vals
                    ));
                }
                None => {
                    ok = false;
                    r.expectation_failures
                        .push(format!("slide {slide_no} chart: series {i} missing"));
                }
            }
        }
        if let Some(l) = spec["data_labels"].as_object() {
            for (si2, gs) in got.series.iter().enumerate() {
                for (key, v) in l {
                    let v = v
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| v.to_string());
                    if gs.labels.get(key) != Some(&v) {
                        ok = false;
                        r.expectation_failures
                            .push(format!("slide {slide_no} chart series {si2}: data label {key} = {:?}, expected {v:?}", gs.labels.get(key)));
                    }
                }
            }
        }
        if spec["workbook_synced"].as_bool() == Some(true) {
            if let Err(m) = workbook_synced(&got, out) {
                ok = false;
                r.expectation_failures.push(format!(
                    "slide {slide_no} chart: embedded workbook not in sync: {m}"
                ));
            }
        }
        if ok {
            let sh = &mut e.shapes[si];
            sh.detail = g.shapes[si].detail.clone();
            let mut want = want;
            // Labels: only the requested keys are asserted; others may be written explicitly.
            for (w, gs) in want.series.iter_mut().zip(&got.series) {
                if w.labels.iter().all(|(k2, v)| gs.labels.get(k2) == Some(v)) {
                    w.labels = gs.labels.clone();
                }
            }
            sh.chart = Some(want);
        }
    }
}

/// Chart caches must equal the embedded workbook cells their formulas point at.
fn workbook_synced(
    ch: &crate::verifier::model_chart::ChartModel,
    out: &Parts,
) -> Result<(), String> {
    let wb = ch
        .workbook
        .as_ref()
        .ok_or("chart has no embedded workbook")?;
    let bytes = out.get(wb).ok_or_else(|| format!("{wb} missing"))?;
    let m = crate::verifier::model_xlsx::load(&read_all(bytes)?)?;
    let cell = |f: &str| -> Result<Vec<String>, String> {
        let (sheet, rng) = f.rsplit_once('!').ok_or_else(|| format!("ref {f}"))?;
        let sheet = sheet.trim_matches('\'');
        let s = m
            .sheets
            .iter()
            .find(|s| s.name == sheet)
            .ok_or_else(|| format!("sheet {sheet} missing"))?;
        let rng = rng.replace('$', "");
        let (a, b) = rng.split_once(':').unwrap_or((&rng, &rng));
        let (a, b) = (
            crate::verifier::refs::parse_cell(a).ok_or("ref")?,
            crate::verifier::refs::parse_cell(b).ok_or("ref")?,
        );
        let mut v = vec![];
        for row in a.row..=b.row {
            for col in a.col..=b.col {
                v.push(
                    s.cells
                        .get(&(row, col))
                        .map(|c| norm_num(&c.value))
                        .unwrap_or_default(),
                );
            }
        }
        Ok(v)
    };
    for (i, s) in ch.series.iter().enumerate() {
        for (f, cache) in [(&s.cat_ref, &s.cats), (&s.val_ref, &s.vals)] {
            if f.is_empty() {
                continue;
            }
            let w = cell(f)?;
            if &w != cache {
                return Err(format!(
                    "series {i} {f}: workbook {w:?} vs chart cache {cache:?}"
                ));
            }
        }
        if !s.name_ref.is_empty() && cell(&s.name_ref)? != vec![s.name.clone()] {
            return Err(format!(
                "series {i} name {:?} vs workbook {:?}",
                s.name,
                cell(&s.name_ref)?
            ));
        }
    }
    Ok(())
}

fn ph_text(s: &SlideModel, pred: impl Fn(&str) -> bool) -> Option<Vec<String>> {
    s.shapes
        .iter()
        .find(|x| pred(&x.ph))
        .map(|x| x.paras.iter().map(|p| para_text(p)).collect())
}

pub(super) fn check_new_slide(
    no: usize,
    got: &SlideModel,
    want: &Value,
    strict_empty: bool,
    r: &mut TaskResult,
) {
    let fail =
        |r: &mut TaskResult, m: String| r.expectation_failures.push(format!("slide {no}: {m}"));
    if let Some(l) = want["layout"].as_str() {
        if got.layout != l {
            fail(r, format!("layout {} expected {l}", got.layout));
        }
    }
    if let Some(l) = want["layout_part"].as_str() {
        if got.layout_part != l {
            fail(r, format!("layout part {} expected {l}", got.layout_part));
        }
    }
    if let Some(t) = want["title"].as_str() {
        let title = ph_text(got, |p| p.starts_with("title") || p.starts_with("ctrTitle"))
            .map(|v| v.join(""));
        if title.as_deref() != Some(t) {
            fail(r, format!("title {title:?}"));
        }
    }
    if let Some(b) = want["bullets"].as_array() {
        let body = ph_text(got, |p| p.starts_with("body")).unwrap_or_default();
        if body != strs(&Value::Array(b.clone())) {
            fail(
                r,
                format!("bullets {body:?} (expected in the layout's body placeholder)"),
            );
        }
    }
    for (ph, lines) in want["placeholders"].as_object().into_iter().flatten() {
        let got_lines = ph_text(got, |p| p == ph);
        if got_lines.as_ref() != Some(&strs(lines)) {
            fail(
                r,
                format!("placeholder {ph}: {got_lines:?} expected {lines}"),
            );
        }
    }
    if let Some(t) = want["table"].as_array() {
        let rows: Vec<Vec<String>> = t.iter().map(strs).collect();
        if !got
            .shapes
            .iter()
            .any(|s| s.detail == format!("table {rows:?}"))
        {
            fail(r, "table not found".into());
        }
    }
    if let Some(c) = want["chart_cats"].as_array() {
        let cats = strs(&Value::Array(c.clone()));
        if !got
            .shapes
            .iter()
            .any(|s| s.detail.starts_with("chart") && s.detail.contains(&format!("cats={cats:?}")))
        {
            fail(
                r,
                format!(
                    "chart with categories {cats:?} not found ({:?})",
                    got.shapes.iter().map(|s| &s.detail).collect::<Vec<_>>()
                ),
            );
        }
    }
    if let Some(c) = want.get("chart") {
        let found = got
            .shapes
            .iter()
            .filter_map(|s| s.chart.as_ref())
            .any(|ch| {
                c["type"]
                    .as_str()
                    .map(|t| ch.types.iter().any(|x| x == t))
                    .unwrap_or(true)
                    && c["series"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                        .all(|(i, s)| {
                            ch.series.get(i).is_some_and(|g| {
                                s["name"].as_str().map(|n| g.name == n).unwrap_or(true)
                                    && s.get("cats")
                                        .map(|x| {
                                            g.cats
                                                == strs(x)
                                                    .iter()
                                                    .map(|v| norm_num(v))
                                                    .collect::<Vec<_>>()
                                        })
                                        .unwrap_or(true)
                                    && s.get("vals")
                                        .map(|x| {
                                            g.vals
                                                == strs(x)
                                                    .iter()
                                                    .map(|v| norm_num(v))
                                                    .collect::<Vec<_>>()
                                        })
                                        .unwrap_or(true)
                            })
                        })
            });
        if !found {
            fail(r, format!("chart {c} not found"));
        }
    }
    if let Some(p) = want.get("picture") {
        let ph = p["ph"].as_str();
        if !got.shapes.iter().any(|s| {
            s.kind == "pic" && s.detail.starts_with("pic ") && ph.map(|x| s.ph == x).unwrap_or(true)
        }) {
            fail(
                r,
                format!(
                    "picture{} with embedded media not found",
                    ph.map(|x| format!(" in {x}")).unwrap_or_default()
                ),
            );
        }
    }
    if let Some(n) = want["notes"].as_str() {
        if got.notes.trim() != n.trim() {
            fail(r, format!("notes {:?} expected {n:?}", got.notes));
        }
    }
    // Placeholders left empty would show "Click to add text" in PowerPoint.
    for s in &got.shapes {
        let meta = ["dt#", "ftr#", "sldNum#", "hdr#"]
            .iter()
            .any(|m| s.ph.starts_with(m));
        if !s.ph.is_empty()
            && !meta
            && s.paras.iter().flatten().all(|r| r.1.is_empty())
            && s.kind == "sp"
        {
            if strict_empty {
                fail(r, format!("empty placeholder {} left on slide", s.ph));
            } else {
                r.notes.push(format!(
                    "slide {no}: empty placeholder {} left on slide",
                    s.ph
                ));
            }
        }
    }
}

fn slide_texts(s: &SlideModel) -> Vec<String> {
    let mut v: Vec<String> = s
        .shapes
        .iter()
        .flat_map(|x| x.paras.iter().map(|p| para_text(p)))
        .filter(|t| !t.is_empty())
        .collect();
    v.extend(
        s.shapes
            .iter()
            .filter(|x| x.detail.starts_with("table"))
            .map(|x| x.detail.clone()),
    );
    if !s.notes.is_empty() {
        v.push(s.notes.clone());
    }
    v
}

pub(super) fn global_checks(o: &PptxModel, a: &PptxModel, ex: &Value, r: &mut TaskResult) {
    let spec = &ex["no_placeholder_text"];
    if !spec.is_null() && spec != &Value::Bool(false) {
        let (extra, ignore) = match spec {
            Value::Array(_) => (strs(spec), vec![]),
            Value::Object(_) => (strs(&spec["extra"]), strs(&spec["ignore"])),
            _ => (vec![], vec![]),
        };
        for (i, s) in a.slides.iter().enumerate() {
            for l in integrity::leftover_prompts(&slide_texts(s), &extra, &ignore) {
                r.expectation_failures
                    .push(format!("slide {}: leftover template text {l}", i + 1));
            }
        }
    }
    if ex["no_sample_slides"].as_bool() == Some(true) {
        let sig = |s: &SlideModel| slide_texts(s).join("\u{1f}");
        let samples: BTreeSet<String> =
            o.slides.iter().map(sig).filter(|s| !s.is_empty()).collect();
        for (i, s) in a.slides.iter().enumerate() {
            if samples.contains(&sig(s)) {
                r.expectation_failures.push(format!(
                    "slide {}: sample slide from the template left in the deck",
                    i + 1
                ));
            }
        }
    }
}
