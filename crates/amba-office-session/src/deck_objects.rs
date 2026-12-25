//! Changes of what stands on a slide: notes, pictures, tables, charts, shapes and the layout.
//!
//! A change is a [`SlideObjectEdit`]. [`plan`](SlideObjectEdit::plan) checks it and gets its
//! picture; [`Session::edit_slide_object`] writes it, one write and one step to undo each.

use std::collections::BTreeSet;
use std::path::Path;

use amba_office::edit_pptx::edit_pptx_bytes;
use amba_office::pptx::apply::Inputs;
use amba_office::pptx::ops::{parse_ops, DeckScope, Op};
use amba_office::pptx::shapes::{at, find, sp_tree, ShapeSel};
use amba_office::pptx::table;
use amba_office::verifier::xml::El;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::deck::{refuse_on_ppt, EditedDeck};
use crate::deck_slides::{open_package, unreadable};
use crate::{DeckOptions, DeckOutcome, Precondition, Session, SessionError, Target, WriteMeta};

/// Longest speaker notes, bytes.
pub const MAX_NOTES_BYTES: usize = 200_000;
/// Most rows of a new table.
pub const MAX_TABLE_ROWS: usize = 10;
/// Most columns of a new table.
pub const MAX_TABLE_COLS: usize = 8;
/// Most categories of a chart.
pub const MAX_CATEGORIES: usize = 50;
/// Most series of a chart.
pub const MAX_SERIES: usize = 20;
/// Most shapes of one paste.
pub const MAX_PASTE: usize = 50;
/// The changes of [`SlideObjectEdit::Table`].
pub const TABLE_ACTIONS: [&str; 6] = [
    "row_above",
    "row_below",
    "col_left",
    "col_right",
    "delete_row",
    "delete_col",
];
const CHART_KINDS: [&str; 4] = ["column", "bar", "line", "pie"];

/// The data of a chart: the names of the categories, and series with a value for each.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartData {
    /// The categories.
    pub categories: Vec<String>,
    /// The series.
    pub series: Vec<ChartSeries>,
}

/// A series of a chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChartSeries {
    /// Its name.
    pub name: String,
    /// Its value for each category; `None` for a gap.
    pub values: Vec<Option<f64>>,
}

impl ChartData {
    fn check(&self) -> Result<(), SessionError> {
        let n = self.categories.len();
        let series = self.series.len();
        if !(1..=MAX_CATEGORIES).contains(&n) || !(1..=MAX_SERIES).contains(&series) {
            return Err(refused(format!(
                "a chart needs 1 to {MAX_CATEGORIES} categories and 1 to {MAX_SERIES} series"
            )));
        }
        if self.series.iter().any(|s| s.values.len() != n) {
            return Err(refused("every series needs one value per category"));
        }
        Ok(())
    }

    fn series_json(&self) -> Value {
        let one = |s: &ChartSeries| json!({ "name": s.name, "values": s.values });
        self.series.iter().map(one).collect()
    }
}

