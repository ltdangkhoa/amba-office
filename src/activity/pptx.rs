//! pptx intent (from the op batch) and applied targets (from the gate's [`DeckScope`]).

use serde_json::Value;

use super::{clip, FileKind, ShapeRef, SummaryKey as K, Target, TargetSet};
use crate::opc::EResult;
use crate::pptx::ops::{DeckScope, Op, SlideStep};
use crate::pptx::shapes::ShapeSel;
use crate::pptx::Deck;

fn t(key: K) -> Target {
    Target::new(FileKind::Pptx, key)
}

fn on(mut tg: Target, slide: usize, shape: Option<&ShapeSel>) -> Target {
    tg.slides = vec![slide as u32];
    if let Some(s) = shape.filter(|s| !s.is_empty()) {
        tg.shapes = vec![ShapeRef {
            id: s.shape_id,
            name: s.shape_name.clone(),
            placeholder: s.placeholder.clone(),
            placeholder_idx: s.placeholder_idx,
        }];
    }
    tg
}

#[derive(Default)]
struct Run {
    out: Vec<Target>,
}

impl Run {
    /// Renumbers earlier slide targets with `f` (`None`: the slide is gone).
    fn remap(&mut self, f: impl Fn(u32) -> Option<u32>) {
        self.out.retain_mut(|tg| {
            if tg.slides.is_empty() {
                return true;
            }
            tg.slides = tg.slides.iter().filter_map(|&s| f(s)).collect();
            !tg.slides.is_empty()
        });
    }

    fn insert(&mut self, at: u32) {
        self.remap(|s| Some(if s >= at { s + 1 } else { s }));
    }

    fn delete(&mut self, gone: u32) {
        self.remap(|s| match s.cmp(&gone) {
            std::cmp::Ordering::Less => Some(s),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(s - 1),
        });
    }

    fn mv(&mut self, from: u32, to: u32) {
        self.remap(|s| {
            if s == from {
                return Some(to);
            }
            let s = if s > from { s - 1 } else { s };
            Some(if s >= to { s + 1 } else { s })
        });
    }
}

/// Where a pptx op batch will land: slide numbers (as in the deck after the batch) and the
/// shapes the ops name. A slide appended at the end has no number until the write; it is
/// reported with `slides: []` and `position: "end"`.
pub fn intent_pptx(ops: &[Op]) -> TargetSet {
    let mut run = Run::default();
    for op in ops {
        let tg = intent_one(&mut run, op);
        run.out.push(tg);
    }
    let mut set = TargetSet {
        targets: run.out,
        collapsed: false,
    };
    set.normalize();
    set
}

fn opt(tg: Target, k: &str, v: Option<impl Into<Value>>) -> Target {
    match v {
        Some(v) => tg.arg(k, v),
        None => tg,
    }
}

