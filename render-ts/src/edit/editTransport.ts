/**
 * The edit transport: the operations the headless edit history needs from its host, and their
 * wire types. A host implements `EditTransport` over its own commands and closes over whatever
 * names the file (a project id, a path, a handle); the history only passes the sheet, the cells
 * and the file version the write is based on.
 *
 * Every call takes the base version (the file version the caller last read or wrote) and
 * resolves with the new `fileVersion`, or rejects with a `SpreadsheetCellEditError`.
 */
import type { CondFormatChange, CondRule } from "./condFormat.js";
import type { CellRule, DataRule } from "./dataValidation.js";
import type { NameChange, NameItem } from "./definedNames.js";
import type { NumberLocale, OfficeLocale } from "./numberLocale.js";
import type { SheetCellPoint } from "../grid/sheetDrawings.js";
import type { PasteStyle, SpreadsheetArea, SpreadsheetPasteCell } from "./pasteTypes.js";

/** One cell to write: its typed input, 0-based like tiles. */
/** The Table Style Options a `setTableOptions` changes; an option left out keeps its state. */
export interface TableStyleOptions {
  /** The header row: off clears its cells (the names stay in the table); on writes them back above the data. */
  headerRow?: boolean;
  totalsRow?: boolean;
  bandedRows?: boolean;
  bandedColumns?: boolean;
  firstColumn?: boolean;
  lastColumn?: boolean;
}

export interface SpreadsheetCellInput {
  row: number;
  col: number;
  value: string;
  /** A number format to set with it (undoing a typed date sets `General` back). */
  format?: string;
  /** `value` is a formula that was stored plain, put back by an undo: not typed, it stays plain. */
  plain?: boolean;
  /**
   * The signs `value` is written with, when they are not those of the grid any more: a text typed or
   * undone after the setting changed. A host passes it on as it is; the engine reads the cell by it.
   */
  numbers?: NumberLocale;
}

/** What a cell write did. */
export interface SpreadsheetCellEditResult {
  fileVersion: string;
  /** The write's revision: reverting it puts the file back exactly as it was. */
  revisionId: string | null;
  /** Each written cell with its input before the edit (writing it back undoes the edit).
   * `previousPlain`: that was a formula stored plain. */
  cells: Array<SpreadsheetCellInput & { previous: string; previousFormat?: string; previousPlain?: boolean }>;
  recalculated: number;
  /** A line break turned wrapping on or grew a row: undo reverts `revisionId`. */
  wrapped?: boolean;
}

/** What reverting an owner edit did. */
export interface SpreadsheetRevertResult {
  fileVersion: string;
  revisionId: string;
}

/** Why a write was refused; nothing was written. */
export type SpreadsheetCellEditError =
  | { kind: "conflict"; message: string; currentVersion: string | null }
  | { kind: "busy"; message: string }
  | { kind: "invalid"; message: string }
  | { kind: "failed"; message: string };

/** A 0-based inclusive sheet range (fill source and target). */
export interface SheetRange {
  firstRow: number;
  lastRow: number;
  firstCol: number;
  lastCol: number;
}

/** A cell exactly as stored: value or formula (without `=`) and its `cellXfs` index. */
export interface RawCell {
  row: number;
  col: number;
  /** Beside a plain formula its saved value, which stays where it cannot be calculated. */
  value: number | string | boolean | null;
  formula?: string;
  style: number;
  /** `formula` is stored plain, and is written so again; a host sends it back as it came. */
  plain?: boolean;
  /** `value` is an error such as `#N/A`, not a text that reads like one. */
  error?: boolean;
}

/** What a paste wrote. */
export interface SpreadsheetPasteResult {
  fileVersion: string;
  revisionId: string | null;
  area: SpreadsheetArea;
  /** Cells written. */
  cells: number;
  recalculated: number;
}

/** The cells a cut paste moves: emptied after the paste copied them (cut, then paste). */
export interface SpreadsheetCutSource extends SpreadsheetArea {
  sheet: string;
}

/** What a fill wrote. */
export interface SpreadsheetFillResult {
  fileVersion: string;
  revisionId: string | null;
  /** The written cells before the fill (writing them back undoes it) and after it. */
  before: RawCell[];
  after: RawCell[];
  recalculated: number;
}

/**
 * A fill drag's tooltip: the text the far end of the fill would show (null when nothing) and,
 * when Ctrl/⌥ would change it, the mode the fill takes now.
 */
export interface SpreadsheetFillPreview {
  text: string | null;
  mode: "series" | "copy" | null;
}

/** What writing stored cells did. */
export interface SpreadsheetPutResult {
  fileVersion: string;
  revisionId: string | null;
}

/** A column width to write: stored characters (cell padding included); 0 hides the column. */
export interface SpreadsheetColSize {
  col: number;
  width: number;
}

/** A row height to write: points; 0 hides the row; null lets the row size itself (AutoFit). */
export interface SpreadsheetRowSize {
  row: number;
  height: number | null;
}

/** What a resize wrote. */
export interface SpreadsheetResizeResult {
  fileVersion: string;
  revisionId: string | null;
  /** Each column with its width before the resize (writing it back undoes the resize). */
  cols: Array<SpreadsheetColSize & { previous: number }>;
  /** Each row with its height before, and the height it shows now (points; 0 hidden). */
  rows: Array<SpreadsheetRowSize & { previous: number | null; shown: number }>;
}

/** The sheet's default sizes to write (`set_default_size`): the row height in points and/or
 * the column width in stored characters. Rows (columns) with a size of their own take it too. */
export interface SpreadsheetDefaultSize {
  rowHeight?: number;
  colWidth?: number;
}

/** What a default-size write wrote. */
export interface SpreadsheetDefaultSizeResult {
  fileVersion: string;
  revisionId: string | null;
}

/** Whole rows or whole columns. */
export type StructureAxis = "rows" | "cols";
export type StructureAction = "insert" | "delete";
/** Where Excel's Insert Cells (right, down) or Delete Cells (left, up) shifts the other cells. */
export type CellShift = "right" | "down" | "left" | "up";

/** What a row/column insert or delete wrote. */
export interface SpreadsheetStructureResult {
  fileVersion: string;
  revisionId: string | null;
  recalculated: number;
}

/** One change to the note or the link of a cell (the cell menu's Comment and Link). */
export type SpreadsheetNoteEdit =
  | { kind: "setComment"; text: string }
  | { kind: "deleteComment" }
  /** The owner's reply: the note becomes a threaded comment. */
  | { kind: "reply"; text: string }
  /** Resolves (`done`) or reopens the note; binary formats refuse it. */
  | { kind: "resolve"; done: boolean }
  | { kind: "setLink"; url?: string; location?: string; tooltip?: string }
  | { kind: "removeLink" };

