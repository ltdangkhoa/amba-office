//! The typed op batch of `presentation_edit` (JSON `{"op": "...", ...}`) and the scope the
//! ops declare. Slides are addressed by 1-based number in the deck as it is when the op
//! runs (after earlier ops); the scope records stable slide ids and shape ids, which the
//! verification gate checks the output against.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use super::chart::SeriesIn;
use super::chart_labels::LabelSpec;
use super::shapes::ShapeSel;
use super::text::ParaSpec;
use super::timing::MotionStep;
use super::EResult;

/// Most ops one `presentation_edit` batch may contain.
pub const MAX_OPS: usize = 300;

/// Explicit geometry in EMU (914 400 per inch); any missing value falls back to the
/// default frame (a placeholder's frame, the layout's content area, or the slide).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Geom {
    /// Left edge in EMU; `None` uses the default frame's.
    #[serde(default)]
    pub x: Option<i64>,
    /// Top edge in EMU; `None` uses the default frame's.
    #[serde(default)]
    pub y: Option<i64>,
    /// Width in EMU; `None` uses the default frame's.
    #[serde(default)]
    pub cx: Option<i64>,
    /// Height in EMU; `None` uses the default frame's.
    #[serde(default)]
    pub cy: Option<i64>,
    /// The default frame is the middle 80% of the slide instead of the layout's body area (the
    /// owner's "insert"); ignored when a placeholder is named.
    #[serde(default)]
    pub centered: bool,
}

/// Text given either as one string or as a list of paragraphs (JSON untagged).
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum TextIn {
    /// One string; each `\n` starts a new paragraph.
    One(String),
    /// Explicit paragraphs, with optional runs, levels and bullets.
    Paras(Vec<ParaSpec>),
}

impl TextIn {
    /// The text as a list of paragraphs (a string is split at `\n`).
    pub fn paras(&self) -> Vec<ParaSpec> {
        match self {
            TextIn::One(s) => s
                .split('\n')
                .map(|l| ParaSpec::Text(l.to_string()))
                .collect(),
            TextIn::Paras(p) => p.clone(),
        }
    }
}

