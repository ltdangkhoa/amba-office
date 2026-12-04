//! pptx expectations + slide-level fidelity diff (masters/layouts/themes compared canonically).

use std::collections::BTreeMap;

use serde_json::Value;

use super::{pptx_deck, TaskResult};
use crate::verifier::model_doc::{self, SlideModel};

type Parts = BTreeMap<String, Vec<u8>>;

pub(super) fn verify_pptx(orig: &Parts, out: &Parts, spec: &Value, r: &mut TaskResult) {
    let o = match model_doc::load_pptx(orig) {
        Ok(m) => m,
        Err(e) => {
            r.notes
                .push(format!("original does not load as a deck model: {e}"));
            return;
        }
    };
    let a = match model_doc::load_pptx(out) {
        Ok(m) => m,
        Err(e) => {
            r.expectation_failures.push(format!("does not open: {e}"));
            return;
        }
    };
    let ex = &spec["expect"];
    let mut expected = o.slides.clone();
    if let Some(rr) = ex.get("replace_runs") {
        let si = rr["slide"].as_u64().unwrap() as usize;
        let ph = rr["ph"].as_str().unwrap();
        let texts: Vec<String> = rr["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let got: Option<Vec<String>> = a
            .slides
            .get(si)
            .and_then(|s| s.shapes.iter().find(|s| s.ph == ph))
            .and_then(|s| s.paras.first())
            .map(|p| p.iter().map(|r| r.1.clone()).collect());
        if got.as_ref() != Some(&texts) {
            r.expectation_failures.push(format!(
                "slide {} {ph}: runs {got:?} expected {texts:?}",
                si + 1
            ));
        }
        if let Some(sh) = expected
            .get_mut(si)
            .and_then(|s| s.shapes.iter_mut().find(|s| s.ph == ph))
        {
            for (run, t) in sh.paras[0].iter_mut().zip(&texts) {
                run.1 = t.clone();
            }
        }
    }
    let mut edits = pptx_deck::Edits::default();
    pptx_deck::text_edits(&o, ex, &mut edits, r);
    pptx_deck::chart_edits(&o, ex, &mut expected, &mut edits, r);
    pptx_deck::notes_edits(&o, ex, &mut expected, &mut edits, r);
    let strict = ex["no_empty_placeholders"].as_bool() == Some(true);
    let seq = pptx_deck::sequence(&o, ex);
    for (i, entry) in seq.iter().enumerate() {
        let got = a.slides.get(i);
        match entry {
            pptx_deck::Entry::New(want) => match got {
                Some(g) => pptx_deck::check_new_slide(i + 1, g, want, strict, r),
                None => r
                    .expectation_failures
                    .push(format!("slide {} missing", i + 1)),
            },
            pptx_deck::Entry::From(k) => {
                let Some(base) = expected.get(*k) else {
                    r.expectation_failures.push(format!(
                        "task spec: deck refers to original slide {k} (deck has {})",
                        expected.len()
                    ));
                    continue;
                };
                let mut e = base.clone();
                match got {
                    None => r.fidelity_diffs.push(format!("slide {} missing", i + 1)),
                    // With an explicit `deck`, the slide order itself is the request.
                    Some(g)
                        if ex.get("deck").is_some()
                            && pptx_deck::signature(g) != pptx_deck::signature(&e) =>
                    {
                        r.expectation_failures.push(format!(
                            "slide {}: expected original slide {} ({})",
                            i + 1,
                            k + 1,
                            pptx_deck::label(&e)
                        ));
                    }
                    Some(g) => {
                        pptx_deck::settle(*k, &mut e, g, out, &edits, i + 1, r);
                        if g != &e {
                            r.fidelity_diffs.push(format!(
                                "slide {}: {}",
                                i + 1,
                                slide_diff(&e, g)
                            ));
                        }
                    }
                }
            }
        }
    }
    if a.slides.len() != seq.len() {
        r.fidelity_diffs.push(format!(
            "slide count {} expected {}",
            a.slides.len(),
            seq.len()
        ));
    }
    pptx_deck::global_checks(&o, &a, ex, r);
    if o.size != a.size {
        r.fidelity_diffs
            .push(format!("slide size {} -> {}", o.size, a.size));
    }
    for (k, v) in &o.masters_layouts {
        match a.masters_layouts.get(k) {
            Some(x) if x == v => {}
            Some(_) => r.fidelity_diffs.push(format!("{k} semantically changed")),
            None => r.fidelity_diffs.push(format!("{k} removed")),
        }
    }
}

fn slide_diff(e: &SlideModel, g: &SlideModel) -> String {
    let mut w = vec![];
    if g.layout != e.layout || g.layout_part != e.layout_part {
        w.push(format!("layout {} -> {}", e.layout, g.layout));
    }
    if g.notes != e.notes {
        w.push("notes".into());
    }
    let texts = |s: &model_doc::Shape| {
        s.paras
            .iter()
            .map(|p| p.iter().map(|r| r.1.clone()).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    for (x, y) in e.shapes.iter().zip(g.shapes.iter()) {
        if x != y {
            w.push(format!(
                "shape '{}' changed{}",
                x.name,
                if texts(x) == texts(y) {
                    " (formatting)"
                } else {
                    " (text)"
                }
            ));
        }
    }
    if e.shapes.len() != g.shapes.len() {
        w.push(format!(
            "shape count {} -> {}",
            e.shapes.len(),
            g.shapes.len()
        ));
    }
    w.join(", ")
}
