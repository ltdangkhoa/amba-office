/**
 * The number check of a spreadsheet grid, headless: stored formula values against a
 * recalculation.
 *
 * - `run` asks the host (`transport.numberCheck`) and opens the bar; only the newest answer
 *   counts, and a failed check reports the error and stays closed. While the bar is open, every
 *   new file version checks again (`versionChanged`); another file closes it.
 * - The differing cells of the shown sheet get corner marks with "stored → recalculated" on
 *   hover (`marks`); `next` and `prev` walk every difference in sheet order, switching sheets.
 * - `accept` writes the recalculated value of the selected difference, or of all of them, as
 *   one owner edit with one undo step: undo reverts the revision, redo accepts again.
 *
 * Only `.xlsx` and `.xlsm` files are checked. Framework-free: the bar is plain state announced
 * through `onChange`; tips and notices are keys for the host to translate.
 */
import type { Box, CellRect, ViewState } from "../grid/geometry.js";
import { cellA1 } from "../grid/sheetLayout.js";
import type { NumberCheckResult, NumberCheckTransport, NumberDiff } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";

/** A cell of a sheet, 0-based. */
export interface SheetCellAt {
  sheet: string;
  row: number;
  col: number;
}

/** A difference as a marked cell: the stored text (`oldText`) and the recalculated one (`newText`). */
export interface NumberCheckCell extends SheetCellAt {
  oldText: string;
  newText: string;
  /** Always empty here; kept so the cell fits a host's other marked-cell shapes. */
  at: string;
}

/** A difference as a marked cell. */
export const numberCheckCellOf = (d: NumberDiff): NumberCheckCell => ({ sheet: d.sheet, row: d.row, col: d.col, oldText: d.stored, newText: d.fresh, at: "" });

/** `Sheet!A1` of a cell, as the host takes it. */
export const sheetCellRef = (c: SheetCellAt): string => `${c.sheet}!${cellA1(c.row, c.col)}`;

/** Whether a file of this name can be checked (`.xlsx`, `.xlsm`). */
export function numberCheckFormat(fileName: string): boolean {
  return /\.(xlsx|xlsm)$/i.test(fileName);
}

/** Cells sorted by sheet position (unknown sheets last), then row, then column. */
export function sortSheetCells<T extends SheetCellAt>(cells: readonly T[], sheetNames: readonly string[]): T[] {
  const pos = (s: string) => {
    const i = sheetNames.findIndex((n) => n.toLowerCase() === s.toLowerCase());
    return i < 0 ? sheetNames.length : i;
  };
  return [...cells].sort((a, b) => pos(a.sheet) - pos(b.sheet) || a.row - b.row || a.col - b.col);
}

/** The geometry the marks need (a `SheetGeometry` fits). */
export interface CellMarkGeometry {
  boxes(rect: CellRect, v: ViewState): Box[];
}

/** A corner mark on screen: `key` is `row:col`, `title` the hover text. */
export type CellMarkBox = Box & { key: string; title: string };

/** Boxes of the marked cells on screen (wider and taller than 2 px); `tip` formats one cell's hover text. */
export function cellMarkBoxes<T extends { row: number; col: number }>(geo: CellMarkGeometry | null, view: ViewState, cells: readonly T[], tip: (c: T) => string): CellMarkBox[] {
  if (!geo) return [];
  const out: CellMarkBox[] = [];
  for (const c of cells) {
    for (const b of geo.boxes({ firstRow: c.row, lastRow: c.row, firstCol: c.col, lastCol: c.col }, view)) {
      if (b.width > 2 && b.height > 2) out.push({ ...b, key: `${c.row}:${c.col}`, title: tip(c) });
    }
  }
  return out;
}

/** The differences of a result as marked cells, in sheet order. */
export function numberCheckCells(result: NumberCheckResult | null, sheetNames: readonly string[]): NumberCheckCell[] {
  return sortSheetCells((result?.diffs ?? []).map(numberCheckCellOf), sheetNames);
}

/** The index of the selected cell among `cells` when it is a difference of the shown sheet, else `cursor`. */
export function numberCheckPosition(cells: readonly NumberCheckCell[], sheet: string | undefined, selection: CellRect, cursor: number): number {
  const i = cells.findIndex((c) => onSheetOf(c, sheet) && c.row === selection.firstRow && c.col === selection.firstCol);
  return i >= 0 ? i : cursor;
}

const onSheetOf = (c: SheetCellAt, sheet: string | undefined) => !!sheet && c.sheet.toLowerCase() === sheet.toLowerCase();

/** The hover tip's key; it takes `{ stored, fresh }` (`∅` for an empty value). */
export type NumberCheckTipKey = "canvas_numcheck_tip";
/** The notices the check reports: a failure with `{ error }`, an accept with `{ n }`; `warn` on refusals. */
export type NumberCheckNoticeKey = "canvas_numcheck_failed" | "canvas_numcheck_pick" | "canvas_numcheck_accepted" | "canvas_edit_busy_notice";

/** The tip's parameters for a cell. */
export const numberCheckTipParams = (c: NumberCheckCell) => ({ stored: c.oldText || "∅", fresh: c.newText || "∅" });

export interface NumberCheckState {
  readonly open: boolean;
  /** A check is being read. */
  readonly running: boolean;
  /** An accept is being written. */
  readonly working: boolean;
  readonly result: NumberCheckResult | null;
  /** The last difference walked to; -1 before any. */
  readonly cursor: number;
}