/// One `presentation_edit` operation, tagged by the JSON field `op` (snake_case variant
/// name, e.g. `{"op": "set_text", ...}`). Row, column, slide and position numbers are 1-based.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Op {
    /// Replaces every paragraph of a shape's text, keeping the paragraph and run formatting of
    /// the text it replaces. Tables and charts have their own ops.
    SetText {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (`shape_id`, `shape_name`, `placeholder`,
        /// `placeholder_idx`; see [`ShapeSel`]).
        #[serde(flatten)]
        shape: ShapeSel,
        /// New text; used when `paragraphs` is absent.
        #[serde(default)]
        text: Option<TextIn>,
        /// New paragraphs; win over `text`. One of the two is required.
        #[serde(default)]
        paragraphs: Option<Vec<ParaSpec>>,
    },
    /// Finds and replaces text across runs (a match spanning runs keeps the first run's
    /// formatting). Fails when the text is not found.
    ReplaceText {
        /// Slide to search; `None` searches every slide the declared scope allows.
        #[serde(default)]
        slide: Option<usize>,
        /// Optional shape selector (see [`ShapeSel`]); when empty, every shape on the slide.
        #[serde(flatten)]
        shape: ShapeSel,
        /// Exact text to find (case-sensitive, must not be empty).
        find: String,
        /// Replacement text.
        replace: String,
        /// `true` (default) replaces every occurrence; `false` only the first one found.
        #[serde(default = "yes")]
        all: bool,
        /// Also search the speaker notes (default `false`).
        #[serde(default)]
        include_notes: bool,
    },
    /// Replaces a slide's speaker notes, creating the notes page when the slide has none. Text
    /// given as one string is compared with the notes: what it does not change keeps its
    /// formats, links and fields. Paragraphs replace all of them.
    SetNotes {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// The notes text.
        text: TextIn,
    },
    /// Adds a slide from a layout and fills its placeholders. Placeholders still empty when
    /// the deck is saved are removed.
    AddSlide {
        /// Layout name (exact, then case- and space-insensitive) or 1-based layout number counted
        /// across all masters.
        layout: Value,
        /// 1-based master number that narrows the layout search; `None` searches every master.
        #[serde(default)]
        master: Option<usize>,
        /// 1-based position of the new slide; `None` or a number past the end appends it.
        #[serde(default)]
        position: Option<usize>,
        /// Text for the title placeholder (a `ctrTitle` placeholder also counts).
        #[serde(default)]
        title: Option<String>,
        /// Text for the subtitle placeholder.
        #[serde(default)]
        subtitle: Option<String>,
        /// Text for the body placeholder (the lowest idx); JSON alias `bullets`.
        #[serde(default, alias = "bullets")]
        body: Option<TextIn>,
        /// Placeholder → text: keys are a type (`title`, `body`, `subTitle`, …) or `idx:N`.
        #[serde(default)]
        placeholders: BTreeMap<String, TextIn>,
        /// Speaker notes for the new slide.
        #[serde(default)]
        notes: Option<TextIn>,
    },
    /// Copies a slide (charts and their workbooks and notes are copied; media are shared).
    DuplicateSlide {
        /// 1-based number of the slide to copy.
        slide: usize,
        /// 1-based position of the copy; `None` puts it right after the original.
        #[serde(default)]
        position: Option<usize>,
    },
    /// Deletes a slide and every part only it used (notes, charts, media no other slide uses).
    DeleteSlide {
        /// 1-based number of the slide to delete.
        slide: usize,
    },
    /// Moves a slide to another position.
    MoveSlide {
        /// 1-based number of the slide to move.
        slide: usize,
        /// 1-based target position; a number past the end moves it to the end.
        to: usize,
    },
    /// Gives a slide another layout; its placeholder content moves to the matching
    /// placeholders of the new layout (content with no counterpart keeps its place).
    ChangeLayout {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Layout name or 1-based layout number counted across all masters.
        layout: Value,
        /// 1-based master number that narrows the layout search.
        #[serde(default)]
        master: Option<usize>,
    },
    /// Deletes one shape; images and charts nothing refers to any more are removed.
    DeleteShape {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (`shape_id`, `shape_name`, `placeholder`,
        /// `placeholder_idx`; see [`ShapeSel`]).
        #[serde(flatten)]
        shape: ShapeSel,
    },
    /// Duplicates one top-level shape (the owner's ⌘D; not offered to the agent): a copy with
    /// new ids on top of the z-order, nudged by `dx`/`dy` (default a quarter inch). Placeholders,
    /// SmartArt and embedded objects are refused.
    DuplicateShape {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]).
        #[serde(flatten)]
        shape: ShapeSel,
        /// Horizontal offset of the copy in EMU.
        #[serde(default)]
        dx: Option<i64>,
        /// Vertical offset of the copy in EMU.
        #[serde(default)]
        dy: Option<i64>,
    },
    /// Copies top-level shapes of `from_slide` onto the top of `slide` (the owner's paste; not
    /// offered to the agent): new ids, an image gets a relationship on `slide`, a chart its own
    /// part. Offset by `dx`/`dy` (default a quarter inch on the same slide, none on another).
    PasteShapes {
        /// 1-based number of the slide that receives the copies.
        slide: usize,
        /// 1-based number of the slide to copy from; `None`: `slide`.
        #[serde(default)]
        from_slide: Option<usize>,
        /// Ids of the shapes to copy, in z-order.
        shape_ids: Vec<u32>,
        /// Horizontal offset of the copies in EMU.
        #[serde(default)]
        dx: Option<i64>,
        /// Vertical offset of the copies in EMU.
        #[serde(default)]
        dy: Option<i64>,
    },
    /// Moves one shape in the z-order of its slide or group (the owner's Sắp xếp menu; not
    /// offered to the agent).
    SetShapeOrder {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]).
        #[serde(flatten)]
        shape: ShapeSel,
        /// Where to move it.
        to: ZOrder,
    },
    /// Moves, resizes and rotates one shape (the owner's drag in the viewer; not offered to
    /// the agent). Omitted `x`/`y`/`cx`/`cy` keep the shape's current frame, resolved from its
    /// layout placeholder when it has none of its own; omitted `rot` keeps the rotation.
    SetShapeXfrm {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]).
        #[serde(flatten)]
        shape: ShapeSel,
        /// Left edge in EMU.
        #[serde(default)]
        x: Option<i64>,
        /// Top edge in EMU.
        #[serde(default)]
        y: Option<i64>,
        /// Width in EMU.
        #[serde(default)]
        cx: Option<i64>,
        /// Height in EMU.
        #[serde(default)]
        cy: Option<i64>,
        /// Rotation in 60000ths of a degree (reduced to one turn; `0` clears it).
        #[serde(default)]
        rot: Option<i64>,
    },
    /// Writes cell values into an existing table, keeping cell formatting; rows past the end
    /// are added as copies of `copy_row`. The frame height follows the rows.
    SetTable {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]); when empty, the table
        /// is picked by `table`, or is the slide's only table.
        #[serde(flatten)]
        shape: ShapeSel,
        /// 1-based number of the table among the slide's top-level tables, used when no shape
        /// selector is given; `None` requires the slide to have exactly one table.
        #[serde(default)]
        table: Option<usize>,
        /// Cell values row by row (JSON strings, numbers or booleans; `null` is an empty cell; `\n`
        /// in a string starts a new paragraph). Each row must fit the table's columns from `start_col`.
        rows: Vec<Vec<Value>>,
        /// 1-based row of the first value (default 1).
        #[serde(default = "one")]
        start_row: usize,
        /// 1-based column of the first value (default 1).
        #[serde(default = "one")]
        start_col: usize,
        /// 1-based row whose formatting added rows copy; `None` copies the last row.
        #[serde(default)]
        copy_row: Option<usize>,
    },
    /// Inserts rows into an existing table as copies of an existing row; short rows are
    /// padded with empty cells.
    AddTableRows {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]); when empty, the table
        /// is picked by `table`, or is the slide's only table.
        #[serde(flatten)]
        shape: ShapeSel,
        /// 1-based number of the table among the slide's top-level tables, used when no shape
        /// selector is given; `None` requires the slide to have exactly one table.
        #[serde(default)]
        table: Option<usize>,
        /// Cell values row by row (JSON strings, numbers or booleans; `null` is an empty cell; `\n`
        /// in a string starts a new paragraph).
        rows: Vec<Vec<Value>>,
        /// 1-based row after which the rows go; `0` puts them first; `None` appends them.
        #[serde(default)]
        after: Option<usize>,
        /// 1-based row whose formatting the new rows copy; `None` copies the `after` row (the
        /// first row for `after: 0`), else the last row.
        #[serde(default)]
        copy_row: Option<usize>,
    },
    /// Deletes consecutive rows of an existing table (at least one row must remain).
    DeleteTableRows {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]); when empty, the table
        /// is picked by `table`, or is the slide's only table.
        #[serde(flatten)]
        shape: ShapeSel,
        /// 1-based number of the table among the slide's top-level tables, used when no shape
        /// selector is given; `None` requires the slide to have exactly one table.
        #[serde(default)]
        table: Option<usize>,
        /// 1-based first row to delete.
        from: usize,
        /// Number of rows to delete (default 1).
        #[serde(default = "one")]
        count: usize,
    },
    /// Inserts empty columns into an existing table as copies of an existing column (width
    /// and cell properties); merges the insert falls inside grow. A table that would cross the
    /// slide's right edge is narrowed to fit, keeping at least its old width.
    AddTableColumns {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]).
        #[serde(flatten)]
        shape: ShapeSel,
        /// 1-based number of the table among the slide's top-level tables, used when no shape
        /// selector is given; `None` requires the slide to have exactly one table.
        #[serde(default)]
        table: Option<usize>,
        /// 1-based column after which the columns go; `0` puts them first; `None` appends them.
        #[serde(default)]
        after: Option<usize>,
        /// Number of columns to add (default 1).
        #[serde(default = "one")]
        count: usize,
    },
    /// Deletes consecutive columns of an existing table (at least one column must remain); the
    /// table gets narrower by their width.
    DeleteTableColumns {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]).
        #[serde(flatten)]
        shape: ShapeSel,
        /// 1-based number of the table among the slide's top-level tables, used when no shape
        /// selector is given; `None` requires the slide to have exactly one table.
        #[serde(default)]
        table: Option<usize>,
        /// 1-based first column to delete.
        from: usize,
        /// Number of columns to delete (default 1).
        #[serde(default = "one")]
        count: usize,
    },
    /// Adds a new table (at most 5 000 cells); the first row is the style's header row.
    AddTable {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Cell values row by row (JSON strings, numbers or booleans; `null` is an empty cell; `\n`
        /// in a string starts a new paragraph). The widest row sets the column count.
        rows: Vec<Vec<Value>>,
        /// Position and size in EMU, flattened into the op object (`x`, `y`, `cx`, `cy`); see [`Geom`].
        #[serde(flatten)]
        geom: Geom,
        /// Put the table in this placeholder's frame (an empty placeholder is replaced).
        #[serde(default, rename = "in_placeholder")]
        in_placeholder: Option<String>,
        /// Table style GUID, e.g. `{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}`; `None` uses the
        /// deck's default table style, else that built-in style.
        #[serde(default)]
        style_id: Option<String>,
    },
    /// Rewrites a native chart's data (bar, column, line, pie, doughnut, area, radar, stock) and its
    /// embedded workbook; series formatting is kept and added series copy the last one.
    SetChartData {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]); when empty, the chart
        /// is picked by `chart`, or is the slide's only chart.
        #[serde(flatten)]
        shape: ShapeSel,
        /// 1-based number of the chart among the slide's top-level charts, used when no shape
        /// selector is given; `None` requires the slide to have exactly one chart.
        #[serde(default)]
        chart: Option<usize>,
        /// New category labels (JSON values written as text); `None` keeps the current ones.
        #[serde(default)]
        categories: Option<Vec<Value>>,
        /// Series i replaces the chart's series i; a missing `name` or `values` keeps the current
        /// one. A new series must give its values; every series needs one value per category.
        #[serde(default)]
        series: Vec<SeriesIn>,
        /// Drop the series past the given list (default: they are kept).
        #[serde(default)]
        remove_other_series: bool,
        /// New chart title; `None` keeps the current title.
        #[serde(default)]
        title: Option<String>,
    },
    /// Sets the data labels of every series of a chart.
    SetDataLabels {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (see [`ShapeSel`]); when empty, the chart
        /// is picked by `chart`, or is the slide's only chart.
        #[serde(flatten)]
        shape: ShapeSel,
        /// 1-based number of the chart among the slide's top-level charts, used when no shape
        /// selector is given; `None` requires the slide to have exactly one chart.
        #[serde(default)]
        chart: Option<usize>,
        /// Label settings, flattened into the op object (see [`LabelSpec`]).
        #[serde(flatten)]
        labels: LabelSpec,
    },
    /// Adds a new native chart with an embedded workbook.
    AddChart {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Chart type, JSON field `type`: `column` (default), `bar`, `line`, `pie` (one series),
        /// `area` or `doughnut`.
        #[serde(rename = "type", default = "column")]
        kind: String,
        /// Chart title; `None` adds no title.
        #[serde(default)]
        title: Option<String>,
        /// Category labels (JSON values written as text); must not be empty.
        categories: Vec<Value>,
        /// At least one series, each with one value per category (`name` optional).
        series: Vec<SeriesIn>,
        /// Position and size in EMU, flattened into the op object (`x`, `y`, `cx`, `cy`); see [`Geom`].
        #[serde(flatten)]
        geom: Geom,
        /// Placeholder whose frame the new chart takes (`title`, `body`, `idx:N`, `type#idx`); an
        /// empty placeholder is removed. `None`: the layout's body area, else a default frame inside the slide.
        #[serde(default)]
        in_placeholder: Option<String>,
    },
    /// Replaces the image of a picture (geometry kept), or fills a picture placeholder.
    SetPicture {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Shape selector, flattened into the op object (`shape_id`, `shape_name`, `placeholder`,
        /// `placeholder_idx`; see [`ShapeSel`]).
        #[serde(flatten)]
        shape: ShapeSel,
        /// Image file (PNG, JPEG or GIF) as listed in the call's `media` argument.
        image: String,
        /// `true` keeps the picture's frame as the bounding box and fits the new image into
        /// it by aspect ratio, centred (the owner's "replace image"); default `false`.
        #[serde(default)]
        fit: bool,
    },
    /// Adds a picture. Without both `cx` and `cy` the image is fitted into the frame,
    /// centred, keeping its aspect ratio.
    AddPicture {
        /// 1-based number of the slide to edit, counted in the deck as it is when this op runs.
        slide: usize,
        /// Image file (PNG, JPEG or GIF) as listed in the call's `media` argument.
        image: String,
        /// Position and size in EMU, flattened into the op object (`x`, `y`, `cx`, `cy`); see [`Geom`].
        #[serde(flatten)]
        geom: Geom,
        /// Placeholder whose frame the new picture takes (`title`, `body`, `idx:N`, `type#idx`); an
        /// empty placeholder is removed. `None`: the layout's body area, else a default frame inside the slide.
        #[serde(default)]
        in_placeholder: Option<String>,
        /// Shape name; `None` gives `Picture N`.
        #[serde(default)]
        name: Option<String>,
        /// Alt text; `None` uses the image's file name.
        #[serde(default)]
        description: Option<String>,
    },
}

