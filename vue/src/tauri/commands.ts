/** The commands and events of the plugin `amba-office`, with their types. They may change with any version. */
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type {
  CellShift,
  ChartEditRequest, NewChart,
  CellRule,
  CondFormatChange,
  CondRule,
  DataRule,
  NameChange,
  NameItem,
  DrawingLinkInput,
  DrawingPlacement,
  FilterAction,
  FilterValues,
  FormatAction,
  NumberCheckResult,
  PivotCreateInput,
  PivotCreateResult,
  PivotEditInput,
  PivotList,
  PivotPanelResult,
  RawCell,
  ReplaceMatches,
  ReplaceOptions,
  ReplaceResult,
  SheetDeletePreview,
  SheetDrawingJson,
  SheetFiltersState,
  SheetOp,
  SheetRange,
  SheetTabList,
  SortColor,
  SortColors,
  SortKey,
  SortPlan,
  SpreadsheetArea,
  SpreadsheetCellEditResult,
  SpreadsheetCellFormat,
  SpreadsheetColSize,
  SpreadsheetCutSource,
  SpreadsheetDefaultSize,
  SpreadsheetDefaultSizeResult,
  SpreadsheetFillPreview,
  SpreadsheetFillResult,
  SpreadsheetFormatResult,
  SpreadsheetNoteEdit,
  SpreadsheetNumberPreview,
  SpreadsheetPasteCell,
  SpreadsheetPasteResult,
  SpreadsheetResizeResult,
  SpreadsheetRowSize,
  SpreadsheetSelectionStats,
  SpreadsheetSheetNotes,
  SpreadsheetSheetsResult,
  SpreadsheetSpillRange,
  SpreadsheetStructureResult,
  SpreadsheetValidationList,
  StructureAction,
  NumberTextAction,
  StructureAxis,
  TableStyleOptions,
  TidyPhase,
  TidyTransport,
  TileRequest,
  NumberLocale,
  OfficeLocale,
} from "amba-office-render";
import type {
  DocxFormatChange,
  DocxHfType,
  DocxLayoutUpdate,
  DocxListAction,
  DocxPageFieldKind,
  DocxPageLayout,
  DocxPageReadout,
  DocxPageSetup,
  DocxParagraphCheck,
  DocxParaTarget,
  DocxPastedTable,
  DocxPasteRun,
  DocxRange,
  DocxReplaceParagraph,
  DocxRunFormat,
  DocxSelectionEnd,
  DocxTableEdit,
  DocxTypedPlace,
  WordAnswer,
  WordArea,
  WordStep,
  WordTypedAsk,
} from "../word";
import type { SheetComplete, SheetFindCells, SheetLayoutData, SheetPdfSheets, SheetPrintLayout, SheetPrintOverrides } from "../sheet";
import type { SavedPdf } from "./documentPdf";
import { office } from "./invoke";
import type { OfficeFile } from "./openFile";

/** Why a command failed; the file is then unchanged. `code` picks the text. */
export interface OfficeError {
  kind: "conflict" | "busy" | "refused" | "invalid" | "failed";
  code: string;
  message: string;
  currentVersion: string | null;
  /** Of a refused pivot: what its text names. */
  params?: Record<string, string>;
}

export interface OpenedFiles {
  files: OfficeFile[];
  failed: { name: string; error: OfficeError }[];
}

/** A cell to write; `from` is the cell a pasted formula was copied from. */
export interface CellInput {
  row: number;
  col: number;
  value: string;
  format?: string;
  from?: [number, number];
  /** `value` is a formula that was stored plain, put back by an undo. */
  plain?: boolean;
  /** The signs `value` was typed with, when they are not today's. */
  numbers?: NumberLocale;
}

/** A fill: the dragged range and the one it goes over. `toggle`: Ctrl or ⌥ is held. */
export interface Drag {
  source: SheetRange;
  target: SheetRange;
  toggle: boolean;
}

/** Placed cells to paste, with the formats and merged cells of their source. */
export interface PasteBlock {
  cells: SpreadsheetPasteCell[];
  merges: SpreadsheetArea[];
  valuesOnly: boolean;
  /** The cells to move, after a cut. */
  cut?: SpreadsheetCutSource;
}