fn intent_one(run: &mut Run, op: &Op) -> Target {
    match op {
        Op::SetText { slide, shape, .. } => on(t(K::SetText), *slide, Some(shape)),
        Op::ReplaceText {
            slide,
            shape,
            find,
            replace,
            all,
            include_notes,
        } => {
            let mut tg = t(K::ReplaceText)
                .arg("find", clip(find))
                .arg("replace", clip(replace))
                .arg("all", *all);
            if *include_notes {
                tg = tg.arg("includeNotes", true);
            }
            match slide {
                Some(s) => on(tg, *s, Some(shape)),
                None => tg,
            }
        }
        Op::SetNotes { slide, .. } => on(t(K::SetNotes), *slide, None),
        Op::AddSlide {
            layout,
            position,
            title,
            ..
        } => {
            let mut tg = t(K::AddSlide).arg("layout", layout.clone());
            if let Some(ti) = title {
                tg = tg.arg("title", clip(ti));
            }
            match position {
                Some(p) => {
                    let p = (*p).max(1) as u32;
                    run.insert(p);
                    tg.slides = vec![p];
                    tg
                }
                None => tg.arg("position", "end"),
            }
        }
        Op::DuplicateSlide { slide, position } => {
            let p = position.unwrap_or(slide + 1).max(1) as u32;
            run.insert(p);
            let mut tg = t(K::DuplicateSlide).arg("from", *slide);
            tg.slides = vec![p];
            tg
        }
        Op::DeleteSlide { slide } => {
            run.delete(*slide as u32);
            on(t(K::DeleteSlide), *slide, None)
        }
        Op::MoveSlide { slide, to } => {
            let (from, to) = (*slide as u32, (*to).max(1) as u32);
            run.mv(from, to);
            on(
                t(K::MoveSlide).arg("from", from).arg("to", to),
                to as usize,
                None,
            )
        }
        Op::DeleteShape { slide, shape } => on(t(K::DeleteShape), *slide, Some(shape)),
        Op::ChangeLayout { slide, layout, .. } => on(
            t(K::ChangeLayout).arg("layout", layout.clone()),
            *slide,
            None,
        ),
        Op::DuplicateShape { slide, shape, .. }
        | Op::SetShapeOrder { slide, shape, .. }
        | Op::SetShapeXfrm { slide, shape, .. } => {
            on(t(K::ChangedShapes).arg("n", 1), *slide, Some(shape))
        }
        Op::PasteShapes {
            slide, shape_ids, ..
        } => on(t(K::ChangedShapes).arg("n", shape_ids.len()), *slide, None),
        Op::SetTable {
            slide,
            shape,
            table,
            rows,
            ..
        } => on(
            opt(t(K::EditTable), "table", *table).arg("rows", rows.len()),
            *slide,
            Some(shape),
        ),
        Op::AddTableRows {
            slide,
            shape,
            table,
            rows,
            after,
            ..
        } => {
            let tg =
                opt(opt(t(K::AddTableRows), "table", *table), "after", *after).arg("n", rows.len());
            on(tg, *slide, Some(shape))
        }
        Op::DeleteTableRows {
            slide,
            shape,
            table,
            from,
            count,
        } => {
            let tg = opt(t(K::DeleteTableRows), "table", *table)
                .arg("from", *from)
                .arg("n", *count);
            on(tg, *slide, Some(shape))
        }
        Op::AddTableColumns {
            slide,
            shape,
            table,
            ..
        }
        | Op::DeleteTableColumns {
            slide,
            shape,
            table,
            ..
        } => on(opt(t(K::EditTable), "table", *table), *slide, Some(shape)),
        Op::AddTable { slide, rows, .. } => on(
            t(K::Table).arg("action", "add").arg("rows", rows.len()),
            *slide,
            None,
        ),
        Op::SetChartData {
            slide,
            shape,
            chart,
            ..
        } => on(opt(t(K::ChartData), "chart", *chart), *slide, Some(shape)),
        Op::SetDataLabels {
            slide,
            shape,
            chart,
            ..
        } => on(opt(t(K::ChartLabels), "chart", *chart), *slide, Some(shape)),
        Op::AddChart {
            slide, kind, title, ..
        } => {
            let tg = t(K::Chart).arg("type", kind.clone());
            on(opt(tg, "title", title.as_deref().map(clip)), *slide, None)
        }
        Op::SetPicture {
            slide,
            shape,
            image,
            ..
        } => on(
            t(K::Picture)
                .arg("action", "replace")
                .arg("image", image.clone()),
            *slide,
            Some(shape),
        ),
        Op::AddPicture {
            slide, image, name, ..
        } => {
            let tg = t(K::Picture)
                .arg("action", "add")
                .arg("image", image.clone());
            on(opt(tg, "name", name.clone()), *slide, None)
        }
    }
}

/// The slide ids (`p:sldId/@id`) of a deck in slide order, for [`applied_pptx`]. Parses the
/// bytes in memory; reads no file.
pub fn pptx_slide_ids(bytes: &[u8]) -> EResult<Vec<u32>> {
    let mut deck = Deck::open(bytes.to_vec())?;
    Ok(deck.slides()?.into_iter().map(|s| s.id).collect())
}

/// Where a pptx edit landed, from the [`DeckScope`] the engine filled for the gate and the
/// slide ids of the written deck in order ([`pptx_slide_ids`] of the output bytes).
///
/// Added slides, changed shapes (by id) and notes per slide, deleted slides (with their id,
/// no number: they are gone) and moved slides. Rewritten chart parts are not listed apart:
/// the chart's frame is among the slide's changed shapes.
pub fn applied_pptx(scope: &DeckScope, slide_ids_after: &[u32]) -> TargetSet {
    let pos = |id: u32| {
        slide_ids_after
            .iter()
            .position(|&x| x == id)
            .map(|i| i as u32 + 1)
    };
    let mut out: Vec<Target> = vec![];
    for step in &scope.steps {
        match step {
            SlideStep::Insert { id, .. } => {
                let mut tg = t(K::AddSlide);
                tg.slides = pos(*id).into_iter().collect();
                out.push(tg);
            }
            SlideStep::Delete { id } => out.push(t(K::DeleteSlide).arg("id", *id)),
            SlideStep::Move { id, .. } => {
                let mut tg = t(K::MoveSlide);
                tg.slides = pos(*id).into_iter().collect();
                out.push(tg);
            }
        }
    }
    for (slide, ids) in &scope.shapes {
        if scope.new_slides.contains(slide) || ids.is_empty() {
            continue;
        }
        let Some(p) = pos(*slide) else { continue };
        let mut tg = t(K::ChangedShapes).arg("n", ids.len());
        tg.slides = vec![p];
        tg.shapes = ids
            .iter()
            .map(|&id| ShapeRef {
                id: Some(id),
                ..Default::default()
            })
            .collect();
        out.push(tg);
    }
    for slide in &scope.notes {
        if let Some(p) = pos(*slide) {
            let mut tg = t(K::SetNotes);
            tg.slides = vec![p];
            out.push(tg);
        }
    }
    let mut set = TargetSet {
        targets: out,
        collapsed: false,
    };
    set.normalize();
    set
}
