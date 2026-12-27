//! What the page writes in a deck. Each edit is a finished save and one change to undo. Undo is
//! `edits::undo`.

use amba_office_session::deck_objects::{ChartData, SlideObjectEdit};
use amba_office_session::deck_slides::SlideEditOp;
use amba_office_session::deck_text::{FormatChange, LevelTarget, NewTextSpec, TextOp};
use amba_office_session::{
    Actor, DeckOutcome, Precondition, Session, SessionError, Target, Version, WriteMeta,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::edits::{check_picture, fields, writing, Written, TOOL};
use crate::slides::{text_error, Paragraph};
use crate::{blocking, App, Office, Result};

/// A shape of a slide.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shape {
    /// The slide, from 1.
    pub slide: usize,
    pub shape_id: u32,
}

/// The place of a shape in EMU, and its rotation in 60,000ths of a degree.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Frame {
    pub x: i64,
    pub y: i64,
    pub cx: i64,
    pub cy: i64,
    pub rot: i64,
}

/// How far from the originals pasted shapes land, in EMU.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Offset {
    pub dx: i64,
    pub dy: i64,
}

/// An edit of a deck as the page asks for it. Slides are counted from 1. The session decides
/// whether it can be made.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SlideEdit {
    /// Slides added, copied, deleted and moved, together one change.
    Slides {
        ops: Vec<SlideEditOp>,
    },
    /// The new text of a paragraph; a line feed starts another one.
    Text {
        at: Paragraph,
        text: String,
    },
    /// The next paragraph joins this one.
    Join {
        at: Paragraph,
    },
    /// A new shape with its first text.
    NewText {
        slide: usize,
        spec: NewTextSpec,
        text: String,
    },
    /// The characters `from..to`, the whole paragraph when they are none, and the paragraph.
    Format {
        at: Paragraph,
        from: usize,
        to: usize,
        change: FormatChange,
    },
    /// Paragraphs one level deeper (`delta` 1) or up (-1).
    Levels {
        slide: usize,
        targets: Vec<LevelTarget>,
        delta: i8,
    },
    /// The speaker notes.
    Notes {
        slide: usize,
        text: String,
    },
    /// `layout`: its number in `slides::layouts`.
    Layout {
        slide: usize,
        layout: usize,
    },
    Transform {
        shape: Shape,
        frame: Frame,
    },
    /// `to`: `front`, `back`, `forward` or `backward`.
    Reorder {
        shape: Shape,
        to: String,
    },
    Duplicate {
        shape: Shape,
    },
    Delete {
        shape: Shape,
    },
    /// Copies of shapes of `from_slide`; with `cut`, those go.
    Paste {
        slide: usize,
        from_slide: usize,
        shape_ids: Vec<u32>,
        cut: bool,
        offset: Option<Offset>,
    },
    InsertTable {
        slide: usize,
        rows: usize,
        cols: usize,
    },
    /// `action`: one of `amba_office_session::deck_objects::TABLE_ACTIONS`, at a cell from 0.
    EditTable {
        shape: Shape,
        action: String,
        row: usize,
        col: usize,
    },
    /// `chart`: `column`, `bar`, `line` or `pie`.
    InsertChart {
        slide: usize,
        chart: String,
        data: ChartData,
    },
    ChartData {
        shape: Shape,
        data: ChartData,
    },
}

/// The write and what the edit says of itself.
type Done = Result<(DeckOutcome, Map<String, Value>)>;

fn object(
    s: &Session,
    t: &Target,
    edit: SlideObjectEdit,
    picture: Vec<u8>,
    base: &Precondition,
    m: &WriteMeta<'_>,
) -> Done {
    // Before the picture is looked at: whether a file of this type takes the edit at all.
    edit.check_file(&t.path)?;
    let plan = edit.plan(|name| Ok((name.into(), picture)))?;
    let out = s.edit_slide_object(t, &plan, base, m)?;
    Ok((out.deck, fields(&json!({ "shapeId": out.shape_id }))))
}

