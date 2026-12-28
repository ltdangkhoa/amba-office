/**
 * The adapter between the harness and the app it drives. The harness knows the editors (their
 * test ids and dev hooks) and the `qa_*` commands, which have the same names in every app. How
 * a file is opened and closed, which commands read a sheet and what the app's texts say belong
 * to the app: it implements `QaHost` and starts the run with `startQa`.
 */
import type { FormatAction, GridPerfSink as SheetPerfSink, PerfLayout as SheetPerfLayout, PivotInfo, PivotPanel, ReplaceMatches, ReplaceOptions, ReplaceResult, SheetRange, SheetDrawingLink, SpreadsheetCellFormat, SpreadsheetColSize, SpreadsheetRowSize, SpreadsheetSheetNotes } from "amba-office-render";
import type { PptxSlideLayout, SlideChartRead, SlideFormatReadout } from "amba-office-vue/slides";
import type { Harness } from "./harness";

/** A sheet of a file as the host's commands name it. */
export interface QaFile {
  /** Empty in an app without projects. */
  projectId: string;
  /** Project-relative path, `/`-separated. */
  path: string;
  sheet: string;
}

/** A document or deck as the host's commands name it. */
export type QaDocument = Omit<QaFile, "sheet">;

/** A fixture to make at `rel`, and the steps that need it when not all of them do. */
export type QaFixture = [kind: string, rel: string, steps?: string[]];

/** Where the fixtures of a scenario are and what they are opened from. */
export interface QaPlace {
  project: { id: string };
  dir: string;
  abs: (rel: string) => string;
}

/** A PDF as a reader sees it. */
export interface QaPdf {
  pages: number;
  /** Width × height of each page, points. */
  sizes: Array<[number, number]>;
  /** The text of each page, its pieces joined by spaces. */
  text: string[];
}

/** A table of a sheet: the fields the scenarios read. */
export interface QaTable {
  name: string;
  range: SheetRange;
  headerRows: number;
  totalsRows: number;
  columns?: string[];
  autoFilter?: boolean;
  filteredCols?: number[];
  styleOptions?: { bandedRows: boolean; bandedColumns: boolean; firstColumn: boolean; lastColumn: boolean };
}

/** A sheet's layout: the fields the scenarios read. */
export interface QaLayout {
  complete?: boolean;
  rowsRead?: number | null;
  lastRow: number | null;
  fileVersion: string;
  defaultRowHeight: number;
  rows: Array<{ first: number; last: number; size: number }>;
  cols: Array<{ first: number; last: number }>;
  frozen: { rows: number; cols: number } | null;
  tables?: QaTable[];
}

/** A drawing of a sheet: the fields the scenarios read. */
export interface QaChart {
  /** Drawn as it is; false for a labelled frame in its place. */
  native: boolean;
  name: string;
  /** `picture`, `shape`, `chart`, …. */
  kind: string;
  /** Its place among the drawings of the sheet. */
  anchor: number;
  /** The cell of its corner, and how far inside that cell, in points of the page. */
  from: { row: number; col: number; dx: number; dy: number };
  /** Points of the page. */
  width: number;
  height: number;
  /** The drawing itself, as the grid gets it. */
  list: string;
  link?: SheetDrawingLink;
}

/** The part of a find's answer to return, and the search it belongs to. */
export interface QaFindPage {
  /** The cell to go on from, `[row, col]`; the first page when left out. */
  from?: [number, number];
  limit: number;
  /** Any name; `cancelFind` stops the search by it. */
  searchId: string;
}

/** The matches of a find: `[row, col, row, col, …]`, 0-based. */
export interface QaFound {
  cells: number[];
  /** More cells match than one answer holds. */
  truncated: boolean;
  /** Where the next page begins; none after the last. */
  next?: [number, number] | null;
}

/** What a reference to cells of a file leads to. */
export interface QaReference {
  valid: boolean;
  /** The cells' text. */
  preview?: string;
  /** Why it leads nowhere. */
  problem?: string;
}

/** The whole sheet was read after its head had been shown. */
export interface QaSheetComplete {
  filePath: string;
  fileVersion: string;
  layout: QaLayout | null;
  error: string | null;
}

/** The grid's layout report with the file it is of: `path` is the `rel` that `openFile` got. */
export interface QaPerfLayout extends SheetPerfLayout {
  path: string;
}

