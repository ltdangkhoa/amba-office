//! pptx part-level patch engine (engine A). [`Deck`] owns the package through the
//! shared OPC part store ([`Parts`]); only the parts an operation changes are re-serialised.
//!
//! Submodules: `shapes` (shape tree, selectors, placeholders), `text` (text bodies with
//! run-property preservation), `slides` (add from layout, duplicate, delete, move, notes),
//! `table` (`a:tbl`), `chart` / `chart_data` / `chart_new` / `chart_labels` (native charts,
//! their embedded workbooks through the xlsx engine, data labels), `media` (pictures, de-duplicated by hash),
//! `ops` (the JSON op batch of `presentation_edit` and its declared scope), `inspect`.

pub mod apply;
pub mod chart;
mod chart_data;
pub mod chart_labels;
mod chart_new;
mod dup_shape;
pub mod format_edit;
pub mod inspect;
mod layout;
pub mod level_edit;
pub mod media;
pub mod neutral;
pub mod new_text;
mod notes_edit;
pub mod ops;
pub mod para_atoms;
pub mod para_edit;
pub mod shape_states;
pub mod shapes;
pub mod slides;
pub mod step_diff;
pub mod step_undo;
pub mod table;
pub mod table_grid;
pub mod text;
pub mod timing;
pub mod xfrm;
mod z_order;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};

use crate::verifier::xml::El;
use crate::zip_limits::Limits;

use super::opc::{rid_attr, EResult, Parts};

/// PresentationML main namespace (`p:`).
pub const NS_P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
/// DrawingML main namespace (`a:`).
pub const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// DrawingML chart namespace (`c:`).
pub const NS_C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
/// Content type of a slide part.
pub const CT_SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";
/// Content type of a notes slide part.
pub const CT_NOTES: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml";
/// Content type of a chart part.
pub const CT_CHART: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
/// Content type of an embedded `.xlsx` workbook.
pub const CT_XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
/// Content type of a `.pptx` presentation main part.
pub const CT_PRES_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml";
/// Content type of a `.potx` template main part.
pub const CT_TEMPLATE_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml";
/// Content type of a `.pptm` macro-enabled presentation main part.
pub const CT_MACRO_MAIN: &str = "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml";

/// A slide in presentation order.
#[derive(Clone, Debug)]
pub struct SlideInfo {
    /// 1-based position.
    pub number: usize,
    /// `p:sldId/@id` — stable for the whole batch.
    pub id: u32,
    /// Relationship id from the presentation part to the slide.
    pub rid: String,
    /// Package path of the slide part, e.g. `ppt/slides/slide1.xml` (empty when unresolved).
    pub part: String,
}

/// A slide layout, numbered across all masters in master order.
#[derive(Clone, Debug)]
pub struct LayoutInfo {
    /// 1-based layout number across all masters.
    pub number: usize,
    /// Layout name (`p:cSld/@name`).
    pub name: String,
    /// `p:sldLayout/@type` (`title`, `obj`, `twoObj`, `secHead`, `titleOnly`, `blank`, `cust`, …).
    pub kind: String,
    /// Package path of the layout part.
    pub part: String,
    /// 1-based number of its slide master.
    pub master: usize,
    /// Package path of the slide master part.
    pub master_part: String,
}

/// An open deck: the package parts plus batch state. Derefs to [`Parts`] for part access.
/// Open with [`Deck::open`], edit, then [`Deck::save`].
pub struct Deck {
    parts: Parts,
    /// The presentation part (normally `ppt/presentation.xml`).
    pub main: String,
    /// Slide parts created by this batch: placeholders still empty at save are removed,
    /// so the deck never shows "Click to add text".
    pub(crate) created: BTreeSet<String>,
    /// Highest slide id seen in this batch: ids of deleted slides are never reused.
    pub(crate) max_slide_id: u32,
    /// Every slide id the batch has seen (for decks whose ids reach the maximum).
    pub(crate) seen_slide_ids: BTreeSet<u32>,
    /// Highest id of a shape this batch took off a slide, by the slide's part: the next shape
    /// there gets another one.
    spent_shape_ids: BTreeMap<String, u32>,
}

impl Deref for Deck {
    type Target = Parts;
    fn deref(&self) -> &Parts {
        &self.parts
    }
}

impl DerefMut for Deck {
    fn deref_mut(&mut self) -> &mut Parts {
        &mut self.parts
    }
}

/// `p:sldId`-style id attribute (`r:id` under any prefix).
fn sld_rid(e: &El) -> String {
    rid_attr(e).unwrap_or_default()
}

