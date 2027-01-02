/**
 * What a host supplies to the sheet editor's parts (`useSheetEditor`, `useSheetPaste`,
 * `useSheetFind`, `useSheetTabs`, …) and to the whole of them (`SheetShellPort`): the writes and
 * reads of the shown file, what that file is, the texts, and the shapes of the places and menus
 * the parts report. The parts keep no file name, no transport and no texts of their own.
 */
import type {
  BinaryEditOffKey,
  CellRect,
  CellTarget,
  EditNoticeKey,
  EditTransport,
  GridCopy,
  PasteNoticeKey,
  SheetNameProblem,
  SheetTabsNoticeKey,
  StructureMenuKey,
  StructureNoticeKey,
  StructureWhatKey,
  TableEditNoticeKey,
  OfficeLocale,
} from "amba-office-render";
import type { AutoFilterMenuKey, AutoFilterNoticeKey, NumberCheckNoticeKey, NumberCheckTipKey, ReplaceStatusKey, SortMenuKey, SortNoticeKey } from "amba-office-render";
import type {
  CellActionMenuKey,
  CellActionNoticeKey,
  ChartLegendPosition,
  ChartTypeName,
  DrawingNoticeKey,
  PivotCreateMenuKey,
  PivotCreateNoticeKey,
  PivotFieldsMenuKey,
  PivotFieldsNoticeKey,
  PivotRefreshMenuKey,
  PivotRefreshNoticeKey,
  PivotRefreshTipKey,
  PivotRefusalKey,
} from "amba-office-render";
import type { CellFormatLabelKey, CellFormatNoticeKey, FreezeMenuKey, FreezeNoticeKey, HideLinesMenuKey, HideLinesNoticeKey, NumberTextMenuKey, NumberTextNoticeKey, SpreadsheetArea, SpreadsheetSelectionStats } from "amba-office-render";
import type { MaybeRefOrGetter } from "vue";
import type { OfficeViewer } from "../document/viewer";
import type { ToolbarSetup } from "../tool-tabs";
import type { SheetPdfCalls } from "./sheetPdfPorts";
import type { SheetGridPort, SheetZoomStore } from "./sheetPorts";

