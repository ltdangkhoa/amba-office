/**
 * Canvas grid driving for QA scenarios: cell positions from the mounted grid's own
 * geometry (the dev-only `window.__ambaCanvasGrids` hook of CanvasSpreadsheetViewer), pointer
 * selection on the canvas, the format bar's controls (inline or in its "more" menu), the bar's
 * readout as shown, and the real host's view of the file (its cell formats and tiles) to
 * compare against.
 */
import { decodeTile, type CellRect, type SheetGeometry, type SpreadsheetCellFormat, type TileCell, type ViewState } from "amba-office-render";
import { byTestId, click, clickAt, drag, frames, openTabOf, press, sleep, testId, waitFor } from "./dom";
import { host, type QaFile } from "./host";

interface Ref<T> {
  value: T;
}

interface GridHook {
  el: HTMLElement;
  geometry: Ref<SheetGeometry | null>;
  view: Ref<ViewState>;
  /** The grid's zoom: view pixels × zoom = screen pixels. */
  zoom?: Ref<number>;
  frozenLoose?: Ref<boolean>;
  scrollTo?: (left: number, top: number) => void;
  active: Ref<{ row: number; col: number }>;
  range: Ref<CellRect>;
  /** The selection cut to the used range (Excel parity 6/7: `range` reaches the sheet's end after a header click). */
  usedRange?: Ref<CellRect>;
  /** The cell the grid paints at (row, col), from its loaded tiles. */
  cellAt?: (row: number, col: number) => { cell: TileCell } | null;
  fileVersion: () => string | undefined;
  /** False while the layout covers only the head of a large sheet. */
  layoutComplete?: () => boolean;
  /** The sheet name shown. */
  sheet?: () => string | undefined;
  /** The undo steps and whether a write is on its way: `saving` ends with the host's answer, before the new version is shown. */
  edits?: () => { undo: number; redo: number; saving: boolean };
  flush: () => void;
  /** `useSheetGrid.frameStats` and the dev-only cold reset. */
  stats: () => unknown;
  resetCold?: () => void;
}

export type SheetFile = QaFile;

/** True when `el` is laid out inside the window (hidden file tabs sit at left: -99999px). */
function onScreen(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.height > 0 && r.right > 0 && r.left < window.innerWidth;
}

/**
 * The grid in front. A file opened earlier keeps its viewer mounted, moved off-screen, while
 * another tab is shown, so after switching back to it the last registered grid may be a hidden
 * one: the on-screen grid wins, else the last one still in the page.
 */
function frontGrid(): GridHook | undefined {
  const all = (window as unknown as { __ambaCanvasGrids?: GridHook[] }).__ambaCanvasGrids ?? [];
  const mounted = [...all].reverse().filter((x) => x.el?.isConnected);
  return mounted.find((x) => onScreen(x.el)) ?? mounted[0];
}

/** The mounted grid in front (see `frontGrid`). */
export function grid(): GridHook {
  const g = frontGrid();
  if (!g) throw new Error("no canvas grid mounted (dev hook __ambaCanvasGrids missing)");
  return g;
}

function origin(g: GridHook) {
  const r = g.el.getBoundingClientRect();
  return { x: r.left + g.el.clientLeft, y: r.top + g.el.clientTop };
}

/** Client coordinates of the centre of cell (row, col), 0-based. */
export function cellPoint(row: number, col: number): { x: number; y: number } {
  const g = grid();
  const geo = g.geometry.value;
  if (!geo) throw new Error("grid has no geometry yet");
  const [b] = geo.boxes({ firstRow: row, firstCol: col, lastRow: row, lastCol: col }, g.view.value);
  if (!b) throw new Error(`cell ${row},${col} is not on screen`);
  const o = origin(g);
  const z = zoomOf(g);
  return { x: o.x + (b.left + Math.min(b.width / 2, 40)) * z, y: o.y + (b.top + b.height / 2) * z };
}

export const zoomOf = (g: GridHook = grid()) => g.zoom?.value ?? 1;

