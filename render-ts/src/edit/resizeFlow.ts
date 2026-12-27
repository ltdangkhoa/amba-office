/**
 * Column and row resizing in a grid's headers, headless, as in Excel: over a header boundary
 * the host shows `col-resize` / `row-resize`; a drag shows a guide line and the size ("Width:
 * 8.43 (64 pixels)"), the release writes it; a double-click fits the column to its widest
 * displayed text or the row to its content. With whole columns (rows) selected, every selected
 * one is sized (a double-click fits each of them). A width or height of 0 hides it, and the
 * first hidden one right of (below) a boundary is grabbed to show it again: dragged to a size,
 * or double-clicked to fit. AutoFit of a column without text (hidden or not) sets the sheet's
 * default width, as Excel does. With the whole sheet selected, a drag sets the sheet's default row
 * height or column width (`transport.resizeDefault`, Excel's way) when the host has it.
 *
 * The write goes through the host's owner-write path (`writer.send`: version check, busy
 * refusal, owner revision) with `transport.resize`, joins its undo stack, and the new sizes are
 * painted at once (`grid.previewSizes`) until the reloaded layout holds them. Rapid resizes are
 * coalesced: a resize made while another write is in flight is painted at once and joins the
 * next write instead of waiting or being refused; resizes that join the same write are one undo
 * step. Undo reverts that write's revision (falling back to writing the old sizes when a later
 * write of ours changed the file since); redo writes the sizes again.
 *
 * Framework-free: the drag is plain state announced through `onChange`, the guide a pure
 * function of it (`resizeGuide`). The host owns the DOM: it forwards the element's hover,
 * leave, press and double-click, and while `pointerDown` returned true the window's moves and
 * the release; it sets the cursor through `setCursor`.
 */
import type { CellRect, ViewState } from "../grid/geometry.js";
import type { CellRef } from "../grid/cellSource.js";
import type { TileStyle } from "../grid/tileCodec.js";
import type { EditPreview, ResizeStep } from "./editHistory.js";
import type { EditTransport, ResizeTransport, SpreadsheetColSize, SpreadsheetDefaultSize, SpreadsheetResizeResult, SpreadsheetRowSize } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { isWholeSheet } from "./selectionModel.js";
import { autofitColPx, boundaryAt, colChars, dragSize, resizeTargets, rowPoints, storedColWidth, type Boundary, type ResizeAxis, type ResizeGeometry } from "./resize.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** Pixels a boundary must move before a press becomes a resize. */
export const RESIZE_DRAG_SLOP_PX = 2;
/** Rows scanned at most for a column's AutoFit (tiles are loaded on the way). */
export const AUTOFIT_ROW_LIMIT = 100_000;
/** Rows measured at a time, a tile's. */
const FIT_ROWS = 200;

/** A drag in progress: the boundary, the size it would get, and whether it moved past the slop. */
export interface ResizeDrag {
  readonly b: Boundary;
  readonly size: number;
  readonly moved: boolean;
}

/** The resize flow's state; a new object after every change. */
export interface ResizeFlowState {
  readonly drag: ResizeDrag | null;
}

/** The guide line (view pixels along the axis) and its tooltip while dragging. */
export interface ResizeGuide {
  axis: ResizeAxis;
  pos: number;
  label: string;
}

/**
 * The guide of a drag: the line at its new edge and Excel's size (width in characters or height in
 * points, two decimals) with the pixels, worded by the host's `label`.
 */
export function resizeGuide(drag: ResizeDrag | null, mdw: number | undefined, label: (axis: ResizeAxis, size: string, px: number) => string): ResizeGuide | null {
  if (!drag) return null;
  const size = drag.b.axis === "col" ? colChars(drag.size, mdw).toFixed(2) : rowPoints(drag.size).toFixed(2);
  return { axis: drag.b.axis, pos: drag.b.start + drag.size, label: label(drag.b.axis, size, drag.size) };
}

/** The parts of a pointer event the flow reads (a DOM `PointerEvent` or `MouseEvent` fits). */
export interface ResizePointer {
  button: number;
  clientX: number;
  clientY: number;
  preventDefault(): void;
  stopPropagation(): void;
}