/** One reply of a note. */
export interface SpreadsheetNoteReply {
  author: string;
  text: string;
  /** Time stamp as the file holds it, if any. */
  at: string | null;
  /** Written by an agent (the host signs and marks it). */
  byAgent: boolean;
}

/** A cell's note (0-based) with its thread of replies. */
export interface SpreadsheetCellComment {
  /** The place, `Sheet!B2`. */
  place: string;
  author: string;
  text: string;
  at: string | null;
  byAgent: boolean;
  /** The thread is resolved. */
  done: boolean;
  replies: SpreadsheetNoteReply[];
  row: number;
  col: number;
}

/** A hyperlink over a range (0-based, inclusive): a web address or a place in the file. */
export interface SpreadsheetCellLink {
  row: number;
  col: number;
  lastRow: number;
  lastCol: number;
  url: string | null;
  location: string | null;
  tooltip: string | null;
}

/** The notes and hyperlinks of one sheet. */
export interface SpreadsheetSheetNotes {
  comments: SpreadsheetCellComment[];
  links: SpreadsheetCellLink[];
}

/** The block a sort works on, and whether its first row looks like headers. */
export interface SortPlan {
  range: SheetRange;
  header: boolean;
  /** What each column's first-row cell shows. */
  headers: string[];
}

/** The colour of a fill (`cell`) or of a text that a sort goes by: `FFEB9C`, or `none`. */
export interface SortColor {
  cell: boolean;
  color: string;
}

/** The colours a column offers to sort by, of the fills and of the texts; empty when there is no choice. */
export interface SortColors {
  fills: string[];
  inks: string[];
}

/**
 * One level of a sort: a column of the sheet, from 0, and its direction. With a `color` the rows that
 * show it come first, or last when `descending`, and the others keep their order.
 */
export interface SortKey {
  col: number;
  descending: boolean;
  color?: SortColor;
}

/** A comparison of a custom filter (the XML `operator` names). */
export type CustomOp = "equal" | "notEqual" | "greaterThan" | "greaterThanOrEqual" | "lessThan" | "lessThanOrEqual";

/** One comparison against a number, a date serial or a text with `*` `?` wildcards. */
export interface CustomCond {
  op: CustomOp;
  val: string;
}

/** `customFilters`: one or two comparisons, joined by And (`and`) or Or. */
export interface CustomFilters {
  and: boolean;
  conds: CustomCond[];
}

/** `top10`: the `val` largest (`top`) or smallest numbers, or that percent of them. */
export interface Top10 {
  top: boolean;
  percent: boolean;
  val: number;
  filterVal?: number;
}

/** `dynamicFilter`: a date bucket relative to today (`thisMonth`, `Q1`, `M3`, …) or the average. */
export interface DynamicFilter {
  type: string;
  val?: number;
  maxVal?: number;
}

/** A rule instead of a value list; the first one given is written. */
export interface FilterRule {
  custom?: CustomFilters;
  top10?: Top10;
  dynamic?: DynamicFilter;
}

/** Dates that pass beside the values: a year, a month of it, and so on down to a second. */
export interface FilterDateGroup {
  year: number;
  month?: number;
  day?: number;
  hour?: number;
  minute?: number;
  second?: number;
}

/** A day among the values of a filter column: `day` is `2026-10-03`, `text` what a cell with it shows. */
export interface FilterDay {
  day: string;
  text: string;
}

/** One filtered column: the shown values that pass, `blank` for empty cells, or a rule. */
export interface FilterColumn extends FilterRule {
  col: number;
  values: string[];
  blank: boolean;
  /** The dates that pass too. */
  dates?: FilterDateGroup[];
  /** The colour of the fill (`cell`) or the text, as `FFEB9C` or `none`, instead of the values. */
  color?: { cell: boolean; color?: string };
  /** The icon of a conditional format, instead of the values. */
  icon?: FilterIcon;
  /** A criterion the editor does not change: kept as it is. */
  other: boolean;
}

/** An icon of a conditional format: its set, such as `3Arrows`, and its number in it, from 0 for the lowest band. */
export interface FilterIcon {
  set: string;
  index: number;
}

/** A sheet's AutoFilter: its range (header row first) and filtered columns. */
export interface AutoFilterState {
  range: SheetRange;
  columns: FilterColumn[];
}

/** An Excel table of the sheet: its range and its own filter when its buttons are on. */
export interface SheetTableState {
  name: string;
  range: SheetRange;
  headerRows: number;
  totalsRows: number;
  filter: AutoFilterState | null;
}

/** Every filter of a sheet: its own AutoFilter and its Excel tables. */
export interface SheetFiltersState {
  sheet: AutoFilterState | null;
  tables: SheetTableState[];
}

/** What most filled cells of a column hold: numbers and dates offer their own rule form. */
export type FilterColumnKind = "text" | "number" | "date";

/** The shown values of one filter column (at most 1000), in the rows the other columns leave visible. */
export interface FilterValues {
  /** The shown values; those of dates are in `days`. */
  items: string[];
  /** The days of the cells that hold dates, the earliest first. */
  days?: FilterDay[];
  /** The colours of the fills and of the texts, as `FFEB9C` or `none`; empty when there is no choice. */
  fills?: string[];
  inks?: string[];
  /** The icons of conditional formats; empty when there is no choice. */
  icons?: FilterIcon[];
  blank: boolean;
  truncated: boolean;
  kind?: FilterColumnKind;
}

/** One change to a filter: on (around the selection or the active cell), off, or one column's values, rule or none. */
export type FilterAction =
  | { kind: "on"; selection: SheetRange; row: number; col: number }
  | { kind: "off" }
  | { kind: "set"; col: number; values: string[]; blank: boolean; dates?: FilterDateGroup[] }
  | { kind: "color"; col: number; cell: boolean; color: string }
  | { kind: "icon"; col: number; set: string; index: number }
  | { kind: "clear"; col: number }
  | ({ kind: "rule"; col: number } & FilterRule)
  /** No column filters any more; the filter stays on. */
  | { kind: "clearAll" }
  /** The criteria again, on the values the cells have now. */
  | { kind: "reapply" }
  /** The rows that show in column `col` what cell (`row`, `col`) shows; turns a filter on where there is none. */
  | { kind: "cellValue"; row: number; col: number };