/** Every text the parts ask the host for: notices, sheet-name problems, menu labels, chips and tips. */
export type SheetTextKey =
  | "canvas_on_sheet"
  | EditNoticeKey
  | PasteNoticeKey
  | TableEditNoticeKey
  | SheetTabsNoticeKey
  | StructureMenuKey
  | StructureNoticeKey
  | StructureWhatKey
  | SheetNameProblem
  | BinaryEditOffKey
  | "sheet_delete_last"
  | "sheet_hide_last"
  | "canvas_menu_table_rows_above"
  | "canvas_menu_table_rows_below"
  | "canvas_menu_table_cols_left"
  | "canvas_menu_table_cols_right"
  | "canvas_menu_table_rows_delete"
  | "canvas_menu_table_cols_delete"
  | "canvas_contents_cleared"
  | "canvas_copied"
  | "canvas_edit_busy_tip"
  | "canvas_edit_readonly"
  | "canvas_edit_tip"
  | "canvas_edit_tip_paste"
  | "canvas_error"
  | "canvas_fill_handle_tip"
  | "canvas_fill_mode_copy"
  | "canvas_fill_mode_series"
  | "canvas_frozen_wide"
  | "canvas_frozen_wide_tip"
  | "canvas_kept_back"
  | "canvas_kept_changed"
  | "canvas_kept_copy"
  | "canvas_kept_discard"
  | "canvas_kept_emptied"
  | "canvas_kept_lost"
  | "canvas_kept_moved"
  | "canvas_kept_open"
  | "canvas_kept_place"
  | "canvas_kept_waiting"
  | "canvas_legacy_save_as"
  | "canvas_legacy_tip"
  | "canvas_loading"
  | "canvas_menu_clear_contents"
  | "canvas_menu_copy"
  | "canvas_menu_copy_values"
  | "canvas_menu_cut"
  | "canvas_menu_edit_cell"
  | "canvas_menu_delete_cells"
  | "canvas_menu_find"
  | "canvas_menu_insert_cells"
  | "canvas_menu_paste"
  | "canvas_menu_paste_values"
  | "canvas_multi_copy_refused"
  | "canvas_copy_too_big"
  | "canvas_copy_here_only"
  | "canvas_cut_copied_only"
  | "canvas_paste_copy_unfinished"
  | "canvas_reading_whole"
  | "canvas_reading_whole_tip"
  | "canvas_sheet_cleared"
  | "canvas_spill_part_locked"
  | "canvas_table_grown"
  | "canvas_table_grown_undo"
  | "canvas_calculate"
  | "canvas_calculate_tip"
  | "canvas_values_wait"
  | "canvas_xls_note"
  | "canvas_xls_save_copy"
  | "canvas_xls_tip"
  | "canvas_xlsb_note"
  | "canvas_xlsb_tip"
  // List validation, spills and values the file did not store.
  | "btn_cancel"
  | "canvas_amba_computed"
  | "canvas_amba_computed_tip"
  | "canvas_amba_failed"
  | "canvas_amba_failed_fn_tip"
  | "canvas_amba_failed_tip"
  | "canvas_amba_outdated"
  | "canvas_amba_outdated_tip"
  | "canvas_validation_continue"
  | "canvas_validation_default"
  | "canvas_validation_no"
  | "canvas_validation_refused"
  | "canvas_validation_title"
  | "canvas_validation_yes"
  | "confirm_dialog_ok"
  | "ctx_fmt_currency_usd"
  | "ctx_fmt_currency_vnd"
  | "ctx_menu_delete"
  | "ctx_menu_format"
  | "ctx_menu_insert"
  | "ctx_menu_more"
  | "ctx_menu_number_format"
  | "ctx_menu_paste_special"
  | "ctx_menu_sort_filter"
  | "ctx_menu_view"
  | "office_kept_copy_failed"
  | "office_locked"
  | "office_locked_tip"
  // The format bar, freeze panes, column and row sizes, and the selection's stats.
  | CellFormatLabelKey
  | CellFormatNoticeKey
  | FreezeMenuKey
  | FreezeNoticeKey
  | HideLinesMenuKey
  | HideLinesNoticeKey
  | NumberTextMenuKey
  | NumberTextNoticeKey
  | "canvas_resize_height"
  | "canvas_resize_width"
  | "fmt_align"
  | "fmt_bold"
  | "fmt_borders"
  | "fmt_cell_styles"
  | "fmt_clear"
  | "fmt_color_auto"
  | "fmt_color_none"
  | "fmt_color_recent"
  | "fmt_date_custom"
  | "fmt_date_menu"
  | "fmt_dec_down"
  | "fmt_dec_up"
  | "fmt_fill"
  | "fmt_font"
  | "fmt_font_color"
  | "fmt_italic"
  | "fmt_merge"
  | "fmt_num_custom"
  | "fmt_num_more"
  | "fmt_number"
  | "fmt_painter"
  | "fmt_size"
  | "fmt_strike"
  | "fmt_thousands"
  | "fmt_underline"
  | "fmt_unmerge"
  | "fmt_valign"
  | "fmt_wrap"
  | "stats_copied"
  // Sort and filter, replace, tables and the number check.
  | SortMenuKey
  | SortNoticeKey
  | AutoFilterMenuKey
  | AutoFilterNoticeKey
  | ReplaceStatusKey
  | NumberCheckNoticeKey
  | NumberCheckTipKey
  | "binary_off_table_design"
  | "binary_off_table_menu"
  | "btn_delete"
  | "canvas_menu_insert_table"
  | "canvas_numcheck_accept"
  | "canvas_numcheck_accept_all"
  | "canvas_numcheck_close"
  | "canvas_numcheck_count"
  | "canvas_numcheck_next"
  | "canvas_numcheck_none"
  | "canvas_numcheck_prev"
  | "canvas_numcheck_running"
  | "canvas_numcheck_skipped"
  | "canvas_numcheck_tip_rule"
  | "canvas_numcheck_unchecked"
  | "canvas_sort_menu"
  | "canvas_table_banded_cols"
  | "canvas_table_banded_cols_tip"
  | "canvas_table_banded_rows"
  | "canvas_table_banded_rows_tip"
  | "canvas_table_cols_ref_message"
  | "canvas_table_cols_ref_title"
  | "canvas_table_convert_confirm"
  | "canvas_table_convert_range"
  | "canvas_table_create"
  | "canvas_table_design"
  | "canvas_table_first_col"
  | "canvas_table_first_col_tip"
  | "canvas_table_has_headers"
  | "canvas_table_header_row"
  | "canvas_table_header_row_tip"
  | "canvas_table_last_col"
  | "canvas_table_last_col_tip"
  | "canvas_table_range_invalid"
  | "canvas_table_range_label"
  | "canvas_table_resize"
  | "canvas_table_resize_hint"
  | "canvas_table_totals_row"
  | "canvas_table_totals_row_tip"
  // Drawings, charts, links, notes and pivot tables.
  | CellActionMenuKey
  | CellActionNoticeKey
  | DrawingNoticeKey
  | PivotRefreshMenuKey
  | PivotRefreshNoticeKey
  | PivotRefreshTipKey
  | PivotRefusalKey
  | PivotCreateMenuKey
  | PivotCreateNoticeKey
  | PivotFieldsMenuKey
  | PivotFieldsNoticeKey
  | `canvas_chart_type_${ChartTypeName}`
  | `canvas_chart_legend_${ChartLegendPosition | "none"}`
  | "binary_off_chart_tools"
  | "canvas_chart_apply"
  | "canvas_chart_axis_category"
  | "canvas_chart_axis_category_none"
  | "canvas_chart_axis_menu"
  | "canvas_chart_axis_tip"
  | "canvas_chart_axis_value"
  | "canvas_chart_axis_value_none"
  | "canvas_chart_data"
  | "canvas_chart_data_label"
  | "canvas_chart_data_tip"
  | "canvas_chart_legend_menu"
  | "canvas_chart_legend_tip"
  | "canvas_chart_insert"
  | "canvas_chart_none"
  | "canvas_chart_range_invalid"
  | "canvas_chart_title_edit"
  | "canvas_chart_title_label"
  | "canvas_chart_title_menu"
  | "canvas_chart_title_tip"
  | "canvas_chart_type_menu"
  | "canvas_chart_type_tip"
  | "canvas_dlink_add"
  | "canvas_dlink_bad"
  | "canvas_dlink_cell"
  | "canvas_dlink_cell_invalid"
  | "canvas_dlink_defined_name"
  | "canvas_dlink_edit"
  | "canvas_dlink_name_empty"
  | "canvas_dlink_name_placeholder"
  | "canvas_dlink_place"
  | "canvas_dlink_remove"
  | "canvas_dlink_save"
  | "canvas_dlink_screentip"
  | "canvas_dlink_screentip_placeholder"
  | "canvas_dlink_sheet"
  | "canvas_dlink_tip"
  | "canvas_dlink_title"
  | "canvas_dlink_url_empty"
  | "canvas_dlink_url_placeholder"
  | "canvas_dlink_web"
  | "canvas_link_sheet_hidden"
  | "canvas_link_sheet_missing"
  | "canvas_name_no_cells"
  | "canvas_structure_cancel"
  // Cleaning the file, and the PDF dialog.
  | "canvas_tidy"
  | "canvas_tidy_confirm_body"
  | "canvas_tidy_confirm_ok"
  | "canvas_tidy_confirm_title"
  | "canvas_tidy_done"
  | "canvas_tidy_elapsed"
  | "canvas_tidy_own"
  | "canvas_tidy_own_note"
  | "canvas_tidy_own_tip"
  | "canvas_tidy_phase_removing"
  | "canvas_tidy_phase_scanning"
  | "canvas_tidy_phase_verifying"
  | "canvas_tidy_phase_writing"
  | "canvas_tidy_running"
  | "canvas_tidy_same"
  | "canvas_tidy_styles"
  | "canvas_tidy_tip"
  // The toolbar.
  | "sheet_tool_check_numbers"
  | "sheet_tool_delete"
  | "sheet_tool_insert"
  | "sheet_tool_refresh_pivots"
  | "sheet_pdf_area"
  | "sheet_pdf_area_content"
  | "sheet_pdf_area_tip"
  | "sheet_pdf_cancel"
  | "sheet_pdf_clear"
  | "sheet_pdf_do_export"
  | "sheet_pdf_empty"
  | "sheet_pdf_export"
  | "sheet_pdf_exporting"
  | "sheet_pdf_fit"
  | "sheet_pdf_fit_actual"
  | "sheet_pdf_fit_custom"
  | "sheet_pdf_fit_page"
  | "sheet_pdf_fit_width"
  | "sheet_pdf_from_selection"
  | "sheet_pdf_gridlines"
  | "sheet_pdf_headings"
  | "sheet_pdf_help"
  | "sheet_pdf_landscape"
  | "sheet_pdf_loading"
  | "sheet_pdf_margins"
  | "sheet_pdf_margins_narrow"
  | "sheet_pdf_margins_normal"
  | "sheet_pdf_margins_other"
  | "sheet_pdf_margins_wide"
  | "sheet_pdf_next"
  | "sheet_pdf_orientation"
  | "sheet_pdf_page_of"
  | "sheet_pdf_pages"
  | "sheet_pdf_paper"
  | "sheet_pdf_paper_other"
  | "sheet_pdf_portrait"
  | "sheet_pdf_prev"
  | "sheet_pdf_preview"
  | "sheet_pdf_save"
  | "sheet_pdf_save_tip"
  | "sheet_pdf_scale"
  | "sheet_pdf_sheets"
  | "sheet_pdf_sheets_all"
  | "sheet_pdf_sheets_chosen"
  | "sheet_pdf_sheets_current"
  | "sheet_pdf_title"
  | "sheet_pdf_titles"
  | "sheet_pdf_titles_none";