fn yes() -> bool {
    true
}
fn one() -> usize {
    1
}
fn column() -> String {
    "column".into()
}

/// Where [`Op::SetShapeOrder`] moves a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZOrder {
    /// On top of every other shape.
    Front,
    /// Below every other shape.
    Back,
    /// One layer up.
    Forward,
    /// One layer down.
    Backward,
}

impl Op {
    /// The op's JSON name (`set_text`, `add_slide`, …).
    pub fn name(&self) -> &'static str {
        match self {
            Op::SetText { .. } => "set_text",
            Op::ReplaceText { .. } => "replace_text",
            Op::SetNotes { .. } => "set_notes",
            Op::AddSlide { .. } => "add_slide",
            Op::DuplicateSlide { .. } => "duplicate_slide",
            Op::DeleteSlide { .. } => "delete_slide",
            Op::MoveSlide { .. } => "move_slide",
            Op::DeleteShape { .. } => "delete_shape",
            Op::ChangeLayout { .. } => "change_layout",
            Op::DuplicateShape { .. } => "duplicate_shape",
            Op::PasteShapes { .. } => "paste_shapes",
            Op::SetShapeOrder { .. } => "set_shape_order",
            Op::SetShapeXfrm { .. } => "set_shape_xfrm",
            Op::SetTable { .. } => "set_table",
            Op::AddTableRows { .. } => "add_table_rows",
            Op::DeleteTableRows { .. } => "delete_table_rows",
            Op::AddTableColumns { .. } => "add_table_columns",
            Op::DeleteTableColumns { .. } => "delete_table_columns",
            Op::AddTable { .. } => "add_table",
            Op::SetChartData { .. } => "set_chart_data",
            Op::SetDataLabels { .. } => "set_data_labels",
            Op::AddChart { .. } => "add_chart",
            Op::SetPicture { .. } => "set_picture",
            Op::AddPicture { .. } => "add_picture",
        }
    }

    /// Whether the op adds, removes or reorders slides (needs `structure: true` in a declared scope).
    pub fn is_structural(&self) -> bool {
        matches!(
            self,
            Op::AddSlide { .. }
                | Op::DuplicateSlide { .. }
                | Op::DeleteSlide { .. }
                | Op::MoveSlide { .. }
        )
    }

    /// The existing slide the op edits (structural ops and deck-wide replace: None).
    pub fn slide(&self) -> Option<usize> {
        match self {
            Op::ReplaceText { slide, .. } => *slide,
            Op::AddSlide { .. } => None,
            Op::SetText { slide, .. }
            | Op::SetNotes { slide, .. }
            | Op::DuplicateSlide { slide, .. }
            | Op::DeleteSlide { slide }
            | Op::MoveSlide { slide, .. }
            | Op::DeleteShape { slide, .. }
            | Op::ChangeLayout { slide, .. }
            | Op::DuplicateShape { slide, .. }
            | Op::PasteShapes { slide, .. }
            | Op::SetShapeOrder { slide, .. }
            | Op::SetShapeXfrm { slide, .. }
            | Op::SetTable { slide, .. }
            | Op::AddTableRows { slide, .. }
            | Op::DeleteTableRows { slide, .. }
            | Op::AddTableColumns { slide, .. }
            | Op::DeleteTableColumns { slide, .. }
            | Op::AddTable { slide, .. }
            | Op::SetChartData { slide, .. }
            | Op::SetDataLabels { slide, .. }
            | Op::AddChart { slide, .. }
            | Op::SetPicture { slide, .. }
            | Op::AddPicture { slide, .. } => Some(*slide),
        }
    }
}

