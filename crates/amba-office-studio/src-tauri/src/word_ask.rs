//! What the page asks about the text of a document it shows: the place under a point, where a key
//! takes the caret, and the lines of text that is typed and not saved yet. Nothing is written.
//!
//! The page answers most of it itself, from the lines and links of its pages (`word::page`). It
//! asks here where they do not tell.

use amba_office::docx_layout::{TypedAsk, TypedBreak, TypedPlace, TypedRange};
use amba_office_session::document_format::FormatChange;
use amba_office_session::document_text::{scope_of, within, ParaTarget};
use amba_office_session::{
    Area, Dir, DocumentPlaces, DocumentStep, SessionError, ShownLayout, Side, StepBy, StepFrom,
    TypedAnswer,
};
use serde::Deserialize;
use tauri::ipc::Response;

use crate::error::StudioError;
use crate::views::unread;
use crate::{blocking, App, Result, Studio};

/// Which text the person edits.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AskArea {
    Text,
    HeadersAndFooters,
}

impl From<AskArea> for Area {
    fn from(a: AskArea) -> Area {
        match a {
            AskArea::Text => Area::Text,
            AskArea::HeadersAndFooters => Area::HeadersAndFooters,
        }
    }
}

/// A point of a page, from 0, in points.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct AskPoint {
    pub page: u32,
    pub x: f32,
    pub y: f32,
    pub area: AskArea,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AskSide {
    Before,
    After,
}

/// A caret place.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct AskPlace {
    paragraph: u32,
    offset: u32,
    side: AskSide,
    page: u32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AskDir {
    Back,
    Forward,
}

/// What a step passes; `Place`: nothing.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AskBy {
    Char,
    Word,
    Line,
    Page,
    LineEdge,
    StoryEdge,
    DocumentEdge,
    WordAt,
    ParagraphAt,
    Place,
}

/// Where a key takes the caret.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskStep {
    from: AskPlace,
    by: AskBy,
    /// Not needed where it says nothing: `wordAt`, `paragraphAt` and `place`.
    dir: Option<AskDir>,
    /// `line` and `page`: the caret's x before the first of several steps.
    goal_x: Option<f32>,
    /// `page`: the height of the view, in points.
    distance: Option<f32>,
    area: AskArea,
}

fn bad(message: impl Into<String>) -> StudioError {
    StudioError::invalid("bad_question", message)
}

impl AskStep {
    fn read(self) -> Result<DocumentStep> {
        let number = |v: Option<f32>, name: &str| {
            let v = v.filter(|v| v.is_finite());
            v.ok_or_else(|| bad(format!("this step needs {name}")))
        };
        let by = match self.by {
            AskBy::Char => StepBy::Char,
            AskBy::Word => StepBy::Word,
            AskBy::Line => StepBy::Line {
                goal_x: number(self.goal_x, "goalX")?,
            },
            AskBy::Page => StepBy::Page {
                goal_x: number(self.goal_x, "goalX")?,
                distance: number(self.distance, "distance")?,
            },
            AskBy::LineEdge => StepBy::LineEdge,
            AskBy::StoryEdge => StepBy::StoryEdge,
            AskBy::DocumentEdge => StepBy::DocumentEdge,
            AskBy::WordAt => StepBy::WordAt,
            AskBy::ParagraphAt => StepBy::ParagraphAt,
            AskBy::Place => StepBy::Place,
        };
        let dir = match (self.dir, self.by) {
            (Some(AskDir::Back), _) => Dir::Back,
            (Some(AskDir::Forward), _)
            | (None, AskBy::WordAt | AskBy::ParagraphAt | AskBy::Place) => Dir::Forward,
            (None, _) => return Err(bad("this step needs dir")),
        };
        let AskPlace {
            paragraph,
            offset,
            side,
            page,
        } = self.from;
        let side = match side {
            AskSide::Before => Side::Before,
            AskSide::After => Side::After,
        };
        Ok(DocumentStep {
            from: StepFrom {
                paragraph,
                offset,
                side,
                page,
            },
            by,
            dir,
            area: self.area.into(),
        })
    }
}

/// A place is of one layout: a version alone does not say of which.
fn seen_layout(seen: &str, markup: bool) -> Result<ShownLayout> {
    let held = ShownLayout::new(seen, markup);
    if held.generation.is_none() {
        return Err(SessionError::conflict(None, "the question names no layout").into());
    }
    Ok(held)
}

/// The place nearest to a point in the layout `seen`; `None` where there is no text.
pub fn hit(
    s: &Studio,
    id: &str,
    seen: &str,
    at: AskPoint,
    markup: bool,
) -> Result<Option<DocumentPlaces>> {
    let t = s.files.target(id)?;
    let AskPoint { page, x, y, area } = at;
    if !(x.is_finite() && y.is_finite()) {
        return Err(bad("not a point"));
    }
    let held = seen_layout(seen, markup)?;
    let place = s.session.document_hit(&t, &held, (page, x, y), area.into());
    place.map_err(|e| unread(&t, e))
}

