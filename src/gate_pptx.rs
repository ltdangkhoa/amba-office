//! Verification gate (ADR-067 §3) for engine-A pptx edits. The output must be a valid
//! package (well-formed changed parts, content types, no dangling relationships, no
//! orphan parts), open as a deck, keep masters/layouts/themes canonical-equal, have the
//! slide order the declared steps produce and the animations they leave, leave every
//! undeclared shape, slide property, relationship and notes page as it was, and keep every
//! rewritten chart's cached values equal to its embedded workbook. Anything else rejects the output.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Cursor;

use crate::verifier::checks;
use crate::verifier::model_doc::PptxModel;
use crate::verifier::package::{read_all, rels_path, resolve_target};
use crate::verifier::xml::{self, El, Node};
use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};

use super::gate::GateReport;
use super::pptx::ops::DeckScope;
use super::pptx::shapes::{shape_id, SHAPE_KINDS};
use super::pptx::timing::{self, MotionStep};
use crate::xlsx::parse_range;

type Parts = BTreeMap<String, Vec<u8>>;

const MAX_PROBLEMS: usize = 20;

struct Rel {
    id: String,
    kind: String,
    target: String,
    external: bool,
}

fn rels(parts: &Parts, part: &str) -> Vec<Rel> {
    let Some(b) = parts.get(&rels_path(part)) else {
        return vec![];
    };
    let Ok(d) = xml::parse(b) else { return vec![] };
    d.root
        .els()
        .map(|r| {
            let external = r.get("TargetMode") == Some("External");
            let t = r.get("Target").unwrap_or("");
            Rel {
                id: r.get("Id").unwrap_or("").into(),
                kind: r
                    .get("Type")
                    .unwrap_or("")
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .into(),
                target: if external {
                    t.into()
                } else {
                    resolve_target(part, t)
                },
                external,
            }
        })
        .collect()
}

fn main_part(parts: &Parts) -> String {
    rels(parts, "")
        .into_iter()
        .find(|r| r.kind == "officeDocument")
        .map(|r| r.target.trim_start_matches('/').to_string())
        .unwrap_or_else(|| "ppt/presentation.xml".into())
}