/// One change of a slide. Slide numbers count from 1; lengths are EMU.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SlideObjectEdit {
    /// The speaker notes replaced.
    Notes {
        /// The slide.
        slide: usize,
        /// The new notes.
        text: String,
    },
    /// The image of a picture replaced, fitted into the picture's frame.
    ReplaceImage {
        /// The slide.
        slide: usize,
        /// The picture.
        shape_id: u32,
        /// Which image, for the `image` of [`SlideObjectEdit::plan`].
        image_path: String,
    },
    /// A shape deleted.
    DeleteShape {
        /// The slide.
        slide: usize,
        /// The shape.
        shape_id: u32,
    },
    /// Another layout for the slide.
    Layout {
        /// The slide.
        slide: usize,
        /// The number of the layout, as [`Session::slide_layouts`] counts.
        layout: usize,
    },
    /// A shape moved, resized and rotated.
    Transform {
        /// The slide.
        slide: usize,
        /// The shape.
        shape_id: u32,
        /// The left edge.
        x: i64,
        /// The top edge.
        y: i64,
        /// The width.
        cx: i64,
        /// The height.
        cy: i64,
        /// The rotation, 60000ths of a degree.
        rot: i64,
    },
    /// A picture inserted, centred and fitted into the slide.
    InsertPicture {
        /// The slide.
        slide: usize,
        /// Which image, for the `image` of [`SlideObjectEdit::plan`].
        image_path: String,
    },
    /// An empty table inserted, in the deck's own table style.
    InsertTable {
        /// The slide.
        slide: usize,
        /// Its rows.
        rows: usize,
        /// Its columns.
        cols: usize,
    },
    /// A chart inserted.
    InsertChart {
        /// The slide.
        slide: usize,
        /// `column`, `bar`, `line` or `pie`. A pie shows the first series.
        kind: String,
        /// Its data.
        data: ChartData,
    },
    /// The data of a chart replaced.
    SetChartData {
        /// The slide.
        slide: usize,
        /// The chart.
        shape_id: u32,
        /// The new data.
        data: ChartData,
    },
    /// A shape copied on its slide, a little aside and on top.
    Duplicate {
        /// The slide.
        slide: usize,
        /// The shape.
        shape_id: u32,
    },
    /// A shape moved in the order of the shapes.
    Reorder {
        /// The slide.
        slide: usize,
        /// The shape.
        shape_id: u32,
        /// `front`, `back`, `forward` or `backward`.
        to: String,
    },
    /// Copies of shapes pasted, from the same or another slide of the deck.
    Paste {
        /// The slide the copies come to.
        slide: usize,
        /// The slide of the shapes.
        from_slide: usize,
        /// The shapes.
        shape_ids: Vec<u32>,
        /// Delete the shapes themselves.
        cut: bool,
        /// How far right of the shapes the copies stand; `None` for the engine's choice.
        dx: Option<i64>,
        /// How far below.
        dy: Option<i64>,
    },
    /// A row or column of a table inserted or deleted at a cell, from 0.
    Table {
        /// The slide.
        slide: usize,
        /// The table.
        shape_id: u32,
        /// One of [`TABLE_ACTIONS`].
        action: String,
        /// The cell's row.
        row: usize,
        /// The cell's column.
        col: usize,
    },
}

/// A [`SlideObjectEdit`] ready to be written.
#[derive(Debug, Clone)]
pub struct ObjectPlan {
    edit: SlideObjectEdit,
    ops: Vec<Op>,
    media: Vec<(String, Vec<u8>)>,
}

/// A change of a slide, saved.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SlideObjectOutcome {
    /// The write.
    pub deck: DeckOutcome,
    /// The shape that was inserted, copied or pasted (the last of several).
    pub shape_id: Option<u32>,
}

fn refused(message: impl Into<String>) -> SessionError {
    SessionError::invalid("edit", message)
}

impl SlideObjectEdit {
    /// Checks the change and turns it into the engine's operations. `image` answers the image
    /// named by the change as a file name with its extension and the bytes of a PNG or JPEG file.
    pub fn plan(
        self,
        image: impl FnOnce(&str) -> Result<(String, Vec<u8>), SessionError>,
    ) -> Result<ObjectPlan, SessionError> {
        let media = match &self {
            Self::ReplaceImage { image_path, .. } | Self::InsertPicture { image_path, .. } => {
                vec![image(image_path)?]
            }
            _ => Vec::new(),
        };
        let key = media.first().map_or("", |(key, _)| key.as_str());
        let ops = parse_ops(&self.engine_ops(key)?).map_err(refused)?;
        Ok(ObjectPlan {
            edit: self,
            ops,
            media,
        })
    }

    /// Refuses a change that the file `path` cannot hold because of its format: a new object in
    /// a `.ppt`.
    pub fn check_file(&self, path: &Path) -> Result<(), SessionError> {
        let adds = matches!(
            self,
            Self::InsertPicture { .. }
                | Self::InsertTable { .. }
                | Self::InsertChart { .. }
                | Self::SetChartData { .. }
                | Self::Duplicate { .. }
                | Self::Paste { .. }
                | Self::Table { .. }
        );
        if adds {
            refuse_on_ppt(path, &self.label())?;
        }
        Ok(())
    }