/** The list validation of one cell: the values it offers and what a value outside them gets. */
export interface SpreadsheetValidationList {
  /** The values as the source cells show them (formatted dates, prices, percents). */
  items: string[];
  /** What picking an item writes, parallel to `items`: the underlying value (a date's serial number). */
  values?: string[];
  /** The source held more than the 10,000 values offered (`listAccepts` checks the whole source). */
  truncated: boolean;
  allowBlank: boolean;
  /** `showErrorMessage`: a value outside the list is checked at all. */
  showErrorMessage: boolean;
  errorStyle: "stop" | "warning" | "information";
  errorTitle: string | null;
  error: string | null;
  /**
   * The rule hides the in-cell arrow (`showDropDown="1"` in the file): typed values are still
   * checked, as Excel does, but no ▾ button or list is offered. Absent: false.
   */
  arrowHidden?: boolean;
}

/** A border preset of the format bar. */
export type BorderPreset = "all" | "outside" | "thickOutside" | "none" | "top" | "bottom" | "left" | "right";
/** A number format preset; `accounting` is `#,##0;(#,##0);"-"`, `accounting2` the same with two decimals. */
export type NumberPreset = "general" | "number" | "accounting" | "accounting2" | "percent" | "date" | "text";

/** A format change in the engine's `style` object (snake_case keys, as the engine reads them). */
export interface FormatStyle extends PasteStyle {
  strike?: boolean;
}

/** One format action; the host applies it to every area of the selection. */
export type FormatAction =
  | { kind: "style"; style: FormatStyle }
  | { kind: "border"; preset: BorderPreset; color?: string }
  | { kind: "number"; preset: NumberPreset }
  | { kind: "decimals"; delta: 1 | -1 }
  | { kind: "thousands" }
  | { kind: "cellStyle"; name: string }
  | { kind: "merge" }
  | { kind: "unmerge" }
  | { kind: "clear" }
  /** The format painter: the formats of `from` (same sheet), tiled over each area. */
  | { kind: "copyFormat"; from: SpreadsheetArea };

/** What a format action wrote. */
export interface SpreadsheetFormatResult {
  fileVersion: string;
  revisionId: string | null;
  /** Values a merge cleared (all but the top-left of each area). */
  cleared: number;
}

/** An entry of the cell style picker, with a preview of its look. */
export interface CellStyleChoice {
  name: string;
  builtin: boolean;
  bold: boolean;
  size: number;
  fontColor: string | null;
  fill: string | null;
  underlined: boolean;
}

/** What kind of number format a cell has. */
export type NumberKind = "general" | "number" | "accounting" | "percent" | "date" | "text" | "custom";

/** The resolved format of one cell, as the format bar shows it. */
export interface SpreadsheetCellFormat {
  fontName: string;
  fontSize: number;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strike: boolean;
  /** `RRGGBB`, null automatic. */
  fontColor: string | null;
  /** `RRGGBB`, null no fill. */
  fill: string | null;
  hAlign: string;
  vAlign: string;
  wrap: boolean;
  numFormat: string;
  numberKind: NumberKind;
  merged: SpreadsheetArea | null;
  cellStyle: string | null;
  styles: CellStyleChoice[];
}

/** A number format code applied to a cell's value (the custom code dialog's preview). */
export interface SpreadsheetNumberPreview {
  text: string;
  /** The cell is empty, so a sample number was formatted. */
  sample: boolean;
}

/** The cells of a sheet whose shown text or formula contains a query (find). */
export interface SpreadsheetFindResult {
  /** `[row, col, row, col, …]`, 0-based sheet coordinates, row-major. */
  cells: number[];
  /** More cells matched than the host returns. */
  truncated: boolean;
}

/** Which text of a cell a replace query is matched against (Excel's "Look in"). */
export type ReplaceLookIn = "formulas" | "values";

/**
 * Which text of a cell a find matches: a replace's choices, or `"both"` (find only): a cell
 * matches when its shown text or, for a formula cell, `=` and its formula matches, listed
 * once. `"both"` with `forReplace` is refused (`InvalidOptions`): a replace rewrites one text.
 */
export type FindLookIn = ReplaceLookIn | "both";

/**
 * The crate's `FindOptions` as JSON (every field optional, camelCase): what a find matches.
 * `lookIn` `"values"` (the default) matches each cell's shown text; `"formulas"` matches a
 * formula cell on its formula with the leading `=`, any other cell on its shown text;
 * `"both"` matches either (one search instead of a values and a formulas one, each cell once).
 * `forReplace` matches what Find & Replace with the same options would change: the stored
 * input (text as stored, numbers as the editor shows them with `"formulas"`, formula cells
 * only with `"formulas"`), folded per character as replace folds.
 */
export interface SpreadsheetFindOptions {
  caseSensitive?: boolean;
  wholeCell?: boolean;
  /** Worker threads for a large sheet (0: one per core, 1: the calling thread only). */
  threads?: number;
  lookIn?: FindLookIn;
  /** Not with `lookIn: "both"` (the host's find refuses the pair). */
  forReplace?: boolean;
}

/** A page of the crate's `sheet_find_page`: the matches from the cursor on, and the next match. */
export interface SpreadsheetFindPage {
  /** `[row, col, row, col, …]`, 0-based, row-major. */
  cells: number[];
  /** The next match `[row, col]`: pass it back for the next page. null after the last match. */
  next: [number, number] | null;
}

/** A page of the crate's `workbook_find_page`. */
export interface SpreadsheetWorkbookFindPage {
  /** `[sheet, row, col, …]`, sheet by sheet, row-major. */
  cells: number[];
  /** The next match `[sheet, row, col]`, or null after the last one. */
  next: [number, number, number] | null;
}
/** Which sheets a replace visits. */
export type ReplaceWithin = "sheet" | "workbook";

/** What a replace matches: case, the entire cell, formulas or values, the sheet or the workbook. */
export interface ReplaceOptions {
  matchCase: boolean;
  entireCell: boolean;
  lookIn: ReplaceLookIn;
  within: ReplaceWithin;
}

/** The matches of a replace query on the shown sheet, and over the whole scope. */
export interface ReplaceMatches {
  /** `[row, col, row, col, …]`, row-major. */
  cells: number[];
  total: number;
  truncated: boolean;
}

/** What a replace wrote. */
export interface ReplaceResult {
  fileVersion: string;
  /** The revision whose snapshot undoes the replace; null when nothing was written. */
  revisionId: string | null;
  replaced: number;
  /** Formula cells left alone because their new text would not parse. */
  skipped: number;
  /** More cells match than one call replaces (10,000). */
  capped: boolean;
  recalculated: number;
}