/** A sort by the column `keyCol` of the sheet; `header`: the first row stays where it is. */
export interface Sort {
  range: SheetRange;
  keyCol: number;
  descending: boolean;
  /** `keyCol` goes by this colour instead of its values. */
  color?: SortColor;
  /** Rows equal in `keyCol` go by these, one after the other. */
  then?: readonly SortKey[];
  header: boolean;
}

/** What to replace: in one cell of the sheet, or in every match when `cell` is null. */
export interface Replace {
  find: string;
  with: string;
  options: ReplaceOptions;
  cell: { row: number; col: number } | null;
}

/** One change of a table. Rows and columns count from 0 on the sheet. */
export type TableChange =
  | { kind: "addRow" }
  | { kind: "expand"; row: number; col: number }
  | { kind: "expandRange"; range: SheetRange }
  | { kind: "fillColumn"; row: number; col: number; overwrite: boolean }
  | { kind: "insertRows"; row: number; col: number; count: number; below: boolean }
  | { kind: "deleteRows"; range: SheetRange }
  | { kind: "insertColumns"; row: number; col: number; count: number; right: boolean }
  | { kind: "deleteColumns"; range: SheetRange; allowRefErrors: boolean }
  | { kind: "options"; options: TableStyleOptions }
  | { kind: "create"; range: SheetRange; hasHeaders: boolean }
  | { kind: "convertToRange" }
  | { kind: "resize"; range: SheetRange };

/** A place in the text: a paragraph, its text as the page read it, and an offset in characters. */
export interface WordAt {
  paragraph: number;
  expected: string;
  offset: number;
}
/** One change of a document, as `WordEdit` of the Rust side. */
export type WordEdit =
  | { kind: "type"; paragraph: number; expected: string; text: string; caret?: number; burst?: string }
  | { kind: "split"; at: WordAt; text?: string; caret?: number }
  | { kind: "join"; paragraph: number; expected: string; expectedNext: string }
  | { kind: "paste"; range: DocxRange; lines: DocxPasteRun[][] }
  | { kind: "deleteBreak"; at: WordAt; drop: boolean }
  | { kind: "deleteRange"; range: DocxRange }
  | { kind: "restore"; revision: string; paragraph: number; expected: string; count: number }
  | { kind: "replace"; paragraphs: DocxReplaceParagraph[]; with: string; places?: DocxTypedPlace[] }
  | { kind: "format"; range: DocxRange; change: DocxFormatChange }
  | { kind: "list"; range: DocxRange; action: DocxListAction }
  | { kind: "review"; action: "accept" | "reject"; ids: string[] | "all" }
  | { kind: "addComment"; range: DocxRange; text: string; author: string }
  | { kind: "replyComment"; id: string; text: string; author: string }
  | { kind: "resolveComment"; id: string; done: boolean }
  | { kind: "deleteComment"; id: string }
  | { kind: "insertNote"; at: WordAt; note: "footnote" | "endnote" }
  | { kind: "deleteNoteRefs"; paragraph: number; expected: string; text: string }
  | { kind: "resizePicture"; picture: WordPicture; widthPt: number }
  | { kind: "removePicture"; picture: WordPicture }
  | { kind: "insertTable"; at: WordAt; to?: DocxSelectionEnd; rows?: number; cols?: number; pasted?: DocxPastedTable }
  | { kind: "pasteCells"; table: number; row: number; col: number; pasted: DocxPastedTable }
  | { kind: "editTable"; edit: DocxTableEdit }
  | { kind: "insertPageBreak"; at: WordAt }
  | { kind: "pageSetup"; setup: DocxPageSetup }
  | { kind: "addHeaderFooter"; part: "header" | "footer"; pages?: DocxHfType; section?: number }
  | { kind: "titlePage"; section?: number; on: boolean }
  | { kind: "insertPageField"; at: WordAt; field: DocxPageFieldKind; prefix: string }
  | { kind: "updateToc" }
  | { kind: "insertToc"; at: WordAt };
/** A picture in the text, by its place among those of its paragraph. */
export interface WordPicture {
  paragraph: number;
  expected: string;
  index: number;
}

/** One change of a picture, shape or chart. A link that is null goes. */
export type ObjectChange = { kind: "move"; to: DrawingPlacement } | { kind: "delete" } | { kind: "link"; link: DrawingLinkInput | null };