    /// The engine's operations as JSON, the image under the name `image`.
    fn engine_ops(&self, image: &str) -> Result<Value, SessionError> {
        Ok(match self {
            Self::Notes { slide, text } => {
                if text.len() > MAX_NOTES_BYTES {
                    return Err(refused("the notes are too long"));
                }
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                json!([{ "op": "set_notes", "slide": slide, "text": text }])
            }
            Self::DeleteShape { slide, shape_id } => {
                json!([{ "op": "delete_shape", "slide": slide, "shape_id": shape_id }])
            }
            Self::Layout { slide, layout } => {
                json!([{ "op": "change_layout", "slide": slide, "layout": layout }])
            }
            Self::Transform {
                slide,
                shape_id,
                x,
                y,
                cx,
                cy,
                rot,
            } => json!([{
                "op": "set_shape_xfrm", "slide": slide, "shape_id": shape_id,
                "x": x, "y": y, "cx": cx, "cy": cy, "rot": rot
            }]),
            Self::ReplaceImage {
                slide, shape_id, ..
            } => json!([{
                "op": "set_picture", "slide": slide, "shape_id": shape_id,
                "image": image, "fit": true
            }]),
            Self::InsertPicture { slide, .. } => {
                json!([{ "op": "add_picture", "slide": slide, "image": image, "centered": true }])
            }
            Self::InsertTable { slide, rows, cols } => {
                if !(1..=MAX_TABLE_ROWS).contains(rows) || !(1..=MAX_TABLE_COLS).contains(cols) {
                    return Err(refused(format!(
                        "a table has 1 to {MAX_TABLE_ROWS} rows and 1 to {MAX_TABLE_COLS} columns"
                    )));
                }
                let grid = vec![vec![Value::Null; *cols]; *rows];
                json!([{ "op": "add_table", "slide": slide, "rows": grid, "centered": true }])
            }
            Self::InsertChart { slide, kind, data } => {
                if !CHART_KINDS.contains(&kind.as_str()) {
                    return Err(refused("a chart is a column, bar, line or pie chart"));
                }
                data.check()?;
                let mut series = data.series_json();
                if kind == "pie" {
                    series = json!([series[0]]);
                }
                json!([{
                    "op": "add_chart", "slide": slide, "type": kind,
                    "categories": data.categories, "series": series, "centered": true
                }])
            }
            Self::SetChartData {
                slide,
                shape_id,
                data,
            } => {
                data.check()?;
                json!([{
                    "op": "set_chart_data", "slide": slide, "shape_id": shape_id,
                    "categories": data.categories, "series": data.series_json(),
                    "remove_other_series": true
                }])
            }
            Self::Duplicate { slide, shape_id } => {
                json!([{ "op": "duplicate_shape", "slide": slide, "shape_id": shape_id }])
            }
            Self::Reorder {
                slide,
                shape_id,
                to,
            } => {
                if !["front", "back", "forward", "backward"].contains(&to.as_str()) {
                    return Err(refused(
                        "a shape moves to the front, the back, forward or backward",
                    ));
                }
                json!([{ "op": "set_shape_order", "slide": slide, "shape_id": shape_id, "to": to }])
            }
            Self::Paste {
                slide,
                from_slide,
                shape_ids,
                cut,
                dx,
                dy,
            } => {
                if shape_ids.is_empty() || shape_ids.len() > MAX_PASTE {
                    return Err(refused(format!("paste 1 to {MAX_PASTE} shapes at a time")));
                }
                let mut ops = vec![json!({
                    "op": "paste_shapes", "slide": slide, "from_slide": from_slide,
                    "shape_ids": shape_ids, "dx": dx, "dy": dy
                })];
                if *cut {
                    ops.extend(shape_ids.iter().map(
                        |id| json!({ "op": "delete_shape", "slide": from_slide, "shape_id": id }),
                    ));
                }
                Value::Array(ops)
            }
            Self::Table {
                slide,
                shape_id,
                action,
                row,
                col,
            } => table_ops(*slide, *shape_id, action, *row, *col)?,
        })
    }