/** What `window.__ambaGridPerf` may hold. */
export interface QaPerfSink extends SheetPerfSink {
  layout?(l: QaPerfLayout): void;
}

export interface QaHost<P extends QaPlace = QaPlace> {
  /** Resolves when the app can be driven. */
  appReady(): Promise<unknown>;
  /** Makes every fixture given (the step filter has been applied) and the place they are opened from. */
  projectWith(h: Harness, name: string, fixtures: QaFixture[]): Promise<P>;
  /** Opens a file the way a person does. */
  openFile(rel: string): Promise<void>;
  /** Closes a file the way a person does; resolves once its viewer has left the page. */
  closeFile(rel: string, timeout?: number): Promise<void>;
  /** Closes every open file; their paths in the order they were closed. */
  closeAll(timeout?: number): Promise<string[]>;

  // Calls to the host. Each sends its command at once: some callers time them.
  tile(f: QaFile, area: { row: number; col: number; rows: number; cols: number }, locale: string): Promise<ArrayBuffer>;
  /** `sheet: null` is the first sheet. */
  layout(f: Omit<QaFile, "sheet"> & { sheet: string | null }): Promise<QaLayout>;
  /** Without `page`, every match at once. A cancelled search rejects; `String()` of that is `cancelled`. */
  find(f: QaFile, query: string, locale: string, page?: QaFindPage): Promise<QaFound>;
  /** Stops a search. Its later pages are refused too, until `release` forgets it. */
  cancelFind(searchId: string, release: boolean): Promise<unknown>;
  /** The cells that `replaceAll` with the same options would visit. */
  replaceFind(f: QaFile, query: string, options: ReplaceOptions, locale: string): Promise<ReplaceMatches>;
  /** Replaces every match past the editor. `base` as for `formatCells`. */
  replaceAll(f: QaFile, query: string, replacement: string, options: ReplaceOptions, base: string, locale: string): Promise<Pick<ReplaceResult, "replaced" | "skipped" | "capped">>;
  charts(f: QaFile, locale: string): Promise<{ charts: QaChart[] }>;
  cellFormat(f: QaFile, row: number, col: number, locale: string): Promise<SpreadsheetCellFormat>;
  /** Formats cells past the editor. `base` is the version of the file they were seen in; rejects when nothing was written. */
  formatCells(f: QaFile, areas: SheetRange[], action: FormatAction, base: string): Promise<unknown>;
  /** Sets the heights of rows past the editor, in points. `base` as for `formatCells`. */
  resizeRows(f: QaFile, rows: SpreadsheetRowSize[], base: string): Promise<unknown>;
  /** Sets the widths of columns past the editor, in characters. `base` as for `formatCells`. */
  resizeCols(f: QaFile, cols: SpreadsheetColSize[], base: string): Promise<unknown>;
  /** The notes and links of a sheet, as they are in the file. */
  notes(f: QaFile): Promise<SpreadsheetSheetNotes>;
  /**
   * Somebody else writes a note on a cell that has none, and the answers to it: `texts`, all signed
   * `author`. Resolves once the file can be edited again. The app may add its own mark to the name.
   */
  writeThread(f: QaFile, at: { row: number; col: number }, author: string, texts: string[]): Promise<void>;
  /** The pivots of a file, as they are in it. */
  pivots(f: QaDocument): Promise<{ pivots: PivotInfo[] }>;
  /** The fields of a pivot, as they are in the file. */
  pivotPanel(f: QaFile, name: string): Promise<{ panel: PivotPanel }>;
  /** Refreshes a pivot past the editor. `base` as for `formatCells`. */
  refreshPivot(f: QaFile, name: string, base: string): Promise<unknown>;
  /** The control that refreshes every pivot of the shown sheet, ready to be clicked; `null` when there is none after `timeout` ms. */
  refreshAllPivots(timeout: number): Promise<HTMLElement | null>;
  /** Somebody else begins (`busy`), or stops, to work on an open file: until then the app shows it as read-only. */
  hold(f: QaDocument, busy: boolean): Promise<void>;
  /** Starts the number check of the file in front, the way a person does. */
  checkNumbers(): Promise<void>;
  /** Resolves, listening, to the function that stops it. */
  onSheetComplete(cb: (e: QaSheetComplete) => void): Promise<() => void>;