export interface NumberCheckOptions {
  transport: NumberCheckTransport;
  writer: EditWriter;
  /** Whether the host can reach the file now. */
  hasFile: () => boolean;
  /** The file's name or path: its extension says whether it can be checked. */
  fileName: () => string;
  sheetNames: () => readonly string[];
  sheetName: () => string | undefined;
  /** The index of the shown sheet. */
  activeSheet: () => number;
  /** Shows sheet `index`; resolves once its grid is ready. */
  showSheet: (index: number) => Promise<void>;
  selection: () => CellRect;
  select: (row: number, col: number) => void;
  reveal: (row: number, col: number) => void;
  editable: () => boolean;
  readOnly: () => boolean;
  saving: () => boolean;
  /** `warn`: the notice is a refusal or a failure. */
  notify: (key: NumberCheckNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
}

export interface NumberCheck {
  state(): NumberCheckState;
  /** Calls `fn` after every change; returns the unsubscribe. */
  onChange(fn: (s: NumberCheckState) => void): () => void;
  checkable(): boolean;
  /** Runs the check and opens the bar; false when it could not run. */
  run(): Promise<boolean>;
  close(): void;
  /** The file version on screen changed: checks again while the bar is open. */
  versionChanged(version: string | undefined, was: string | undefined): void;
  /** Every difference as a marked cell, in sheet order. */
  cells(): NumberCheckCell[];
  /** How many cells differ (all of them, not only those listed). */
  count(): number;
  unchecked(): number;
  /** Accepting is off (a check or an accept at work, saving, read-only, not editable). */
  disabled(): boolean;
  /** The marks of the shown sheet's differences while the bar is open; `tip` formats the hover text. */
  marks(geo: CellMarkGeometry | null, view: ViewState, tip: (c: NumberCheckCell) => string): CellMarkBox[];
  /** The index of the selected difference, else the last walked to (-1 before any). */
  position(): number;
  next(): Promise<void>;
  prev(): Promise<void>;
  /** Accepts the recalculated value of the selected difference, or of every difference. */
  accept(target: "current" | "all"): Promise<boolean>;
}

export function createNumberCheck(o: NumberCheckOptions): NumberCheck {
  let s: NumberCheckState = { open: false, running: false, working: false, result: null, cursor: -1 };
  const listeners = new Set<(s: NumberCheckState) => void>();
  function set(p: Partial<NumberCheckState>) {
    s = { ...s, ...p };
    for (const fn of listeners) fn(s);
  }
  let asked = 0;

  const checkable = () => o.hasFile() && numberCheckFormat(o.fileName());
  const cells = () => numberCheckCells(s.result, o.sheetNames());
  const count = () => s.result?.diffTotal ?? 0;
  const disabled = () => s.working || s.running || o.saving() || o.readOnly() || !o.editable();
  const position = () => numberCheckPosition(cells(), o.sheetName(), o.selection(), s.cursor);

  async function run(): Promise<boolean> {
    if (!checkable()) return false;
    const mine = ++asked;
    set({ open: true, running: true });
    try {
      const got = await o.transport.numberCheck();
      if (mine === asked) set({ result: got });
      return true;
    } catch (e) {
      if (mine === asked) {
        set({ result: null, open: false });
        o.notify("canvas_numcheck_failed", { error: String((e as { message?: string })?.message ?? e) }, true);
      }
      return false;
    } finally {
      if (mine === asked) set({ running: false });
    }
  }

  function close() {
    asked++;
    set({ open: false, running: false, result: null, cursor: -1 });
  }

  async function go(i: number) {
    const list = cells();
    if (!list.length) return;
    const n = ((i % list.length) + list.length) % list.length;
    const c = list[n];
    set({ cursor: n });
    const idx = o.sheetNames().findIndex((name) => name.toLowerCase() === c.sheet.toLowerCase());
    if (idx >= 0 && idx !== o.activeSheet()) await o.showSheet(idx);
    o.select(c.row, c.col);
    o.reveal(c.row, c.col);
  }

  async function accept(target: "current" | "all"): Promise<boolean> {
    if (disabled() || !count()) {
      if (o.readOnly()) o.notify("canvas_edit_busy_notice", undefined, true);
      return false;
    }
    const i = position();
    if (target === "current" && i < 0) {
      o.notify("canvas_numcheck_pick", undefined, true);
      return false;
    }
    const refs = target === "all" ? [] : [sheetCellRef(cells()[i])];
    const send = () => o.writer.send((base) => o.transport.acceptRecalculated(refs, base));
    set({ working: true });
    try {
      const res = await send();
      if (!res) return false;
      o.notify("canvas_numcheck_accepted", { n: res.recalculated });
      let revision = res.revisionId;
      if (revision) {
        o.writer.record({
          sheet: o.sheetName() ?? "",
          cells: [],
          wide: true,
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
      }
      return true;
    } finally {
      set({ working: false });
    }
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    checkable,
    run,
    close,
    versionChanged(v, was) {
      if (s.open && v && v !== was) void run();
    },
    cells,
    count,
    unchecked: () => s.result?.unchecked ?? 0,
    disabled,
    marks: (geo, view, tip) => (s.open ? cellMarkBoxes(geo, view, cells().filter((c) => onSheetOf(c, o.sheetName())), tip) : []),
    position,
    next: () => go(position() + 1),
    prev: () => go(position() < 0 ? cells().length - 1 : position() - 1),
    accept,
  };
}