impl Deck {
    /// Opens a `.pptx`/`.pptm`/`.potx` package from its bytes; errors when it is not a
    /// PowerPoint deck or it is over the default [`Limits`].
    pub fn open(bytes: Vec<u8>) -> EResult<Self> {
        Self::open_with_limits(bytes, &Limits::default())
    }

    /// [`Deck::open`] with caller-chosen package size limits.
    pub fn open_with_limits(bytes: Vec<u8>, limits: &Limits) -> EResult<Self> {
        let mut parts = Parts::open_with_limits(bytes, limits)?;
        parts.no_name_reuse = true;
        let main = parts
            .rels_of("")?
            .into_iter()
            .find(|r| r.kind == "officeDocument" && !r.external)
            .map(|r| r.target.trim_start_matches('/').to_string())
            .unwrap_or_else(|| "ppt/presentation.xml".into());
        if !parts.has_part(&main) {
            return Err("not a PowerPoint deck (ppt/presentation.xml missing)".into());
        }
        if parts.doc(&main)?.root.local() != "presentation" {
            return Err(format!("{main} is not a presentation part"));
        }
        let mut deck = Self {
            parts,
            main,
            created: BTreeSet::new(),
            max_slide_id: 255,
            seen_slide_ids: BTreeSet::new(),
            spent_shape_ids: BTreeMap::new(),
        };
        deck.seen_slide_ids = deck.slides()?.iter().map(|s| s.id).collect();
        deck.max_slide_id = deck
            .seen_slide_ids
            .iter()
            .max()
            .copied()
            .unwrap_or(255)
            .max(255);
        Ok(deck)
    }

    /// The id a new shape on the slide `part` gets: neither one that is there nor one that was.
    pub(crate) fn next_shape_id(&mut self, part: &str) -> EResult<u32> {
        let spent = self
            .spent_shape_ids
            .get(part)
            .map_or(0, |id| id.saturating_add(1));
        Ok(shapes::next_id(&self.doc(part)?.root).max(spent))
    }

    /// Notes that the shape `id` was taken off the slide `part`.
    pub(crate) fn spend_shape_id(&mut self, part: &str, id: u32) {
        let last = self.spent_shape_ids.entry(part.to_string()).or_default();
        *last = id.max(*last);
    }

    /// Slides in presentation order (`p:sldIdLst`).
    pub fn slides(&mut self) -> EResult<Vec<SlideInfo>> {
        let main = self.main.clone();
        let rels = self.rels_of(&main)?;
        let d = self.doc(&main)?;
        let Some(list) = d.root.child("sldIdLst") else {
            return Ok(vec![]);
        };
        let mut out = vec![];
        for (i, s) in list.els().enumerate() {
            let rid = sld_rid(s);
            let part = rels
                .iter()
                .find(|r| r.id == rid)
                .map(|r| r.target.clone())
                .unwrap_or_default();
            out.push(SlideInfo {
                number: i + 1,
                id: s.get("id").and_then(|v| v.parse().ok()).unwrap_or(0),
                rid,
                part,
            });
        }
        Ok(out)
    }

    /// Slide by 1-based number (current order, after earlier ops of the batch).
    pub fn slide(&mut self, number: usize) -> EResult<SlideInfo> {
        let slides = self.slides()?;
        if number == 0 || number > slides.len() {
            return Err(format!(
                "slide {number} does not exist (the deck has {} slide{})",
                slides.len(),
                if slides.len() == 1 { "" } else { "s" }
            ));
        }
        let s = slides[number - 1].clone();
        if s.part.is_empty() || !self.has_part(&s.part) {
            return Err(format!("slide {number} has no slide part"));
        }
        Ok(s)
    }

