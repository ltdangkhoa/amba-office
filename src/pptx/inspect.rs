//! `presentation_inspect`: a bounded structural summary of a deck — slides with their
//! layout, shapes (stable ids, kind, placeholder, text, tables, chart series, pictures),
//! notes; layouts with their placeholders — everything `presentation_edit` ops address.

use serde_json::{json, Value};

use super::shapes::{self, placeholder, sp_tree, SHAPE_KINDS};
use super::{chart, chart_data, table, text, Deck, EResult};

const MAX_SLIDES: usize = 200;
const MAX_TEXT: usize = 400;
const MAX_PARAS: usize = 40;
const MAX_POINTS: usize = 60;
const MAX_TABLE_ROWS: usize = 30;

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

fn shape_json(deck: &mut Deck, slide_part: &str, e: &crate::verifier::xml::El) -> EResult<Value> {
    let mut v = json!({
        "id": shapes::shape_id(e).unwrap_or(0),
        "name": shapes::shape_name(e),
        "kind": shapes::kind(e),
    });
    if let Some((t, idx)) = placeholder(e) {
        v["placeholder"] = json!({ "type": t, "idx": idx });
    }
    if let Some((x, y, cx, cy)) = shapes::xfrm(e) {
        v["frame"] = json!({ "x": x, "y": y, "cx": cx, "cy": cy });
    }
    if let Some(tx) = e.child("txBody") {
        let paras = text::paragraphs(tx);
        if paras.iter().any(|p| !p.is_empty()) {
            v["text"] = json!(paras
                .iter()
                .take(MAX_PARAS)
                .map(|p| clip(p, MAX_TEXT))
                .collect::<Vec<_>>());
        } else {
            v["empty"] = json!(true);
        }
    }
    match shapes::kind(e) {
        "table" => {
            if let Some(t) = table::tbl(e) {
                let cells = table::texts(t);
                v["table"] = json!({
                    "rows": cells.len(),
                    "cols": table::grid_cols(t),
                    "cells": cells.iter().take(MAX_TABLE_ROWS).map(|r| r.iter().map(|c| clip(c, 80)).collect::<Vec<_>>()).collect::<Vec<_>>(),
                });
            }
        }
        "chart" => {
            if let Ok(part) = chart_data::chart_part(deck, slide_part, e) {
                let d = chart::read(&deck.doc(&part)?.root);
                let emb = chart_data::embedding(deck, &part)?;
                v["chart"] = json!({
                    "part": part,
                    "types": d.types,
                    "title": d.title,
                    "embedded_workbook": emb.is_some(),
                    "editable": d.types.iter().all(|t| chart::EDITABLE.contains(&t.as_str())),
                    "series": d.series.iter().map(|s| json!({
                        "name": s.name,
                        "categories": s.categories.iter().take(MAX_POINTS).collect::<Vec<_>>(),
                        "values": s.values.iter().take(MAX_POINTS).collect::<Vec<_>>(),
                        "range": s.values_ref,
                    })).collect::<Vec<_>>(),
                });
            }
        }
        "picture" => {
            if let Some(d) = e
                .child("nvPicPr")
                .and_then(|n| n.child("cNvPr"))
                .and_then(|c| c.get("descr"))
            {
                v["description"] = json!(clip(d, 200));
            }
        }
        "group" => {
            let kids: Vec<Value> = e
                .els()
                .filter(|c| SHAPE_KINDS.contains(&c.local()))
                .map(|c| {
                    let t = c.child("txBody").map(|tx| text::paragraphs(tx).join(" / ")).unwrap_or_default();
                    json!({ "id": shapes::shape_id(c).unwrap_or(0), "kind": shapes::kind(c), "text": clip(&t, MAX_TEXT) })
                })
                .collect();
            v["members"] = json!(kids);
        }
        _ => {}
    }
    Ok(v)
}

impl Deck {
    /// JSON overview of the deck for the model: slide size (EMU), slides (at most 200) with
    /// their layout, shapes (id, kind, text, frame, table and chart data), notes, and the layouts
    /// with their placeholders. `only`: report just this 1-based slide.
    pub fn inspect(&mut self, only: Option<usize>) -> EResult<Value> {
        let layouts = self.layouts()?;
        let slides = self.slides()?;
        let (cx, cy) = self.slide_size()?;
        let mut out_slides = vec![];
        for s in slides.iter().take(MAX_SLIDES) {
            if only.is_some_and(|n| n != s.number) {
                continue;
            }
            if s.part.is_empty() || !self.has_part(&s.part) {
                out_slides.push(json!({ "number": s.number, "error": "slide part missing" }));
                continue;
            }
            let lpart = self.rel_target(&s.part, "slideLayout")?;
            let layout = layouts.iter().find(|l| Some(&l.part) == lpart.as_ref());
            let root = self.doc(&s.part)?.root.clone();
            let mut shapes_out = vec![];
            for e in sp_tree(&root)?
                .els()
                .filter(|e| SHAPE_KINDS.contains(&e.local()))
            {
                shapes_out.push(shape_json(self, &s.part, e)?);
            }
            let mut v = json!({
                "number": s.number,
                "slide_id": s.id,
                "layout": layout.map(|l| l.name.clone()),
                "layout_number": layout.map(|l| l.number),
                "shapes": shapes_out,
            });
            if root.get("show") == Some("0") {
                v["hidden"] = json!(true);
            }
            if let Some(n) = self.rel_target(&s.part, "notesSlide")? {
                let nroot = self.doc(&n)?.root.clone();
                let notes: Vec<String> = sp_tree(&nroot)?
                    .els()
                    .filter(|e| placeholder(e).is_some_and(|(t, _)| t == "body"))
                    .filter_map(|e| e.child("txBody").map(|t| text::paragraphs(t).join("\n")))
                    .collect();
                v["notes"] = json!(clip(&notes.join("\n"), 2000));
            }
            out_slides.push(v);
        }
        let mut layouts_out = vec![];
        for l in &layouts {
            let root = self.doc(&l.part)?.root.clone();
            let phs: Vec<Value> = sp_tree(&root)?
                .els()
                .filter_map(|e| {
                    placeholder(e).map(
                        |(t, idx)| json!({ "type": t, "idx": idx, "name": shapes::shape_name(e) }),
                    )
                })
                .collect();
            layouts_out.push(json!({ "number": l.number, "name": l.name, "master": l.master, "placeholders": phs }));
        }
        let main = self.main.clone();
        let template = self.content_type_of(&main)?.as_deref() == Some(super::CT_TEMPLATE_MAIN);
        Ok(json!({
            "slide_count": slides.len(),
            "slide_size": { "cx": cx, "cy": cy },
            "template": template,
            "masters": self.masters()?.len(),
            "notes_master": self.rel_target(&main, "notesMaster")?.is_some(),
            "slides": out_slides,
            "slides_truncated": slides.len() > MAX_SLIDES,
            "layouts": layouts_out,
        }))
    }
}