export type SheetTextParams = Record<string, string | number>;

/** The table writes: absent (undefined) when the format has no table writer, read at each call. */
export type SheetTableCall =
  | "addTableRow"
  | "expandTable"
  | "expandTableRange"
  | "fillTableColumn"
  | "insertTableRows"
  | "deleteTableRows"
  | "insertTableColumns"
  | "deleteTableColumns"
  | "setTableOptions"
  | "createTable"
  | "convertTableToRange"
  | "resizeTable";

/** Writes and reads of the file shown when the call is made. */
export type SheetEditTransport = Required<
  Pick<EditTransport, "writeCells" | "revertOwnerEdit" | "paste" | "sheetTabs" | "changeSheets" | "previewSheetDelete">
> &
  Pick<EditTransport, SheetTableCall> &
  Pick<EditTransport, "readValidationList" | "listAccepts" | "readCellRule" | "cellAllows"> &
  /** For the fill handle. A host without `fill` shows none. */
  Pick<EditTransport, "fill" | "previewFill" | "putCells"> &
  /** For `useSheetStructure`, the spill guard and clearing cells. A host without them leaves them out. */
  Partial<Pick<EditTransport, "changeStructure" | "shiftCells" | "readSpills" | "clearContents">> &
  /** For `useSheetSort`, `useSheetFilter`, `useSheetReplace` and `useSheetNumberCheck`. A host without the calls of a tool does not show it. */
  Pick<EditTransport, "planSort" | "sort" | "sortLevels" | "readSortColors" | "readFilters" | "readFilterValues" | "filter" | "replaceFind" | "replace" | "numberCheck" | "acceptRecalculated"> &
  /** For `useSheetFormat`, `useSheetFreeze`, `useSheetHideLines`, `useSheetNumberText`, `useSheetCondFormat`, `useSheetDataValidation`, `useSheetNames`, `useSheetResize` and `useSheetStats`. In the same way. */
  Pick<EditTransport, "readCellFormat" | "previewNumberFormat" | "format" | "freeze" | "hideLines" | "numberText" | "condFormats" | "editCondFormats" | "setValidation" | "readNames" | "editName" | "resize" | "resizeDefault"> &
  /** For `useSheetDrawings` and `useSheetCellActions`. In the same way. */
  Pick<EditTransport, "moveDrawing" | "deleteDrawing" | "setDrawingLink" | "editChart" | "addChart" | "readNotes" | "editNote"> &
  /** For `useSheetPivot`, `useSheetPivotCreate` and `useSheetPivotFields`. In the same way. */
  Pick<EditTransport, "listPivots" | "refreshPivot" | "createPivot" | "pivotPanel" | "editPivot"> &
  /** For `useSheetTidy`. In the same way. */
  Pick<EditTransport, "tidyInfo" | "tidy"> &
  /** For `useSheetPdfExport`. In the same way; without `savePageSetup` it offers no "save to file". */
  Partial<SheetPdfCalls> & {
    /** The stats of `areas` (0-based, inclusive) over the whole sheet, in the sheet's formats (reads only). */
    readSelectionStats?(sheet: string, areas: SpreadsheetArea[], locale: OfficeLocale): Promise<SpreadsheetSelectionStats>;
    /** Calculates every formula of a workbook that is calculated by hand (F9). Without it there is no button. */
    calculate?(baseVersion: string): Promise<{ fileVersion: string; revisionId: string | null }>;
    /** Saves a delimited file in another encoding. */
    convertText?(encoding: string, baseVersion: string): Promise<{ fileVersion: string; revisionId: string | null }>;
  };