/** How the person reads the cells. Rules such as "this month" count from `today`, months from 1. */
export interface Reader {
  locale: OfficeLocale;
  today: { year: number; month: number; day: number };
}

type Answer<F extends (...args: never[]) => unknown> = Awaited<ReturnType<F>>;

/** What to print. `overrides`: the choices that replace the page setup of the file; null for none. */
export interface PrintJob {
  sheets: SheetPdfSheets;
  overrides: SheetPrintOverrides | null;
  /** How the person reads numbers and dates. */
  locale: OfficeLocale;
}

export interface FontFace {
  face: number;
  family: string;
  weight: number;
  italic: boolean;
}

/** A drawing as Rust sends it: `list` is the encoded drawing. */
type Chart = Omit<SheetDrawingJson, "ambd"> & { list: string };

/** How a delimited file is read. */
export interface TextFormat {
  /** Such as `utf-8`. */
  encoding: string;
  /** It starts with a byte order mark. */
  bom: boolean;
  delimiter: string;
  /** The person chose it; else it was found. */
  encodingChosen: boolean;
  delimiterChosen: boolean;
  /** Some rows have more columns than a sheet. */
  cutsColumns: boolean;
}

/** What a new file can be. */
export type NewFileFormat = "xlsx" | "docx" | "pptx";

