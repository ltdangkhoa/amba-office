//! Pictures, shapes and charts on a sheet: move, resize, delete, link, and what a chart shows.
//!
//! An object is named by its sheet and its `anchor`, its place among the objects of the sheet
//! (`SheetChart::anchor`). A chart edit is an operation ([`chart_op`]). The other changes are not:
//! [`DrawingChange`] rewrites the file's bytes, a `.xlsx` in its package and a `.xls` in its own
//! records. [`Session::change_drawing`] writes one.

use amba_office::edit::Edited;
use amba_office::xlsx::drawing_edit::{delete_drawing, move_drawing, Placement};
use amba_office::xlsx::drawing_link_edit::set_drawing_link;
use amba_office::xlsx::ops::{parse_ops, Op};
use amba_office::xlsx::view::DrawingLink;
use serde_json::Value;

use crate::edit::{EditStep, Format};
use crate::older::xls::drawing_edit::{edit_drawing, DrawingEdit};
pub use crate::older::{xls::SaveError, EditedXls};
use crate::{Precondition, Session, SessionError, Target, Version, WriteMeta, WriteOutcome};

/// The operations [`chart_op`] makes.
pub const CHART_OPS: [&str; 5] = [
    "set_chart_title",
    "set_chart_type",
    "set_chart_series_range",
    "set_chart_legend",
    "set_axis_title",
];

/// The operation of `edit`, an object with one of [`CHART_OPS`] as `op` and its fields, on the
/// chart at `anchor` of `sheet`. Any sheet or anchor in `edit` is ignored. The file is not read.
pub fn chart_op(sheet: &str, anchor: u32, edit: &Value) -> Result<Op, SessionError> {
    let invalid = |m: String| SessionError::invalid("chart_edit", m);
    let Value::Object(fields) = edit else {
        return Err(invalid("a chart edit is an object with an op".into()));
    };
    let name = fields.get("op").and_then(Value::as_str).unwrap_or_default();
    if !CHART_OPS.contains(&name) {
        return Err(invalid(format!("not a chart edit: {name:?}")));
    }
    if sheet.trim().is_empty() {
        return Err(SessionError::invalid("no_sheet", "no sheet named"));
    }
    let mut v = fields.clone();
    v.insert("sheet".into(), Value::from(sheet));
    v.insert("anchor".into(), Value::from(anchor));
    let mut ops = parse_ops(&Value::Array(vec![Value::Object(v)])).map_err(invalid)?;
    ops.pop().ok_or_else(|| invalid("empty chart edit".into()))
}

/// One change of a picture, shape, group or chart.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum DrawingChange<'a> {
    /// It moves to this box, or gets its size.
    Move(&'a Placement),
    /// It goes.
    Delete,
    /// It gets this link, or loses the one it has. Not for a `.xls`.
    Link(Option<&'a DrawingLink>),
}

impl DrawingChange<'_> {
    /// Changes the object in the package `input`.
    pub fn in_package(&self, input: &[u8], sheet: &str, anchor: u32) -> Result<Edited, String> {
        match self {
            Self::Move(to) => move_drawing(input, sheet, anchor, to),
            Self::Delete => delete_drawing(input, sheet, anchor),
            Self::Link(link) => set_drawing_link(input, sheet, anchor, *link).map_err(Into::into),
        }
    }

    /// Changes the object in the `.xls` file `input`.
    pub fn in_xls(&self, input: &[u8], sheet: &str, anchor: u32) -> Result<EditedXls, SaveError> {
        let edit = match self {
            Self::Move(to) => DrawingEdit::Move(to),
            Self::Delete => DrawingEdit::Delete,
            Self::Link(_) => {
                return Err(SaveError {
                    code: "xls_edit_unsupported",
                    reason: "a drawing's link cannot be saved into an .xls yet".into(),
                })
            }
        };
        edit_drawing(input, sheet, anchor, edit)
    }
}

impl Session {
    /// Changes the picture, shape, group or chart at `anchor` of `sheet`, with the same version
    /// check, undo copy and checks as every other write. An `.xlsb` is refused.
    pub fn change_drawing(
        &self,
        t: &Target,
        sheet: &str,
        anchor: u32,
        change: &DrawingChange<'_>,
        base: &Version,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        let format = Format::of(&t.path)?;
        let base = Precondition::Version(base.clone());
        self.edit_by(t, &base, m, |input| match format {
            Format::Xls => match change.in_xls(input, sheet, anchor) {
                Ok(e) => Ok(EditStep::Xls(Box::new(e))),
                Err(e) => Err(SessionError::invalid(e.code, e.reason)),
            },
            Format::Xlsb => Err(SessionError::invalid(
                "xlsb_edit_unsupported",
                "a drawing cannot be changed in an .xlsb",
            )),
            Format::Xlsx => match change.in_package(input, sheet, anchor) {
                Ok(e) => Ok(EditStep::Package(Box::new(e))),
                Err(e) => Err(SessionError::invalid("edit", e)),
            },
        })
    }
}

#[cfg(test)]
#[path = "plan_objects_tests.rs"]
mod tests;
