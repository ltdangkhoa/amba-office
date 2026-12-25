/**
 * Excel's fill handle, headless: the small square at the selection's bottom-right corner,
 * offered only while the host says the owner may write the file now (`canFill`). Dragging it
 * down, up, right or left outlines the cells to fill (one direction, the larger one) and shows
 * the value the far end will get (`transport.previewFill`); the release fills them
 * (`transport.fill`: series rules and formats are the host's), Ctrl or ⌥ held at the release
 * toggling series and copy. Pressing or releasing the key mid-drag re-previews at once, and the
 * tooltip names the mode where toggling changes the result. A double-click fills down as far as
 * the data of the column beside the selection goes (left, else right; `fillDownEnd`), within the
 * sheet's used range, and inside an Excel table its last data row (`fillTableBound`). The fill is one undo
 * step: undo reverts the fill's revision (or, without one, writes the old cells back), redo
 * writes the filled cells again.
 *
 * Framework-free: the drag and its tooltip are plain state announced through `onChange`; the
 * handle box, the outline and the tooltip's place are pure functions of it (`fillHandleBox`,
 * `fillPreviewBoxes`, `fillTipAt`). The host owns the DOM: it sends the press on the handle,
 * and while `pointerDown` returned true the window's moves, the release, the modifier keys and
 * the blur, then stops listening.
 */
import type { Box, CellRect, Hit, ViewState } from "../grid/geometry.js";
import type { FillTransport, RawCell, SheetRange } from "./editTransport.js";
import type { CellRef } from "../grid/cellSource.js";
import type { EditWriter } from "./pasteFlow.js";
import { tableAt, tableLastDataRow, type EditTable } from "./tableEdit.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** Size of the handle square in pixels. */
export const FILL_HANDLE_PX = 7;
/**
 * The last row a double-click on the fill handle fills down to, as Excel finds it: the column
 * left of the source, or when the cell below the source there is empty, the column right of it,
 * must continue the data beside the source (a non-empty cell right below the source's last
 * row); the fill then goes down that column's contiguous run, to the row before its first empty
 * cell. With data on both sides the left one wins, even when the right one is longer. -1 when
 * neither side continues (nothing to fill). `lastRow` bounds the scan (the sheet's used range):
 * no run goes past it.
 */
export async function fillDownEnd(src: CellRect, colCount: number, lastRow: number, has: (row: number, col: number) => Promise<boolean>): Promise<number> {
  for (const col of [src.firstCol - 1, src.lastCol + 1]) {
    if (col < 0 || col >= colCount || src.lastRow + 1 > lastRow) continue;
    if (!(await has(src.lastRow + 1, col))) continue;
    let r = src.lastRow + 1;
    while (r + 1 <= lastRow && (await has(r + 1, col))) r++;
    return r;
  }
  return -1;
}

/**
 * The last row a double-click fill may reach from `src` (Excel): a source inside one table's
 * data rows fills no further than the table's last data row (never into its totals row or below
 * the table); elsewhere `bound`.
 */
export function fillTableBound(tables: readonly EditTable[] | null | undefined, src: CellRect, bound: number): number {
  const t = tableAt(tables, src.firstRow, src.firstCol);
  if (!t || src.lastCol > t.range.lastCol || src.lastRow > t.range.lastRow) return bound;
  const last = tableLastDataRow(t);
  return last >= src.firstRow ? Math.min(bound, last) : bound;
}

/** One axis of the sheet, as the fill handle uses it (an `Axis` fits). */
export interface FillAxis {
  readonly count: number;
  size(i: number): number;
}

/** The sheet's geometry, as the fill handle uses it (a `SheetGeometry` fits). */
export interface FillGeometry {
  readonly headerW: number;
  readonly headerH: number;
  readonly rows: FillAxis;
  readonly cols: FillAxis;
  /** The rectangle grown over the merges it touches. */
  expand(rect: CellRect): CellRect;
  colX(col: number, v: ViewState): number;
  rowY(row: number, v: ViewState): number;
  hit(x: number, y: number, v: ViewState): Hit;
  boxes(rect: CellRect, v: ViewState): Box[];
}