/** Where a moved or resized drawing goes: its anchor corners and its box in sheet px from A1. */
export interface DrawingPlacement {
  from: SheetCellPoint;
  to: SheetCellPoint;
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * The link a drawing's link edit writes (`set_drawing_link`): exactly one of `url` (an
 * external address) or `location` (`'Sheet 2'!A1` or a defined name, no leading `#`), and an
 * optional `tooltip`. `null` removes the link.
 */
export type DrawingLinkInput =
  | { url: string; location?: undefined; tooltip?: string }
  | { location: string; url?: undefined; tooltip?: string };

/** The chart types `set_chart_type` writes. */
export type ChartTypeName =
  | "column" | "column_stacked" | "column_percent"
  | "bar" | "bar_stacked" | "bar_percent"
  | "line" | "line_stacked" | "line_percent"
  | "area" | "area_stacked" | "area_percent"
  | "pie" | "doughnut" | "scatter";

/** Where `set_chart_legend` puts the legend. */
export type ChartLegendPosition = "right" | "left" | "top" | "bottom" | "top_right";

/**
 * One edit of a chart already on a sheet, as the crate's op of the same name takes it (less
 * `sheet` and `anchor`): `chartEditOp` gives the whole op.
 */
export type ChartEditRequest =
  | { op: "set_chart_title"; text: string | null }
  | { op: "set_chart_type"; type: ChartTypeName }
  | { op: "set_chart_series_range"; series: number; values: string; categories?: string; name?: string }
  | { op: "set_chart_legend"; position: ChartLegendPosition | null }
  | { op: "set_axis_title"; axis: "category" | "value"; text: string | null };

/** A chart to draw from cells of a sheet. */
export interface NewChart {
  /** The cells it shows; one cell stands for the filled cells around it. Several ranges have the same rows or the same columns. */
  ranges: SheetRange[];
  type: ChartTypeName;
  /** The cells it lies over. */
  place: SheetRange;
}

/** The crate op (JSON object) of `edit` on the chart at index `anchor` of `sheet`'s drawing. */
export function chartEditOp(sheet: string, anchor: number, edit: ChartEditRequest): Record<string, unknown> {
  return { ...edit, sheet, anchor };
}

/** A 0-based inclusive block of a sheet (a pivot's source); the same shape as `SheetRange`. */
export type SheetRect = SheetRange;

/** A pivot of the workbook: where it sits and whether the host can refresh it. */
export interface PivotInfo {
  sheet: string;
  name: string;
  /** The pivot's location (`A3:G11`). */
  location: string;
  refreshable: boolean;
  /** Why it cannot be refreshed, for the owner (the host's own text). */
  notice: string | null;
  /** The reason as a code of `PIVOT_REFUSALS`, and the values its text names. */
  code?: string | null;
  params?: Record<string, string> | null;
}

/** The pivots of a file, at the version they were read from. */
export interface PivotList {
  fileVersion: string;
  pivots: PivotInfo[];
}

/** The aggregates a pivot value can take. */
export type PivotAggName = "sum" | "count" | "average" | "min" | "max";

/**
 * A new pivot: the source block, the row and column fields (a name may carry a date group,
 * `Date:months`), the values with their aggregate, the filters, and where it goes.
 */
export interface PivotCreateInput {
  /** `Sheet!A1:D20`, header row first. */
  source: string;
  rows: string[];
  cols: string[];
  values: Array<{ field: string; agg: PivotAggName }>;
  filters: string[];
  /** `Sheet!H2`; null for a new sheet. */
  at: string | null;
}

/** What creating a pivot wrote. */
export interface PivotCreateResult extends SpreadsheetStructureResult {
  /** The sheet holding the new pivot. */
  sheet: string;
  /** The new pivot's name. */
  name: string;
}

/** A row or column field: `{ field, group }` (`years`, `quarters`, `months`, `range:10`). */
export interface PivotAxis {
  field: string;
  group: string | null;
}

/** A value field: its column, aggregate, caption and number format. */
export interface PivotValue {
  field: string;
  agg: PivotAggName | string;
  name?: string;
  format: string | null;
}

/** What the field panel shows for one pivot. */
export interface PivotPanel {
  sheet: string;
  name: string;
  location: string;
  /** Every source field; `group` marks a grouping field Excel added. */
  fields: Array<{ name: string; kind: "text" | "number" | "date" | "group" }>;
  rows: PivotAxis[];
  cols: PivotAxis[];
  values: PivotValue[];
  filters: string[];
  layout: "compact" | "outline" | "tabular";
  totals: boolean;
  /** Why this pivot cannot be changed, for the owner (the host's own text). */
  notice: string | null;
  /** The reason as a code of `PIVOT_REFUSALS`, and the values its text names. */
  code?: string | null;
  params?: Record<string, string> | null;
}

/** A pivot's panel, at the version it was read from. */
export interface PivotPanelResult {
  fileVersion: string;
  panel: PivotPanel;
}

/** The panel's whole state. Rows and columns are names (`Date:quarters`) or `{ field, group: null }` to ungroup. */
export interface PivotEditInput {
  sheet: string;
  name: string;
  rows: Array<string | { field: string; group: null }>;
  cols: Array<string | { field: string; group: null }>;
  values: Array<{ field: string; agg: string; format: string | null }>;
  filters: string[];
  layout: string;
  totals: boolean;
}

/**
 * A dynamic-array spill of a sheet, 0-based and inclusive: the anchor (top-left, the cell that
 * holds the formula) and the cells its result spilled into. `formula` is without `=`.
 */
export interface SpreadsheetSpillRange {
  firstRow: number;
  firstCol: number;
  lastRow: number;
  lastCol: number;
  formula: string;
}

/** A formula cell whose stored value differs from a recalculation; row and col are 0-based. */
export interface NumberDiff {
  sheet: string;
  row: number;
  col: number;
  stored: string;
  fresh: string;
}

/** What the number check found (it reads only). */
export interface NumberCheckResult {
  fileVersion: string;
  checked: number;
  /** At most 2,000; `diffTotal` counts them all. */
  diffs: NumberDiff[];
  diffTotal: number;
  /** Formula cells the evaluator could not compute. */
  unchecked: number;
  uncheckedCells: { cell: string; reason: string }[];
  /** Too large to evaluate: nothing was compared. */
  skipped: boolean;
}

/** How bloated a workbook is, and what a tidy would remove. */
export interface SpreadsheetTidyInfo {
  removableCells: number;
  /** Empty cells formatted like their row or column: always removed. */
  sameFormatCells: number;
  /** Empty cells with a format of their own that draws nothing: removed only when asked. */
  ownFormatCells: number;
  namedStyles: number;
  unusedNamedStyles: number;
  /** Worth offering: many removable cells or named styles. */
  bloated: boolean;
}