/** The cells a search page found. */
export interface SheetFindCells {
  /** `[row, col, row, col, …]`, 0-based sheet coordinates, row-major. */
  cells: number[];
  /** The next match: ask the next page from it; absent or null after the last. */
  next?: [number, number] | null;
  /** More cells matched than the host returns. */
  truncated: boolean;
}

/** One page of a search of `sheet` (null: the first): from a cell, at most `limit` cells, under an id `cancel` takes. */
export type SheetFindPage = (
  sheet: string | null,
  query: string,
  locale: OfficeLocale,
  page: { from: [number, number] | null; limit: number; searchId: string },
) => Promise<SheetFindCells>;

/** The host's search of the file shown when the call is made. */
export interface SheetSearchPort {
  find: SheetFindPage;
  /** Stops the search `searchId`. `release`: the find bar closed, the host drops what it keeps for finding. */
  cancel(searchId: string, release: boolean): Promise<void>;
}

/** What the shown file is. The host decides; the parts never see a path. */
export interface SheetFileInfo {
  /** Opaque; another file has another key. */
  key(): string;
  /** There is a file to read and write. */
  has(): boolean;
  /** Cells may be edited in this format. */
  editableFormat(): boolean;
  /** Sheets may be added, renamed, moved and deleted. */
  sheetsEditable(): boolean;
  /** No sheets (CSV, TSV): places carry only the range. */
  sheetless(): boolean;
  /** ".xls" or ".xlsb", else null. */
  binaryExt(): ".xls" | ".xlsb" | null;
  /** The file's name with its extension, which says what a binary save refuses. */
  name(): string;
}

