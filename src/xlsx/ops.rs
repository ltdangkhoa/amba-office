//! The typed op batch of `spreadsheet_edit` (JSON `{"op": "...", ...}` objects). Each op
//! runs against the in-memory [`Workbook`](super::Workbook) and declares what it changes in the
//! [`EditScope`](super::scope::EditScope) that the verification gate checks the output against.
//!
//! Conventions shared by every op: `sheet` names are matched like Excel (exact, then
//! case-insensitive); cells and ranges are A1 strings (`B5`, `A1:D40`, `$` ignored); row
//! numbers are 1-based as in Excel; columns are letters. A batch is all-or-nothing: the
//! first failing op aborts it and nothing is written.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use super::cells::StyleChange;
use super::EResult;

/// Most ops one batch may hold; a longer (or empty) batch is rejected before anything runs.
pub const MAX_OPS: usize = 500;

/// A format change (JSON `style` object) applied on top of each target cell's current
/// format. Every field is optional; `None` (absent) leaves that property as it is.
/// Colours are hex `RRGGBB`, `#RRGGBB` or `AARRGGBB`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct StyleSpec {
    /// `true` makes the font bold, `false` removes bold.
    pub bold: Option<bool>,
    /// `true` makes the font italic, `false` removes italic.
    pub italic: Option<bool>,
    /// Font size in points.
    pub size: Option<f64>,
    /// Font colour, hex `RRGGBB`.
    pub font_color: Option<String>,
    /// Solid background fill colour, hex `RRGGBB`.
    pub fill: Option<String>,
    /// Excel number format code, e.g. `#,##0.00` or `0%`.
    pub num_format: Option<String>,
    /// Horizontal alignment: `left`, `center`, `right`, `general`, `justify`, `fill`,
    /// `centerContinuous` or `distributed`.
    pub align: Option<String>,
    /// `true` turns text wrapping on, `false` turns it off.
    pub wrap: Option<bool>,
    /// `true` underlines the text (single), `false` removes the underline.
    #[serde(default)]
    pub underline: Option<bool>,
    /// Font name, e.g. `Times New Roman`.
    #[serde(default)]
    pub font: Option<String>,
    /// Vertical alignment: `top`, `center`, `bottom`, `justify` or `distributed`.
    #[serde(default)]
    pub valign: Option<String>,
    /// The four border lines (`{"left": {"style": "thin", "color": "000000"}, ...}`); replaces
    /// the cell's border.
    #[serde(default)]
    pub border: Option<super::styles::CellBorders>,
    /// `true` strikes the text through, `false` removes the strikethrough.
    #[serde(default)]
    pub strike: Option<bool>,
    /// Per-side border edits kept on top of the cell's border (`{"bottom": {"style": "thin"},
    /// "top": null}`: draw the bottom line, remove the top one, keep the others).
    #[serde(default)]
    pub border_edges: Option<super::styles::BorderEdges>,
    /// A cell style of the workbook by name (`Good`, `Heading 1`, a custom style): the
    /// format starts from that style. A built-in style the workbook lacks (`Normal`, `Title`,
    /// `Heading 1/2`, `Total`, `Good`, `Bad`, `Neutral`) is added to it first, as Excel does.
    #[serde(default)]
    pub cell_style: Option<String>,
    /// `true` starts from the workbook's default format instead of each cell's own, so the
    /// cell gets exactly this format (the owner's paste in the viewer); default `false`.
    #[serde(default)]
    pub replace: bool,
}

impl StyleSpec {
    pub(crate) fn change(&self) -> StyleChange {
        StyleChange {
            bold: self.bold,
            italic: self.italic,
            size: self.size,
            font_color: self.font_color.clone(),
            fill: self.fill.clone(),
            num_format: self.num_format.clone(),
            h_align: self.align.clone(),
            wrap: self.wrap,
            underline: self.underline,
            font_name: self.font.clone(),
            v_align: self.valign.clone(),
            borders: self.border.clone(),
            strike: self.strike,
            border_edges: self.border_edges.clone(),
            cell_style: self.cell_style.clone(),
            from_default: self.replace,
        }
    }
}

/// One cell of a `set_cells` op. `formula`, `date` and `value` are tried in that order; a
/// cell with none of them is an error.
///
/// Start from [`CellSpec::new`] and set the fields it needs: more may come.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
pub struct CellSpec {
    /// A1 address of the cell (JSON `ref`, alias `cell`); `$` and case are ignored.
    #[serde(rename = "ref", alias = "cell")]
    pub cell: String,
    /// Literal number, text or boolean. `Some(Value::Null)` when the JSON has
    /// `"value": null` (clear), `None` when absent. Text starting with `=` is refused:
    /// formulas go in `formula`.
    #[serde(default, deserialize_with = "present")]
    pub value: Option<Value>,
    /// Formula, with or without the leading `=`; its syntax is checked before writing. Numbers have a `.`.
    /// `;` between arguments is written as `,`, and refused beside a comma that could be a decimal sign.
    #[serde(default)]
    pub formula: Option<String>,
    /// ISO date `YYYY-MM-DD` (optional `T12:30[:00]`), written as an Excel date serial
    /// (days since 1899-12-30). The cell's number format is not changed.
    #[serde(default)]
    pub date: Option<String>,
    /// Cell whose format this cell takes (`B2` on the same sheet, or `Sheet!B2`); wins over
    /// the op-level `style_from`.
    #[serde(default)]
    pub style_from: Option<String>,
    /// `value` is literal text even when it starts with `=` (typed with a leading `'`, or
    /// pasted from another app): it is not refused as a misplaced formula.
    #[serde(default)]
    pub text: bool,
    /// `value` is an error value (`#N/A`) and not its text.
    #[serde(default)]
    pub error: bool,
    /// The string of the file whose formats inside the text `value` keeps.
    #[serde(default)]
    pub runs: Option<super::kept_runs::KeptRuns>,
    /// `formula` is not typed but a copy of one stored plain (filled, pasted, put back by an undo):
    /// it stays plain, and a range where one value is needed is the cell of its own row or column.
    /// Without it a formula that needs an array is stored as one, as when it is typed.
    ///
    /// A `value` given with it is the saved value the formula had, an error with `error`. It is written
    /// only where the formula has no certain value here, and marked as one that may be out of date.
    #[serde(default)]
    pub plain: bool,
    /// `formula` is not typed but a copy of one stored as an array formula (put back by an undo). It is
    /// stored as when it is typed; a `value` given with it is the saved value it had, as with `plain`.
    /// Beside a typed formula a `value` is ignored.
    #[serde(default)]
    pub array: bool,
}