/** What a tidy wrote. */
export interface SpreadsheetTidyResult {
  fileVersion: string;
  revisionId: string;
  removedCells: number;
  removedStyles: number;
  bytesBefore: number;
  bytesAfter: number;
}

/** How a sheet tab shows: Excel's three sheet states. */
export type SheetTabState = "visible" | "hidden" | "veryHidden";

/** One sheet of the workbook, in file order. */
export interface SheetTab {
  name: string;
  state: SheetTabState;
  /** `RRGGBB` of the tab colour. */
  tabColor: string | null;
  /** A chart sheet (no grid). */
  chart: boolean;
}

/** The sheets of a file as the host reads them. */
export interface SheetTabList {
  fileVersion: string;
  sheets: SheetTab[];
  activeTab: number;
}

/** One change to the sheets of a workbook. */
export type SheetOp =
  | { kind: "add"; after?: string; name?: string }
  | { kind: "rename"; sheet: string; to: string }
  | { kind: "delete"; sheet: string }
  | { kind: "duplicate"; sheet: string; name?: string }
  | { kind: "move"; sheet: string; to: number }
  | { kind: "hide"; sheet: string }
  | { kind: "unhide"; sheet: string }
  | { kind: "tabColor"; sheet: string; color: string | null };

/** What a sheet change wrote. */
export interface SpreadsheetSheetsResult {
  fileVersion: string;
  revisionId: string | null;
  sheets: SheetTab[];
  /** The sheet to select after the change. */
  active: string;
}

/** What deleting a sheet would break: the references that would turn into `#REF!`. */
export interface SheetDeletePreview {
  refErrors: number;
}

/**
 * The host's write operations for one open file. Cell writes and reverts are needed by the
 * history and the cell editor; the others only by the paste flow (`paste`), the fill handle
 * (`fill`, `previewFill`, `putCells`), the resize flow (`resize`), row/column structure
 * edits (`changeStructure`, `shiftCells`), the cell actions (`readNotes`, `editNote`, `clearContents`), the
 * sort (`planSort`, `sort`), the AutoFilter (`readFilters`, `readFilterValues`, `filter`),
 * list validation (`readValidationList`), the cell format (`readCellFormat`, `format`,
 * `previewNumberFormat`), find and replace (`find`, `replaceFind`, `replace`), freeze panes
 * (`freeze`), drawing edits (`moveDrawing`, `deleteDrawing`, `setDrawingLink`), pivot tables (`listPivots`,
 * `refreshPivot`, `createPivot`, `pivotPanel`, `editPivot`), the spill guard (`readSpills`),
 * the number check (`numberCheck`, `acceptRecalculated`) and the workbook tidy (`tidyInfo`,
 * `tidy`), which take a transport that has them.
 */
