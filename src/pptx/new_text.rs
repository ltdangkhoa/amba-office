//! New text shapes on a slide, typed by the owner (F-p3-placeholders of M122): the first
//! keystroke into a layout placeholder the slide has no shape for, and into a new text box.
//!
//! * [`NewTextShape::Placeholder`]: a `p:sp` with `p:ph` (type, orient, size, idx as the layout
//!   has them), an empty `p:spPr` (the frame is inherited) and the text body PowerPoint writes
//!   (an empty `a:bodyPr`, `a:lstStyle`, one `a:p`). It is refused when the layout has no such
//!   text placeholder or the slide already has a shape for it (edit that one with
//!   [`super::para_edit::edit_paragraph_text`]).
//! * [`NewTextShape::TextBox`]: a `p:sp` with `txBox="1"`, a rectangle frame at the given EMU
//!   position and size, no fill and a wrapping, auto-growing text body.
//!
//! The shape gets the smallest `cNvPr` id above every id on the slide (unique per slide) and is
//! appended to the shape tree. The text then goes in through the paragraph editor, so the rules
//! of [`super::para_edit`] (text limits, `\n` makes paragraphs, U+000B a line break) hold, and
//! the result is one package for one verification and one revision. An empty text is refused
//! ([`ParaRefusal::NoChange`]): nothing is created until there is something to keep.

use crate::verifier::xml::{El, Node};

use super::ops::DeckScope;
use super::para_edit::{check_text, edit_paragraph_text, ParaError, ParaRefusal};
use super::shapes::{
    next_id, placeholder, placeholder_from_layout, shape_id, sp_tree, sp_tree_mut, type_matches,
};
use super::Deck;

/// Largest side of a new text box (EMU), twice a 16:9 widescreen slide's width.
pub const MAX_BOX_EMU: i64 = 25_000_000;

/// What to create.
#[derive(Debug, Clone, PartialEq)]
pub enum NewTextShape {
    /// The slide's shape for layout placeholder (`ph_type`, `idx`); `ph_type` is the `type`
    /// attribute of the layout's `p:ph` (`None`: the schema default, `obj`).
    Placeholder {
        /// The layout placeholder's `type` attribute.
        ph_type: Option<String>,
        /// The layout placeholder's `idx`.
        idx: u32,
    },
    /// A text box with this frame (EMU).
    TextBox {
        /// Left edge.
        x: i64,
        /// Top edge.
        y: i64,
        /// Width.
        cx: i64,
        /// Height.
        cy: i64,
    },
}

/// A done creation: the package ready for the gate and what the viewer needs to follow it.
pub struct NewTextEdited {
    /// The edited package.
    pub bytes: Vec<u8>,
    /// What the edit declares it changes (input to the verification gate).
    pub scope: DeckScope,
    /// `p:cNvPr/@id` of the new shape; its text is paragraph 0.
    pub shape_id: u32,
    /// The text as written, newlines normalised to `\n`.
    pub text: String,
    /// Paragraphs the text made.
    pub paragraphs: usize,
}

/// Placeholder types the text editor can fill.
fn text_type(t: &str) -> bool {
    matches!(t, "title" | "ctrTitle" | "subTitle" | "body" | "obj")
}

fn text_box(id: u32, x: i64, y: i64, cx: i64, cy: i64) -> El {
    let nv = El::new("p:nvSpPr")
        .with_child(
            El::new("p:cNvPr")
                .with_attr("id", &id.to_string())
                .with_attr("name", &format!("TextBox {}", id - 1)),
        )
        .with_child(El::new("p:cNvSpPr").with_attr("txBox", "1"))
        .with_child(El::new("p:nvPr"));
    let sp_pr = El::new("p:spPr")
        .with_child(
            El::new("a:xfrm")
                .with_child(
                    El::new("a:off")
                        .with_attr("x", &x.to_string())
                        .with_attr("y", &y.to_string()),
                )
                .with_child(
                    El::new("a:ext")
                        .with_attr("cx", &cx.to_string())
                        .with_attr("cy", &cy.to_string()),
                ),
        )
        .with_child(
            El::new("a:prstGeom")
                .with_attr("prst", "rect")
                .with_child(El::new("a:avLst")),
        )
        .with_child(El::new("a:noFill"));
    let tx = El::new("p:txBody")
        .with_child(
            El::new("a:bodyPr")
                .with_attr("wrap", "square")
                .with_attr("rtlCol", "0")
                .with_child(El::new("a:spAutoFit")),
        )
        .with_child(El::new("a:lstStyle"))
        .with_child(El::new("a:p"));
    El::new("p:sp")
        .with_child(nv)
        .with_child(sp_pr)
        .with_child(tx)
}