/// Up-front limit the caller declares (`presentation_edit {scope}`): which existing slides
/// may change and whether slides may be added, removed or reordered.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Limit {
    /// 1-based numbers of the existing slides the batch may edit; `None` allows every slide.
    #[serde(default)]
    pub slides: Option<Vec<usize>>,
    /// `Some(true)` allows adding, deleting, duplicating and moving slides; when a scope is
    /// given, anything else refuses those ops. Without a scope they are allowed.
    #[serde(default)]
    pub structure: Option<bool>,
}

/// One structural change to the slide order, in the order the batch made it.
#[derive(Debug, Clone, PartialEq)]
pub enum SlideStep {
    /// New slide id at 0-based position.
    Insert {
        /// Slide id (`p:sldId/@id`) of the new slide.
        id: u32,
        /// 0-based position in the slide list (clamped to its end).
        at: usize,
    },
    /// A slide was removed.
    Delete {
        /// Slide id of the removed slide.
        id: u32,
    },
    /// A slide was moved.
    Move {
        /// Slide id of the moved slide.
        id: u32,
        /// 0-based target position (clamped to the end).
        to: usize,
    },
}

/// What the batch declared it changes; anything else that differs fails the gate.
#[derive(Debug, Clone, Default)]
pub struct DeckScope {
    /// Structural slide changes, in order.
    pub steps: Vec<SlideStep>,
    /// Slide id → top-level shape ids that may differ (changed, added or removed).
    pub shapes: BTreeMap<u32, BTreeSet<u32>>,
    /// Slides whose speaker notes may differ.
    pub notes: BTreeSet<u32>,
    /// Slides whose layout may differ.
    pub layouts: BTreeSet<u32>,
    /// Ids of the slides the batch added.
    pub new_slides: BTreeSet<u32>,
    /// Chart parts (and their embedded workbooks) that were rewritten.
    pub charts: BTreeSet<String>,
    /// Slide id → what its animations follow, in order: shapes that are gone, paragraphs with
    /// other numbers.
    pub motion: BTreeMap<u32, Vec<MotionStep>>,
    /// The main part's content type switched from template to presentation.
    pub converted_template: bool,
}