/** The fill range for a drag from `src` to the cell (row, col): one direction, the larger one. */
export function fillTarget(src: CellRect, row: number, col: number): CellRect | null {
  const down = row - src.lastRow;
  const up = src.firstRow - row;
  const right = col - src.lastCol;
  const left = src.firstCol - col;
  const v = Math.max(down, up);
  const h = Math.max(right, left);
  if (v <= 0 && h <= 0) return null;
  if (v >= h) return down > 0 ? { ...src, lastRow: row } : { ...src, firstRow: row };
  return right > 0 ? { ...src, lastCol: col } : { ...src, firstCol: col };
}

/**
 * The handle's box (view pixels) at the selection's bottom-right corner; null without a geometry,
 * when filling is off (`canFill` is read only with a geometry) or the corner is out of view.
 */
export function fillHandleBox(geo: FillGeometry | null, v: ViewState, selection: CellRect, canFill: () => boolean): Box | null {
  if (!geo || !canFill()) return null;
  const r = geo.expand(selection);
  // Whole rows, columns or the sheet: the corner lies past the laid-out grid, so no handle.
  if (r.lastRow >= geo.rows.count || r.lastCol >= geo.cols.count) return null;
  const x = geo.colX(r.lastCol, v) + geo.cols.size(r.lastCol);
  const y = geo.rowY(r.lastRow, v) + geo.rows.size(r.lastRow);
  if (x < geo.headerW || y < geo.headerH || x > v.width || y > v.height) return null;
  return { left: x - FILL_HANDLE_PX / 2 - 1, top: y - FILL_HANDLE_PX / 2 - 1, width: FILL_HANDLE_PX, height: FILL_HANDLE_PX };
}

/** The outline of the range being filled (one box per pane it crosses). */
export function fillPreviewBoxes(geo: FillGeometry | null, v: ViewState, target: CellRect | null | undefined): Box[] {
  return target && geo ? geo.boxes(target, v) : [];
}

/** The fill tooltip: the far end's text and the mode when toggling changes it. */
export interface FillTip {
  text: string;
  mode: "series" | "copy" | null;
}

/** Where the tooltip goes (past the outline's far corner) and its text with the mode's label. */
export function fillTipAt(boxes: readonly Box[], tip: FillTip | null, modeLabel: (mode: "series" | "copy") => string): { left: number; top: number; text: string } | null {
  if (!tip || !boxes.length) return null;
  const right = Math.max(...boxes.map((x) => x.left + x.width));
  const bottom = Math.max(...boxes.map((x) => x.top + x.height));
  const { text, mode } = tip;
  return { left: right + 4, top: bottom + 2, text: mode ? `${text} · ${modeLabel(mode)}` : text };
}

/** The fill handle's state; a new object after every change. */
export interface FillHandleState {
  /** The drag in progress: the range to fill (null back inside the source) and whether Ctrl/⌥ is held. */
  readonly drag: { readonly target: CellRect | null; readonly toggle: boolean } | null;
  readonly tip: FillTip | null;
}

/** The parts of a pointer event the fill handle reads (a DOM `PointerEvent` fits). */
export interface FillPointer {
  button: number;
  clientX: number;
  clientY: number;
  ctrlKey: boolean;
  altKey: boolean;
  preventDefault(): void;
  stopPropagation(): void;
}

export interface FillHandleOptions {
  transport: FillTransport;
  writer: Pick<EditWriter, "send" | "record">;
  geometry: () => FillGeometry | null;
  view: () => ViewState;
  selection: () => CellRect;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  /** Why a fill that had begun is not made. */
  notify?: (key: "canvas_edit_busy_notice" | "canvas_edit_conflict") => void;
  /** Whether the owner may fill now (editable, not read-only, no edit open or saving). */
  canFill: () => boolean;
  /** Whether the host has a file to preview at all (default: true). */
  ready?: () => boolean;
  /** Event point → view point of the grid. */
  pointAt: (e: { clientX: number; clientY: number }) => { x: number; y: number };
  /** The cell's data, loading its tile when needed (the double-click's scan). */
  cellLoaded: (row: number, col: number) => Promise<CellRef | null>;
  /**
   * The last row of the sheet's used range (0-based): the double-click's scan stops there.
   * Default: the geometry's last row.
   */
  lastUsedRow?: () => number;
  /** The sheet's Excel tables (the layout's): a double-click inside one stops at its last data row. */
  tables?: () => readonly EditTable[] | null | undefined;
  /** Selects the filled range. */
  selectRect: (r: CellRect) => void;
}