    /// What the change did, for the revision.
    fn label(&self) -> String {
        match self {
            Self::Notes { slide, .. } => format!("notes of slide {slide} edited"),
            Self::ReplaceImage {
                slide, shape_id, ..
            } => format!("image of shape {shape_id} on slide {slide} replaced"),
            Self::DeleteShape { slide, shape_id } => {
                format!("shape {shape_id} on slide {slide} deleted")
            }
            Self::Layout { slide, layout } => format!("layout {layout} set on slide {slide}"),
            Self::Transform {
                slide, shape_id, ..
            } => format!("shape {shape_id} on slide {slide} moved or resized"),
            Self::InsertPicture { slide, .. } => format!("picture inserted on slide {slide}"),
            Self::InsertTable { slide, rows, cols } => {
                format!("{rows}x{cols} table inserted on slide {slide}")
            }
            Self::InsertChart { slide, kind, .. } => {
                format!("{kind} chart inserted on slide {slide}")
            }
            Self::SetChartData {
                slide, shape_id, ..
            } => format!("data of chart {shape_id} on slide {slide} edited"),
            Self::Duplicate { slide, shape_id } => {
                format!("shape {shape_id} on slide {slide} duplicated")
            }
            Self::Reorder {
                slide,
                shape_id,
                to,
            } => format!("shape {shape_id} on slide {slide} moved ({to})"),
            Self::Paste {
                slide,
                from_slide,
                shape_ids,
                cut,
                ..
            } => {
                let verb = if *cut { "moved" } else { "pasted" };
                let n = shape_ids.len();
                format!("{n} shape(s) {verb} from slide {from_slide} to slide {slide}")
            }
            Self::Table {
                slide,
                shape_id,
                action,
                row,
                col,
            } => {
                let (row, col) = (row + 1, col + 1);
                let what = match action.as_str() {
                    "row_above" => format!("row inserted above row {row}"),
                    "row_below" => format!("row inserted below row {row}"),
                    "col_left" => format!("column inserted left of column {col}"),
                    "col_right" => format!("column inserted right of column {col}"),
                    "delete_row" => format!("row {row} deleted"),
                    _ => format!("column {col} deleted"),
                };
                format!("table {shape_id} on slide {slide}: {what}")
            }
        }
    }

    /// The shape the change added, by what it declared to have changed.
    fn added(&self, scope: &DeckScope) -> Option<u32> {
        match self {
            // One new shape, and new shapes get the highest ids.
            Self::InsertPicture { .. }
            | Self::InsertTable { .. }
            | Self::InsertChart { .. }
            | Self::Duplicate { .. } => scope.shapes.values().flatten().max().copied(),
            Self::Paste {
                slide,
                from_slide,
                shape_ids,
                cut,
                ..
            } => pasted_id(scope, shape_ids, *cut, slide == from_slide),
            _ => None,
        }
    }
}

/// The id of the last shape a paste added: the highest one of the scope, without what a cut
/// deleted. Ids repeat from slide to slide, so a cut across slides is told apart by the scope
/// entry that holds exactly the deleted ids.
fn pasted_id(scope: &DeckScope, shape_ids: &[u32], cut: bool, same_slide: bool) -> Option<u32> {
    let deleted: BTreeSet<u32> = shape_ids.iter().copied().collect();
    let all = || scope.shapes.values();
    if !cut {
        return all().flatten().max().copied();
    }
    if same_slide {
        let new = all().flatten().filter(|id| !deleted.contains(id));
        return new.max().copied();
    }
    let added = all().filter(|s| **s != deleted).flatten().max().copied();
    added.or_else(|| all().flatten().max().copied())
}

/// The engine's operation for a change at the cell (`row`, `col`) of a table.
fn table_ops(
    slide: usize,
    shape_id: u32,
    action: &str,
    row: usize,
    col: usize,
) -> Result<Value, SessionError> {
    let (r, c) = (row + 1, col + 1);
    let mut op = match action {
        "row_above" => json!({ "op": "add_table_rows", "rows": [[]], "after": row, "copy_row": r }),
        "row_below" => json!({ "op": "add_table_rows", "rows": [[]], "after": r, "copy_row": r }),
        "col_left" => json!({ "op": "add_table_columns", "after": col }),
        "col_right" => json!({ "op": "add_table_columns", "after": c }),
        "delete_row" => json!({ "op": "delete_table_rows", "from": r }),
        "delete_col" => json!({ "op": "delete_table_columns", "from": c }),
        _ => {
            return Err(refused(format!(
                "a table edit is one of {}",
                TABLE_ACTIONS.join(", ")
            )))
        }
    };
    op["slide"] = json!(slide);
    op["shape_id"] = json!(shape_id);
    Ok(json!([op]))
}

/// The data of a chart in a deck.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ChartRead {
    /// Its data.
    pub data: ChartData,
    /// [`SlideObjectEdit::SetChartData`] can change it: a chart of a plain type.
    pub editable: bool,
}

/// The grid of a table as the file has it. A row that its text makes taller is drawn taller.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TableGrid {
    /// The widths of the columns, EMU.
    pub cols: Vec<i64>,
    /// The heights of the rows, EMU.
    pub rows: Vec<i64>,
}

