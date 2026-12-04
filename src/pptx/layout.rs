//! Changing a slide's layout (P3c of M122): the slide's layout relationship is repointed and
//! its placeholders are mapped onto the new layout's, so their content stays. A placeholder
//! the new layout has no counterpart for keeps its place through an explicit `a:xfrm` (an
//! empty one is dropped), and the new layout's placeholders that nothing filled appear empty,
//! as PowerPoint's "Layout" menu does.

use crate::verifier::package::rels_path;
use crate::verifier::xml::{El, Node};

use super::shapes::{
    self, layout_placeholders, placeholder, placeholder_from_layout, sp_tree, sp_tree_mut,
};
use super::{Deck, EResult, LayoutInfo, SlideInfo};
use crate::opc::relative_target;

type Frame = (i64, i64, i64, i64);

/// Placeholder kinds that stand for one another across layouts.
fn family(ty: &str) -> &str {
    match ty {
        "title" | "ctrTitle" => "title",
        "body" | "obj" | "subTitle" => "body",
        other => other,
    }
}

fn ph_el_mut(e: &mut El) -> Option<&mut El> {
    let nv = e.els_mut().find(|c| c.local().starts_with("nv"))?;
    nv.child_mut("nvPr")?.child_mut("ph")
}

fn is_footer(ty: &str) -> bool {
    matches!(ty, "dt" | "ftr" | "sldNum" | "hdr")
}

/// Writes an explicit frame into a shape's `spPr` (a graphic frame always has its own).
pub(super) fn set_frame(e: &mut El, g: Frame) {
    if e.local() == "graphicFrame" {
        return;
    }
    let xf = El::new("a:xfrm")
        .with_child(
            El::new("a:off")
                .with_attr("x", &g.0.to_string())
                .with_attr("y", &g.1.to_string()),
        )
        .with_child(
            El::new("a:ext")
                .with_attr("cx", &g.2.to_string())
                .with_attr("cy", &g.3.to_string()),
        );
    if e.child("spPr").is_none() {
        let at = e
            .children
            .iter()
            .position(|n| matches!(n, Node::El(c) if c.local() == "blipFill"))
            .map_or(1, |i| i + 1);
        e.children
            .insert(at.min(e.children.len()), Node::El(El::new("p:spPr")));
    }
    let sp = e.child_mut("spPr").expect("spPr");
    sp.children
        .retain(|n| !matches!(n, Node::El(c) if c.local() == "xfrm"));
    sp.children.insert(0, Node::El(xf));
}

fn is_empty_text(e: &El) -> bool {
    e.local() == "sp"
        && e.child("txBody")
            .is_none_or(|t| t.find_all("t").iter().all(|t| t.text().is_empty()))
}

impl Deck {
    /// Points slide `s` at `layout` and maps its placeholders onto the layout's. Returns the
    /// ids of the top-level shapes that changed, were added or removed.
    pub fn change_layout(&mut self, s: &SlideInfo, layout: &LayoutInfo) -> EResult<Vec<u32>> {
        let old = self
            .rel_target(&s.part, "slideLayout")?
            .ok_or("the slide has no layout")?;
        if old == layout.part {
            return Err(format!(
                "the slide already uses the layout '{}'",
                layout.name
            ));
        }
        let lroot = self.doc(&layout.part)?.root.clone();
        let new_phs = layout_placeholders(&lroot);
        let new_key: Vec<(String, u32)> = new_phs.iter().filter_map(placeholder).collect();
        let tree = sp_tree(&self.doc(&s.part)?.root)?.clone();
        // Frames the old layout gave to shapes that have none of their own.
        let mut frames: Vec<(usize, Option<Frame>)> = vec![];
        let mut claimed = vec![false; new_key.len()];
        let mut plan: Vec<(usize, Option<usize>)> = vec![];
        for (i, n) in tree.children.iter().enumerate() {
            let Node::El(e) = n else { continue };
            let Some((t, idx)) = placeholder(e) else {
                continue;
            };
            if is_footer(&t) {
                continue;
            }
            let own = shapes::xfrm(e).is_some();
            frames.push((
                i,
                if own {
                    None
                } else {
                    shapes::placeholder_geometry(self, &s.part, &t, idx)?
                },
            ));
            let exact = new_key.iter().position(|(nt, ni)| *nt == t && *ni == idx);
            let hit = exact.filter(|k| !claimed[*k]).or_else(|| {
                new_key
                    .iter()
                    .enumerate()
                    .filter(|(k, (nt, _))| !claimed[*k] && family(nt) == family(&t))
                    .min_by_key(|(_, (_, ni))| *ni)
                    .map(|(k, _)| k)
            });
            if let Some(k) = hit {
                claimed[k] = true;
            }
            plan.push((i, hit));
        }
        let mut touched = vec![];
        let mut drop_idx = vec![];
        let d = self.doc(&s.part)?;
        let mut next = shapes::next_id(&d.root);
        let tree = sp_tree_mut(&mut d.root)?;
        for (i, hit) in &plan {
            let Node::El(e) = &mut tree.children[*i] else {
                continue;
            };
            let id = shapes::shape_id(e).unwrap_or(0);
            match hit {
                Some(k) => {
                    let want = placeholder_from_layout(&new_phs[*k], 0)
                        .find_all("ph")
                        .first()
                        .map(|p| (*p).clone());
                    if let (Some(ph), Some(want)) = (ph_el_mut(e), want) {
                        ph.attrs.retain(|(k, _)| {
                            !matches!(k.as_str(), "type" | "idx" | "orient" | "sz")
                        });
                        ph.attrs.extend(want.attrs.iter().cloned());
                    }
                    if e.local() == "sp" {
                        if let Some(sp) = e.child_mut("spPr") {
                            sp.children
                                .retain(|n| !matches!(n, Node::El(c) if c.local() == "xfrm"));
                        }
                    }
                    touched.push(id);
                }
                None if is_empty_text(e) => {
                    drop_idx.push(*i);
                    touched.push(id);
                }
                None => {
                    if let Some(g) = frames.iter().find(|f| f.0 == *i).and_then(|f| f.1) {
                        set_frame(e, g);
                        touched.push(id);
                    }
                }
            }
        }
        for i in drop_idx.into_iter().rev() {
            tree.children.remove(i);
        }
        for (k, lph) in new_phs.iter().enumerate() {
            if !claimed[k] && placeholder(lph).is_some() {
                tree.children
                    .push(Node::El(placeholder_from_layout(lph, next)));
                touched.push(next);
                next += 1;
            }
        }
        self.touch(&s.part);
        let target = relative_target(&s.part, &layout.part);
        let rp = rels_path(&s.part);
        let rel = self
            .doc(&rp)?
            .root
            .els_mut()
            .find(|r| r.get("Type").is_some_and(|t| t.ends_with("/slideLayout")))
            .ok_or("the slide has no layout relationship")?;
        rel.set("Target", &target);
        self.touch(&rp);
        touched.sort_unstable();
        touched.dedup();
        Ok(touched)
    }
}