/** The host grid's parts the flow uses. */
export interface ResizeGrid {
  /** Paints new sizes (stored widths, heights in points) until `settle(version)` or `drop()`. */
  previewSizes: (cols: Map<number, number>, rows: Map<number, number>) => EditPreview;
  /** Width of `text` in a cell of `style`, glyphs snapped to whole pixels. */
  textWidth: (style: TileStyle, text: string) => number;
  cellAt: (row: number, col: number) => CellRef | null;
  isLoaded: (row: number, col: number) => boolean;
  /** The cell, loading its tile first. */
  cellLoaded: (row: number, col: number) => Promise<CellRef | null>;
  /** Paints new default sizes (every row or column without a hidden flag) until settled or dropped. */
  previewDefault?: (size: SpreadsheetDefaultSize) => EditPreview;
}

export interface ResizeFlowOptions {
  transport: ResizeTransport & Pick<EditTransport, "resizeDefault">;
  writer: EditWriter;
  geometry: () => ResizeGeometry | null;
  view: () => ViewState;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  /** Why a resize that had waited is not made. */
  notify?: (key: "canvas_edit_busy_notice" | "canvas_edit_conflict") => void;
  selection: () => CellRect | null;
  /** Formula view: AutoFit measures formulas. */
  showFormulas: () => boolean;
  /** Whether the owner may write the file now (an editable file, no other writer at work). */
  canResize: () => boolean;
  /** Whether a write is in flight (a queued resize waits for it). */
  saving: () => boolean;
  /** Resolves once `saving()` is false; default: checks every `IDLE_POLL_MS`. */
  whenIdle?: () => Promise<void>;
  /** Whether the host's grid element is there to hit-test (default: true). */
  ready?: () => boolean;
  /** Event point → view point of the grid (zoom applied). */
  pointAt: (e: { clientX: number; clientY: number }) => { x: number; y: number };
  grid: ResizeGrid;
  /** The tooltip while dragging: Excel's width in characters or height in points, and pixels. */
  label: (axis: ResizeAxis, size: string, px: number) => string;
  /** Sets the grid element's cursor (`""`, `col-resize`, `row-resize`). */
  setCursor: (cursor: string) => void;
  /** Timers for the default `whenIdle`. */
  setTimer?: (fn: () => void, ms: number) => unknown;
}

/** How often the default `whenIdle` checks `saving()`. */
export const IDLE_POLL_MS = 20;

export interface ResizeFlow {
  state(): ResizeFlowState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: ResizeFlowState) => void): () => void;
  /** The guide of the drag in progress, null when none. */
  guide(): ResizeGuide | null;
  /** The pointer moved over the grid element: the cursor follows the boundary under it. */
  hover(e: { clientX: number; clientY: number }): void;
  /** The pointer left the grid element. */
  leave(): void;
  /**
   * A press on the grid element. True when it grabbed a boundary: the event is consumed (no
   * selection) and the host forwards the window's `pointerMove` and `pointerUp` until the release.
   */
  pointerDown(e: ResizePointer): boolean;
  pointerMove(e: { clientX: number; clientY: number }): void;
  /** The release: writes the dragged size when it moved past the slop and changed. */
  pointerUp(): void;
  /** A double-click: AutoFit of the boundary under it (consumed when there is one). */
  doubleClick(e: ResizePointer): void;
  /** Sizes the boundary's column or row (and the selected ones with it) to `px` pixels. */
  resizeTo(b: Boundary, px: number): Promise<boolean>;
  /** Excel's AutoFit of the boundary's column or row (and the selected ones with it). */
  autofit(b: Boundary): Promise<boolean>;
  /** Writes one side of a resize step again (`EditHistoryOptions.replayResize`). */
  replay(sheet: string, step: ResizeStep, side: "before" | "after"): Promise<boolean>;
  /** Resizing became impossible (busy, not editable): ends a drag and clears the cursor. */
  disable(): void;
  /** Ends a drag without writing (unmount). */
  cancel(): void;
  /** Whether a resize, a fit or a replay has not ended: it waits, reads cells or writes. */
  pending(): boolean;
}

/** Sizes waiting for one write; later resizes of the same sheet merge into the open batch. */
interface Batch {
  sheet: string;
  at: WritePlace;
  record: boolean;
  cols: Map<number, number>;
  rows: Map<number, number | null>;
  shown: EditPreview[];
  done: Array<(res: SpreadsheetResizeResult | null) => void>;
}