export const commands = {
  /** Opens the file at an absolute path, where the app allows it. */
  openPath: (path: string) => office<OfficeFile>("open_path", { path }),
  /** How the person writes numbers and dates, as the app or the computer says. */
  locale: () => office<OfficeLocale>("locale"),
  openDialog: () => office<OpenedFiles>("open_dialog"),
  /** An empty file where the person chose; null when they cancelled. `name`: what the dialog offers, without an ending. */
  newFile: (format: NewFileFormat, name: string) => office<OfficeFile | null>("new_file", { format, name }),
  /** Null when the person cancelled. */
  saveCopy: (id: string) => office<OfficeFile | null>("save_copy", { id }),
  /** The `.xlsx` copy of an older file; null when the person cancelled. `unprotected`: they agreed that it has no password. */
  copyAsXlsx: (id: string, unprotected: boolean, locale: OfficeLocale) => office<{ file: OfficeFile; macrosDropped: boolean } | null>("copy_as_xlsx", { id, unprotected, locale }),
  /** The `.ods` copy of a `.csv` or `.tsv`; null when the person cancelled. */
  copyAsOds: (id: string, locale: OfficeLocale) => office<OfficeFile | null>("copy_as_ods", { id, locale }),
  /** The `.docx` copy of a `.doc`, the `.pptx` copy of a `.ppt`; the rest as `copyAsXlsx`. */
  copyAsNewer: (id: string, unprotected: boolean) => office<OfficeFile | null>("copy_as_newer", { id, unprotected }),
  /** The picture the person chose in the system's dialog; null when they cancelled. */
  pickPicture: async () => {
    const bytes = new Uint8Array(await office<ArrayBuffer>("pick_picture"));
    return bytes.length ? bytes : null;
  },
  /** Opens a file that has a password. The password is kept nowhere. `attempt` names the try for `cancelUnlock`. */
  unlock: (id: string, password: string, attempt: number) => office<void>("unlock", { id, password, attempt }),
  cancelUnlock: (id: string, attempt: number) => office<void>("unlock_cancel", { id, attempt }),
  /** Whether the file was opened with a password, which a save keeps. */
  hasPassword: (id: string) => office<boolean>("has_password", { id }),
  /** True once after a save made a damaged file whole. */
  repaired: (id: string) => office<boolean>("repaired", { id }),
  close: (id: string) => office<void>("close", { id }),
  /** `language`: files without a mark of their encoding are read as people who use it write them. */
  tabs: (id: string, language?: string) => office<SheetTabList>("tabs", { id, language }),
  textFormat: (id: string) => office<TextFormat>("text_format", { id }),
  /** Null: as it seems to be. The file does not change. */
  readTextAs: (id: string, encoding: string | null, delimiter: string | null) => office<TextFormat>("read_text_as", { id, encoding, delimiter }),
  convertText: (id: string, encoding: string, base: string) => office<SpreadsheetStructureResult & TextFormat>("convert_text", { id, encoding, base }),
  layout: (id: string, sheet: string | null) => office<SheetLayoutData>("layout", { id, sheet }),
  tile: (id: string, sheet: string | null, { row, col, rows, cols }: TileRequest, locale: OfficeLocale, version?: string) =>
    office<ArrayBuffer>("tile", { id, sheet, area: { row, col, rows, cols }, locale, version }),
  charts: (id: string, sheet: string | null, locale: OfficeLocale) => office<{ charts: Chart[] }>("charts", { id, sheet, locale }),
  find: (id: string, sheet: string | null, query: string, locale: OfficeLocale, page: { from: [number, number] | null; limit: number; searchId: string }) =>
    office<SheetFindCells>("find", { id, sheet, query, locale, page }),
  findCancel: (searchId: string, release: boolean) => office<void>("find_cancel", { searchId, release }),
  editCells: (id: string, sheet: string, cells: CellInput[], base: string, locale: OfficeLocale) =>
    office<SpreadsheetCellEditResult>("edit_cells", { id, sheet, cells, base, locale }),
  fill: (id: string, sheet: string, drag: Drag, base: string) => office<SpreadsheetFillResult>("fill", { id, sheet, drag, base }),
  fillPreview: (id: string, sheet: string, drag: Drag, locale: OfficeLocale) => office<SpreadsheetFillPreview>("fill_preview", { id, sheet, drag, locale }),
  putCells: (id: string, sheet: string, cells: RawCell[], base: string) => office<SpreadsheetStructureResult>("put_cells", { id, sheet, cells, base }),
  spills: (id: string, sheet: string) => office<SpreadsheetSpillRange[]>("spills", { id, sheet }),
  /** The list rule of a cell; null when it has none. */
  validationList: (id: string, sheet: string, at: { row: number; col: number }, locale: OfficeLocale) => office<SpreadsheetValidationList | null>("validation_list", { id, sheet, at, locale }),
  /** Whether that rule allows `value`, also past the values it offers. */
  validationAccepts: (id: string, sheet: string, at: { row: number; col: number }, value: string, locale: OfficeLocale) =>
    office<boolean | null>("validation_list_accepts", { id, sheet, at, value, locale }),
  paste: (id: string, sheet: string, block: PasteBlock, base: string, locale: OfficeLocale) => office<SpreadsheetPasteResult>("paste", { id, sheet, block, base, locale }),
  changeLines: (id: string, sheet: string, lines: { axis: StructureAxis; action: StructureAction; at: number; count: number }, base: string) =>
    office<SpreadsheetStructureResult>("change_lines", { id, sheet, lines, base }),
  hideLines: (id: string, sheet: string, lines: { axis: StructureAxis; at: number; count: number; hidden: boolean }, base: string) =>
    office<SpreadsheetStructureResult>("hide_lines", { id, sheet, lines, base }),
  numberText: (id: string, sheet: string, areas: SheetRange[], to: NumberTextAction, base: string, locale: OfficeLocale) =>
    office<SpreadsheetStructureResult>("number_text", { id, sheet, areas, to, base, locale }),
  condFormats: (id: string, sheet: string, locale: OfficeLocale) => office<CondRule[]>("cond_formats", { id, sheet, locale }),
  cellRule: (id: string, sheet: string, at: { row: number; col: number }, locale: OfficeLocale) => office<CellRule | null>("cell_rule", { id, sheet, at, locale }),
  cellAllows: (id: string, sheet: string, at: { row: number; col: number }, value: string, locale: OfficeLocale) =>
    office<boolean | null>("cell_allows", { id, sheet, at, value, locale }),
  setValidation: (id: string, sheet: string, range: string, rule: DataRule | null, base: string, locale: OfficeLocale) =>
    office<SpreadsheetStructureResult>("set_validation", { id, sheet, range, rule, base, locale }),
  names: (id: string, locale: OfficeLocale) => office<NameItem[]>("names", { id, locale }),
  editName: (id: string, change: NameChange, base: string, locale: OfficeLocale) => office<SpreadsheetStructureResult>("edit_name", { id, change, base, locale }),
  editCondFormats: (id: string, sheet: string, change: CondFormatChange, base: string, locale: OfficeLocale) =>
    office<SpreadsheetStructureResult>("edit_cond_formats", { id, sheet, change, base, locale }),
  shiftCells: (id: string, sheet: string, area: SheetRange, shift: CellShift, base: string) => office<SpreadsheetStructureResult>("shift_cells", { id, sheet, area, shift, base }),
  clear: (id: string, sheet: string, areas: SheetRange[], base: string) => office<SpreadsheetStructureResult>("clear", { id, sheet, areas, base }),
  format: (id: string, sheet: string, areas: SheetRange[], action: FormatAction, base: string) => office<SpreadsheetFormatResult>("format", { id, sheet, areas, action, base }),
  /** The format of a cell, for the format bar. */
  cellFormat: (id: string, sheet: string, at: { row: number; col: number }, locale: OfficeLocale) => office<SpreadsheetCellFormat>("cell_format", { id, sheet, at, locale }),
  /** A cell as the number format `code` would show it. */
  numberPreview: (id: string, sheet: string, at: { row: number; col: number }, code: string, locale: OfficeLocale) =>
    office<SpreadsheetNumberPreview>("number_preview", { id, sheet, at, code, locale }),
  /** A size of 0 hides; a row without a height fits its content. */
  resize: (id: string, sheet: string, sizes: { cols: SpreadsheetColSize[]; rows: SpreadsheetRowSize[] }, base: string) =>
    office<SpreadsheetResizeResult>("resize", { id, sheet, sizes, base }),
  defaultSize: (id: string, sheet: string, size: SpreadsheetDefaultSize, base: string) => office<SpreadsheetDefaultSizeResult>("default_size", { id, sheet, size, base }),
  /** Every formula of a workbook that is calculated by hand. */
  calculate: (id: string, base: string) => office<SpreadsheetStructureResult>("calculate", { id, base }),
  freeze: (id: string, sheet: string, rows: number, cols: number, base: string) => office<SpreadsheetStructureResult>("freeze", { id, sheet, rows, cols, base }),
  /** What a sort works on: the selection, or the cells around `at`; null when there is nothing to sort. */
  sortPlan: (id: string, sheet: string, selection: SheetRange, at: { row: number; col: number }, locale: OfficeLocale) =>
    office<SortPlan | null>("sort_plan", { id, sheet, selection, at, locale }),
  /** The colours that column `col` of a sort of `range` can go by. */
  sortColors: (id: string, sheet: string, range: SheetRange, header: boolean, col: number) => office<SortColors>("sort_colors", { id, sheet, range, header, col }),
  sort: (id: string, sheet: string, sort: Sort, base: string) => office<SpreadsheetStructureResult>("sort", { id, sheet, sort, base }),
  /** The sheet's own filter and those of its tables. */
  filters: (id: string, sheet: string) => office<SheetFiltersState>("filters", { id, sheet }),
  /** What the checklist of a column offers. `table`: the filter of that table; null: the sheet's own. */
  filterValues: (id: string, sheet: string, table: string | null, col: number, reader: Reader) => office<FilterValues>("filter_values", { id, sheet, table, col, reader }),
  filter: (id: string, sheet: string, table: string | null, action: FilterAction, reader: Reader, base: string) =>
    office<SpreadsheetStructureResult>("filter", { id, sheet, table, action, reader, base }),
  /** The cells a replace with the same options would visit. */
  replaceFind: (id: string, sheet: string, find: string, options: ReplaceOptions, locale: OfficeLocale) => office<ReplaceMatches>("replace_find", { id, sheet, find, options, locale }),
  /** Writes nothing, and names no revision, when no cell changes. */
  replace: (id: string, sheet: string, replace: Replace, base: string, locale: OfficeLocale) => office<ReplaceResult>("replace", { id, sheet, replace, base, locale }),
  /** `table` is not used for a new table. */
  changeTable: (id: string, sheet: string, table: string, change: TableChange, base: string) => office<SpreadsheetStructureResult>("change_table", { id, sheet, table, change, base }),
  /** `anchor`: the place of the object among those of its sheet. */
  changeObject: (id: string, sheet: string, anchor: number, change: ObjectChange, base: string) => office<SpreadsheetStructureResult>("change_object", { id, sheet, anchor, change, base }),
  addChart: (id: string, sheet: string, chart: NewChart, base: string) => office<SpreadsheetStructureResult>("add_chart", { id, sheet, chart, base }),
  editChart: (id: string, sheet: string, anchor: number, edit: ChartEditRequest, base: string) => office<SpreadsheetStructureResult>("edit_chart", { id, sheet, anchor, edit, base }),
  /** Opens a web or mail address outside the app; any other is refused. */
  openLink: (address: string) => office<void>("open_link", { address }),
  /** The notes and the links of the cells of a sheet. */
  notes: (id: string, sheet: string) => office<SpreadsheetSheetNotes>("notes", { id, sheet }),
  /** `author` signs a note or a reply. */
  editNote: (id: string, sheet: string, at: { row: number; col: number }, edit: SpreadsheetNoteEdit, author: string, base: string) => office<SpreadsheetStructureResult>("edit_note", { id, sheet, at, edit, author, base }),
  pivots: (id: string) => office<PivotList>("pivots", { id }),
  pivotFields: (id: string, sheet: string, name: string) => office<PivotPanelResult>("pivot_fields", { id, sheet, name }),
  createPivot: (id: string, pivot: PivotCreateInput, base: string) => office<PivotCreateResult>("create_pivot", { id, pivot, base }),
  editPivot: (id: string, pivot: PivotEditInput, base: string) => office<SpreadsheetStructureResult>("edit_pivot", { id, pivot, base }),
  /** Without a name every pivot of the sheet; with an empty sheet every one of the file. */
  refreshPivot: (id: string, sheet: string, name: string | null, base: string) => office<SpreadsheetStructureResult>("refresh_pivot", { id, sheet, name, base }),
  /** The saved results of the formulas against a fresh calculation. */
  checkNumbers: (id: string) => office<NumberCheckResult>("check_numbers", { id }),
  /** Saves the calculated results of `cells` (`Sheet!A1`); none: of every cell that differs. */
  acceptNumbers: (id: string, cells: string[], base: string) => office<SpreadsheetStructureResult>("accept_numbers", { id, cells, base }),
  printLayout: (id: string, job: PrintJob) => office<SheetPrintLayout>("print_layout", { id, job }),
  /** A page of the job, from 0, as an encoded drawing. */
  printPage: (id: string, job: PrintJob, page: number) => office<ArrayBuffer>("print_page", { id, job, page }),
  /** Null when the person cancelled the save dialog. */
  exportPdf: (id: string, job: PrintJob) => office<{ name: string; missingScripts: string[] } | null>("export_pdf", { id, job }),
  pageSetup: (id: string, sheets: string[], overrides: SheetPrintOverrides, base: string) => office<SpreadsheetStructureResult>("page_setup", { id, sheets, overrides, base }),
  /** What a cleaning would remove. */
  tidyInfo: (id: string) => office<Answer<TidyTransport["tidyInfo"]>>("tidy_info", { id }),
  /** `own`: empty cells with a format of their own go too. Says each phase as `amba-office://tidy`. */
  tidy: (id: string, own: boolean, base: string) => office<Answer<TidyTransport["tidy"]>>("tidy", { id, own, base }),
  /** The filled cells around a cell. */
  region: (id: string, sheet: string, at: { row: number; col: number }) => office<SheetRange>("region", { id, sheet, at }),
  /** Sum, average and count over the whole sheet. */
  stats: (id: string, sheet: string, areas: SheetRange[], locale: OfficeLocale) => office<SpreadsheetSelectionStats>("stats", { id, sheet, areas, locale }),
  changeSheets: (id: string, ops: SheetOp[], base: string) => office<SpreadsheetSheetsResult>("change_sheets", { id, ops, base }),
  sheetDeletePreview: (id: string, sheet: string) => office<SheetDeletePreview>("sheet_delete_preview", { id, sheet }),
  undo: (id: string, revision: string, base: string) =>
    office<{ fileVersion: string; revisionId: string | null }>("undo", { id, revision, base }),
  fontFaces: () => office<FontFace[]>("font_faces"),
  font: (face: number) => office<ArrayBuffer>("font", { face }),
  licences: () => office<{ name: string; text: string }[]>("licences"),
  /** The pages of a document. `markup`: with tracked changes shown; `lines`: with text lines, for an editor. */
  wordLayout: (id: string, markup?: boolean, lines?: boolean, firstPages?: number) => office<DocxPageLayout>("word_layout", { id, markup, lines, firstPages }),
  /** `markup`: with tracked changes shown. Null when the person cancelled the save dialog. */
  wordExportPdf: (id: string, markup: boolean, language: string) => office<SavedPdf | null>("word_export_pdf", { id, markup, language }),
  /** What changed since the layout `base`; `basePartial`: it has the first pages only. */
  wordLayoutUpdate: (id: string, base: string, basePartial: boolean, markup?: boolean, lines?: boolean) => office<DocxLayoutUpdate>("word_layout_update", { id, base, basePartial, markup, lines }),
  wordPage: (id: string, page: number, version: string, markup?: boolean, lines?: boolean) => office<ArrayBuffer>("word_page", { id, page, version, markup, lines }),
  /** The place under a point, and where a step leads, in the layout that goes by `seen`. */
  wordHit: (id: string, seen: string, at: { page: number; x: number; y: number; area: WordArea }, markup?: boolean) => office<WordAnswer | null>("word_hit", { id, seen, at, markup }),
  wordStep: (id: string, seen: string, step: WordStep, markup?: boolean) => office<WordAnswer | null>("word_step", { id, seen, step, markup }),
  /** The lines a typed text will have. Nothing is written. */
  wordTypedLines: (id: string, version: string, typed: WordTypedAsk, markup?: boolean, target?: DocxParaTarget) => office<ArrayBuffer>("word_typed_lines", { id, version, typed, markup, target }),
  wordFormat: (id: string, range: DocxRange, target?: DocxParaTarget) => office<DocxRunFormat>("word_format", { id, range, target }),
  /** `section`: from 1; null: the last. */
  wordPageSetup: (id: string, section: number | null, version: string) => office<DocxPageReadout>("word_page_setup", { id, section, version }),
  /** Both are refused as the edit would be. */
  wordCheckParagraph: (id: string, paragraph: number, expected: string, base: string, target?: DocxParaTarget) =>
    office<DocxParagraphCheck>("word_check_paragraph", { id, paragraph, expected, base, target }),
  wordCheckRange: (id: string, range: DocxRange, base: string) => office<{ fileVersion: string; text: string }>("word_check_range", { id, range, base }),
  /** One change of a document. `target`: the header, footer, note or text box whose paragraphs are meant. */
  wordEdit: <T>(id: string, edit: WordEdit, base: string, target?: DocxParaTarget) => office<T>("word_edit", { id, edit, base, target }),
  wordInsertPicture: <T>(id: string, at: WordAt, bytes: number[], base: string, target?: DocxParaTarget) => office<T>("word_insert_picture", { id, at, bytes, base, target }),
};

interface Events {
  /** The whole read of a large sheet has ended. */
  "amba-office://sheet-complete": SheetComplete & { id: string };
  /** Another program changed the file. */
  "amba-office://file-changed": { id: string; fileVersion: string };
  "amba-office://file-gone": { id: string };
  /** How far the cleaning of a file is. */
  "amba-office://tidy": { id: string; phase: TidyPhase };
}

/** Hears what is said to this page. Without its label a page hears what is said to the other windows as well. */
export function onOffice<K extends keyof Events>(event: K, cb: (payload: Events[K]) => void): Promise<() => void> {
  return listen<Events[K]>(event, (e) => cb(e.payload), { target: getCurrentWebview().label });
}

const completed = new Set<(e: Events["amba-office://sheet-complete"]) => void>();

/** Hears the ends of whole reads. No event is missed once `listenForSheets` has resolved. */
export function onSheetComplete(cb: (e: Events["amba-office://sheet-complete"]) => void): () => void {
  completed.add(cb);
  return () => completed.delete(cb);
}

/** Called once, before the first file opens: a grid that listens later could miss an answer. */
export async function listenForSheets(): Promise<void> {
  await onOffice("amba-office://sheet-complete", (e) => {
    for (const cb of [...completed]) cb(e);
  });
}
