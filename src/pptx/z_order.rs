//! Moves a shape in the z-order of its slide (or of the group that holds it): to the front or
//! back, or one layer up or down. Only the shape's place among its sibling shapes changes.

use super::ops::ZOrder;
use super::shapes::{at_mut, sp_tree_mut, Found, SHAPE_KINDS};
use super::{Deck, EResult, SlideInfo};
use crate::verifier::xml::Node;

/// Reorders the shape at `found` of `slide`; an error when it is already there.
pub fn reorder(deck: &mut Deck, slide: &SlideInfo, found: &Found, to: ZOrder) -> EResult<()> {
    let (idx, parent) = found.path.split_last().ok_or("shape has no path")?;
    let d = deck.doc(&slide.part)?;
    let container = at_mut(sp_tree_mut(&mut d.root)?, parent).ok_or("shape vanished")?;
    // Child indices of the drawn siblings, bottom to top (the group's own properties are not shapes).
    let layers: Vec<usize> = container
        .children
        .iter()
        .enumerate()
        .filter_map(|(i, n)| match n {
            Node::El(e) if SHAPE_KINDS.contains(&e.local()) || e.local() == "AlternateContent" => {
                Some(i)
            }
            _ => None,
        })
        .collect();
    let pos = layers
        .iter()
        .position(|i| i == idx)
        .ok_or("shape vanished")?;
    let top = layers.len() - 1;
    let target = match to {
        ZOrder::Front => top,
        ZOrder::Back => 0,
        ZOrder::Forward => (pos + 1).min(top),
        ZOrder::Backward => pos.saturating_sub(1),
    };
    if target == pos {
        return Err(match to {
            ZOrder::Front | ZOrder::Forward => "the shape is already on top",
            ZOrder::Back | ZOrder::Backward => "the shape is already at the bottom",
        }
        .into());
    }
    // After the shape is taken out, the sibling it must pass sits at `layers[target]` (moving up:
    // one below its old index, so inserting there puts the shape above it).
    let node = container.children.remove(*idx);
    container.children.insert(layers[target], node);
    deck.touch(&slide.part);
    Ok(())
}