export function createResizeFlow(o: ResizeFlowOptions): ResizeFlow {
  let s: ResizeFlowState = { drag: null };
  /** What a resize is about, taken when it is chosen. */
  interface From {
    at: WritePlace;
    geo: ResizeGeometry | null;
    sel: CellRect | null;
  }
  const from = (): From => ({ at: writePlace(o), geo: o.geometry(), sel: o.selection() });
  let dragFrom: From | null = null;
  /** Whether a resize that waited may still be written; if not, the notice says why. */
  function holds(at: WritePlace): boolean {
    const held = placeHolds(o, at);
    if (!held) o.notify?.("canvas_edit_conflict");
    else if (!o.canResize()) o.notify?.("canvas_edit_busy_notice");
    return held && o.canResize();
  }
  const listeners = new Set<(s: ResizeFlowState) => void>();
  function set(drag: ResizeDrag | null) {
    s = { drag };
    for (const fn of listeners) fn(s);
  }
  const ready = () => o.ready?.() ?? true;
  const cursorOf = (axis: ResizeAxis) => (axis === "col" ? "col-resize" : "row-resize");

  function boundaryUnder(e: { clientX: number; clientY: number }): Boundary | null {
    const geo = o.geometry();
    if (!geo || !ready() || !o.canResize()) return null;
    const p = o.pointAt(e);
    return boundaryAt(geo, o.view(), p.x, p.y);
  }

  function hover(e: { clientX: number; clientY: number }) {
    if (s.drag) return;
    const b = boundaryUnder(e);
    o.setCursor(b ? cursorOf(b.axis) : "");
  }

  function leave() {
    if (!s.drag) o.setCursor("");
  }

  function pointerDown(e: ResizePointer): boolean {
    if (e.button !== 0) return false;
    const b = boundaryUnder(e);
    if (!b) return false;
    // Before the grid's own handler: a boundary press never selects.
    e.preventDefault();
    e.stopPropagation();
    dragFrom = from();
    set({ b, size: b.size, moved: false });
    o.setCursor(cursorOf(b.axis));
    return true;
  }

  function pointerMove(e: { clientX: number; clientY: number }) {
    const d = s.drag;
    if (!d || !ready()) return;
    const p = o.pointAt(e);
    const size = dragSize(d.b, d.b.axis === "col" ? p.x : p.y);
    // A pixel of jitter while double-clicking is no resize (it would write one before the fit).
    if (size !== d.size && (d.moved || Math.abs(size - d.b.size) >= RESIZE_DRAG_SLOP_PX)) set({ ...d, size, moved: true });
  }

  function stopDrag() {
    if (s.drag) set(null);
  }

  function pointerUp() {
    const d = s.drag;
    stopDrag();
    if (d?.moved && d.size !== d.b.size) void counted(sizeTo(d.b, d.size, dragFrom ?? from()));
  }

  function doubleClick(e: ResizePointer) {
    const b = boundaryUnder(e);
    if (!b) return;
    e.preventDefault();
    e.stopPropagation();
    void autofit(b);
  }

  let open = 0;
  function counted(work: Promise<boolean>): Promise<boolean> {
    // It may wait for another write: an undo pressed meanwhile waits for both.
    const end = o.writer.hold?.();
    const ended = (done: boolean) => {
      open--;
      end?.(!done);
    };
    open++;
    work.then(ended, () => ended(false));
    return work;
  }
  const resizeTo = (b: Boundary, px: number) => counted(sizeTo(b, px, from()));
  const autofit = (b: Boundary) => counted(fit(b));

  async function sizeTo(b: Boundary, px: number, f: From) {
    const { geo, sel, at } = f;
    if (!geo || !at.sheet) return false;
    if (sel && isWholeSheet(sel) && o.transport.resizeDefault) {
      return writeDefault(at, b.axis === "col" ? { colWidth: storedColWidth(px, geo.mdw) } : { rowHeight: rowPoints(px) });
    }
    const targets = resizeTargets(b.axis, b.index, sel, geo);
    if (b.axis === "col") {
      const width = storedColWidth(px, geo.mdw);
      return apply(at, targets.map((col) => ({ col, width })), []);
    }
    const height = rowPoints(px);
    return apply(at, [], targets.map((row) => ({ row, height })));
  }

  async function fit(b: Boundary) {
    const { geo, sel, at } = from();
    if (!geo || !at.sheet) return false;
    const targets = resizeTargets(b.axis, b.index, sel, geo);
    if (b.axis === "row") return apply(at, [], targets.map((row) => ({ row, height: null })));
    const cols: SpreadsheetColSize[] = [];
    for (const col of targets) {
      const px = await fitColumn(geo, col);
      // Another sheet's cells were measured.
      if (at.sheet !== o.sheetName()) {
        o.notify?.("canvas_edit_busy_notice");
        return false;
      }
      // A column without text, hidden or not, goes to the sheet's default width (Excel's AutoFit
      // of an empty column); one already at that width is not written.
      const size = px ?? (geo.cols.size(col) === geo.cols.defaultSize ? null : geo.cols.defaultSize);
      if (size !== null) cols.push({ col, width: storedColWidth(size, geo.mdw) });
    }
    return cols.length ? apply(at, cols, []) : false;
  }

  /** The sheet's default size (the whole sheet's border drag), one undo step: undo reverts the
   * write's revision, redo writes the size again. Waits for the resizes in flight. */
  async function writeDefault(at: WritePlace, size: SpreadsheetDefaultSize): Promise<boolean> {
    const call = o.transport.resizeDefault;
    const sheet = at.sheet;
    if (!call || !sheet || !o.canResize()) return false;
    const later = o.setTimer ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
    const tick = () => new Promise<void>((r) => void later(r, IDLE_POLL_MS));
    while (running || o.saving()) await (o.saving() ? idle() : tick());
    if (!holds(at)) return false;
    const preview = () => (sheet === o.sheetName() ? o.grid.previewDefault?.(size) : undefined);
    const send = () => o.writer.send((base) => call(sheet, size, base), preview());
    const res = await send();
    if (!res) return false;
    let revision = res.revisionId;
    o.writer.record({
      sheet,
      cells: [],
      replay: async (side) => {
        if (side === "before") {
          const id = revision;
          return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
        }
        const again = await send();
        if (again) revision = again.revisionId;
        return !!again;
      },
    });
    return true;
  }

  /** Pixels column `col` needs for its widest text. Measured block by block: a grid need not keep the whole column. */
  async function fitColumn(geo: ResizeGeometry, col: number): Promise<number | null> {
    const last = Math.min(geo.lastRow, AUTOFIT_ROW_LIMIT - 1);
    let best: number | null = null;
    for (let r0 = 0; r0 <= last; r0 += FIT_ROWS) {
      const r1 = Math.min(last, r0 + FIT_ROWS - 1);
      for (let r = r0; r <= r1; r++) if (!o.grid.isLoaded(r, col)) await o.grid.cellLoaded(r, col);
      const px = autofitColPx({ col, r0, r1, source: { cellAt: o.grid.cellAt }, geo, showFormulas: o.showFormulas(), textWidth: o.grid.textWidth });
      if (px !== null) best = Math.max(best ?? 0, px);
    }
    return best;
  }

  function idle(): Promise<void> {
    if (!o.saving()) return Promise.resolve();
    if (o.whenIdle) return o.whenIdle();
    const later = o.setTimer ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
    return new Promise<void>((resolve) => {
      const check = () => (o.saving() ? later(check, IDLE_POLL_MS) : resolve());
      later(check, IDLE_POLL_MS);
    });
  }

  const queue: Batch[] = [];
  let running = false;

  /** Writes the sizes; the new ones are painted at once. `record` adds an undo step. */
  function apply(at: WritePlace, cols: SpreadsheetColSize[], rows: SpreadsheetRowSize[], record = true): Promise<boolean> {
    return write(at, cols, rows, record).then((r) => !!r);
  }

  function write(at: WritePlace, cols: SpreadsheetColSize[], rows: SpreadsheetRowSize[], record: boolean): Promise<SpreadsheetResizeResult | null> {
    const sheet = at.sheet;
    if (!sheet || !o.canResize()) return Promise.resolve(null);
    const fixedRows = rows.filter((r): r is { row: number; height: number } => r.height !== null);
    const shown =
      sheet === o.sheetName() && (cols.length || fixedRows.length)
        ? o.grid.previewSizes(new Map(cols.map((c) => [c.col, c.width])), new Map(fixedRows.map((r) => [r.row, r.height])))
        : undefined;
    return new Promise((resolve) => {
      const last = queue[queue.length - 1];
      // While a write is in flight the next batch stays open: this resize joins it.
      const batch: Batch = last && last.sheet === sheet && last.at.mark === at.mark && last.record === record ? last : { sheet, at, record, cols: new Map(), rows: new Map(), shown: [], done: [] };
      if (batch !== last) queue.push(batch);
      for (const c of cols) batch.cols.set(c.col, c.width);
      for (const r of rows) batch.rows.set(r.row, r.height);
      if (shown) batch.shown.push(shown);
      batch.done.push(resolve);
      void run();
    });
  }

  async function run() {
    if (running) return;
    running = true;
    try {
      while (queue.length) {
        // Another write of this file (a cell edit) goes first; the batch stays open meanwhile.
        // Looked at again after the wait: a value whose check has just ended is written first.
        while (o.saving()) await idle();
        const b = queue.shift()!;
        const res = await send(b);
        for (const d of b.done) d(res);
      }
    } finally {
      running = false;
    }
  }

  async function send(b: Batch): Promise<SpreadsheetResizeResult | null> {
    const cols = [...b.cols].map(([col, width]) => ({ col, width }));
    const rows = [...b.rows].map(([row, height]) => ({ row, height }));
    const shown: EditPreview = { settle: (v) => b.shown.forEach((x) => x.settle(v)), drop: () => b.shown.forEach((x) => x.drop()) };
    if (!holds(b.at)) {
      shown.drop();
      return null;
    }
    const res = await o.writer.send((base) => o.transport.resize(b.sheet, cols, rows, base), shown);
    if (!res) return null;
    // Automatic rows: their content height is known now (already in the file).
    const auto = res.rows.filter((r) => r.height === null);
    if (b.sheet === o.sheetName() && auto.length) o.grid.previewSizes(new Map(), new Map(auto.map((r) => [r.row, r.shown]))).settle(res.fileVersion);
    if (b.record) record(b.sheet, res);
    return res;
  }

  /** One undo step per write: undo restores the write's snapshot, redo writes the sizes again. */
  function record(sheet: string, res: SpreadsheetResizeResult) {
    const step: ResizeStep = {
      cols: res.cols.map((c) => ({ col: c.col, before: c.previous, after: c.width })),
      rows: res.rows.map((r) => ({ row: r.row, before: r.previous, after: r.height })),
    };
    let revision = res.revisionId;
    const replayStep = async (side: "before" | "after") => {
      if (side === "before" && revision) {
        const id = revision;
        const shown =
          sheet === o.sheetName()
            ? o.grid.previewSizes(
                new Map(step.cols.map((c) => [c.col, c.before])),
                new Map(step.rows.filter((r) => r.before !== null).map((r) => [r.row, r.before as number])),
              )
            : undefined;
        const cols = step.cols.map((c) => ({ col: c.col, width: c.before }));
        const rows = step.rows.map((r) => ({ row: r.row, height: r.before }));
        // A later write of ours changed the file since (an undone cell edit): the old sizes are
        // written instead. A conflict from outside (another version) is the writer's to handle.
        const undo = (base: string) =>
          o.transport.revertOwnerEdit(id, base).catch((e: { kind?: string; currentVersion?: string | null }) => {
            if (e?.kind === "conflict" && e.currentVersion === base) return o.transport.resize(sheet, cols, rows, base);
            throw e;
          });
        return !!(await o.writer.send(undo, shown));
      }
      const again = await sides(sheet, step, side);
      if (again && side === "after") revision = again.revisionId;
      return !!again;
    };
    o.writer.record({ sheet, cells: [], resize: step, replay: replayStep });
  }

  function sides(sheet: string, step: ResizeStep, side: "before" | "after") {
    return write(
      { ...writePlace(o), sheet },
      step.cols.map((c) => ({ col: c.col, width: c[side] })),
      step.rows.map((r) => ({ row: r.row, height: r[side] })),
      false,
    );
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    guide: () => resizeGuide(s.drag, o.geometry()?.mdw, o.label),
    hover,
    leave,
    pointerDown,
    pointerMove,
    pointerUp,
    doubleClick,
    resizeTo,
    autofit,
    replay: (sheet, step, side) => counted(sides(sheet, step, side).then((r) => !!r)),
    disable() {
      stopDrag();
      o.setCursor("");
    },
    cancel: stopDrag,
    pending: () => open > 0,
  };
}