export interface FillHandle {
  state(): FillHandleState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: FillHandleState) => void): () => void;
  /**
   * A press on the handle. True when a drag started: the event is consumed and the host
   * forwards the window's `pointerMove`, `pointerUp`, `key` (down and up) and `blur` until the
   * drag ends.
   */
  pointerDown(e: FillPointer): boolean;
  /** A move while dragging: the outline follows the furthest direction (clamped to the view). */
  pointerMove(e: { clientX: number; clientY: number; ctrlKey: boolean; altKey: boolean }): void;
  /** The release: the drag ends and fills, Ctrl/⌥ held now toggling. */
  pointerUp(e: { ctrlKey: boolean; altKey: boolean }): void;
  /** A key down or up during the drag: Alt or Control toggles series/copy at once. */
  key(e: { key: string; ctrlKey: boolean; altKey: boolean }): void;
  /** The window lost focus during the drag: no modifier is held any more. */
  blur(): void;
  /** Ends a drag without filling (the host unmounts). */
  cancel(): void;
  /** Whether a drag is in progress. */
  dragging(): boolean;
  /** Double-click on the handle: fills down beside the data; true when written. */
  doubleClick(e: { ctrlKey: boolean; altKey: boolean; preventDefault(): void; stopPropagation(): void }): Promise<boolean>;
  /** Fills `target` from `source` and records the undo step; true when written. */
  fill(source: CellRect, target: CellRect, toggle: boolean): Promise<boolean>;
}

function range(r: CellRect): SheetRange {
  return { firstRow: r.firstRow, lastRow: r.lastRow, firstCol: r.firstCol, lastCol: r.lastCol };
}