/** Client x of the right edge of column `col` in the header (it must be on screen). */
export function colEdgeX(col: number): number {
  const g = grid();
  const geo = g.geometry.value!;
  return origin(g).x + (geo.colX(col + 1, g.view.value) - 1) * zoomOf(g);
}

/** Client y of the middle of the column header. */
export function headerY(): number {
  const g = grid();
  return origin(g).y + (g.geometry.value!.headerH / 2) * zoomOf(g);
}

/** `B3`, `AK52`: column letters past Z too (the x-edit-sweep "nothing to paste" on AB…AK came from `[52`). */
export const a1 = (row: number, col: number) => {
  let s = "";
  for (let n = col + 1; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
  return `${s}${row + 1}`;
};

/** Waits until the grid in front has a size: just after a file is shown it can still be laid out with none, and no cell is on screen then. */
export async function gridReady(): Promise<void> {
  await waitFor(() => {
    const g = grid();
    const v = g.view.value;
    return !!g.geometry.value && g.el.clientWidth > 0 && g.el.clientHeight > 0 && v.width > 0 && v.height > 0;
  }, "the grid to have a width and a height", 5000);
}

/** Clicks a cell (shift: extends the selection from the anchor). */
export async function clickCell(row: number, col: number, shift = false) {
  await gridReady();
  const p = cellPoint(row, col);
  clickAt(p.x, p.y, { shift }, grid().el);
  await frames(2);
}

/** Clicks the header of column `col` (selects the whole column; shift: extends from the anchor). */
export async function clickColumnHeader(col: number, shift = false) {
  await gridReady();
  const g = grid();
  const geo = g.geometry.value!;
  const p = cellPoint(0, col);
  const o = origin(g);
  clickAt(p.x, o.y + (geo.headerH / 2) * zoomOf(g), { shift }, g.el);
  await frames(2);
}

/** Client point in the header of row `row` (it and column A must be on screen). */
export function rowHeaderPoint(row: number): { x: number; y: number } {
  const g = grid();
  const p = cellPoint(row, 0);
  return { x: origin(g).x + (g.geometry.value!.headerW / 2) * zoomOf(g), y: p.y };
}

/** Clicks the header of row `row` (selects the whole row; shift: extends from the anchor). */
export async function clickRowHeader(row: number, shift = false) {
  await gridReady();
  const p = rowHeaderPoint(row);
  clickAt(p.x, p.y, { shift }, grid().el);
  await frames(2);
}

/** The selection with a header's extent (to the sheet's end), as the structure edits read it. */
export function fullSelection(): CellRect {
  return { ...grid().range.value };
}

/** The selection cut to the used range, as copy, stats and clear read it. */
export function usedSelection(): CellRect {
  return { ...(grid().usedRange?.value ?? grid().range.value) };
}

/** Drags a selection from one cell to another with the pointer. */
export async function dragCells(r0: number, c0: number, r1: number, c1: number) {
  await gridReady();
  const a = cellPoint(r0, c0);
  const b = cellPoint(r1, c1);
  await drag(grid().el, a.x, a.y, b.x, b.y);
  await frames(2);
}

export function selection(): CellRect {
  return { ...grid().range.value };
}

export function sameRect(a: CellRect, b: CellRect): boolean {
  return a.firstRow === b.firstRow && a.firstCol === b.firstCol && a.lastRow === b.lastRow && a.lastCol === b.lastCol;
}

/** A key on the grid (it holds the focus after a click). */
export async function gridKey(key: string, mods: { meta?: boolean; shift?: boolean } = {}) {
  const g = grid();
  g.el.focus({ preventScroll: true });
  press(key, mods, g.el);
  await frames(2);
}

/**
 * Types `text` as a keyboard does: the key goes to the field that has the focus, then the text arrives
 * there. For typing on without a wait: while the text before is still being checked, only a key in the
 * field moves on to the next cell. Gives back the open cell editor.
 */
export async function typeAtFocus(text: string): Promise<HTMLTextAreaElement> {
  const field = document.activeElement;
  if (!(field instanceof HTMLTextAreaElement && grid().el.contains(field))) throw new Error("no text field of the grid has the focus");
  press(text.charAt(0), {}, field);
  field.setRangeText(text, field.selectionStart, field.selectionEnd, "end");
  field.dispatchEvent(new InputEvent("input", { bubbles: true, data: text, inputType: "insertText" }));
  return (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
}

/** Waits until the grid shows a file version other than `prev` (a write or an undo landed). */
export async function nextVersion(prev: string | undefined, what: string, timeout = 10_000): Promise<string> {
  return waitFor(() => {
    const v = grid().fileVersion();
    return v && v !== prev ? v : null;
  }, what, timeout);
}

export const version = () => grid().fileVersion();

// ─── Format bar ───

/** The viewer in front: the sheet on screen, else the Word view on screen, else the last sheet still in the page, else the document. */
export function viewerRoot(): ParentNode {
  const front = frontGrid();
  const sheet = front?.el.closest('[data-testid="canvas-sheet-viewer"]');
  if (front && sheet && onScreen(front.el)) return sheet;
  // Earlier tabs keep their views mounted, hidden: a hidden sheet is not in front of a shown Word view.
  const words = (window as unknown as { __ambaWordViewers?: Array<{ el?: HTMLElement }> }).__ambaWordViewers ?? [];
  const shown = [...words].reverse().filter((x) => x.el?.isConnected && x.el.getClientRects().length > 0);
  const word = shown.find((x) => onScreen(x.el!));
  return word?.el ?? sheet ?? shown[0]?.el ?? document;
}

/**
 * The zoom picker (`canvas-zoom`) of the grid in front. A host may teleport it into the
 * file header (`preview-viewer-bar`), outside the viewer, so it is looked up in the viewer first
 * (a viewer without a preview header keeps it in its own bar), then among the shown pickers.
 */
export function zoomPicker(): HTMLSelectElement | null {
  // In a toolbar with tabs it is in the View tab, which need not be the open one.
  const shown = (el: Element) => el.getClientRects().length > 0 || (!!el.closest("[data-tool-tab]") && el.closest('[data-testid="office-format-bar"]')!.getClientRects().length > 0);
  const own = [...viewerRoot().querySelectorAll<HTMLSelectElement>('[data-testid="canvas-zoom"]')].find(shown);
  if (own) return own;
  return [...document.querySelectorAll<HTMLSelectElement>('[data-testid="canvas-zoom"]')].reverse().find(shown) ?? null;
}

/** The zoom picker sits in the file header, not in the format bar. */
export const zoomInHeader = (el: Element | null) => !!el?.closest('[data-testid="preview-viewer-bar"]') && !el.closest('[data-testid="office-format-bar"]');

/** Where the app shows the zoom picker. */
export const zoomPlace = () => (host().zoomInBar ? "format bar" : "file header");
/** The zoom picker sits there. */
export const zoomInPlace = (el: Element | null) => (host().zoomInBar ? !!el?.closest('[data-testid="office-format-bar"]') : zoomInHeader(el));

/**
 * The format bar of the grid in front. A file opened earlier keeps its viewer (and bar) in the
 * page while hidden, so the bar is looked up inside the front grid's viewer.
 */
export function bar(): HTMLElement {
  const b = byTestId("office-format-bar", viewerRoot());
  if (!b) throw new Error("format bar not shown");
  return b;
}

/** The rows of commands of the bar: one for each tab, the open one first; the bar itself when it has no tabs. */
function rows(): HTMLElement[] {
  const tabs = Array.from(bar().querySelectorAll<HTMLElement>("[data-tool-tab]"));
  return tabs.length ? tabs.sort((a, b) => Number(a.hidden) - Number(b.hidden)) : [bar()];
}

/** A control of the bar, opening the tab it is in, and the "more" menu when the bar is narrow. A tab that comes with the selection is waited for. */
export function control(id: string): Promise<HTMLElement> {
  return waitFor(async () => {
    const inline = byTestId(`fb-${id}`, bar());
    if (inline) {
      if (openTabOf(inline)) await frames(2);
      return inline;
    }
    for (const row of rows()) {
      const more = byTestId("fb-more", row);
      if (!more) continue;
      if (!byTestId("fb-more-pop", row)) click(more);
      await frames(2);
      const folded = byTestId(`fb-${id}`, row);
      if (folded) return folded;
      if (byTestId("fb-more-pop", row)) click(more);
    }
    return null;
  }, `control fb-${id}`, 3000);
}

/** Presses a button or toggle of the bar. */
export async function pressControl(id: string) {
  click(await control(id));
  await frames(2);
}

/**
 * Opens a menu / colour control and picks `value` (`fb-<id>-<value>`, or a colour swatch). As a
 * person does, once the control is no longer greyed out: the cell styles are, just after a file was
 * opened, until the first cell's format and the workbook's styles have been read.
 */
export async function pickControl(id: string, value: string, color = false) {
  const button = await control(id);
  await waitFor(() => !(button as HTMLButtonElement).disabled, `fb-${id} to be enabled`, 3000);
  click(button);
  const item = await testId(color ? (value ? `fb-color-${value}` : "fb-color-none") : `fb-${id}-${value}`, bar(), 3000);
  click(item);
  await frames(2);
}

export interface BarReadout {
  font: string;
  size: string;
  bold: boolean;
  italic: boolean;
  merged: boolean;
  number: string;
  fill: string;
  disabled: boolean;
}

/** What the bar shows now (the readout as the user sees it). */
export function readBar(): BarReadout {
  const b = bar();
  const q = (id: string) => byTestId(`fb-${id}`, b);
  const fillBar = q("fill")?.querySelector<HTMLElement>(".fb-color-bar");
  return {
    font: (q("font") as HTMLInputElement | null)?.value ?? "",
    size: (q("size") as HTMLInputElement | null)?.value ?? "",
    bold: q("bold")?.getAttribute("aria-pressed") === "true",
    italic: q("italic")?.getAttribute("aria-pressed") === "true",
    merged: q("merge")?.getAttribute("aria-pressed") === "true",
    number: (q("number")?.textContent ?? "").trim(),
    fill: fillBar?.style.background ?? "",
    disabled: b.getAttribute("aria-disabled") === "true",
  };
}

/** Waits until the bar's readout satisfies `ok`. */
export async function barShows(ok: (r: BarReadout) => boolean, what: string, timeout = 6000): Promise<BarReadout> {
  // Controls the bar moved into its ⋯ menu (a narrow pane) are read with the menu open.
  // With tabs, what the bar reads out is in the first one.
  const row = () => bar().querySelector<HTMLElement>("[data-tool-tab]") ?? bar();
  const more = byTestId("fb-more", row());
  if (more && !byTestId("fb-more-pop", row())) click(more);
  try {
    return await waitFor(() => {
      const r = readBar();
      return ok(r) ? r : null;
    }, `format bar ${what}`, timeout);
  } finally {
    const m = byTestId("fb-more", row());
    if (m && byTestId("fb-more-pop", row())) click(m);
  }
}

// ─── The host's view of the file ───

export function engineFormat(f: SheetFile, row: number, col: number): Promise<SpreadsheetCellFormat> {
  return host().cellFormat(f, row, col, "en");
}

/** The displayed text of cells, as the host renders them for the grid's tiles. To compare with the grid's own text, give the language the grid is in. */
export async function displayed(f: SheetFile, row0: number, col0: number, rows: number, cols: number, locale = "en"): Promise<Map<string, TileCell>> {
  const buf = await host().tile(f, { row: row0, col: col0, rows, cols }, locale);
  const tile = decodeTile(buf);
  return new Map(tile.cells.map((c) => [a1(c.row, c.col), c]));
}

/** Settles after a write: the version moved and the next frame painted. */
export async function settle(prev: string | undefined, what: string) {
  await nextVersion(prev, what);
  await sleep(150);
  await frames(2);
}