/** The grid's own copy, so a paste here knows it. */
export interface SheetOwnCopyPort {
  /** Keeps the copy together with the file shown now; null forgets the last one. */
  remember(copy: Omit<GridCopy, "projectId" | "filePath"> | null): void;
  /** Whether `copy` was made in the file shown now. */
  isSameFile(copy: GridCopy): boolean;
}

/** A place on the grid: one or more ranges of a sheet (no sheet in a sheetless file). */
export type SheetPlace = CellTarget;

/** One entry of a context menu the host draws. */
export interface SheetMenuItem {
  id: string;
  label: string;
  icon?: string;
  disabled?: boolean;
  /** Why the item is off, for its tooltip. */
  hint?: string;
  /** Shown with a check mark (the current choice of a submenu). */
  checked?: boolean;
  /** A submenu: the item opens these instead of running. */
  children?: SheetMenuItem[];
  /** Right-aligned shortcut hint (grouped layout only). */
  shortcut?: string;
  /** A separator above this item (grouped layout only). */
  separatorBefore?: boolean;
  /** Grouped layout: the item belongs to the host's assistant block instead of the top level. */
  section?: "agent" | "ask";
  /** Called by the host after the menu has closed. */
  run(): void;
}

/** A right-click or the menu key on the grid; `x` / `y` are client coordinates. */
export interface SheetMenuRequest {
  x: number;
  y: number;
  place: SheetPlace;
  /** The selected values as TSV, capped. */
  text?: string;
  /** `text` was cut at its cap. */
  textTruncated?: boolean;
  items?: SheetMenuItem[];
  /** `grouped`: a compact menu with submenus. */
  layout?: "grouped";
}

