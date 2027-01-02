//! Changes to what lies over the cells: pictures, shapes and charts.

use amba_office::xlsx::drawing_edit::Placement;
use amba_office::xlsx::view::DrawingLink;
use amba_office_session::plan_charts::{chart_of_cells, NewChart};
use amba_office_session::plan_objects::{chart_op, DrawingChange};
use amba_office_session::{Actor, Version, WriteMeta};
use serde::Deserialize;
use serde_json::Value;

use crate::changes::{apply, change, Saved};
use crate::edits::{writing, TOOL};
use crate::{blocking, App, Office, Result};

/// One change of a picture, shape, group or chart, as the page asks for it.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ObjectChange {
    /// It moves to this box, or gets its size.
    Move {
        to: Placement,
    },
    Delete,
    /// It gets this link; `null` takes the one it has away.
    Link {
        link: Option<DrawingLink>,
    },
}

impl ObjectChange {
    fn as_drawing(&self) -> DrawingChange<'_> {
        match self {
            Self::Move { to } => DrawingChange::Move(to),
            Self::Delete => DrawingChange::Delete,
            Self::Link { link } => DrawingChange::Link(link.as_ref()),
        }
    }
}

/// Changes the object at `anchor`, its place among the objects of `sheet`.
pub fn change_object(
    s: &Office,
    id: &str,
    sheet: &str,
    anchor: u32,
    c: &ObjectChange,
    base: &str,
) -> Result<Saved> {
    let t = s.files.writable(id)?;
    let (base, c) = (Version::from(base), c.as_drawing());
    let out = writing(s, &t, &base, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        s.session
            .change_drawing(&t, sheet, anchor, &c, &base, &meta)
    })?;
    Ok(Saved::from(&out))
}

/// Changes what a chart shows. `edit` is one of the session's `CHART_OPS` with its fields.
pub fn edit_chart(
    s: &Office,
    id: &str,
    sheet: &str,
    anchor: u32,
    edit: &Value,
    base: &str,
) -> Result<Saved> {
    let op = chart_op(sheet, anchor, edit)?;
    Ok(Saved::from(&apply(s, id, &[op], base)?))
}

/// Draws a new chart of cells of `sheet`.
pub fn add_chart(s: &Office, id: &str, sheet: &str, chart: &NewChart, base: &str) -> Result<Saved> {
    let done = change(s, id, base, |wb| {
        Ok((vec![chart_of_cells(wb, sheet, chart)?], ()))
    })?;
    Ok(done.0)
}

#[tauri::command(async, rename = "add_chart")]
pub async fn add_chart_command(
    app: App<'_>,
    id: String,
    sheet: String,
    chart: NewChart,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| add_chart(s, &id, &sheet, &chart, &base)).await
}

/// Moves, resizes, deletes or links a picture, shape, group or chart.
#[tauri::command(async, rename = "change_object")]
pub async fn change_object_command(
    app: App<'_>,
    id: String,
    sheet: String,
    anchor: u32,
    change: ObjectChange,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| {
        change_object(s, &id, &sheet, anchor, &change, &base)
    })
    .await
}

#[tauri::command(async, rename = "edit_chart")]
pub async fn edit_chart_command(
    app: App<'_>,
    id: String,
    sheet: String,
    anchor: u32,
    edit: Value,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| {
        edit_chart(s, &id, &sheet, anchor, &edit, &base)
    })
    .await
}