export interface EditTransport {
  /** Writes typed inputs into `sheet`. */
  writeCells(sheet: string, cells: SpreadsheetCellInput[], baseVersion: string): Promise<SpreadsheetCellEditResult>;
  /** Reverts the owner edit `revisionId` (the file goes back to its snapshot). */
  revertOwnerEdit(revisionId: string, baseVersion: string): Promise<SpreadsheetRevertResult>;
  /**
   * Pastes cells (already placed and tiled) into `sheet` as one owner edit. `valuesOnly` keeps
   * the target's formats and merges; `cutFrom` moves the cut cells (the host re-points the
   * references to them and empties them in the same write).
   */
  paste?(
    sheet: string,
    cells: SpreadsheetPasteCell[],
    merges: SpreadsheetArea[],
    valuesOnly: boolean,
    baseVersion: string,
    cutFrom?: SpreadsheetCutSource,
  ): Promise<SpreadsheetPasteResult>;
  /**
   * Fills `target` (extending `source` in one direction) as Excel's AutoFill does; `toggle`:
   * Ctrl/⌥ held (a single number counts up, a series is copied).
   */
  fill?(sheet: string, source: SheetRange, target: SheetRange, toggle: boolean, baseVersion: string): Promise<SpreadsheetFillResult>;
  /** What a fill would show at its far end (reads only). */
  previewFill?(sheet: string, source: SheetRange, target: SheetRange, toggle: boolean): Promise<SpreadsheetFillPreview>;
  /** Writes cells exactly as a fill returned them (its undo and redo). */
  putCells?(sheet: string, cells: RawCell[], baseVersion: string): Promise<SpreadsheetPutResult>;
  /** Writes column widths and row heights of `sheet`. */
  resize?(sheet: string, cols: SpreadsheetColSize[], rows: SpreadsheetRowSize[], baseVersion: string): Promise<SpreadsheetResizeResult>;
  /** Sets the sheet's default row height and/or column width (a border drag on the whole sheet,
   * op `set_default_size`). Absent: such a drag sizes the columns one by one, the dragged row only. */
  resizeDefault?(sheet: string, size: SpreadsheetDefaultSize, baseVersion: string): Promise<SpreadsheetDefaultSizeResult>;
  /** Inserts (before `at`) or deletes `count` whole rows or columns of `sheet`. */
  changeStructure?(
    sheet: string,
    axis: StructureAxis,
    action: StructureAction,
    at: number,
    count: number,
    baseVersion: string,
  ): Promise<SpreadsheetStructureResult>;
  /** Hides `count` whole rows or columns of `sheet` from `at`, or shows them with the size they had (op `set_lines_hidden`). */
  hideLines?(sheet: string, axis: StructureAxis, at: number, count: number, hidden: boolean, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * The numbers stored as text in `areas` (`isNumberText`): `convert` writes them as numbers, `ignore` notes in the file
   * that they are meant so (op `ignore_number_text`).
   */
  numberText?(sheet: string, areas: SpreadsheetArea[], to: NumberTextAction, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** The conditional formats of `sheet`, the first to count first. */
  condFormats?(sheet: string): Promise<CondRule[]>;
  /** Adds, changes, deletes, clears or reorders conditional formats (op `edit_conditional_formats`). */
  editCondFormats?(sheet: string, change: CondFormatChange, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Excel's Insert Cells (`shift` right or down) or Delete Cells (left or up) on `range` of
   * `sheet` (the xlsx ops `insert_cells` / `delete_cells`); a refusal's message names its reason
   * (`shiftRefusalKey`).
   */
  shiftCells?(sheet: string, range: SheetRange, shift: CellShift, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Adds one data row at the end of the Excel table `table` (op `add_table_row`; Tab on the
   * table's last cell, `tableEdit`): the empty row below joins it, else the cells from its end
   * down move down one row in its columns (the totals row with them).
   */
  addTableRow?(sheet: string, table: string, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Grows the Excel table `table` by the value just typed at (`row`, `col`), the row below it
   * or the column right of it (op `expand_table`; Excel's "Include new rows and columns in
   * table", `tableEdit`).
   */
  expandTable?(sheet: string, table: string, row: number, col: number, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Grows the Excel table `table` by the block just pasted at `range`, starting in the row below
   * it or the column right of it: all its rows or columns join the table (op `expand_table` with
   * an A1 range; Excel's auto-expansion on paste, `tableEdit`).
   */
  expandTableRange?(sheet: string, table: string, range: SheetRange, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Fills the column of the Excel table `table` with the formula just typed at (`row`, `col`), a
   * data cell, and makes it a calculated column (op `fill_table_column`, Excel's calculated
   * column autofill). Refused when other cells of the column hold values, unless `overwrite`.
   */
  fillTableColumn?(sheet: string, table: string, row: number, col: number, overwrite: boolean, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Excel's "Insert Table Rows Above / Below" (op `insert_table_rows`) at the row of (`row`, `col`). */
  insertTableRows?(sheet: string, table: string, row: number, col: number, count: number, below: boolean, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Excel's "Delete Table Rows" (op `delete_table_rows`): the data rows of `range`. */
  deleteTableRows?(sheet: string, table: string, range: SheetRange, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Excel's "Insert Table Columns to the Left / Right" (op `insert_table_columns`) at the column of (`row`, `col`). */
  insertTableColumns?(sheet: string, table: string, row: number, col: number, count: number, right: boolean, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Excel's "Delete Table Columns" (op `delete_table_columns`): the table columns of `range`. */
  deleteTableColumns?(sheet: string, table: string, range: SheetRange, allowRefErrors: boolean, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Excel's Table Style Options on the Excel table `table` (op `set_table_options`): the totals
   * row on (a row under the data: "Total" and `SUBTOTAL(109,…)` of a number column last, or the
   * totals the columns had) or off, the header row on or off, banded rows / columns, first /
   * last column. An option left out keeps its state.
   */
  setTableOptions?(sheet: string, table: string, options: TableStyleOptions, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Excel's Insert ▸ Table (Ctrl+T) over `range` (op `create_table`): with `hasHeaders` its first
   * row names the columns (empty ones `ColumnN`, repeats numbered), otherwise a `Column1…` header
   * row is inserted above it. Refused over another table, merged cells or a pivot table.
   */
  createTable?(sheet: string, range: SheetRange, hasHeaders: boolean, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Excel's Convert to Range on the Excel table `table` (op `convert_table_to_range`): the table
   * goes, its cells and formats stay, structured references become absolute A1 references.
   */
  convertTableToRange?(sheet: string, table: string, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Excel's Resize Table on the Excel table `table` (op `resize_table`): `range` keeps the
   * table's header row and overlaps it; columns may change. Refused over another table.
   */
  resizeTable?(sheet: string, table: string, range: SheetRange, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Reads the notes and hyperlinks of `sheet` (reads only). */
  readNotes?(sheet: string): Promise<SpreadsheetSheetNotes>;
  /** Changes the note or the link of one cell of `sheet`. */
  editNote?(sheet: string, row: number, col: number, edit: SpreadsheetNoteEdit, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Empties the values and formulas of `areas` (formats, notes, links and validation stay). */
  clearContents?(sheet: string, areas: SpreadsheetArea[], baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Plans a sort of `selection` (or, for a single cell, the current region of `row`/`col`): the
   * block and whether its first row looks like headers; null when there is nothing to sort
   * (reads only). `locale` reads the header texts.
   */
  planSort?(sheet: string, selection: SheetRange, row: number, col: number, locale?: OfficeLocale): Promise<SortPlan | null>;
  /** Sorts the rows of `range` by `keyCol` (whole rows move with their values, formulas and formats); `header` keeps the first row. */
  sort?(sheet: string, range: SheetRange, keyCol: number, descending: boolean, header: boolean, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * `sort` by several columns: rows equal in the first of `keys` go by the second, and so on. Called
   * with two keys or more, or with a key that goes by a colour; without it the "Sort…" dialog offers
   * one column and no colours.
   */
  sortLevels?(sheet: string, range: SheetRange, keys: readonly SortKey[], header: boolean, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * The colours that column `col` shows in the rows a sort of `range` moves (reads only); without it
   * the "Sort…" dialog offers no colours.
   */
  readSortColors?(sheet: string, range: SheetRange, header: boolean, col: number): Promise<SortColors>;
  /** Reads every filter of `sheet`: its AutoFilter and its Excel tables (reads only). */
  readFilters?(sheet: string): Promise<SheetFiltersState>;
  /** The shown values of column `col` of the sheet's filter, or of the Excel table `table`'s (reads only). */
  readFilterValues?(sheet: string, col: number, locale?: OfficeLocale, table?: string): Promise<FilterValues>;
  /** Changes the sheet's filter, or the Excel table `table`'s; rows that do not pass are hidden. */
  filter?(sheet: string, action: FilterAction, baseVersion: string, locale?: OfficeLocale, table?: string): Promise<SpreadsheetStructureResult>;
  /** The list validation of cell (row, col) of `sheet` (0-based), or null for a cell without one (reads only). `locale` formats the source values. */
  readValidationList?(sheet: string, row: number, col: number, locale?: OfficeLocale): Promise<SpreadsheetValidationList | null>;
  /**
   * Whether `value`, typed into cell (row, col) of `sheet`, is one of the values of the cell's
   * list rule, checked against the whole source (a `truncated` list offers only its first
   * values); the shown texts match whatever the case, the underlying values as they are. Null
   * for a cell without a list rule (reads only). `locale` is `readValidationList`'s.
   */
  listAccepts?(sheet: string, row: number, col: number, value: string, locale?: OfficeLocale): Promise<boolean | null>;
  /** The data validation of cell (row, col) of `sheet`, of any kind, with all the cells it is for; null for none (reads only). */
  readCellRule?(sheet: string, row: number, col: number, locale?: OfficeLocale): Promise<CellRule | null>;
  /**
   * Whether the rule of cell (row, col), of any kind, allows what is typed (reads only); null without a rule, and when the
   * host cannot tell. Without this call only lists are checked.
   */
  cellAllows?(sheet: string, row: number, col: number, value: string, locale?: OfficeLocale): Promise<boolean | null>;
  /** Gives the cells of `range` (A1 areas) one rule in place of theirs, or none (op `set_data_validation`). */
  setValidation?(sheet: string, range: string, rule: DataRule | null, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** The defined names of the workbook, in alphabetical order (reads only). */
  readNames?(locale?: OfficeLocale): Promise<NameItem[]>;
  /** Adds, changes or deletes a defined name (ops `set_defined_name`, `rename_defined_name`, `delete_defined_name`). */
  editName?(change: NameChange, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** The format of cell (row, col) of `sheet` (0-based) for the format bar (reads only). */
  readCellFormat?(sheet: string, row: number, col: number, locale?: OfficeLocale): Promise<SpreadsheetCellFormat>;
  /** Applies `action` to every area (0-based, inclusive) of `sheet` as one owner edit. */
  format?(sheet: string, areas: SpreadsheetArea[], action: FormatAction, baseVersion: string): Promise<SpreadsheetFormatResult>;
  /** Cell (row, col) of `sheet` under the number format `code` (reads only; an empty cell formats a sample). */
  previewNumberFormat?(sheet: string, row: number, col: number, code: string, locale?: OfficeLocale): Promise<SpreadsheetNumberPreview>;
  /** The cells of `sheet` (null: the first sheet) whose shown text or formula contains `query` (reads only). */
  find?(sheet: string | null, query: string, locale?: OfficeLocale): Promise<SpreadsheetFindResult>;
  /** The cells of `sheet` a replace of `query` with `options` would change, and the count over its scope (reads only). */
  replaceFind?(sheet: string, query: string, options: ReplaceOptions, locale?: OfficeLocale): Promise<ReplaceMatches>;
  /** Replaces `query` with `replacement` in `cell` of `sheet`, or in every match when `cell` is null, as one owner edit. */
  replace?(
    sheet: string,
    query: string,
    replacement: string,
    options: ReplaceOptions,
    cell: { row: number; col: number } | null,
    baseVersion: string,
    locale?: OfficeLocale,
  ): Promise<ReplaceResult>;
  /** Freezes the top `rows` and the left `cols` of `sheet` (`0, 0` unfreezes) as one owner edit. */
  freeze?(sheet: string, rows: number, cols: number, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Moves or resizes the drawing at index `anchor` of the sheet's drawing part to `to`. */
  moveDrawing?(sheet: string, anchor: number, to: DrawingPlacement, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Sets, replaces or (with `null`) removes the link of the shape, picture, connector or group
   * at index `anchor` of the sheet's drawing part as one owner edit: the host runs
   * `xlsx::drawing_link_edit::set_drawing_link`. Charts are refused.
   */
  setDrawingLink?(sheet: string, anchor: number, link: DrawingLinkInput | null, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Deletes the drawing at index `anchor` of the sheet's drawing part (a picture, shape or chart). */
  deleteDrawing?(sheet: string, anchor: number, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /**
   * Edits the chart at index `anchor` of the sheet's drawing part (its title, type, a series'
   * ranges, its legend or an axis title) as one owner edit: the host runs `chartEditOp(sheet,
   * anchor, edit)`. `.xls` and `.xlsb` refuse it.
   */
  editChart?(sheet: string, anchor: number, edit: ChartEditRequest, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Draws a new chart of cells of `sheet` as one owner edit; it lies over the sheet's other objects. `.xls` and `.xlsb` refuse it. */
  addChart?(sheet: string, chart: NewChart, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Lists the pivots of the file, where each sits and whether it can be refreshed (reads only). */
  listPivots?(): Promise<PivotList>;
  /** Refreshes the pivot `name` of `sheet`, or every pivot of `sheet` (`name` null; `sheet` "" for the workbook). */
  refreshPivot?(sheet: string, name: string | null, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** Creates a pivot as one owner edit. */
  createPivot?(input: PivotCreateInput, baseVersion: string): Promise<PivotCreateResult>;
  /** What the field panel shows for the pivot `name` of `sheet` (reads only). */
  pivotPanel?(sheet: string, name: string): Promise<PivotPanelResult>;
  /** Applies a field panel's state to its pivot as one owner edit. */
  editPivot?(input: PivotEditInput, baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** The dynamic-array spills of `sheet` (reads only; empty when it has none). */
  readSpills?(sheet: string): Promise<SpreadsheetSpillRange[]>;
  /** Compares every stored formula value of the file with a recalculation (reads only). */
  numberCheck?(): Promise<NumberCheckResult>;
  /** Writes the recalculated values of `cells` (`Sheet!A1`; empty: every differing cell) as one owner edit. */
  acceptRecalculated?(cells: string[], baseVersion: string): Promise<SpreadsheetStructureResult>;
  /** How bloated the file is (reads only). */
  tidyInfo?(): Promise<SpreadsheetTidyInfo>;
  /** Removes the empty formatted cells and unused named styles as one owner edit; `removeOwnFormat` takes the own-format cells too. */
  tidy?(baseVersion: string, removeOwnFormat: boolean): Promise<SpreadsheetTidyResult>;
  /** The sheets of the file: names, states and tab colours (reads only). */
  sheetTabs?(): Promise<SheetTabList>;
  /** Applies `ops` to the sheets as one owner edit. */
  changeSheets?(ops: SheetOp[], baseVersion: string): Promise<SpreadsheetSheetsResult>;
  /** What deleting `sheet` would break (reads only; a binary file may refuse the delete here). */
  previewSheetDelete?(sheet: string): Promise<SheetDeletePreview>;
}

/** A transport with the paste operation (the paste flow's). */
export type PasteTransport = Required<Pick<EditTransport, "paste" | "revertOwnerEdit">>;
/** A transport with the fill operations (the fill handle's). */
export type FillTransport = Required<Pick<EditTransport, "fill" | "previewFill" | "putCells" | "revertOwnerEdit">>;

/** A transport with the resize operation (the resize flow's). */
export type ResizeTransport = Required<Pick<EditTransport, "resize" | "revertOwnerEdit">>;
/** A transport with the row/column insert and delete (structure edits'). */
export type StructureTransport = Required<Pick<EditTransport, "changeStructure" | "revertOwnerEdit">> & Pick<EditTransport, "shiftCells">;
/** A transport with the notes, links and clear contents (the cell actions'). */
export type CellActionsTransport = Required<Pick<EditTransport, "readNotes" | "editNote" | "clearContents" | "revertOwnerEdit">>;
/** A transport with the sort plan and the sort (the sort's). */
export type SortTransport = Required<Pick<EditTransport, "planSort" | "sort" | "revertOwnerEdit">> & Pick<EditTransport, "sortLevels" | "readSortColors">;
/** A transport with the filter reads and writes (the AutoFilter's). */
export type AutoFilterTransport = Required<Pick<EditTransport, "readFilters" | "readFilterValues" | "filter" | "revertOwnerEdit">>;
/** A transport with the validation list read (list validation's; it writes through the cell editor). */
export type ListValidationTransport = Required<Pick<EditTransport, "readValidationList">> & Pick<EditTransport, "listAccepts" | "readCellRule" | "cellAllows">;
/** A transport with the cell format read, the format write and the number format preview (the cell format's). */
export type CellFormatTransport = Required<Pick<EditTransport, "readCellFormat" | "format" | "previewNumberFormat" | "revertOwnerEdit">>;
/** A transport with the sheet search (find's). */
export type FindTransport = Required<Pick<EditTransport, "find">>;
/** A transport with the replace search and the replace write (replace's). */
export type ReplaceTransport = Required<Pick<EditTransport, "replaceFind" | "replace" | "revertOwnerEdit">>;

/** A transport with the write that hides and shows rows and columns (`createHideLines`'). */
export type HideLinesTransport = Required<Pick<EditTransport, "hideLines" | "revertOwnerEdit">>;
/** What is done with numbers that are stored as text. */
export type NumberTextAction = "convert" | "ignore";
/** A transport with the write for numbers stored as text (`createNumberText`'s). */
export type NumberTextTransport = Required<Pick<EditTransport, "numberText" | "revertOwnerEdit">>;
/** A transport with the freeze write (freeze panes'). */
export type FreezeTransport = Required<Pick<EditTransport, "freeze" | "revertOwnerEdit">>;
/** A transport with the chart edits (chart edits'). */
export type ChartEditTransport = Required<Pick<EditTransport, "editChart" | "revertOwnerEdit">>;
/** A transport with the drawing move and delete (drawing edits'). */
export type DrawingTransport = Required<Pick<EditTransport, "moveDrawing" | "deleteDrawing" | "revertOwnerEdit">>;

/** A transport with the pivot list and refresh (pivot refresh's). */
export type PivotTransport = Required<Pick<EditTransport, "listPivots" | "refreshPivot" | "revertOwnerEdit">>;
/** A transport with the block plan and the pivot create (the create dialog's; the plan is the sort's). */
export type PivotCreateTransport = Required<Pick<EditTransport, "planSort" | "createPivot" | "revertOwnerEdit">>;
/** A transport with the panel read and the pivot edit (the field panel's). */
export type PivotFieldsTransport = Required<Pick<EditTransport, "pivotPanel" | "editPivot" | "revertOwnerEdit">>;

/** A transport with the spill read (the spill guard's). */
export type SpillTransport = Required<Pick<EditTransport, "readSpills">>;
/** A transport with the check and the accept (the number check's). */
export type NumberCheckTransport = Required<Pick<EditTransport, "numberCheck" | "acceptRecalculated" | "revertOwnerEdit">>;
/** A transport with the bloat read and the tidy (the workbook tidy's). */
export type TidyTransport = Required<Pick<EditTransport, "tidyInfo" | "tidy" | "revertOwnerEdit">>;

/** A transport with the sheet list, the sheet changes and the delete preview (the sheet tabs'). */
export type SheetTabsTransport = Required<Pick<EditTransport, "sheetTabs" | "changeSheets" | "previewSheetDelete" | "revertOwnerEdit">>;

/** A rejection as a `SpreadsheetCellEditError` (anything without a `kind` is `failed`). */
export function editErrorOf(e: unknown): SpreadsheetCellEditError {
  if (e && typeof e === "object" && "kind" in e) return e as SpreadsheetCellEditError;
  return { kind: "failed", message: e instanceof Error ? e.message : String(e) };
}

/**
 * The refusal codes of a binary save (`.xls`, `.xlsb`): an edit the format cannot keep yet. The
 * engine refuses it with `invalid` and a message that starts with the code
 * (`xls_structure_unsupported: …`); nothing was written. A host offers an `.xlsx` copy.
 */
export const BINARY_SAVE_REFUSALS = [
  "xls_structure_unsupported",
  "xls_edit_unsupported",
  "xls_style_unsupported",
  "xls_formula_unsupported",
  "xls_shared_formula_unsupported",
  "xlsb_structure_unsupported",
  "xlsb_edit_unsupported",
  "xlsb_style_unsupported",
  "xlsb_formula_unsupported",
  "xlsb_shared_formula_unsupported",
] as const;
export type BinarySaveRefusal = (typeof BINARY_SAVE_REFUSALS)[number];

/** The binary save refusal code a refusal message starts with, or null. */
export function binarySaveRefusal(message: string): BinarySaveRefusal | null {
  const code = message.trim().split(":", 1)[0];
  return (BINARY_SAVE_REFUSALS as readonly string[]).includes(code) ? (code as BinarySaveRefusal) : null;
}

/** Whether a refusal message is a binary save's refusal (`EditHistoryOptions.isFormatRefusal`). */
export const isBinarySaveRefusal = (message: string): boolean => binarySaveRefusal(message) !== null;

/**
 * Edits a binary workbook refuses before anything is written: a host greys them out with this
 * reason instead of letting the save fail. On `.xls`: hide/show a sheet, a tab colour, a new
 * note, a link; on `.xlsb`: hide/show and tab colour.
 */
export type BinaryEdit = "hide" | "color" | "note" | "link";
/** The reason's key for each binary edit (`{ ext }` is `.xls` or `.xlsb`). */
export type BinaryEditOffKey = "binary_off_hide" | "binary_off_color" | "binary_off_note" | "binary_off_link";
const BINARY_OFF: Record<string, readonly BinaryEdit[]> = { xls: ["hide", "color", "note", "link"], xlsb: ["hide", "color"] };
const OFF_KEY: Record<BinaryEdit, BinaryEditOffKey> = { hide: "binary_off_hide", color: "binary_off_color", note: "binary_off_note", link: "binary_off_link" };

/** Why `edit` is off for the file named `fileName` (key and `{ ext }`), or null when it saves. */
export function binaryEditOff(fileName: string, edit: BinaryEdit): { key: BinaryEditOffKey; params: { ext: string } } | null {
  const ext = /\.(xls|xlsb)$/i.exec(fileName)?.[1].toLowerCase();
  return ext && BINARY_OFF[ext].includes(edit) ? { key: OFF_KEY[edit], params: { ext: `.${ext}` } } : null;
}