/// (slide id, slide part) in presentation order.
fn slide_list(parts: &Parts) -> Vec<(u32, String)> {
    let main = main_part(parts);
    let r = rels(parts, &main);
    let Some(d) = parts.get(&main).and_then(|b| xml::parse(b).ok()) else {
        return vec![];
    };
    d.root
        .child("sldIdLst")
        .map(|l| {
            l.els()
                .filter_map(|s| {
                    let id = s.get("id")?.parse().ok()?;
                    let rid = super::opc::rid_attr(s)?;
                    let part = r.iter().find(|x| x.id == rid)?.target.clone();
                    Some((id, part))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn reachable(parts: &Parts) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut q: VecDeque<String> = rels(parts, "")
        .into_iter()
        .filter(|r| !r.external)
        .map(|r| r.target.trim_start_matches('/').to_string())
        .collect();
    while let Some(p) = q.pop_front() {
        if !parts.contains_key(&p) || !seen.insert(p.clone()) {
            continue;
        }
        for r in rels(parts, &p) {
            if !r.external {
                let t = r.target.split('#').next().unwrap_or("").to_string();
                if !t.is_empty() {
                    q.push_back(t);
                }
            }
        }
    }
    seen
}

fn canon(b: &[u8]) -> Option<String> {
    xml::parse(b).ok().map(|d| xml::canonical(&d))
}

fn canon_el(e: &El) -> String {
    xml::canonical(&xml::Doc {
        decl: None,
        root: e.clone(),
    })
}

/// Shapes of a slide keyed by id (canonical XML) and the slide without its shapes, its animations
/// after `motion`.
fn split_slide(b: &[u8], motion: &[MotionStep]) -> Option<(Vec<(u32, String)>, String)> {
    let mut d = xml::parse(b).ok()?;
    for step in motion {
        timing::apply(&mut d.root, step);
    }
    let root_attrs = d.root.attrs.clone();
    let root_name = d.root.name.clone();
    let tree = d.root.child_mut("cSld")?.child_mut("spTree")?;
    let mut shapes = vec![];
    // Namespace declarations live on the root; canonicalise each shape inside a copy of
    // the root so prefixes resolve the same way.
    tree.children.retain(|n| match n {
        Node::El(e) if SHAPE_KINDS.contains(&e.local()) || e.local() == "AlternateContent" => {
            let mut holder = El::new(&root_name);
            holder.attrs = root_attrs.clone();
            holder.children.push(Node::El(e.clone()));
            let id = if e.local() == "AlternateContent" {
                e.find_all("cNvPr")
                    .first()
                    .and_then(|c| c.get("id"))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0)
            } else {
                shape_id(e).unwrap_or(0)
            };
            shapes.push((id, canon_el(&holder)));
            false
        }
        _ => true,
    });
    Some((shapes, xml::canonical(&d)))
}

fn rel_set(parts: &Parts, part: &str) -> BTreeSet<(String, String, String)> {
    rels(parts, part)
        .into_iter()
        .map(|r| (r.id, r.kind, r.target))
        .collect()
}

fn notes_of(parts: &Parts, slide: &str) -> Option<String> {
    rels(parts, slide)
        .into_iter()
        .find(|r| r.kind == "notesSlide")
        .map(|r| r.target)
}

fn r_prefix(root: &El) -> String {
    root.attrs
        .iter()
        .find(|(k, v)| k.starts_with("xmlns:") && v == super::opc::NS_REL)
        .map(|(k, _)| k[6..].to_string())
        .unwrap_or_else(|| "r".into())
}

/// Compares the original and edited packages against the declared `scope`; the report's
/// `problems` list every violation (`ok` is true when there is none).
pub fn verify_pptx_edit(orig_bytes: &[u8], out_bytes: &[u8], scope: &DeckScope) -> GateReport {
    let mut r = GateReport::default();
    let (orig, out) = match (read_all(orig_bytes), read_all(out_bytes)) {
        (Ok(o), Ok(a)) => (o, a),
        (Err(e), _) => {
            r.problems
                .push(format!("original is not a zip package: {e}"));
            return r;
        }
        (_, Err(e)) => {
            r.problems.push(format!("output is not a zip package: {e}"));
            return r;
        }
    };
    // Opening the output as a deck parses every slide: it runs beside the other checks.
    std::thread::scope(|s| {
        let open = s.spawn(|| crate::verifier::model_doc::load_pptx(&out));
        check_parts(r, &orig, &out, scope, open)
    })
}

/// The checks of [`verify_pptx_edit`] on the two unzipped packages; `open` is the output's
/// load as a deck.
fn check_parts(
    mut r: GateReport,
    orig: &Parts,
    out: &Parts,
    scope: &DeckScope,
    open: std::thread::ScopedJoinHandle<'_, Result<PptxModel, String>>,
) -> GateReport {
    // Byte comparison only: every changed or added part is checked below.
    r.parts_total = orig.len();
    r.parts_identical = orig.iter().filter(|(k, v)| out.get(*k) == Some(*v)).count();
    r.parts_changed = orig
        .iter()
        .filter(|(k, v)| out.get(*k).is_some_and(|o| o != *v))
        .map(|(k, _)| k.clone())
        .collect();
    r.parts_added = out
        .keys()
        .filter(|k| !orig.contains_key(*k))
        .cloned()
        .collect();
    r.parts_removed = orig
        .keys()
        .filter(|k| !out.contains_key(*k))
        .cloned()
        .collect();
    let p = &mut r.problems;

    for name in r.parts_changed.iter().chain(&r.parts_added) {
        if crate::verifier::wellformed::is_xml_part(name) {
            if let Err(e) = crate::verifier::wellformed::check_written(name, &out[name], orig) {
                p.push(format!("package: ill-formed XML in {name}: {e}"));
            }
        }
    }
    // The original's issues matter only when the output has some: with none, nothing is new.
    let issues = checks::structure_issues(out);
    if !issues.is_empty() {
        let before = checks::structure_issues(orig);
        p.extend(
            issues
                .into_iter()
                .filter(|i| !before.contains(i))
                .map(|i| format!("package: {i}")),
        );
    }
    if let Err(e) = open.join().unwrap_or_else(|e| std::panic::resume_unwind(e)) {
        p.push(format!("the edited deck does not open: {e}"));
    }

    // Orphans: parts nothing reaches any more (pre-existing orphans are tolerated).
    // What the original reaches is worked out only when the output has an unreached part.
    let ra = reachable(out);
    let ro = std::cell::OnceCell::new();
    for k in out.keys() {
        if k.ends_with(".rels") || k == "[Content_Types].xml" || k.ends_with('/') || ra.contains(k)
        {
            continue;
        }
        if !orig.contains_key(k) || ro.get_or_init(|| reachable(orig)).contains(k) {
            p.push(format!("orphan part left in the package: {k}"));
        }
    }

    // Masters, layouts, themes and notes masters never change.
    for (k, v) in orig {
        let fixed = [
            "ppt/slideMasters/",
            "ppt/slideLayouts/",
            "ppt/theme/",
            "ppt/notesMasters/",
            "ppt/handoutMasters/",
        ];
        if fixed.iter().any(|f| k.starts_with(f)) && !k.ends_with(".rels") {
            match out.get(k) {
                Some(o) if o == v || canon(o) == canon(v) => {}
                Some(_) => p.push(format!("outside the requested change: {k} changed")),
                None => p.push(format!("outside the requested change: {k} removed")),
            }
        }
    }

    // Slide order.
    let so = slide_list(orig);
    let sa = slide_list(out);
    let ids_o: Vec<u32> = so.iter().map(|s| s.0).collect();
    let ids_a: Vec<u32> = sa.iter().map(|s| s.0).collect();
    let expected = scope.expected_order(&ids_o);
    if expected != ids_a {
        p.push(format!(
            "slide order {ids_a:?} differs from the requested {expected:?}"
        ));
    }

    // Allowed part changes.
    let main = main_part(orig);
    let mut allowed: BTreeSet<String> = [
        main.clone(),
        rels_path(&main),
        "[Content_Types].xml".into(),
        "docProps/app.xml".into(),
    ]
    .into();
    for c in &scope.charts {
        allowed.insert(c.clone());
        allowed.insert(rels_path(c));
        for rel in rels(out, c) {
            if rel.kind == "package" {
                allowed.insert(rel.target);
            }
        }
    }

    // Existing slides: undeclared shapes, slide properties, relationships and notes kept.
    for (id, part_o) in &so {
        let Some((_, part_a)) = sa.iter().find(|s| s.0 == *id) else {
            continue;
        };
        let declared = scope.shapes.get(id).cloned().unwrap_or_default();
        let notes_declared = scope.notes.contains(id);
        if !declared.is_empty() || notes_declared {
            allowed.insert(part_o.clone());
            allowed.insert(rels_path(part_o));
        }
        let (Some(bo), Some(ba)) = (orig.get(part_o), out.get(part_a)) else {
            p.push(format!("slide {id}: slide part missing"));
            continue;
        };
        if bo != ba {
            let motion = scope.motion.get(id).map_or(&[][..], Vec::as_slice);
            if let (Ok(o), Ok(a)) = (xml::parse(bo), xml::parse(ba)) {
                let wrong = timing::problems(&o.root, &a.root, motion);
                p.extend(wrong.into_iter().map(|w| format!("slide {id}: {w}")));
            }
            match (split_slide(bo, motion), split_slide(ba, &[])) {
                (Some((sho, resto)), Some((sha, resta))) => {
                    if resto != resta {
                        p.push(format!("outside the requested change: slide {id} properties outside its shapes changed"));
                    }
                    let keep_o: Vec<&(u32, String)> =
                        sho.iter().filter(|s| !declared.contains(&s.0)).collect();
                    let keep_a: Vec<&(u32, String)> =
                        sha.iter().filter(|s| !declared.contains(&s.0)).collect();
                    if keep_o != keep_a {
                        let changed: Vec<String> = keep_o
                            .iter()
                            .filter(|s| !keep_a.contains(s))
                            .map(|s| s.0.to_string())
                            .chain(
                                keep_a
                                    .iter()
                                    .filter(|s| !keep_o.contains(s))
                                    .map(|s| s.0.to_string()),
                            )
                            .collect();
                        p.push(format!(
                            "outside the requested change: slide {id} shape(s) {} changed",
                            changed.join(", ")
                        ));
                    }
                    let mut seen = BTreeSet::new();
                    for (sid, _) in &sha {
                        if *sid != 0 && !seen.insert(*sid) {
                            p.push(format!("slide {id}: duplicate shape id {sid}"));
                        }
                    }
                }
                _ => p.push(format!("slide {id}: slide part unreadable")),
            }
        }
        // Relationships: undeclared slides keep theirs exactly; declared ones keep every
        // relationship still referenced and may add new ones.
        let (rs_o, rs_a) = (rel_set(orig, part_o), rel_set(out, part_a));
        if declared.is_empty() && !notes_declared {
            if rs_o != rs_a {
                p.push(format!(
                    "outside the requested change: relationships of slide {id} changed"
                ));
            }
        } else if let Ok(d) = xml::parse(ba) {
            let mut used = vec![];
            super::pptx::media::referenced_rids(&d.root, &r_prefix(&d.root), &mut used);
            let have: BTreeSet<&String> = rs_a.iter().map(|x| &x.0).collect();
            // An empty reference the original has too does not block the edit.
            let mut was = vec![];
            if let Ok(d) = xml::parse(bo) {
                super::pptx::media::referenced_rids(&d.root, &r_prefix(&d.root), &mut was);
            }
            let empty = |ids: &[String]| ids.iter().filter(|u| u.is_empty()).count();
            if empty(&used) > empty(&was) {
                p.push(format!(
                    "slide {id}: an empty reference has no relationship"
                ));
            }
            let named = used.iter().filter(|u| !u.is_empty());
            for u in named.filter(|u| !have.contains(u)) {
                p.push(format!("slide {id}: reference {u} has no relationship"));
            }
            for (rid, kind, target) in &rs_o {
                if kind == "slideLayout"
                    && !scope.layouts.contains(id)
                    && !rs_a.contains(&(rid.clone(), kind.clone(), target.clone()))
                {
                    p.push(format!(
                        "outside the requested change: layout of slide {id} changed"
                    ));
                }
            }
        }
        let (no, na) = (notes_of(orig, part_o), notes_of(out, part_a));
        if !notes_declared {
            let eq = match (&no, &na) {
                (None, None) => true,
                (Some(a), Some(b)) => orig
                    .get(a)
                    .zip(out.get(b))
                    .is_some_and(|(x, y)| x == y || canon(x) == canon(y)),
                _ => false,
            };
            if !eq {
                p.push(format!(
                    "outside the requested change: notes of slide {id} changed"
                ));
            }
        } else if let Some(n) = &no {
            allowed.insert(n.clone());
            allowed.insert(rels_path(n));
        }
    }

    // New slides own their parts (slide, relationships, notes).
    for (id, part) in &sa {
        if scope.new_slides.contains(id) {
            allowed.insert(part.clone());
            allowed.insert(rels_path(part));
            if let Some(n) = notes_of(out, part) {
                allowed.insert(n.clone());
                allowed.insert(rels_path(&n));
            }
        }
    }

    // Parts that changed or were removed must be allowed (removed: only after deletes).
    for k in &r.parts_changed {
        if !allowed.contains(k) {
            p.push(format!("outside the requested change: part {k} changed"));
        }
    }
    let structural_delete = scope
        .steps
        .iter()
        .any(|s| matches!(s, super::pptx::ops::SlideStep::Delete { .. }));
    let pruned_shapes = !scope.shapes.is_empty();
    for k in &r.parts_removed {
        if !(structural_delete || pruned_shapes) {
            p.push(format!("outside the requested change: part {k} removed"));
        } else if ra.contains(k) {
            p.push(format!("part {k} removed but still referenced"));
        }
    }

    // New slides: a valid layout, unique shape ids.
    for (id, part) in &sa {
        if ids_o.contains(id) {
            continue;
        }
        if !scope.new_slides.contains(id) {
            p.push(format!("slide {id} appeared without being requested"));
        }
        let layout_ok = rels(out, part)
            .iter()
            .any(|r| r.kind == "slideLayout" && out.contains_key(&r.target));
        if !layout_ok {
            p.push(format!("new slide {id} has no valid layout"));
        }
        if let Some((sh, _)) = out.get(part).and_then(|b| split_slide(b, &[])) {
            let mut seen = BTreeSet::new();
            for (sid, _) in sh {
                if !seen.insert(sid) {
                    p.push(format!("new slide {id}: duplicate shape id {sid}"));
                }
            }
        }
    }

    // Chart caches vs embedded workbooks for rewritten and new charts.
    let charts: BTreeSet<String> = scope
        .charts
        .iter()
        .cloned()
        .chain(
            r.parts_added
                .iter()
                .filter(|k| k.starts_with("ppt/charts/chart") && k.ends_with(".xml"))
                .cloned(),
        )
        .collect();
    for c in charts {
        let pre = if orig.contains_key(&c) {
            chart_consistency(orig, &c)
        } else {
            vec![]
        };
        p.extend(
            chart_consistency(out, &c)
                .into_iter()
                .filter(|i| !pre.contains(i)),
        );
    }

    if p.len() > MAX_PROBLEMS {
        let n = p.len() - MAX_PROBLEMS;
        p.truncate(MAX_PROBLEMS);
        p.push(format!("… {n} more"));
    }
    r.ok = r.problems.is_empty();
    r
}

fn cell_text(d: &Data) -> Option<String> {
    match d {
        Data::Empty => None,
        Data::String(s) => Some(s.clone()),
        Data::Float(f) => Some(crate::xlsx::fmt_num(*f)),
        Data::Int(i) => Some(i.to_string()),
        Data::Bool(b) => Some(if *b { "1".into() } else { "0".into() }),
        other => Some(other.to_string()),
    }
}

/// Every `c:f` range of the chart must hold, in its embedded workbook, the values of its
/// cache (numbers compared numerically).
pub fn chart_consistency(parts: &Parts, chart: &str) -> Vec<String> {
    let mut out = vec![];
    let Some(cd) = parts.get(chart).and_then(|b| xml::parse(b).ok()) else {
        return vec![format!("chart {chart} unreadable")];
    };
    let Some(emb) = rels(parts, chart)
        .into_iter()
        .find(|r| r.kind == "package" && !r.external)
        .map(|r| r.target)
    else {
        return out;
    };
    let Some(bytes) = parts.get(&emb) else {
        return vec![format!("chart {chart}: embedded workbook {emb} missing")];
    };
    let mut wb: Xlsx<_> = match open_workbook_from_rs(Cursor::new(bytes.clone())) {
        Ok(w) => w,
        Err(e) => {
            return vec![format!(
                "chart {chart}: embedded workbook does not open: {e}"
            )]
        }
    };
    let mut sheets: BTreeMap<String, calamine::Range<Data>> = BTreeMap::new();
    for e in cd.root.find_all("f") {
        let f = e.text();
        let Some((s, rng)) = f.rsplit_once('!') else {
            continue;
        };
        let sheet = s.trim_matches('\'').replace("''", "'");
        let Ok((a, b)) = parse_range(rng) else {
            continue;
        };
        if !sheets.contains_key(&sheet) {
            match wb.worksheet_range(&sheet) {
                Ok(r) => {
                    sheets.insert(sheet.clone(), r);
                }
                Err(e) => {
                    out.push(format!(
                        "chart {chart}: sheet '{sheet}' of the embedded workbook: {e}"
                    ));
                    continue;
                }
            }
        }
        let range = &sheets[&sheet];
        let get = |row: u32, col: u32| range.get_value((row, col)).and_then(cell_text);
        let cells: Vec<Option<String>> = (a.row..=b.row)
            .flat_map(|r| (a.col..=b.col).map(move |c| (r, c)))
            .map(|(r, c)| get(r, c))
            .collect();
        // The cache is the sibling of this c:f.
        let cache = find_cache_for(&cd.root, &f);
        let Some(cache) = cache else { continue };
        for (i, want) in cache.iter().enumerate() {
            let got = cells.get(i).cloned().flatten();
            let same = match (want, &got) {
                (None, None) => true,
                (Some(w), Some(g)) => {
                    w == g
                        || w.parse::<f64>()
                            .ok()
                            .zip(g.parse::<f64>().ok())
                            .is_some_and(|(x, y)| (x - y).abs() <= 1e-9 * x.abs().max(1.0))
                }
                (None, Some(g)) => g.trim().is_empty(),
                (Some(w), None) => w.is_empty(),
            };
            if !same {
                out.push(format!("chart {chart}: {f} point {} is {want:?} in the chart but {got:?} in the embedded workbook", i + 1));
                break;
            }
        }
        if cache.len() != cells.len() {
            out.push(format!(
                "chart {chart}: {f} covers {} cells but the cache has {} points",
                cells.len(),
                cache.len()
            ));
        }
    }
    out
}

fn find_cache_for(root: &El, f: &str) -> Option<Vec<Option<String>>> {
    let mut found = None;
    root.walk(&mut |e| {
        if found.is_some() || !e.local().ends_with("Ref") || e.local() == "multiLvlStrRef" {
            return;
        }
        if e.child("f").map(|x| x.text()).as_deref() != Some(f) {
            return;
        }
        if let Some(c) = e.els().find(|c| c.local().ends_with("Cache")) {
            let n: usize = c
                .child("ptCount")
                .and_then(|p| p.get("val"))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let mut v = vec![None; n.min(100_000)];
            for pt in c.els().filter(|x| x.local() == "pt") {
                let i: usize = pt
                    .get("idx")
                    .and_then(|x| x.parse().ok())
                    .unwrap_or(usize::MAX);
                if i < v.len() {
                    v[i] = pt.child("v").map(|x| x.text());
                }
            }
            found = Some(v);
        }
    });
    found
}