impl Session {
    /// Writes one change of a slide.
    pub fn edit_slide_object(
        &self,
        t: &Target,
        plan: &ObjectPlan,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<SlideObjectOutcome, SessionError> {
        plan.edit.check_file(&t.path)?;
        let deck = self.edit_deck(t, base, DeckOptions::default(), m, |package| {
            let inputs = Inputs {
                media: &plan.media,
                limit: None,
            };
            let e = edit_pptx_bytes(package, &plan.ops, &inputs, false).map_err(refused)?;
            Ok(EditedDeck {
                bytes: e.bytes,
                scope: e.scope,
                applied: vec![plan.edit.label()],
            })
        })?;
        Ok(SlideObjectOutcome {
            shape_id: plan.edit.added(&deck.report.scope),
            deck,
        })
    }

    /// The data of the chart `shape_id` on slide `slide` (from 1). Not for a `.ppt`.
    pub fn slide_chart(
        &self,
        t: &Target,
        slide: usize,
        shape_id: u32,
    ) -> Result<ChartRead, SessionError> {
        let mut deck = open_package(self.deck_file(t)?)?;
        let info = deck.inspect(Some(slide)).map_err(unreadable)?;
        let is_it =
            |s: &&Value| s["id"].as_u64() == Some(u64::from(shape_id)) && s["kind"] == "chart";
        let shapes = info["slides"][0]["shapes"].as_array();
        let shape = shapes
            .and_then(|a| a.iter().find(is_it))
            .ok_or_else(|| refused("the shape is not a chart"))?;
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let chart = &shape["chart"];
        let series = list(&chart["series"]);
        let series = series.iter().map(|s| ChartSeries {
            name: text(&s["name"]),
            values: list(&s["values"]).iter().map(Value::as_f64).collect(),
        });
        let categories = list(&chart["series"][0]["categories"]);
        Ok(ChartRead {
            data: ChartData {
                categories: categories.iter().map(text).collect(),
                series: series.collect(),
            },
            editable: chart["editable"].as_bool().unwrap_or(false),
        })
    }

    /// The grid of the table `shape_id` on slide `slide` (from 1). Not for a `.ppt`.
    pub fn slide_table(
        &self,
        t: &Target,
        slide: usize,
        shape_id: u32,
    ) -> Result<TableGrid, SessionError> {
        let mut deck = open_package(self.deck_file(t)?)?;
        let s = deck.slide(slide).map_err(refused)?;
        let root = &deck.doc(&s.part).map_err(unreadable)?.root;
        let sel = ShapeSel {
            shape_id: Some(shape_id),
            ..Default::default()
        };
        let found = find(root, &sel).map_err(refused)?;
        let frame = sp_tree(root)
            .ok()
            .and_then(|t| at(t, &found.path))
            .ok_or_else(|| refused("the shape is gone"))?;
        let t = table::tbl(frame).ok_or_else(|| refused("the shape is not a table"))?;
        let emu = |e: &El, k: &str| e.get(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        let grid = t.child("tblGrid").into_iter().flat_map(|g| g.els());
        let cols = grid.filter(|e| e.local() == "gridCol");
        let rows = t.els().filter(|e| e.local() == "tr");
        Ok(TableGrid {
            cols: cols.map(|e| emu(e, "w")).collect(),
            rows: rows.map(|e| emu(e, "h")).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(action: &str, row: usize, col: usize) -> Value {
        table_ops(2, 7, action, row, col).unwrap()[0].clone()
    }

    #[test]
    fn each_action_names_one_engine_op_with_one_based_numbers() {
        assert_eq!(
            op("row_above", 0, 1),
            json!({
                "op": "add_table_rows", "rows": [[]], "after": 0, "copy_row": 1,
                "slide": 2, "shape_id": 7
            })
        );
        assert_eq!(op("row_below", 2, 0)["after"], 3);
        assert_eq!(
            op("col_left", 0, 2),
            json!({ "op": "add_table_columns", "after": 2, "slide": 2, "shape_id": 7 })
        );
        assert_eq!(op("col_right", 0, 2)["after"], 3);
        assert_eq!(op("delete_row", 4, 0)["from"], 5);
        assert_eq!(op("delete_col", 0, 0)["op"], "delete_table_columns");
        assert!(table_ops(1, 1, "merge", 0, 0).is_err());
    }
}