export function createFillHandle(o: FillHandleOptions): FillHandle {
  let s: FillHandleState = { drag: null, tip: null };
  const listeners = new Set<(s: FillHandleState) => void>();
  let tipKey = "";
  let source: CellRect | null = null;
  /** Where the drag began. */
  let dragAt: WritePlace | undefined;

  function set(patch: Partial<FillHandleState>) {
    s = { ...s, ...patch };
    for (const fn of [...listeners]) fn(s);
  }

  async function updateTip(src: CellRect, target: CellRect, toggle: boolean) {
    const sheet = o.sheetName();
    if (!(o.ready?.() ?? true) || !sheet) return;
    const key = JSON.stringify([target, toggle]);
    if (key === tipKey) return;
    tipKey = key;
    try {
      const p = await o.transport.previewFill(sheet, range(src), range(target), toggle);
      if (key === tipKey && s.drag) set({ tip: p.text === null ? null : { text: p.text, mode: p.mode } });
    } catch {
      if (key === tipKey) set({ tip: null });
    }
  }

  function pointerDown(e: FillPointer): boolean {
    const geo = o.geometry();
    if (e.button !== 0 || !geo || !o.canFill()) return false;
    e.preventDefault();
    e.stopPropagation();
    source = geo.expand(o.selection());
    dragAt = writePlace(o);
    set({ drag: { target: null, toggle: false }, tip: null });
    tipKey = "";
    return true;
  }

  /** Series or copy now: the modifier state changed without the pointer moving. */
  function setToggle(toggle: boolean) {
    const d = s.drag;
    if (!d || d.toggle === toggle) return;
    set({ drag: { ...d, toggle } });
    if (d.target && source) void updateTip(source, d.target, toggle);
  }

  function key(e: { key: string; ctrlKey: boolean; altKey: boolean }) {
    if (e.key === "Alt" || e.key === "Control") setToggle(e.altKey || e.ctrlKey);
  }

  function pointerMove(e: { clientX: number; clientY: number; ctrlKey: boolean; altKey: boolean }) {
    const geo = o.geometry();
    // The cells of another sheet say nothing about the fill.
    if (!s.drag || !geo || !source || dragAt?.sheet !== o.sheetName()) return;
    const { x, y } = o.pointAt(e);
    const v = o.view();
    const hit = geo.hit(Math.max(geo.headerW, Math.min(x, v.width - 1)), Math.max(geo.headerH, Math.min(y, v.height - 1)), v);
    if (hit.area !== "cell") return;
    const target = fillTarget(source, hit.row, hit.col);
    const toggle = e.ctrlKey || e.altKey;
    set({ drag: { target, toggle } });
    if (target) void updateTip(source, target, toggle);
    else set({ tip: null });
  }

  function cancel() {
    if (s.drag || s.tip) set({ drag: null, tip: null });
    tipKey = "";
  }

  function pointerUp(e: { ctrlKey: boolean; altKey: boolean }) {
    const d = s.drag;
    const src = source;
    cancel();
    // The modifiers held at the release decide, as in Excel (a toggle let go before it is off).
    if (d?.target && src) void fill(src, d.target, e.ctrlKey || e.altKey, dragAt);
  }

  async function fill(src: CellRect, target: CellRect, toggle: boolean, at?: WritePlace): Promise<boolean> {
    if (at && !placeHolds(o, at)) {
      o.notify?.("canvas_edit_conflict");
      return false;
    }
    const sheet = at ? at.sheet : o.sheetName();
    if (!sheet) return false;
    if (!o.canFill()) {
      o.notify?.("canvas_edit_busy_notice");
      return false;
    }
    const res = await o.writer.send((base) => o.transport.fill(sheet, range(src), range(target), toggle, base));
    if (!res) return false;
    if (sheet === o.sheetName()) o.selectRect(target);
    if (!res.after.length) return true;
    // Undo goes back to the revision snapshot taken before the fill: writing the old cells
    // back cannot restore a dynamic array the fill blocked (its spilled values, written as
    // plain cells, would keep blocking it). Redo writes the filled cells again.
    let revision = res.revisionId;
    const put = (cells: RawCell[]) => async () => {
      const r = await o.writer.send((base) => o.transport.putCells(sheet, cells, base));
      if (r) revision = r.revisionId;
      return !!r;
    };
    const revert = async () => {
      const id = revision;
      if (!id) return put(res.before)();
      return !!(await o.writer.send((base) => o.transport.revertOwnerEdit(id, base)));
    };
    const redo = put(res.after);
    const corners = [
      { row: target.firstRow, col: target.firstCol, before: "", after: "" },
      { row: target.lastRow, col: target.lastCol, before: "", after: "" },
    ];
    o.writer.record({ sheet, cells: corners, changes: [target], replay: (side) => (side === "before" ? revert() : redo()) });
    return true;
  }

  async function doubleClick(e: { ctrlKey: boolean; altKey: boolean; preventDefault(): void; stopPropagation(): void }): Promise<boolean> {
    e.preventDefault();
    e.stopPropagation();
    const geo = o.geometry();
    if (!geo || !o.canFill()) return false;
    const src = geo.expand(o.selection());
    const at = writePlace(o);
    const has = async (row: number, col: number) => {
      const c = await o.cellLoaded(row, col);
      return !!c && c.cell.value.kind !== "empty";
    };
    const bound = fillTableBound(o.tables?.(), src, Math.min(geo.rows.count - 1, o.lastUsedRow?.() ?? geo.rows.count - 1));
    const last = await fillDownEnd(src, geo.cols.count, bound, has);
    // Cells of another sheet were read: how far to fill is not known.
    if (at.sheet !== o.sheetName()) {
      o.notify?.("canvas_edit_busy_notice");
      return false;
    }
    if (last <= src.lastRow) return false;
    return fill(src, { ...src, lastRow: last }, e.ctrlKey || e.altKey, at);
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    pointerDown,
    pointerMove,
    pointerUp,
    key,
    blur: () => setToggle(false),
    cancel,
    dragging: () => !!s.drag,
    doubleClick,
    fill: (src, target, toggle) => fill(src, target, toggle),
  };
}
