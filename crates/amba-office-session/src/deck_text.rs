//! Text on slides: typed, joined, formatted and moved between levels.
//!
//! Each call is one write of one deck. A paragraph is named by an engine [`Target`](TextTarget):
//! the slide, the shape (a table's frame with a cell, or a shape inside a group by its own id)
//! and the paragraph in that text. What the engine refuses to edit comes back as
//! [`SessionError::Invalid`] with the code of its [`ParaRefusal`],
//! such as `notFound`, `field` or `noChange`; [`is_text_refusal`] tells these codes from others.

use amba_office::pptx::format_edit::{format_paragraph_at, read_format_at, Formatted};
use amba_office::pptx::level_edit::shift_levels_at;
use amba_office::pptx::new_text::{create_text_shape, NewTextShape};
use amba_office::pptx::para_atoms::join_paragraphs;
use amba_office::pptx::para_edit::{edit_text_at, ParaError, ParaRefusal};
use serde::Deserialize;

pub use amba_office::pptx::format_edit::{FormatChange, FormatReadout};
pub use amba_office::pptx::para_edit::Target as TextTarget;

use crate::deck::{refuse_on_ppt, EditedDeck};
use crate::{DeckOptions, DeckOutcome, Precondition, Session, SessionError, Target, WriteMeta};

/// What a text write does to its paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextOp<'a> {
    /// Writes this text over the whole paragraph. The runs keep their formats where the text
    /// stays the same; a line feed starts another paragraph.
    Replace(&'a str),
    /// Merges the next paragraph into it.
    JoinNext,
}

/// Text on a slide, saved.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SlideTextOutcome {
    /// The write.
    pub deck: DeckOutcome,
    /// The paragraph's text before.
    pub previous: String,
    /// The text as written, with `\n` for every line end.
    pub text: String,
    /// Paragraphs in place of the one: 1, or more after a line feed.
    pub paragraphs: usize,
}

/// A paragraph of a slide whose level changes: [`TextTarget`] without the slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelTarget {
    /// The shape that holds the text, or the table's frame.
    pub shape_id: u32,
    /// The table cell (row, column), from 0.
    #[serde(default)]
    pub cell: Option<(usize, usize)>,
    /// The paragraph, from 0.
    pub para: usize,
}

/// A new shape for text.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum NewTextSpec {
    /// The slide's own shape for a placeholder of its layout.
    #[serde(rename_all = "camelCase")]
    Placeholder {
        /// The placeholder's type, when the layout gives one.
        ph_type: Option<String>,
        /// Its index.
        idx: u32,
    },
    /// A text box with this frame, in EMU.
    TextBox {
        /// The left edge.
        x: i64,
        /// The top edge.
        y: i64,
        /// The width.
        cx: i64,
        /// The height.
        cy: i64,
    },
}

impl From<&NewTextSpec> for NewTextShape {
    fn from(s: &NewTextSpec) -> Self {
        match s {
            NewTextSpec::Placeholder { ph_type, idx } => NewTextShape::Placeholder {
                ph_type: ph_type.clone().filter(|t| !t.is_empty()),
                idx: *idx,
            },
            NewTextSpec::TextBox { x, y, cx, cy } => NewTextShape::TextBox {
                x: *x,
                y: *y,
                cx: *cx,
                cy: *cy,
            },
        }
    }
}

/// A new shape with its first text, saved.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct NewTextOutcome {
    /// The write.
    pub deck: DeckOutcome,
    /// The id of the shape. Its text starts at paragraph 0.
    pub shape_id: u32,
    /// The text as written, with `\n` for every line end.
    pub text: String,
    /// Paragraphs the text made.
    pub paragraphs: usize,
}

/// Whether `code`, that of a [`SessionError::Invalid`] of the calls here, says why a paragraph
/// cannot be edited so. Any other code is a fault of the call or of the file's type.
pub fn is_text_refusal(code: &str) -> bool {
    ParaRefusal::from_code(code).is_some()
}

fn refused(e: ParaError) -> SessionError {
    match e {
        ParaError::Refused(r) => SessionError::invalid(r.code(), r.message()),
        ParaError::Failed(m) => SessionError::invalid("edit", m),
    }
}

