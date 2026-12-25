//! Slides of a deck added, copied, deleted and moved: [`Session::edit_slides`].

use amba_office::pptx::apply::{apply_ops, Inputs};
use amba_office::pptx::ops::{parse_ops, DeckScope, SlideStep};
use amba_office::pptx::{Deck, LayoutInfo};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::deck::EditedDeck;
use crate::{
    DeckOptions, DeckOutcome, Precondition, Session, SessionError, Stage, Target, WriteMeta,
};

/// Changes one [`Session::edit_slides`] takes at most.
pub const MAX_SLIDE_OPS: usize = 300;

/// One change of the slides. Slide numbers count from 1 in the deck as it is when the change is
/// made.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
#[non_exhaustive]
pub enum SlideEditOp {
    /// A new slide right after slide `after`, with that slide's layout; after a title slide, with
    /// the deck's layout for a title and content.
    Add {
        /// The slide before the new one; 0 for a new first slide.
        after: usize,
    },
    /// A copy of a slide right after it.
    Duplicate {
        /// The slide.
        slide: usize,
    },
    /// A slide deleted.
    Delete {
        /// The slide.
        slide: usize,
    },
    /// A slide moved.
    Move {
        /// The slide.
        slide: usize,
        /// Its new number.
        to: usize,
    },
}

/// A changed row of slides, saved.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SlidesOutcome {
    /// The write.
    pub deck: DeckOutcome,
    /// The slides to select now, from 1: the added, copied or moved ones, else the slide now
    /// where the first deleted one was.
    pub selected: Vec<usize>,
    /// Slides the deck has now.
    pub slide_count: usize,
}

/// [`SlideEditOp`]s applied in memory, not checked or written yet.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SlidesEdited {
    /// The edited package.
    pub deck: EditedDeck,
    /// As in [`SlidesOutcome`].
    pub selected: Vec<usize>,
    /// As in [`SlidesOutcome`].
    pub slide_count: usize,
}

/// The layout a slide added after slide `after` takes (see [`SlideEditOp::Add`]).
fn layout_for(deck: &mut Deck, after: usize) -> Result<LayoutInfo, String> {
    let layouts = deck.layouts()?;
    let own = if after > 0 {
        let s = deck.slide(after)?;
        deck.rel_target(&s.part, "slideLayout")?
            .and_then(|p| layouts.iter().find(|l| l.part == p).cloned())
    } else {
        None
    };
    if let Some(l) = own.as_ref().filter(|l| l.kind != "title") {
        return Ok(l.clone());
    }
    let master = own.as_ref().map(|l| l.master);
    let pool = || {
        layouts
            .iter()
            .filter(|l| master.is_none_or(|m| l.master == m))
    };
    let named = |l: &&LayoutInfo| {
        let lower = l.name.to_lowercase();
        let n: String = lower.chars().filter(|c| c.is_alphanumeric()).collect();
        n == "titleandcontent" || n == "titlecontent"
    };
    pool()
        .find(|l| l.kind == "obj")
        .or_else(|| pool().find(named))
        .cloned()
        .or(own)
        .or_else(|| layouts.first().cloned())
        .ok_or_else(|| "the deck has no slide layout".to_string())
}