/** Everything the assembled editor (`useSheetShell`, drawn by `SheetEditor`) asks of its host. */
export interface SheetShellPort {
  grid: SheetGridPort;
  zoom: SheetZoomStore;
  file: SheetFileInfo;
  edit: SheetEditTransport;
  search: SheetSearchPort;
  ownCopy: SheetOwnCopyPort;
  /** The filled region around a cell (select all), or null to walk the loaded tiles. */
  region(sheet: string, row: number, col: number): Promise<CellRect | null>;
  /** Where the shown sheet of a file is kept: its index in the file, or null for none. */
  activeSheet: { load(): number | null; save(index: number): void };
  text(key: SheetTextKey, params?: SheetTextParams): string;
  /** The text of a refused binary save (`message` as the host refused it), or null for the general one. */
  refusalText(message: string): string | null;
  locale(): OfficeLocale;
  /** On a Mac ⌘ adds a range or a reference, elsewhere Ctrl. */
  mac: boolean;
  dark(): boolean;
  /** One text per place: a place with the last one's text is not reported again. */
  placeKey(place: SheetPlace): string;
  /** Regroups the cell menu for a compact menu with submenus; absent: a flat menu. */
  groupMenu?(items: SheetMenuItem[]): SheetMenuItem[];
  /** Commands the host hides, moves and adds in the toolbar (`useSheetTools`); absent: the package's own order. */
  toolbar?: MaybeRefOrGetter<ToolbarSetup | undefined>;
  /** The file is only shown, without any bar of the editor: the host drives it with the handle `view`. */
  viewer?: MaybeRefOrGetter<OfficeViewer | undefined>;
  /** The host shows the one lock badge itself: no lock chip in the formula row. */
  lockShownElsewhere(): boolean;

  /** Changes when the file changed on disk: the grid checks the file, the editor drops its undo history. */
  fileVersion(): string | number | undefined;
  /** Someone else writes the file: read-only meanwhile. */
  busy(): boolean;
  /** Locked by policy. */
  locked(): boolean;
  /** Opened read-only because of its format. */
  readOnlyFormat(): boolean;

  /** The settled selection; null only without a sheet layout. */
  placeChanged(place: SheetPlace | null): void;
  openMenu(request: SheetMenuRequest): void;
  /** A cell was written; `value` is what was typed. */
  cellEdited(e: { sheet: string; row: number; col: number; value: string }): void;
  /** The sheet could not be opened. */
  openFailed(message: string): void;
  /** "Save as .xlsx" on a legacy file, at the cell the user is on. */
  saveCopy(at: { sheet: number; row: number; col: number }): void;
}

/** The calls that write nothing. Every other one is a write, so one that is new is counted, and kept from a viewer, without a word here. */
export const SHEET_READS: Partial<Record<keyof SheetEditTransport, true>> = {
  cellAllows: true,
  condFormats: true,
  listAccepts: true,
  listPivots: true,
  numberCheck: true,
  pivotPanel: true,
  planSort: true,
  readSortColors: true,
  previewFill: true,
  previewNumberFormat: true,
  previewSheetDelete: true,
  printLayout: true,
  printPage: true,
  readCellFormat: true,
  readFilters: true,
  readFilterValues: true,
  readNames: true,
  readNotes: true,
  readSelectionStats: true,
  readSpills: true,
  readCellRule: true,
  readValidationList: true,
  replaceFind: true,
  sheetTabs: true,
  tidyInfo: true,
};