/// The slide's new shape element, or the refusal.
fn build(deck: &mut Deck, part: &str, spec: &NewTextShape) -> Result<(El, u32), ParaError> {
    match spec {
        NewTextShape::TextBox { x, y, cx, cy } => {
            if *cx <= 0 || *cy <= 0 || *cx > MAX_BOX_EMU || *cy > MAX_BOX_EMU {
                return Err(ParaRefusal::Unsupported.into());
            }
            let id = next_id(&deck.doc(part)?.root);
            Ok((text_box(id, *x, *y, *cx, *cy), id))
        }
        NewTextShape::Placeholder { ph_type, idx } => {
            let want = ph_type.clone().unwrap_or_else(|| "obj".into());
            if !text_type(&want) {
                return Err(ParaRefusal::Unsupported.into());
            }
            let layout = deck
                .rel_target(part, "slideLayout")?
                .ok_or(ParaRefusal::NotFound)?;
            let lroot = &deck.doc(&layout)?.root;
            let lph = sp_tree(lroot)?
                .els()
                .filter(|e| e.local() == "sp")
                .find(|e| {
                    let ph = e
                        .child("nvSpPr")
                        .and_then(|n| n.child("nvPr"))
                        .and_then(|n| n.child("ph"));
                    ph.is_some_and(|ph| {
                        ph.get("type") == ph_type.as_deref()
                            && placeholder(e).is_some_and(|(_, i)| i == *idx)
                    })
                })
                .cloned()
                .ok_or(ParaRefusal::NotFound)?;
            let root = &deck.doc(part)?.root;
            let taken = sp_tree(root)?.els().any(|e| {
                placeholder(e).is_some_and(|(t, i)| {
                    i == *idx && (*idx != 0 || type_matches(&want, &t) || type_matches(&t, &want))
                })
            });
            if taken {
                return Err(ParaRefusal::Unsupported.into());
            }
            let id = next_id(root);
            Ok((placeholder_from_layout(&lph, id), id))
        }
    }
}

/// Creates the shape `spec` on slide `slide` (1-based) holding `text` (see the module docs).
/// Nothing is verified or written; run the gate on the result.
pub fn create_text_shape(
    input: &[u8],
    slide: usize,
    spec: &NewTextShape,
    text: &str,
) -> Result<NewTextEdited, ParaError> {
    let new = check_text(text)?;
    if new.is_empty() {
        return Err(ParaRefusal::NoChange.into());
    }
    let mut deck = Deck::open(input.to_vec())?;
    let s = deck
        .slides()?
        .get(slide.wrapping_sub(1))
        .ok_or(ParaRefusal::NotFound)?
        .clone();
    let (el, id) = build(&mut deck, &s.part, spec)?;
    debug_assert_eq!(shape_id(&el), Some(id));
    let d = deck.doc(&s.part)?;
    sp_tree_mut(&mut d.root)?.children.push(Node::El(el));
    deck.touch(&s.part);
    let created = deck.save()?;
    let mut done = edit_paragraph_text(&created, slide, id, 0, &new)?;
    done.scope.shape(s.id, id);
    Ok(NewTextEdited {
        bytes: done.bytes,
        scope: done.scope,
        shape_id: id,
        text: done.text,
        paragraphs: done.paragraphs,
    })
}

#[cfg(test)]
#[path = "new_text_tests.rs"]
mod tests;