impl CellSpec {
    /// The cell at `cell` (A1) with nothing to write yet: set `value`, `formula` or `date`.
    pub fn new(cell: impl Into<String>) -> Self {
        Self {
            cell: cell.into(),
            value: None,
            formula: None,
            date: None,
            style_from: None,
            text: false,
            error: false,
            runs: None,
            plain: false,
            array: false,
        }
    }
}

/// One cell of a `set_cell_xf` op.
#[derive(Debug, Clone, Deserialize)]
pub struct CellXf {
    /// A1 address of the cell (JSON `ref`).
    #[serde(rename = "ref")]
    pub cell: String,
    /// `cellXfs` index.
    pub xf: u32,
}

/// One data series of an `add_chart` op. `values` must be sheet-qualified
/// (`'Data'!$B$2:$B$13`).
#[derive(Debug, Clone, Deserialize)]
pub struct SeriesSpec {
    /// Legend name; empty (default) for none.
    #[serde(default)]
    pub name: String,
    /// Range of the category (x-axis) labels; empty (default) for none.
    #[serde(default)]
    pub categories: String,
    /// Range of the series values (required).
    pub values: String,
}

/// Print settings written by [`Op::SetPageSetup`]. Every field is optional; `None` leaves
/// the file's setting. Print area and titles are A1 references without a sheet (`A1:H40`,
/// `1:3`, `A:B`); an empty string removes them.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PageSetupSpec {
    /// `portrait` or `landscape`.
    pub orientation: Option<String>,
    /// Excel `paperSize` code (1 Letter, 8 A3, 9 A4, …).
    pub paper_size: Option<u32>,
    /// A fixed scale in percent (10–400); turns fitting off.
    pub scale: Option<u32>,
    /// Pages wide when fitting (0 = automatic); with `fit_to_height`, turns fitting on.
    pub fit_to_width: Option<u32>,
    /// Pages tall when fitting (0 = automatic).
    pub fit_to_height: Option<u32>,
    /// `printOptions gridLines`.
    pub grid_lines: Option<bool>,
    /// `printOptions headings`.
    pub headings: Option<bool>,
    /// `printOptions horizontalCentered`.
    pub center_horizontally: Option<bool>,
    /// `printOptions verticalCentered`.
    pub center_vertically: Option<bool>,
    /// Margins in inches: left, right, top, bottom, header, footer.
    pub margins: Option<[f64; 6]>,
    /// `_xlnm.Print_Area` of the sheet.
    pub print_area: Option<String>,
    /// The rows part of `_xlnm.Print_Titles`.
    pub title_rows: Option<String>,
    /// The columns part of `_xlnm.Print_Titles`.
    pub title_cols: Option<String>,
}

/// A further level of [`Op::SortRange`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SortThen {
    /// The column, letters.
    pub key: String,
    /// Largest first (Z→A); with a `color`, its rows last.
    #[serde(default)]
    pub descending: bool,
    /// Goes by a colour instead of the values.
    #[serde(default)]
    pub color: Option<super::sort::SortColor>,
}