  // Documents and decks. An app that leaves one out names the steps that need it in `differences`.
  /** The control whose click opens `rel`, ready to be clicked: some callers time from that click. */
  openControl?(rel: string): Promise<Element>;
  /**
   * Puts the picture `rel` in: `press` clicks the editor's button, and the app's own way to choose
   * a file does the rest. `shown` runs while a choice inside the page is on the screen.
   */
  pickPicture?(rel: string, press: () => Promise<void>, shown?: () => Promise<void>): Promise<void>;
  slideLayout?(f: QaDocument, locale?: string): Promise<PptxSlideLayout>;
  /** Slides are 1-based, `shapeId` is the shape's id in the file. */
  chartData?(f: QaDocument, slide: number, shapeId: number): Promise<SlideChartRead>;
  /** The format over `from..to` (code points) of a shape's 0-based paragraph. */
  slideFormat?(f: QaDocument, slide: number, shapeId: number, para: number, from: number, to: number): Promise<SlideFormatReadout>;

  /** Follows a written reference to cells, `file#'Sheet'!A1:A2`. */
  resolveReference?(projectId: string, reference: string): Promise<QaReference>;

  /**
   * The next click asks for a new file, a PDF or a copy, and it goes to `rel`. An app that shows a
   * save dialog has it answered with that; one that writes next to the source does nothing.
   */
  willSave(rel: string): Promise<void>;
  /** Opens the PDF dialog of the workbook in front, the way a person does. */
  startPdfExport(): Promise<void>;
  /** The PDF of every sheet as bytes, past the dialog. `path`: the file it was written to, if one was. */
  exportPdfBytes(f: QaDocument, locale: string): Promise<{ bytes: Uint8Array | null; path: string | null }>;
  /** Opens the dialog that cleans the workbook in front, the way a person does. */
  startTidy(): Promise<void>;
  /** Whether cleaning the workbook in front is offered, or becomes so within `timeout` ms. */
  tidyOffered(timeout: number): Promise<boolean>;
  /**
   * What the app says on the screen about the file in front: its copy has lost the macros, or the
   * save has repaired it, and the [?] tip of the latter.
   */
  fileNotice(kind: "macros" | "repaired" | "repairedTip"): HTMLElement | null;
  /** The sentence in place of a file of PowerPoint 95 that says why it is not shown, and the one that says what to do. */
  tooOldNotice?(): { why: HTMLElement; tip: HTMLElement } | null;
  /** What the app shows in place of the file in front when it cannot open it. */
  openError(): HTMLElement | null;

  /** The sentence that says a deck was saved as the PDF `rel`. */
  pdfSaved?(rel: string, timeout?: number): Promise<string>;
  /** Reads a PDF the app wrote, with the app's own reader. */
  pdfInfo?(bytes: Uint8Array): Promise<QaPdf>;

  /** Shows the app in another language, by its code, with the signs its numbers have; returns the one before. */
  setLanguage(code: string): string;
  /** The app has no file header: the zoom picker sits in the format bar. */
  zoomInBar?: boolean;
  /** Opens the menu of the shown file's header; its item with this test id, `null` when the menu has none after `timeout` ms. */
  openFileMenu?(id: string, timeout?: number): Promise<HTMLElement | null>;
  closeFileMenu?(): void;

  /** Every accepted wording of a text key, in all languages the host ships. */
  texts(key: string): string[];

  /**
   * The steps of shared scenarios this app cannot do, by id, each with the reason. They are
   * reported as skipped, and a fixture that only they need is not made.
   */
  differences?: Readonly<Record<string, string>>;
}

let current: QaHost | null = null;

export function setHost(h: QaHost): void {
  current = h;
}

/** The app being driven. */
export function host(): QaHost {
  if (!current) throw new Error("no QA host: the app must start the harness with startQa()");
  return current;
}

/** A member of the host that not every app has. */
export function hostCan<K extends "openControl" | "pickPicture" | "slideLayout" | "chartData" | "slideFormat" | "resolveReference" | "tooOldNotice" | "pdfSaved" | "pdfInfo" | "openFileMenu" | "closeFileMenu">(name: K): NonNullable<QaHost[K]> {
  const h = host();
  const f = h[name];
  if (!f) throw new Error(`this app has no ${name}: name the step in its differences`);
  return f.bind(h) as NonNullable<QaHost[K]>;
}
