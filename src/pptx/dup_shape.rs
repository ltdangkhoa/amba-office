//! Duplicates one top-level shape (the owner's ⌘D and "Nhân bản" on a slide): a deep copy with
//! fresh shape ids, nudged down and to the right, placed on top of the z-order. A picture shares
//! its image relationship; a chart gets its own copy of the chart part and its workbook so the
//! two charts stay independent. Placeholders and other graphic frames (SmartArt, embedded
//! objects) are refused. [`copy_shape`] puts the copy on another slide of the deck (paste): the
//! picture's image gets a relationship on the target slide, a chart its own part.

use super::shapes::{self, next_id, placeholder, sp_tree, sp_tree_mut, Found};
use super::{xfrm, Deck, EResult, SlideInfo};
use crate::opc::relative_target;
use crate::verifier::xml::{El, Node};

/// Default nudge of a copy: a quarter inch in EMU.
pub const DEFAULT_OFFSET: i64 = 228_600;

/// What [`duplicate`] added.
pub struct Duplicated {
    /// Id of the new shape.
    pub id: u32,
    /// The chart part copied for a chart, which the batch's scope must declare.
    pub chart: Option<String>,
}

/// Copies the top-level shape at `found` of `slide`, moved by `offset` (EMU; flipped when the
/// copy would leave the slide).
pub fn duplicate(
    deck: &mut Deck,
    slide: &SlideInfo,
    found: &Found,
    offset: (i64, i64),
) -> EResult<Duplicated> {
    copy_shape(deck, slide, found, slide, offset)
}

/// Copies the top-level shape at `found` of slide `src` onto the top of slide `dst` (the same
/// slide or another one of the deck), moved by `offset`.
pub fn copy_shape(
    deck: &mut Deck,
    src: &SlideInfo,
    found: &Found,
    dst: &SlideInfo,
    offset: (i64, i64),
) -> EResult<Duplicated> {
    if found.path.len() != 1 {
        return Err("only a top-level shape can be duplicated".into());
    }
    let slide = src;
    let root = deck.doc(&slide.part)?.root.clone();
    let mut copy = shapes::at(sp_tree(&root)?, &found.path)
        .ok_or("shape vanished")?
        .clone();
    if placeholder(&copy).is_some() {
        return Err("a placeholder cannot be duplicated".into());
    }
    let kind = shapes::kind(&copy);
    if !xfrm::can_place(&copy) || matches!(kind, "smartart" | "object" | "ink") {
        return Err(format!("a {kind} cannot be duplicated"));
    }
    if src.part != dst.part {
        carry_relationships(deck, src, dst, &mut copy)?;
    }
    let dst_root = deck.doc(&dst.part)?.root.clone();
    let mut next = next_id(&dst_root);
    copy.walk_mut(&mut |e| {
        if e.local() == "cNvPr" {
            e.set("id", &next.to_string());
            next += 1;
        }
    });
    let id = shapes::shape_id(&copy).ok_or("shape has no id")?;
    let mut chart = None;
    if kind == "chart" {
        let attr = format!("{}:id", deck.r_prefix(&slide.part)?);
        let rid = copy
            .find_all("chart")
            .first()
            .and_then(|c| c.get(&attr).map(String::from))
            .ok_or("the chart has no relationship")?;
        let src = deck
            .rels_of(&slide.part)?
            .into_iter()
            .find(|r| r.id == rid)
            .ok_or("the chart part is missing")?;
        let part = deck.copy_chart(&src.target)?;
        let new_rid = deck.add_rel(&dst.part, "chart", &relative_target(&dst.part, &part))?;
        copy.walk_mut(&mut |e| {
            if e.local() == "chart" && e.get(&attr).is_some() {
                e.set(&attr, &new_rid);
            }
        });
        chart = Some(part);
    }
    if let Some(((x, y, cx, cy), _)) = xfrm::own_frame(&copy) {
        let (sx, sy) = deck.slide_size()?;
        let dx = if x + cx + offset.0 > sx {
            -offset.0
        } else {
            offset.0
        };
        let dy = if y + cy + offset.1 > sy {
            -offset.1
        } else {
            offset.1
        };
        xfrm::set_xfrm(&mut copy, (x + dx, y + dy, cx, cy), None)?;
    }
    let d = deck.doc(&dst.part)?;
    sp_tree_mut(&mut d.root)?.children.push(Node::El(copy));
    deck.touch(&dst.part);
    Ok(Duplicated { id, chart })
}

/// Gives `copy` (taken from slide `src`) the relationships it needs on slide `dst`: its images.
/// A chart is handled by the caller; any other relationship (a link, a video) is refused.
fn carry_relationships(
    deck: &mut Deck,
    src: &SlideInfo,
    dst: &SlideInfo,
    copy: &mut El,
) -> EResult<()> {
    let prefix = deck.r_prefix(&src.part)?;
    if deck.r_prefix(&dst.part)? != prefix {
        return Err("the two slides name their relationships differently".into());
    }
    let rels = deck.rels_of(&src.part)?;
    let key = format!("{prefix}:");
    let mut mapped: Vec<(String, String)> = vec![];
    let mut err = None;
    copy.walk_mut(&mut |e| {
        for (k, v) in e.attrs.iter_mut() {
            if !k.starts_with(&key) {
                continue;
            }
            let Some(rel) = rels.iter().find(|r| r.id == *v) else {
                continue;
            };
            if rel.kind == "chart" {
                continue;
            }
            if rel.kind != "image" || rel.external {
                err = Some(format!(
                    "a shape with a {} cannot be pasted on another slide",
                    rel.kind
                ));
                continue;
            }
            if let Some((_, new)) = mapped.iter().find(|(old, _)| *old == rel.id) {
                *v = new.clone();
                continue;
            }
            match deck.add_rel(&dst.part, "image", &relative_target(&dst.part, &rel.target)) {
                Ok(new) => {
                    mapped.push((rel.id.clone(), new.clone()));
                    *v = new;
                }
                Err(e) => err = Some(e),
            }
        }
    });
    err.map_or(Ok(()), Err)
}