impl Session {
    /// Writes text over a paragraph of a slide, or joins it with the next one.
    pub fn edit_slide_text(
        &self,
        t: &Target,
        at: &TextTarget,
        op: TextOp<'_>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<SlideTextOutcome, SessionError> {
        let mut done = (String::new(), String::new(), 0);
        let deck = self.edit_deck(t, base, DeckOptions::default(), m, |package| {
            let edited = match op {
                TextOp::Replace(text) => edit_text_at(package, at, text),
                TextOp::JoinNext => join_paragraphs(package, at),
            };
            let e = edited.map_err(refused)?;
            done = (e.previous, e.text, e.paragraphs);
            let line = format!("text of shape {} on slide {} edited", at.shape_id, at.slide);
            Ok(EditedDeck {
                bytes: e.bytes,
                scope: e.scope,
                applied: vec![line],
            })
        })?;
        let (previous, text, paragraphs) = done;
        Ok(SlideTextOutcome {
            deck,
            previous,
            text,
            paragraphs,
        })
    }

    /// Formats the characters `from..to` of a paragraph, and the paragraph itself, as `change`
    /// says.
    pub fn format_slide_text(
        &self,
        t: &Target,
        at: &TextTarget,
        (from, to): (usize, usize),
        change: &FormatChange,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DeckOutcome, SessionError> {
        let (shape, slide) = (at.shape_id, at.slide);
        let line = format!("text format of shape {shape} on slide {slide} changed");
        self.write_formatted(t, line, base, m, |package| {
            format_paragraph_at(package, at, from, to, change)
        })
    }

    /// Moves paragraphs of slide `slide` (from 1) one level deeper (`delta` 1) or up (-1), in
    /// one write.
    pub fn shift_slide_levels(
        &self,
        t: &Target,
        slide: usize,
        targets: &[LevelTarget],
        delta: i8,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DeckOutcome, SessionError> {
        let way = if delta > 0 { "deeper" } else { "up" };
        let n = targets.len();
        let line = format!("{n} paragraph(s) on slide {slide} moved one level {way}");
        let at = |t: &LevelTarget| TextTarget {
            slide,
            shape_id: t.shape_id,
            cell: t.cell,
            para: t.para,
        };
        let targets: Vec<TextTarget> = targets.iter().map(at).collect();
        self.write_formatted(t, line, base, m, |package| {
            shift_levels_at(package, &targets, delta)
        })
    }

    fn write_formatted(
        &self,
        t: &Target,
        line: String,
        base: &Precondition,
        m: &WriteMeta<'_>,
        make: impl FnOnce(&[u8]) -> Result<Formatted, ParaError>,
    ) -> Result<DeckOutcome, SessionError> {
        self.edit_deck(t, base, DeckOptions::default(), m, |package| {
            let e = make(package).map_err(refused)?;
            Ok(EditedDeck {
                bytes: e.bytes,
                scope: e.scope,
                applied: vec![line],
            })
        })
    }

    /// The format of the characters `from..to` of a paragraph, or at the caret when they are
    /// none. What differs among them is `None`.
    pub fn slide_format(
        &self,
        t: &Target,
        at: &TextTarget,
        (from, to): (usize, usize),
    ) -> Result<FormatReadout, SessionError> {
        read_format_at(&self.deck_package(t)?, at, from, to).map_err(refused)
    }

    /// Creates a shape on slide `slide` (from 1) with its first text, in one write: undoing it
    /// takes both away. A `.ppt` cannot hold a new one.
    pub fn add_slide_text(
        &self,
        t: &Target,
        slide: usize,
        spec: &NewTextSpec,
        text: &str,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<NewTextOutcome, SessionError> {
        refuse_on_ppt(&t.path, "a new text box")?;
        let shape = NewTextShape::from(spec);
        let mut done = (0, String::new(), 0);
        let deck = self.edit_deck(t, base, DeckOptions::default(), m, |package| {
            let e = create_text_shape(package, slide, &shape, text).map_err(refused)?;
            done = (e.shape_id, e.text, e.paragraphs);
            let line = format!("text shape {} added on slide {slide}", e.shape_id);
            Ok(EditedDeck {
                bytes: e.bytes,
                scope: e.scope,
                applied: vec![line],
            })
        })?;
        let (shape_id, text, paragraphs) = done;
        Ok(NewTextOutcome {
            deck,
            shape_id,
            text,
            paragraphs,
        })
    }
}