/// Where a key takes the caret in the layout `seen`; `None` where there is no such text.
pub fn step(
    s: &Studio,
    id: &str,
    seen: &str,
    ask: AskStep,
    markup: bool,
) -> Result<Option<DocumentPlaces>> {
    let t = s.files.target(id)?;
    let held = seen_layout(seen, markup)?;
    let place = s.session.document_step(&t, &held, &ask.read()?);
    place.map_err(|e| unread(&t, e))
}

/// A place in the texts of an [`AskTyped`]: `text` is an index, `before` the end of a line that
/// goes on in the next one.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct AskTypedPlace {
    text: usize,
    offset: u32,
    #[serde(default)]
    before: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct AskTypedRange {
    text: usize,
    start: u32,
    end: u32,
}

impl From<AskTypedRange> for TypedRange {
    fn from(r: AskTypedRange) -> TypedRange {
        let AskTypedRange { text, start, end } = r;
        TypedRange { text, start, end }
    }
}

/// A page or column break that goes: `paragraph` is an index of the paragraphs replaced; `drop`:
/// it goes with its paragraph.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct AskTypedBreak {
    paragraph: usize,
    offset: u32,
    #[serde(default)]
    drop: bool,
}

/// A format chosen for the characters `range`, which the file does not have yet.
#[derive(Debug, Clone, Deserialize)]
pub struct AskTypedFormat {
    range: AskTypedRange,
    change: FormatChange,
}

/// Typed texts in place of `count` paragraphs from `first` on, which read `expected`: all of
/// them, or the first and the last one.
#[derive(Debug, Clone, Deserialize)]
pub struct AskTyped {
    first: u32,
    count: u32,
    expected: Vec<String>,
    texts: Vec<String>,
    caret: AskTypedPlace,
    format: Option<AskTypedFormat>,
    composing: Option<AskTypedRange>,
    #[serde(default)]
    breaks: Vec<AskTypedBreak>,
    page: Option<u32>,
    /// Where in the first of `expected` a selection began that was typed over.
    cut: Option<u32>,
}

impl AskTyped {
    fn read(self) -> TypedAsk {
        let AskTypedPlace {
            text,
            offset,
            before,
        } = self.caret;
        let caret = TypedPlace {
            text,
            offset,
            before,
        };
        let mut ask =
            TypedAsk::new(self.first, self.count, self.texts, caret).expecting(self.expected);
        if let Some(f) = self.format {
            ask = ask.with_format(f.range.into(), f.change);
        }
        if let Some(r) = self.composing {
            ask = ask.with_composing(r.into());
        }
        if let Some(cut) = self.cut {
            ask = ask.over_selection_from(cut);
        }
        for b in self.breaks {
            let AskTypedBreak {
                paragraph,
                offset,
                drop,
            } = b;
            ask = ask.without_break(TypedBreak {
                paragraph,
                offset,
                drop,
            });
        }
        match self.page {
            Some(page) => ask.on_page(page),
            None => ask,
        }
    }
}

/// The lines the typed text will have in the file, which is still at `version`. Invalid with a
/// code of its own: there are none for it, and the page waits for those of the saved file.
pub fn typed_lines(
    s: &Studio,
    id: &str,
    version: &str,
    ask: AskTyped,
    markup: bool,
    target: &Option<ParaTarget>,
) -> Result<Vec<u8>> {
    let t = s.files.target(id)?;
    let (held, ask) = (ShownLayout::new(version, markup), ask.read());
    let answer = within(&scope_of(target), || s.session.typed_lines(&t, &held, &ask));
    match answer.map_err(|e| unread(&t, e))? {
        TypedAnswer::Lines(lines) => Ok(lines.bytes()),
        TypedAnswer::NotAlone(why) => Err(StudioError::invalid(
            why.code(),
            "this text has no lines before it is saved",
        )),
    }
}

#[tauri::command(async)]
pub async fn studio_word_hit(
    app: App<'_>,
    id: String,
    seen: String,
    at: AskPoint,
    markup: Option<bool>,
) -> Result<Option<DocumentPlaces>> {
    let markup = markup.unwrap_or_default();
    blocking(app, move |s| hit(s, &id, &seen, at, markup)).await
}

#[tauri::command(async)]
pub async fn studio_word_step(
    app: App<'_>,
    id: String,
    seen: String,
    step: AskStep,
    markup: Option<bool>,
) -> Result<Option<DocumentPlaces>> {
    let markup = markup.unwrap_or_default();
    blocking(app, move |s| self::step(s, &id, &seen, step, markup)).await
}

/// The lines as bytes, not JSON.
#[tauri::command(async)]
pub async fn studio_word_typed_lines(
    app: App<'_>,
    id: String,
    version: String,
    typed: AskTyped,
    markup: Option<bool>,
    target: Option<ParaTarget>,
) -> Result<Response> {
    let markup = markup.unwrap_or_default();
    let bytes = blocking(app, move |s| {
        typed_lines(s, &id, &version, typed, markup, &target)
    });
    bytes.await.map(Response::new)
}