/// One edit op, tagged by its JSON `op` field in snake_case (`SetCells` is
/// `{"op": "set_cells", ...}`). Fields marked optional may be absent from the JSON.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Op {
    /// Writes individual cells (values, formulas or dates), optionally reformatting them.
    SetCells {
        /// Target sheet.
        sheet: String,
        /// The cells to write.
        cells: Vec<CellSpec>,
        /// Format change applied on top of each cell's format (after `style_from`).
        #[serde(default)]
        style: Option<StyleSpec>,
        /// Cell (`B2` or `Sheet!B2`) whose format every written cell takes; `None` keeps
        /// each cell's own format.
        #[serde(default)]
        style_from: Option<String>,
    },
    /// A block of values/formulas from `start`: one array per row; a string
    /// starting with `=` is a formula, `{formula|date|value}` objects as in `set_cells`, and
    /// `null` leaves that cell as it is.
    SetRange {
        /// Target sheet.
        sheet: String,
        /// Top-left cell (JSON aliases `range`, `start_cell`, `anchor`; a range uses its
        /// first cell). Default `A1`.
        #[serde(
            default = "a1",
            alias = "range",
            alias = "start_cell",
            alias = "anchor"
        )]
        start: String,
        /// Rows of cell values, top to bottom.
        rows: Vec<Vec<Value>>,
        /// Format change applied to every written cell, as in `set_cells`.
        #[serde(default)]
        style: Option<StyleSpec>,
        /// Cell whose format every written cell takes, as in `set_cells`.
        #[serde(default)]
        style_from: Option<String>,
    },
    /// Empties the value of every existing cell of `range`; formats are kept.
    ClearCells {
        /// Target sheet.
        sheet: String,
        /// A1 range to clear.
        range: String,
    },
    /// Changes the format of every cell of `range`; needs `style`, `style_from` or both.
    SetFormat {
        /// Target sheet.
        sheet: String,
        /// A1 range to format.
        range: String,
        /// Format change applied on top (after `style_from`).
        #[serde(default)]
        style: Option<StyleSpec>,
        /// Cell (`B2` or `Sheet!B2`) whose format the range takes first.
        #[serde(default)]
        style_from: Option<String>,
    },
    /// Copies cell formats from range `from` to range `to`, tiling the source pattern to
    /// fill a larger target; a whole-column source also carries its column width.
    CopyFormat {
        /// Target sheet (both ranges are on it).
        sheet: String,
        /// Source A1 range.
        from: String,
        /// Destination A1 range.
        to: String,
    },
    /// Puts cells back to the format with `cellXfs` index `xf` (the owner's undo of an
    /// agent's format change); an index the workbook does not have is refused.
    SetCellXf {
        /// Target sheet.
        sheet: String,
        /// The cells and their format index.
        cells: Vec<CellXf>,
    },
    /// Inserts rows, shifting cells and references below them; new rows take the format
    /// of the row above (not its values).
    InsertRows {
        /// Target sheet.
        sheet: String,
        /// 1-based row the new rows go before (number or numeric string).
        #[serde(deserialize_with = "num")]
        before: u32,
        /// How many rows to insert; default 1.
        #[serde(default = "one", deserialize_with = "num")]
        count: u32,
    },
    /// Deletes rows. References into them become `#REF!`; such an edit is refused unless
    /// `allow_ref_errors`.
    DeleteRows {
        /// Target sheet.
        sheet: String,
        /// 1-based first row to delete.
        #[serde(deserialize_with = "num")]
        from: u32,
        /// How many rows to delete; default 1.
        #[serde(default = "one", deserialize_with = "num")]
        count: u32,
        /// Accept new `#REF!` errors instead of refusing the edit; default `false`.
        #[serde(default)]
        allow_ref_errors: bool,
    },
    /// Inserts columns, shifting references to their right; new columns inherit the
    /// format of the column to the left.
    InsertCols {
        /// Target sheet.
        sheet: String,
        /// Column letter(s) the new columns go before, e.g. `D`.
        before: String,
        /// How many columns to insert; default 1.
        #[serde(default = "one", deserialize_with = "num")]
        count: u32,
    },
    /// Deletes columns; `#REF!` handling as in `DeleteRows`.
    DeleteCols {
        /// Target sheet.
        sheet: String,
        /// Column letter(s) of the first column to delete.
        from: String,
        /// How many columns to delete; default 1.
        #[serde(default = "one", deserialize_with = "num")]
        count: u32,
        /// Accept new `#REF!` errors instead of refusing the edit; default `false`.
        #[serde(default)]
        allow_ref_errors: bool,
    },
    /// Rows after the last row of a block, above its totals row; ranges ending at that row
    /// grow (see `append.rs`).
    AppendRows {
        /// Target sheet.
        sheet: String,
        /// The block: an A1 range, an Excel table name, or `"used"` (default, the sheet's
        /// used area). JSON alias `after`.
        #[serde(default = "used_block", alias = "after")]
        after_last_row_of: String,
        /// Rows of values; formulas are `{"formula": ...}` objects here, `null` or a short
        /// row leaves the cell to `fill_formulas`. A row wider than the block is refused.
        rows: Vec<Vec<Value>>,
        /// 1-based template row for formats and formulas; default the block's last data row.
        #[serde(default, deserialize_with = "opt_num")]
        style_from_row: Option<u32>,
        /// `"auto"` (default, detected by formula structure), `"none"`, or a 1-based row number.
        #[serde(default)]
        totals_row: Option<Value>,
        /// Fill cells left empty with the template row's formulas, shifted; default `true`.
        #[serde(default = "yes")]
        fill_formulas: bool,
        /// Grow multi-row references ending at the block's last row; default `true`.
        #[serde(default = "yes")]
        extend_refs: bool,
    },
    /// Adds an empty worksheet at the end.
    AddSheet {
        /// Name of the new sheet.
        name: String,
    },
    /// Renames a sheet and rewrites every reference to it.
    RenameSheet {
        /// Current sheet name.
        from: String,
        /// New sheet name.
        to: String,
    },
    /// Deletes a sheet; references to it become `#REF!`, refused unless `allow_ref_errors`.
    DeleteSheet {
        /// Sheet to delete.
        name: String,
        /// Accept new `#REF!` errors instead of refusing the edit; default `false`.
        #[serde(default)]
        allow_ref_errors: bool,
    },
    /// Duplicates a sheet (with its sheet-scoped names such as the print area).
    CopySheet {
        /// Sheet to copy.
        from: String,
        /// Name of the copy (JSON alias `to`).
        #[serde(alias = "to")]
        name: String,
    },
    /// Moves a sheet to 0-based tab position `to` (the owner's tab bar; not in the
    /// agents' op table). Sheet-local names and the workbook view follow.
    MoveSheet {
        /// Sheet to move.
        name: String,
        /// 0-based target position; past the end means last.
        to: u32,
    },
    /// Hides (`hidden`) or shows a sheet (not in the agents' op table). Hiding the
    /// last visible sheet is refused; `veryHidden` is never written.
    SetSheetHidden {
        /// Target sheet.
        name: String,
        /// `true` hides, `false` shows.
        hidden: bool,
    },
    /// Sets (`RRGGBB`) or clears (`null`) a sheet's tab colour (not in the agents'
    /// op table).
    SetTabColor {
        /// Target sheet.
        name: String,
        /// `RRGGBB`, or `null` to clear.
        #[serde(default)]
        color: Option<String>,
    },
    /// Sets column widths.
    SetColWidth {
        /// Target sheet.
        sheet: String,
        /// Column letter → width in Excel character units (0–255).
        cols: BTreeMap<String, f64>,
    },
    /// Sets row heights (the owner's row resize in the viewer; not in the agents'
    /// op table). Row number (1-based) → points (0–409, 0 hides the row), or `null` to let
    /// Excel size the row automatically.
    SetRowHeight {
        /// Target sheet.
        sheet: String,
        /// 1-based row number → height in points or `null`.
        #[serde(deserialize_with = "row_keys")]
        rows: BTreeMap<u32, Option<f64>>,
    },
    /// Sets the sheet's default row height and/or default column width
    /// (`<sheetFormatPr defaultRowHeight customHeight>`, `defaultColWidth`), as Excel does
    /// when the whole sheet is selected and a row or column border is dragged: rows (columns)
    /// with a size of their own take the new one too; hidden ones stay hidden. Not in the
    /// agents' op table.
    SetDefaultSize {
        /// Target sheet.
        sheet: String,
        /// Points, above 0 and at most 409.
        #[serde(default)]
        row_height: Option<f64>,
        /// Characters, above 0 and at most 255.
        #[serde(default)]
        col_width: Option<f64>,
    },
    /// Grows rows to at least a height as Excel's automatic height (`ht` without
    /// `customHeight`): the owner typed a line break into a cell (not in the
    /// agents' op table). Rows with a custom height and hidden rows are left alone.
    GrowRowHeight {
        /// Target sheet.
        sheet: String,
        /// 1-based row number → least height in points.
        #[serde(deserialize_with = "row_keys")]
        rows: BTreeMap<u32, f64>,
    },
    /// Sorts the rows of a range by one column (the owner's sort in the
    /// viewer, not in the agents' op table). Whole rows of the range move with their values,
    /// formulas (relative references follow the new row) and formats; see
    /// [`super::sort_apply`]. A range with an Excel table's columns inside the table sorts
    /// only the table's data rows (never its header or totals row) and writes the table's
    /// sort state.
    SortRange {
        /// Target sheet.
        sheet: String,
        /// The range, header row included when `header`.
        range: String,
        /// The key column, letters.
        key: String,
        /// Largest first (Z→A); with a `color`, its rows last.
        #[serde(default)]
        descending: bool,
        /// Goes by a colour instead of the values.
        #[serde(default)]
        color: Option<super::sort::SortColor>,
        /// Further levels: rows equal in `key` go by the first of these, and so on.
        #[serde(default)]
        then: Vec<SortThen>,
        /// The first row of `range` is a header row and stays in place.
        #[serde(default)]
        header: bool,
    },
    /// Writes or removes a sheet's AutoFilter and hides or shows the rows it filters
    /// (the owner's filter in the viewer, not in the agents' op table).
    SetAutoFilter {
        /// Target sheet.
        sheet: String,
        /// An Excel table on the sheet whose own filter this is (its `range` is then the
        /// table's header and data rows; `None` range turns its filter buttons off).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        table: Option<String>,
        /// The filter range, header row first; `None` removes the filter.
        #[serde(default)]
        range: Option<String>,
        /// Value filters that replace those columns' criteria.
        #[serde(default)]
        set: Vec<super::auto_filter::FilterColumn>,
        /// Columns (0-based on the sheet) whose criteria are removed.
        #[serde(default)]
        clear: Vec<u32>,
        /// 1-based rows to hide.
        #[serde(default)]
        hide: Vec<u32>,
        /// 1-based rows to show again.
        #[serde(default)]
        show: Vec<u32>,
    },
    /// Calculates every formula of the workbook (the owner's F9 in a workbook that is calculated by hand;
    /// not in the agents' op table).
    Calculate {},
    /// Hides rows or columns of a sheet, or shows them again with the height or width they had (the
    /// owner's Hide and Unhide; not in the agents' op table). A size of 0 hides too, and forgets the size.
    SetLinesHidden {
        /// Target sheet.
        sheet: String,
        /// Rows, such as `3:5` or `3`.
        #[serde(default)]
        rows: Option<String>,
        /// Columns, such as `B:D` or `B`.
        #[serde(default)]
        cols: Option<String>,
        /// `true` hides, `false` shows.
        hidden: bool,
    },
    /// Freezes the first `rows` rows and `cols` columns of a sheet, or unfreezes with `0, 0`
    /// (the owner's freeze in the viewer, not in the agents' op table).
    SetFreeze {
        /// Target sheet.
        sheet: String,
        /// Frozen rows above the split.
        rows: u32,
        /// Frozen columns left of the split.
        cols: u32,
    },
    /// Notes in the file that the numbers stored as text in `range` are meant so, as `Ignore Error` does:
    /// no spreadsheet marks them there any more (the owner's; not in the agents' op table).
    IgnoreNumberText {
        /// Target sheet.
        sheet: String,
        /// The cells, such as `B2:B40`.
        range: String,
    },
    /// Writes or replaces the note (legacy comment) on a cell (the owner's Comment item;
    /// not in the agents' op table).
    SetComment {
        /// Target sheet.
        sheet: String,
        /// A1 address of the cell.
        cell: String,
        /// The note text.
        text: String,
        /// The note's author (default `AMBA`).
        #[serde(default)]
        author: Option<String>,
    },
    /// Adds a reply to the comment thread on a cell (threaded comments).
    ReplyComment(super::threads::ReplyComment),
    /// Marks the comment thread on a cell resolved, or open again.
    ResolveComment(super::threads::ResolveComment),
    /// Removes the note on a cell, with its thread.
    DeleteComment {
        /// Target sheet.
        sheet: String,
        /// A1 address of the cell.
        cell: String,
    },
    /// Sets the hyperlink of a cell: an external `url`, or a `location` in the workbook
    /// (`Sheet2!A1`); the owner's Link item (not in the agents' op table).
    SetHyperlink {
        /// Target sheet.
        sheet: String,
        /// A1 address of the cell.
        cell: String,
        /// External address (`https://...`, `mailto:...`).
        #[serde(default)]
        url: Option<String>,
        /// Place in this workbook; used when there is no `url`.
        #[serde(default)]
        location: Option<String>,
        /// Hover text.
        #[serde(default)]
        tooltip: Option<String>,
    },
    /// Removes the hyperlink of a cell (owner only).
    DeleteHyperlink {
        /// Target sheet.
        sheet: String,
        /// A1 address of the cell.
        cell: String,
    },
    /// Writes a sheet's print settings (the owner's "save the page setup to the
    /// file" from the PDF dialog; not in the agents' op table).
    SetPageSetup {
        /// Target sheet.
        sheet: String,
        /// The settings; absent fields are left as they are.
        setup: Box<PageSetupSpec>,
    },
    /// Merges a range of at least two cells; refused when it overlaps an existing merge.
    MergeCells {
        /// Target sheet.
        sheet: String,
        /// A1 range to merge.
        range: String,
    },
    /// Removes the merge whose range is exactly `range`.
    UnmergeCells {
        /// Target sheet.
        sheet: String,
        /// A1 range of the existing merge.
        range: String,
    },
    /// Cut and paste (owner only; not in the agents' op table): every reference to the cells
    /// of `range` on `sheet` follows them to `to` (the top-left) on `to_sheet`, as Excel's
    /// move does. Runs before the batch writes the moved cells.
    MoveReferences {
        /// The cut sheet.
        sheet: String,
        /// A1 range that moves.
        range: String,
        /// The sheet it lands on.
        to_sheet: String,
        /// A1 top-left cell it lands on.
        to: String,
    },
    /// Excel's Insert Cells: empty cells take the place of `range`, the cells at and after it in
    /// its rows shift right (`shift: "right"`) or those in its columns shift down (`"down"`).
    /// References, merges, conditional-format and validation ranges, notes and hyperlinks of the
    /// moving cells follow; what the shift cannot keep exact (a table, a pivot table, part of an
    /// array formula, spill or merge, a rule range the band cuts, cells pushed off the sheet) is
    /// refused. A range the whole sheet wide (down) or tall (right) inserts entire rows/columns.
    InsertCells {
        /// Target sheet.
        sheet: String,
        /// A1 range of the new cells, e.g. `B3:C4`.
        range: String,
        /// `right` or `down`.
        shift: super::shift_cells::CellShift,
    },
    /// Excel's Delete Cells: the cells of `range` go and the cells after them in its rows shift
    /// left (`shift: "left"`) or those below in its columns shift up (`"up"`). References into
    /// the deleted cells become `#REF!` (refused unless `allow_ref_errors`); the rest as
    /// [`Op::InsertCells`].
    DeleteCells {
        /// Target sheet.
        sheet: String,
        /// A1 range of the deleted cells.
        range: String,
        /// `left` or `up`.
        shift: super::shift_cells::CellShift,
        /// Accept new `#REF!` errors instead of refusing the edit; default `false`.
        #[serde(default)]
        allow_ref_errors: bool,
    },
    /// Adds one conditional-format rule on `range`.
    AddConditionalFormat {
        /// Target sheet.
        sheet: String,
        /// A1 range (or space-separated ranges) the rule applies to.
        range: String,
        /// Rule type (JSON `type`): `cell` (default), `expression`, `color_scale` or `data_bar`.
        #[serde(rename = "type", default = "cell_kind")]
        kind: String,
        /// `cell` rules: `lessThan`, `equal`, `between`, … ; default `greaterThan`.
        #[serde(default)]
        operator: Option<String>,
        /// `cell` rules: the compared value (number, text or formula).
        #[serde(default)]
        value: Option<Value>,
        /// `cell` rules: the upper bound for `between` / `notBetween`.
        #[serde(default)]
        value2: Option<Value>,
        /// `expression` rules: the formula (required there).
        #[serde(default)]
        formula: Option<String>,
        /// Highlight fill colour, hex `RRGGBB` (`cell` / `expression`).
        #[serde(default)]
        fill: Option<String>,
        /// Highlight font colour, hex `RRGGBB` (`cell` / `expression`).
        #[serde(default)]
        font_color: Option<String>,
        /// Highlight with bold text (`cell` / `expression`); default `false`.
        #[serde(default)]
        bold: bool,
        /// `color_scale`: 2 or 3 hex colours, low to high.
        #[serde(default)]
        colors: Vec<String>,
        /// `data_bar`: bar colour, hex; default `638EC6`.
        #[serde(default)]
        color: Option<String>,
    },
    /// Adds, changes, deletes, clears or reorders conditional formats as a person does (the owner's; not in
    /// the agents' op table).
    EditConditionalFormats {
        /// Target sheet.
        sheet: String,
        /// The change, its fields beside `op` and `sheet`.
        #[serde(flatten)]
        change: super::cf_edit::CfChange,
    },
    /// Moves the conditional format whose range is exactly `from` to range `to`.
    SetCfRange {
        /// Target sheet.
        sheet: String,
        /// Current range of the conditional format, spelled as stored.
        from: String,
        /// New A1 range.
        to: String,
    },
    /// Sets the data validation of `range` as a person does, in place of what its cells had (the owner's; not
    /// in the agents' op table).
    SetDataValidation {
        /// Target sheet.
        sheet: String,
        /// A1 range (or space-separated ranges).
        range: String,
        /// The rule; without it the cells have none.
        #[serde(default)]
        rule: Option<super::dv_edit::DataRule>,
    },
    /// Adds a data-validation rule on `range`.
    AddDataValidation {
        /// Target sheet.
        sheet: String,
        /// A1 range (or space-separated ranges) to validate.
        range: String,
        /// Validation type (JSON `type`): `list`, `whole`, `decimal`, `date`, `textLength`
        /// or `custom`.
        #[serde(rename = "type")]
        kind: String,
        /// `list`: the allowed values (at most 255 characters joined).
        #[serde(default)]
        values: Vec<Value>,
        /// `list`: a range or formula holding the allowed values; wins over `values`.
        #[serde(default)]
        source: Option<String>,
        /// Numeric/date/length types: comparison operator; default `between` with `max`,
        /// else `greaterThanOrEqual`.
        #[serde(default)]
        operator: Option<String>,
        /// Numeric/date/length types: lower bound (required there).
        #[serde(default)]
        min: Option<Value>,
        /// Numeric/date/length types: upper bound.
        #[serde(default)]
        max: Option<Value>,
        /// `custom`: the validating formula (required there).
        #[serde(default)]
        formula: Option<String>,
        /// Accept empty cells; default `true`.
        #[serde(default = "yes")]
        allow_blank: bool,
        /// Input message shown when the cell is selected.
        #[serde(default)]
        prompt: Option<String>,
        /// Error message shown for an invalid entry.
        #[serde(default)]
        error: Option<String>,
    },
    /// Creates or replaces a defined name.
    SetDefinedName {
        /// The name (Excel name rules; not a cell address).
        name: String,
        /// What it refers to, e.g. `=Data!$B$2:$B$13` (leading `=` optional).
        refers_to: String,
        /// Sheet for a sheet-local name; `None` for a workbook-wide name.
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Gives a defined name another name. Every formula that uses it follows: cells, other names, tables,
    /// conditional formats, data validation, links, charts, pivot sources and linked shapes.
    RenameDefinedName {
        /// The name (case-insensitive).
        name: String,
        /// Its new name. Refused when a name or a table on any sheet is called so.
        to: String,
        /// Sheet of a sheet-local name; `None` for a workbook-wide name.
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Deletes a defined name.
    DeleteDefinedName {
        /// The name (case-insensitive).
        name: String,
        /// Sheet of a sheet-local name; `None` for a workbook-wide name.
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Excel's Resize Table: the new range keeps the table's header row (its first row) and
    /// must overlap the old range; it may not overlap another table, merged cells or a pivot
    /// table. Columns may change too: a new column is named by its header cell (or `ColumnN`),
    /// a dropped column's structured references become `#REF!`. Pivot caches built on the
    /// table follow.
    ResizeTable {
        /// Table name (any sheet).
        table: String,
        /// New A1 range of the whole table (JSON `ref`, alias `range`).
        #[serde(rename = "ref", alias = "range")]
        range: String,
    },
    /// Adds one data row at the end of an Excel table, as Tab on the table's last cell does
    /// in Excel (the owner's grid; not in the agents' op table): the table takes the empty
    /// row below it, else the cells from its end down (the totals row with them) move down
    /// one row in the table's columns. The new row takes the formats of the row above and the
    /// formulas of the calculated columns.
    AddTableRow {
        /// Table name (any sheet).
        table: String,
    },
    /// Grows an Excel table by a value typed just below it or just right of it (Excel's
    /// "Include new rows and columns in table"; the owner's grid, not in the agents' op table):
    /// `cell` in the row below the table and in its columns adds that row (refused with a
    /// totals row); in the column right of it and in its rows, that column (its header the
    /// typed header text, else the first free `ColumnN`). `cell` must hold a value.
    ExpandTable {
        /// Table name (any sheet).
        table: String,
        /// The typed cell, A1 on the table's sheet; or a pasted block (A1 range) starting just
        /// below or just right of the table, which adds all its rows or columns.
        cell: String,
    },
    /// Fills a table column with the formula typed into one of its data cells and makes it a
    /// calculated column (`calculatedColumnFormula`), as Excel does when a formula is typed
    /// into an empty table column (the owner's grid; not in the agents' op table). Refused
    /// when other data cells of the column hold values, unless `overwrite` (Excel's
    /// "Overwrite all cells in this column with this formula").
    FillTableColumn {
        /// Table name (any sheet).
        table: String,
        /// The cell holding the typed formula, A1 on the table's sheet.
        cell: String,
        /// Overwrite the values in the column's other data cells.
        #[serde(default)]
        overwrite: bool,
    },
    /// Excel's "Insert Table Rows Above / Below": `count` rows (default 1) inserted in the
    /// table only, the cells of its columns from there down moving down (the owner's grid; not
    /// in the agents' op table). New rows take the formats and calculated formulas.
    InsertTableRows {
        /// Table name (any sheet).
        table: String,
        /// A cell of the row to insert at, A1 on the table's sheet.
        at: String,
        /// Rows to insert (default 1).
        #[serde(default)]
        count: Option<u32>,
        /// Insert under the row of `at` instead of above it.
        #[serde(default)]
        below: bool,
    },
    /// Excel's "Delete Table Rows": the data rows `range` covers, the cells below in the
    /// table's columns moving up (the owner's grid). Every data row leaves one empty row.
    DeleteTableRows {
        /// Table name (any sheet).
        table: String,
        /// A1 range on the table's sheet; its rows count.
        range: String,
    },
    /// Excel's "Insert Table Columns to the Left / Right": `count` columns (default 1) named
    /// `ColumnN`, the cells of the table's rows moving right (the owner's grid).
    InsertTableColumns {
        /// Table name (any sheet).
        table: String,
        /// A cell of the column to insert at, A1 on the table's sheet.
        at: String,
        /// Columns to insert (default 1).
        #[serde(default)]
        count: Option<u32>,
        /// Insert right of the column of `at` instead of left of it.
        #[serde(default)]
        right: bool,
    },
    /// Excel's "Delete Table Columns": the table columns `range` covers, the cells right of
    /// them in the table's rows moving left (the owner's grid). Structured references to a
    /// deleted column become `#REF!` (refused unless `allow_ref_errors`).
    DeleteTableColumns {
        /// Table name (any sheet).
        table: String,
        /// A1 range on the table's sheet; its columns count.
        range: String,
        /// Accept formulas that become `#REF!`.
        #[serde(default)]
        allow_ref_errors: bool,
    },
    /// Excel's Table Style Options (the owner's grid; not in the agents' op table): the
    /// totals row on or off, banded rows and columns, first and last column. An option left
    /// out keeps its state. Turning the totals row on adds a row under the data (moving the
    /// cells below down when that row is taken) with "Total" first and `SUBTOTAL(109,…)` of
    /// a number column last, or the totals the columns had before; off clears its contents.
    /// The header row off clears its cells (the column names stay in the table); on writes
    /// the names back in the row above the data, moving the table down when that row is taken.
    SetTableOptions {
        /// Table name (any sheet).
        table: String,
        /// Show the header row (`headerRowCount`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        header_row: Option<bool>,
        /// Show the totals row.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        totals_row: Option<bool>,
        /// Banded rows (`showRowStripes`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        banded_rows: Option<bool>,
        /// Banded columns (`showColumnStripes`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        banded_columns: Option<bool>,
        /// First column emphasis (`showFirstColumn`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first_column: Option<bool>,
        /// Last column emphasis (`showLastColumn`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_column: Option<bool>,
    },
    /// A new Excel table over a block whose first row holds the headers.
    AddTable {
        /// Target sheet.
        sheet: String,
        /// A1 range: header row plus at least one data row; must not overlap a table.
        range: String,
        /// Table name; default the first free `TableN`.
        #[serde(default)]
        name: Option<String>,
        /// Table style name; default `TableStyleMedium2`.
        #[serde(default)]
        style: Option<String>,
    },
    /// Excel's Convert to Range (the owner's grid; not in the agents' op table): the table goes,
    /// its cells keep their values and formats, and structured references to it become the
    /// absolute A1 references they read (`Sales[Qty]` → `$B$2:$B$4`, `[@Qty]` → `$B2`).
    ConvertTableToRange {
        /// Table name (any sheet).
        table: String,
    },
    /// Excel's Insert ▸ Table (Ctrl+T) over a selection (the owner's grid; not in the agents'
    /// op table). With `has_headers` (default) the first row holds the headers: empty ones
    /// become `ColumnN`, repeated ones get a number, and the cells are written to match; a
    /// one-row selection takes the empty row below. Without, a `Column1…` header row is
    /// inserted above the selection (its cells move down). Refused over another table,
    /// merged cells or a pivot table.
    CreateTable {
        /// Target sheet.
        sheet: String,
        /// A1 range of the selection.
        range: String,
        /// "My table has headers" (default on).
        #[serde(default = "yes")]
        has_headers: bool,
        /// Table name; default the first free `TableN`.
        #[serde(default)]
        name: Option<String>,
        /// Table style name; default `TableStyleMedium2`.
        #[serde(default)]
        style: Option<String>,
    },
    /// Recomputes pivot tables from their source data (X2P-P1): the one named `name`,
    /// every pivot on `sheet`, or every pivot of the workbook.
    RefreshPivot {
        /// Sheet holding the pivot; `None` for every sheet.
        #[serde(default)]
        sheet: Option<String>,
        /// Pivot table name; `None` for every pivot on the sheet(s).
        #[serde(default)]
        name: Option<String>,
    },
    /// Creates a pivot table from a source range or table (X2P-P2A), or changes an
    /// existing one when no source is given (X2P-P2B).
    CreatePivot(super::pivot::PivotOp),
    /// Adds a chart anchored on a sheet.
    AddChart {
        /// Sheet the chart is drawn on.
        sheet: String,
        /// Chart type (JSON `type`), one of [`CHART_TYPES`](super::chart_edit::CHART_TYPES); default
        /// `column`.
        #[serde(rename = "type", default = "column_kind")]
        kind: String,
        /// Chart title; empty (default) for none.
        #[serde(default)]
        title: String,
        /// Top-left cell of the chart, e.g. `H2`.
        anchor: String,
        /// Size as (columns, rows) of cells; default (8, 15).
        #[serde(default)]
        size: Option<(u32, u32)>,
        /// 1–255 data series.
        series: Vec<SeriesSpec>,
    },
    /// The title of a chart on a sheet (the owner's chart tools). The chart is the
    /// `anchor`-th object of the sheet's drawing (`SheetChart::anchor`); `text` null removes
    /// the title. Refused for `.xls` and `.xlsb`.
    SetChartTitle {
        /// Sheet the chart is on.
        sheet: String,
        /// Index of the chart's anchor in the sheet's drawing part.
        anchor: u32,
        /// The new title; null for none.
        #[serde(default)]
        text: Option<String>,
    },
    /// The type of a chart on a sheet: every series in one plot group of `type`
    /// (`column`, `bar`, `line`, `area` each also `_stacked` or `_percent`, `pie`,
    /// `doughnut`, `scatter`), with the axes it needs.
    SetChartType {
        /// Sheet the chart is on.
        sheet: String,
        /// Index of the chart's anchor in the sheet's drawing part.
        anchor: u32,
        /// The new type (JSON `type`).
        #[serde(rename = "type")]
        kind: String,
    },
    /// The ranges one series of a chart reads (A1, sheet-qualified or on the chart's sheet);
    /// the caches are filled from the stored cells.
    SetChartSeriesRange {
        /// Sheet the chart is on.
        sheet: String,
        /// Index of the chart's anchor in the sheet's drawing part.
        anchor: u32,
        /// The series, 0-based in plot order.
        series: u32,
        /// Values (scatter: Y values).
        values: String,
        /// Categories (scatter: X values); left out keeps them.
        #[serde(default)]
        categories: Option<String>,
        /// Series name: a cell reference (`Data!$B$1`) or text; left out keeps it.
        #[serde(default)]
        name: Option<String>,
    },
    /// A chart's legend: `position` `right`, `left`, `top`, `bottom` or `top_right`
    /// (or `r`, `l`, `t`, `b`, `tr`); null removes it.
    SetChartLegend {
        /// Sheet the chart is on.
        sheet: String,
        /// Index of the chart's anchor in the sheet's drawing part.
        anchor: u32,
        /// Where the legend goes; null for none.
        #[serde(default)]
        position: Option<String>,
    },
    /// The title of a chart's `category` (X) or `value` (Y) axis; `text` null removes it.
    SetAxisTitle {
        /// Sheet the chart is on.
        sheet: String,
        /// Index of the chart's anchor in the sheet's drawing part.
        anchor: u32,
        /// `category` or `value`.
        axis: String,
        /// The new title; null for none.
        #[serde(default)]
        text: Option<String>,
    },
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

/// A row number or count given as a number or a numeric string.
fn num<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    match Value::deserialize(d)? {
        Value::Number(n) => n
            .as_u64()
            .and_then(|x| u32::try_from(x).ok())
            .ok_or_else(|| serde::de::Error::custom("expected a positive whole number")),
        Value::String(s) => s
            .trim()
            .parse()
            .map_err(|_| serde::de::Error::custom(format!("expected a number, got '{s}'"))),
        other => Err(serde::de::Error::custom(format!(
            "expected a number, got {other}"
        ))),
    }
}

/// A map keyed by row number. JSON object keys are strings, which an internally tagged enum
/// cannot turn into `u32` by itself, so each key goes through [`num`].
fn row_keys<'de, D, V>(d: D) -> Result<BTreeMap<u32, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    struct Row(u32);
    impl<'de> Deserialize<'de> for Row {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            num(d).map(Row)
        }
    }
    let rows = BTreeMap::<Row, V>::deserialize(d)?;
    Ok(rows.into_iter().map(|(Row(r), v)| (r, v)).collect())
}

