//! The empty text placeholders of a slide (F-p3-placeholders): the data the view needs to draw
//! "click to add title" prompts and to type into them. Drawn nowhere in the display list, so a
//! prompt never reaches the PDF export or a thumbnail.

use crate::verifier::xml::El;

use super::style::{Levels, RunProps};
use super::text::{body_text, TextCtx};
use super::walk::{find_ph, own_xfrm, ph_class, Layer, Map, Walker};
use super::{SlidePlaceholder, SlideTextLook};
use crate::display::Rect;
use crate::pptx::shapes::{placeholder, shape_id, type_matches};

/// Placeholder types a person types text into.
fn text_type(t: &str) -> bool {
    matches!(t, "title" | "ctrTitle" | "subTitle" | "body" | "obj")
}

fn ph_of(e: &El) -> Option<&El> {
    e.child("nvSpPr")?.child("nvPr")?.child("ph")
}

/// The slide's own shape holds text (a field counts: slide numbers and dates are content).
fn has_text(e: &El) -> bool {
    e.child("txBody").is_some_and(|tx| {
        tx.find_all("t").iter().any(|t| !t.text().is_empty()) || !tx.find_all("fld").is_empty()
    })
}

fn role(ty: &str) -> &'static str {
    match ty {
        "title" | "ctrTitle" => "title",
        "subTitle" => "subtitle",
        _ => "body",
    }
}

/// The layout's own prompt: its text, when its `p:ph` says it is custom.
fn prompt_of(layout_ph: Option<&El>) -> Option<String> {
    let l = layout_ph?;
    if !matches!(ph_of(l)?.get("custPrompt"), Some("1" | "true")) {
        return None;
    }
    let t = body_text(l.child("txBody")?).join(" ");
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_string())
}

impl Walker<'_, '_> {
    /// How text on the first level of a placeholder of type `ty` is written.
    fn first_level(&self, ty: &str, layout_ph: Option<&El>, master_ph: Option<&El>) -> RunProps {
        let i = match ph_class(ty) {
            "title" => 0,
            "body" => 1,
            _ => 2,
        };
        let mut levels: Levels = self.src.defaults.clone();
        levels.merge(&self.src.tx_styles[i]);
        for src in [master_ph, layout_ph].into_iter().flatten() {
            levels.merge_el(src.child("txBody").and_then(|t| t.child("lstStyle")));
        }
        levels.0[0].def_run.clone()
    }

    fn look_of(&self, first: &RunProps) -> Option<SlideTextLook> {
        let ctx = TextCtx {
            fonts: self.fonts,
            colors: &self.colors,
            slide_number: self.index + 1,
            lines: false,
        };
        ctx.look(first)
    }

    /// The empty text placeholders of `slide`: its own shapes without text, then the layout's
    /// placeholders it has no shape for (date, footer, slide number and header excluded).
    pub(crate) fn empty_placeholders(&self, slide: &El) -> Vec<SlidePlaceholder> {
        let Some(tree) = slide.child("cSld").and_then(|c| c.child("spTree")) else {
            return vec![];
        };
        let mut out = vec![];
        let mut slide_phs: Vec<(String, u32)> = vec![];
        for e in tree.els().filter(|e| e.local() == "sp") {
            let Some((ty, idx)) = placeholder(e) else {
                continue;
            };
            slide_phs.push((ty.clone(), idx));
            if !text_type(&ty) || has_text(e) {
                continue;
            }
            let Some(id) = shape_id(e) else {
                continue;
            };
            let Some((rect, _, _)) = self.bounds(e, Layer::Slide, Map::EMU) else {
                continue;
            };
            let (layout_ph, master_ph) = self.inherited(e, Layer::Slide);
            let first = self.first_level(&ty, layout_ph.as_deref(), master_ph.as_deref());
            out.push(SlidePlaceholder {
                shape: Some(id.to_string()),
                ph_type: ph_of(e)
                    .and_then(|p| p.get("type"))
                    .unwrap_or("")
                    .to_string(),
                idx,
                role: role(&ty).into(),
                rect,
                prompt: prompt_of(layout_ph.as_deref()),
                size: first.size,
                look: self.look_of(&first),
            });
        }
        let Some(layout) = self.src.layout.as_deref() else {
            return out;
        };
        let Some(ltree) = layout.child("cSld").and_then(|c| c.child("spTree")) else {
            return out;
        };
        for l in ltree.els().filter(|e| e.local() == "sp") {
            let Some((ty, idx)) = placeholder(l) else {
                continue;
            };
            let ph_type = ph_of(l).and_then(|p| p.get("type"));
            let typed = ph_type.unwrap_or("obj");
            if !text_type(typed) {
                continue;
            }
            let made = slide_phs.iter().any(|(st, si)| {
                if idx != 0 {
                    *si == idx
                } else {
                    *si == 0 && (type_matches(&ty, st) || type_matches(st, &ty))
                }
            });
            if made {
                continue;
            }
            let master_ph = find_ph(&self.src.master, &ty, 0, false);
            let Some(x) = own_xfrm(l).or_else(|| master_ph.and_then(own_xfrm)) else {
                continue;
            };
            let rect: Rect = Map::EMU.rect(x.off.0, x.off.1, x.ext.0, x.ext.1);
            let first = self.first_level(typed, Some(l), master_ph);
            out.push(SlidePlaceholder {
                shape: None,
                ph_type: ph_type.unwrap_or("").to_string(),
                idx,
                role: role(typed).into(),
                rect,
                prompt: prompt_of(Some(l)),
                size: first.size,
                look: self.look_of(&first),
            });
        }
        out
    }
}