    /// Slide by its `p:sldId/@id`; errors when there is none.
    pub fn slide_by_id(&mut self, id: u32) -> EResult<SlideInfo> {
        self.slides()?
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| format!("no slide with id {id}"))
    }

    /// Target of the first relationship of `kind` from `part`.
    pub fn rel_target(&mut self, part: &str, kind: &str) -> EResult<Option<String>> {
        Ok(self
            .rels_of(part)?
            .into_iter()
            .find(|r| r.kind == kind && !r.external)
            .map(|r| r.target))
    }

    /// Package paths of the slide masters, in `p:sldMasterIdLst` order.
    pub fn masters(&mut self) -> EResult<Vec<String>> {
        let main = self.main.clone();
        let rels = self.rels_of(&main)?;
        let d = self.doc(&main)?;
        Ok(d.root
            .child("sldMasterIdLst")
            .map(|l| {
                l.els()
                    .filter_map(|m| {
                        let rid = sld_rid(m);
                        rels.iter().find(|r| r.id == rid).map(|r| r.target.clone())
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Every slide layout, numbered across all masters (master order, then layout order).
    pub fn layouts(&mut self) -> EResult<Vec<LayoutInfo>> {
        let mut out = vec![];
        for (mi, master) in self.masters()?.into_iter().enumerate() {
            let rels = self.rels_of(&master)?;
            let order: Vec<String> = self
                .doc(&master)?
                .root
                .child("sldLayoutIdLst")
                .map(|l| l.els().map(sld_rid).collect())
                .unwrap_or_default();
            for rid in order {
                let Some(r) = rels.iter().find(|r| r.id == rid) else {
                    continue;
                };
                if !self.has_part(&r.target) {
                    continue;
                }
                let root = &self.doc(&r.target)?.root;
                let name = root
                    .child("cSld")
                    .and_then(|c| c.get("name"))
                    .unwrap_or("")
                    .to_string();
                let kind = root.get("type").unwrap_or("cust").to_string();
                out.push(LayoutInfo {
                    number: out.len() + 1,
                    name,
                    kind,
                    part: r.target.clone(),
                    master: mi + 1,
                    master_part: master.clone(),
                });
            }
        }
        Ok(out)
    }

    /// Layout by name (exact, then case/space-insensitive) or 1-based number; `master`
    /// narrows the search to one master. With several masters, the first match wins.
    pub fn layout(
        &mut self,
        sel: &serde_json::Value,
        master: Option<usize>,
    ) -> EResult<LayoutInfo> {
        let all = self.layouts()?;
        let pool: Vec<&LayoutInfo> = all
            .iter()
            .filter(|l| master.is_none_or(|m| l.master == m))
            .collect();
        let names = || {
            pool.iter()
                .map(|l| format!("{} '{}'", l.number, l.name))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if let Some(n) = sel.as_u64() {
            return pool
                .iter()
                .find(|l| l.number as u64 == n)
                .map(|l| (*l).clone())
                .ok_or_else(|| format!("no layout number {n} (layouts: {})", names()));
        }
        let name = sel
            .as_str()
            .ok_or("'layout' must be a layout name or number")?;
        let key = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        pool.iter()
            .find(|l| l.name == name)
            .or_else(|| pool.iter().find(|l| key(&l.name) == key(name)))
            .map(|l| (*l).clone())
            .ok_or_else(|| format!("no layout named '{name}' (layouts: {})", names()))
    }

    /// Slide size (cx, cy) in EMU.
    pub fn slide_size(&mut self) -> EResult<(i64, i64)> {
        let main = self.main.clone();
        let d = self.doc(&main)?;
        let s = d.root.child("sldSz");
        let n = |k: &str, def: i64| {
            s.and_then(|s| s.get(k))
                .and_then(|v| v.parse().ok())
                .unwrap_or(def)
        };
        Ok((n("cx", 12_192_000), n("cy", 6_858_000)))
    }

    /// Converts a template package (`.potx`) to a presentation (`.pptx`) by switching the
    /// main part's content type; masters, layouts and theme stay as they are.
    pub fn convert_template_to_presentation(&mut self) -> EResult<bool> {
        let pn = format!("/{}", self.main);
        let d = self.doc(super::opc::CONTENT_TYPES)?;
        let mut changed = false;
        for e in d.root.els_mut() {
            if e.local() == "Override"
                && e.get("PartName") == Some(pn.as_str())
                && e.get("ContentType") == Some(CT_TEMPLATE_MAIN)
            {
                e.set("ContentType", CT_PRES_MAIN);
                changed = true;
            }
        }
        if changed {
            self.touch(super::opc::CONTENT_TYPES);
        }
        Ok(changed)
    }

    /// Keeps the still-empty placeholders of the slides this batch created, as PowerPoint's
    /// "New Slide" does (a person adds a slide to type in it; an agent fills it at once).
    pub fn keep_empty_placeholders(&mut self) {
        self.created.clear();
    }

    /// Removes still-empty placeholders from slides this batch created and serialises the
    /// package (only changed parts are rewritten).
    pub fn save(mut self) -> EResult<Vec<u8>> {
        for part in std::mem::take(&mut self.created) {
            if self.has_part(&part) {
                shapes::drop_empty_placeholders(&mut self, &part)?;
            }
        }
        self.parts.finish()
    }
}

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod motion_deck;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_chart;
#[cfg(test)]
pub(crate) mod tests_chart_caches;
#[cfg(test)]
mod tests_dup;
#[cfg(test)]
mod tests_layout;
#[cfg(test)]
mod tests_motion;
#[cfg(test)]
mod tests_paste;
#[cfg(test)]
mod tests_slides;
#[cfg(test)]
mod tests_xfrm;