impl DeckScope {
    /// Declares that shape `id` (top-level) on slide id `slide` may differ.
    pub fn shape(&mut self, slide: u32, id: u32) {
        self.shapes.entry(slide).or_default().insert(id);
    }

    /// Adds the scope of a later batch on the same deck.
    pub fn merge(&mut self, other: DeckScope) {
        self.steps.extend(other.steps);
        for (slide, ids) in other.shapes {
            self.shapes.entry(slide).or_default().extend(ids);
        }
        for (slide, steps) in other.motion {
            self.motion.entry(slide).or_default().extend(steps);
        }
        self.notes.extend(other.notes);
        self.layouts.extend(other.layouts);
        self.new_slides.extend(other.new_slides);
        self.charts.extend(other.charts);
        self.converted_template |= other.converted_template;
    }

    /// Expected slide id order after the steps.
    pub fn expected_order(&self, original: &[u32]) -> Vec<u32> {
        let mut v = original.to_vec();
        for s in &self.steps {
            match s {
                SlideStep::Insert { id, at } => v.insert((*at).min(v.len()), *id),
                SlideStep::Delete { id } => v.retain(|x| x != id),
                SlideStep::Move { id, to } => {
                    v.retain(|x| x != id);
                    v.insert((*to).min(v.len()), *id);
                }
            }
        }
        v
    }
}

/// Parses the `ops` JSON array (1 to [`MAX_OPS`] items). Errors name the failing op as
/// `ops[i] (name)`.
pub fn parse_ops(v: &Value) -> EResult<Vec<Op>> {
    let arr = v.as_array().ok_or("'ops' must be an array of operations")?;
    if arr.is_empty() || arr.len() > MAX_OPS {
        return Err(format!("'ops' must contain 1–{MAX_OPS} operations"));
    }
    arr.iter()
        .enumerate()
        .map(|(i, o)| {
            serde_json::from_value::<Op>(o.clone()).map_err(|e| {
                format!(
                    "ops[{i}] ({}): {e}",
                    o.get("op").and_then(|x| x.as_str()).unwrap_or("?")
                )
            })
        })
        .collect()
}

pub use super::apply::apply_ops;