fn opt_num<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    num(d).map(Some)
}

fn a1() -> String {
    "A1".into()
}

fn used_block() -> String {
    "used".into()
}

fn one() -> u32 {
    1
}
fn yes() -> bool {
    true
}
fn cell_kind() -> String {
    "cell".into()
}
fn column_kind() -> String {
    "column".into()
}

/// One invalid op of a batch: its index, its (normalized) name and serde's complaint.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct OpIssue {
    /// 0-based position of the op in the batch.
    pub index: usize,
    /// Op name after normalizing aliases, or `?` when it has none.
    pub op: String,
    /// Why the op is invalid.
    pub message: String,
}

/// Leaves the characters a file cannot hold out of the names an op gives, before anything reads
/// them: a later op, or a new workbook, may take its sheet from this one.
pub(super) fn clean_names(op: &mut Value) {
    for key in ["sheet", "name", "from", "to"] {
        if let Some(Value::String(s)) = op.get_mut(key) {
            *s = crate::xml_chars::cleaned(std::mem::take(s));
        }
    }
}

/// Parses every op, collecting all invalid ones. `Err(Err(msg))` is a batch-level problem
/// (not an array, empty, too long).
pub fn parse_all(v: &Value) -> Result<Vec<Op>, Result<Vec<OpIssue>, String>> {
    use super::op_shapes::{normalize, semantic_error};
    let arr = v
        .as_array()
        .ok_or_else(|| Err("'ops' must be an array of operations".to_string()))?;
    if arr.is_empty() || arr.len() > MAX_OPS {
        return Err(Err(format!("'ops' must contain 1–{MAX_OPS} operations")));
    }
    let mut ops = Vec::with_capacity(arr.len());
    let mut issues = Vec::new();
    for (i, raw) in arr.iter().enumerate() {
        let mut o = normalize(raw);
        clean_names(&mut o);
        let name = o
            .get("op")
            .and_then(|x| x.as_str())
            .unwrap_or("?")
            .to_string();
        let parsed = match semantic_error(&o) {
            Some(e) => Err(e.to_string()),
            None => serde_json::from_value::<Op>(o).map_err(|e| e.to_string()),
        };
        match parsed {
            Ok(op) => ops.push(op),
            Err(message) => issues.push(OpIssue {
                index: i,
                op: name,
                message,
            }),
        }
    }
    if issues.is_empty() {
        Ok(ops)
    } else {
        Err(Ok(issues))
    }
}

/// The shape line of `op`, or the op names when it is unknown.
pub fn expected_line(op: &str) -> String {
    super::op_shapes::shape_of(op)
        .unwrap_or_else(|| format!("one of: {}", super::op_shapes::op_names().join(", ")))
}

/// Parse and bound-check an op batch. Common near-miss shapes are read as the canonical op
/// ([`super::op_shapes::normalize`]); every invalid op is reported in one error, each with
/// its exact expected shape and an example.
pub fn parse_ops(v: &Value) -> EResult<Vec<Op>> {
    match parse_all(v) {
        Ok(ops) => Ok(ops),
        Err(Err(batch)) => Err(batch),
        Err(Ok(issues)) => {
            let lines: Vec<String> = issues
                .iter()
                .map(|x| {
                    format!(
                        "ops[{}] ({}): {}. Expected: {}",
                        x.index,
                        x.op,
                        x.message,
                        expected_line(&x.op)
                    )
                })
                .collect();
            Err(format!(
                "{} of {} op(s) are invalid, nothing was applied:\n{}",
                issues.len(),
                v.as_array().map_or(0, Vec::len),
                lines.join("\n")
            ))
        }
    }
}

pub use super::apply::apply_ops;