impl SlideEdit {
    fn write(self, s: &Session, t: &Target, base: &Precondition, m: &WriteMeta<'_>) -> Done {
        let text = |at: Paragraph, op: TextOp<'_>| -> Done {
            let out = s.edit_slide_text(t, &at.into(), op, base, m);
            let out = out.map_err(text_error)?;
            let done = json!({
                "previous": out.previous, "text": out.text, "paragraphs": out.paragraphs,
            });
            Ok((out.deck, fields(&done)))
        };
        let formatted = |out: std::result::Result<DeckOutcome, SessionError>| -> Done {
            Ok((out.map_err(text_error)?, Map::new()))
        };
        let edit = match self {
            SlideEdit::Slides { ops } => {
                let out = s.edit_slides(t, &ops, base, m)?;
                let done = json!({ "slideCount": out.slide_count, "selected": out.selected });
                return Ok((out.deck, fields(&done)));
            }
            SlideEdit::Text { at, text: new } => return text(at, TextOp::Replace(&new)),
            SlideEdit::Join { at } => return text(at, TextOp::JoinNext),
            SlideEdit::NewText { slide, spec, text } => {
                let out = s.add_slide_text(t, slide, &spec, &text, base, m);
                let out = out.map_err(text_error)?;
                let done = json!({
                    "shapeId": out.shape_id, "text": out.text, "paragraphs": out.paragraphs,
                });
                return Ok((out.deck, fields(&done)));
            }
            SlideEdit::Format {
                at,
                from,
                to,
                change,
            } => {
                return formatted(s.format_slide_text(t, &at.into(), (from, to), &change, base, m))
            }
            SlideEdit::Levels {
                slide,
                targets,
                delta,
            } => return formatted(s.shift_slide_levels(t, slide, &targets, delta, base, m)),
            SlideEdit::Notes { slide, text } => SlideObjectEdit::Notes { slide, text },
            SlideEdit::Layout { slide, layout } => SlideObjectEdit::Layout { slide, layout },
            SlideEdit::Transform {
                shape: Shape { slide, shape_id },
                frame: Frame { x, y, cx, cy, rot },
            } => SlideObjectEdit::Transform {
                slide,
                shape_id,
                x,
                y,
                cx,
                cy,
                rot,
            },
            SlideEdit::Reorder {
                shape: Shape { slide, shape_id },
                to,
            } => SlideObjectEdit::Reorder {
                slide,
                shape_id,
                to,
            },
            SlideEdit::Duplicate {
                shape: Shape { slide, shape_id },
            } => SlideObjectEdit::Duplicate { slide, shape_id },
            SlideEdit::Delete {
                shape: Shape { slide, shape_id },
            } => SlideObjectEdit::DeleteShape { slide, shape_id },
            SlideEdit::Paste {
                slide,
                from_slide,
                shape_ids,
                cut,
                offset,
            } => SlideObjectEdit::Paste {
                slide,
                from_slide,
                shape_ids,
                cut,
                dx: offset.map(|o| o.dx),
                dy: offset.map(|o| o.dy),
            },
            SlideEdit::InsertTable { slide, rows, cols } => {
                SlideObjectEdit::InsertTable { slide, rows, cols }
            }
            SlideEdit::EditTable {
                shape: Shape { slide, shape_id },
                action,
                row,
                col,
            } => SlideObjectEdit::Table {
                slide,
                shape_id,
                action,
                row,
                col,
            },
            SlideEdit::InsertChart {
                slide,
                chart: kind,
                data,
            } => SlideObjectEdit::InsertChart { slide, kind, data },
            SlideEdit::ChartData {
                shape: Shape { slide, shape_id },
                data,
            } => SlideObjectEdit::SetChartData {
                slide,
                shape_id,
                data,
            },
        };
        object(s, t, edit, Vec::new(), base, m)
    }
}

/// Runs a write of the deck `id`, which the page read as `base`.
fn save(
    s: &Office,
    id: &str,
    base: &str,
    write: impl FnOnce(&Session, &Target, &Precondition, &WriteMeta<'_>) -> Done,
) -> Result<Written> {
    let t = s.files.writable(id)?;
    let version = Version::from(base);
    let (deck, done) = writing(s, &t, &version, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        write(
            &s.session,
            &t,
            &Precondition::Version(version.clone()),
            &meta,
        )
    })?;
    Ok(Written::of(base, Some(&deck.write), done))
}

pub fn edit(s: &Office, id: &str, edit: SlideEdit, base: &str) -> Result<Written> {
    save(s, id, base, |s, t, base, m| edit.write(s, t, base, m))
}

/// Puts the picture `bytes` on slide `slide`, in the place of the picture `shape_id` when it is
/// given.
pub fn insert_picture(
    s: &Office,
    id: &str,
    slide: usize,
    shape_id: Option<u32>,
    bytes: Vec<u8>,
    base: &str,
) -> Result<Written> {
    check_picture(&bytes)?;
    // Only the name of the bytes in the call: the engine reads their type from them.
    let image_path = "picture".to_string();
    let edit = match shape_id {
        Some(shape_id) => SlideObjectEdit::ReplaceImage {
            slide,
            shape_id,
            image_path,
        },
        None => SlideObjectEdit::InsertPicture { slide, image_path },
    };
    save(s, id, base, |s, t, base, m| {
        object(s, t, edit, bytes, base, m)
    })
}

#[tauri::command(async, rename = "deck_edit")]
pub async fn deck_edit_command(
    app: App<'_>,
    id: String,
    edit: SlideEdit,
    base: String,
) -> Result<Written> {
    blocking(app, move |s| self::edit(s, &id, edit, &base)).await
}

/// Apart from the other edits, whose JSON would hold the bytes twice.
#[tauri::command(async, rename = "deck_insert_picture")]
pub async fn deck_insert_picture_command(
    app: App<'_>,
    id: String,
    slide: usize,
    shape_id: Option<u32>,
    bytes: Vec<u8>,
    base: String,
) -> Result<Written> {
    blocking(app, move |s| {
        insert_picture(s, &id, slide, shape_id, bytes, &base)
    })
    .await
}