/// Applies `ops` to the package `input` in memory. The error is the engine's text.
pub fn apply_slide_ops(input: &[u8], ops: &[SlideEditOp]) -> Result<SlidesEdited, String> {
    let mut deck = Deck::open(input.to_vec())?;
    let before = deck.slides()?.len();
    let inputs = Inputs::default();
    let mut scope = DeckScope::default();
    let mut applied = vec![];
    let mut focus: Vec<u32> = vec![];
    let mut deleted_at: Option<usize> = None;
    for (i, op) in ops.iter().enumerate() {
        let engine = match op {
            SlideEditOp::Add { after } => {
                let l = layout_for(&mut deck, *after)?;
                json!({ "op": "add_slide", "layout": l.number, "position": after + 1 })
            }
            SlideEditOp::Duplicate { slide } => json!({ "op": "duplicate_slide", "slide": slide }),
            SlideEditOp::Delete { slide } => {
                deleted_at = Some(deleted_at.map_or(*slide, |d| d.min(*slide)));
                json!({ "op": "delete_slide", "slide": slide })
            }
            SlideEditOp::Move { slide, to } => {
                json!({ "op": "move_slide", "slide": slide, "to": to })
            }
        };
        let engine = parse_ops(&json!([engine]))?;
        let (more, msgs) = apply_ops(&mut deck, &engine, &inputs)
            .map_err(|e| e.replacen("ops[0]", &format!("ops[{i}]"), 1))?;
        for step in &more.steps {
            match step {
                SlideStep::Insert { id, .. } | SlideStep::Move { id, .. } => focus.push(*id),
                SlideStep::Delete { id } => focus.retain(|f| f != id),
            }
        }
        scope.merge(more);
        applied.extend(msgs);
    }
    let slides = deck.slides()?;
    if slides.is_empty() && before > 0 {
        return Err("a deck keeps at least one slide: the last slide cannot be deleted".into());
    }
    let focused = slides.iter().filter(|s| focus.contains(&s.id));
    let mut selected: Vec<usize> = focused.map(|s| s.number).collect();
    if selected.is_empty() {
        if let Some(at) = deleted_at {
            selected.push(at.min(slides.len()).max(1));
        }
    }
    deck.keep_empty_placeholders();
    let bytes = deck.save()?;
    Ok(SlidesEdited {
        deck: EditedDeck {
            bytes,
            scope,
            applied,
        },
        selected,
        slide_count: slides.len(),
    })
}

/// One layout of a deck.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct LayoutEntry {
    /// Its number across all masters, from 1.
    pub number: usize,
    /// Its name.
    pub name: String,
    /// Its type in the file, such as `title` or `obj`.
    pub kind: String,
    /// The number of its master, from 1.
    pub master: usize,
}

/// The layouts of a deck, and which one each slide has.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SlideLayouts {
    /// The layouts.
    pub layouts: Vec<LayoutEntry>,
    /// The layout number of each slide; 0 when it has none.
    pub slide_layouts: Vec<usize>,
}

/// The deck `package` for reading; one that does not open is refused as `not_a_deck`.
pub(crate) fn open_package(package: Vec<u8>) -> Result<Deck, SessionError> {
    Deck::open(package).map_err(|m| SessionError::invalid("not_a_deck", m))
}

pub(crate) fn unreadable(message: String) -> SessionError {
    SessionError::failed(Stage::Read, message)
}

impl Session {
    /// Adds, copies, deletes and moves slides of the deck `t` in one write. The last slide stays.
    pub fn edit_slides(
        &self,
        t: &Target,
        ops: &[SlideEditOp],
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<SlidesOutcome, SessionError> {
        if ops.is_empty() || ops.len() > MAX_SLIDE_OPS {
            return Err(SessionError::invalid(
                "ops",
                format!("'ops' must contain 1–{MAX_SLIDE_OPS} operations"),
            ));
        }
        let mut after = (Vec::new(), 0);
        let deck = self.edit_deck(t, base, DeckOptions::default(), m, |package| {
            let e = apply_slide_ops(package, ops).map_err(|m| SessionError::invalid("edit", m))?;
            after = (e.selected, e.slide_count);
            Ok(e.deck)
        })?;
        Ok(SlidesOutcome {
            deck,
            selected: after.0,
            slide_count: after.1,
        })
    }

    /// The layouts of the deck `t` and the layout of each slide.
    pub fn slide_layouts(&self, t: &Target) -> Result<SlideLayouts, SessionError> {
        let mut deck = open_package(self.deck_package(t)?)?;
        let layouts = deck.layouts().map_err(unreadable)?;
        let mut slide_layouts = vec![];
        for s in deck.slides().map_err(unreadable)? {
            let part = deck
                .rel_target(&s.part, "slideLayout")
                .map_err(unreadable)?;
            let of = |p: String| layouts.iter().find(|l| l.part == p).map(|l| l.number);
            slide_layouts.push(part.and_then(of).unwrap_or(0));
        }
        let entry = |l: LayoutInfo| LayoutEntry {
            number: l.number,
            name: l.name,
            kind: l.kind,
            master: l.master,
        };
        Ok(SlideLayouts {
            layouts: layouts.into_iter().map(entry).collect(),
            slide_layouts,
        })
    }
}
