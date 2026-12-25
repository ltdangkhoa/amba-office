/**
 * Dynamic-array spills in a spreadsheet grid, headless:
 *
 * - the host reads a sheet's spill ranges (`transport.readSpills`) once per file version; only
 *   the newest answer counts. Another file or sheet drops the old ranges at once; a new version
 *   of the same sheet keeps them until read, so a key pressed meanwhile (Delete right after an
 *   undo) still sees them;
 * - when the active cell lies in a spill, the whole range is outlined (`spillBoxes`), and a
 *   spilled cell other than the anchor shows the anchor's formula, dimmed, in the formula bar
 *   (`spilledFormulaAt`). Nothing is outlined for a cell outside a spill;
 * - Delete on spilled cells without their anchor is refused (`handleKey`), as Excel refuses
 *   changing part of an array; clearing the anchor clears the whole spill.
 *
 * Framework-free: the ranges are plain state announced through `onChange`.
 */
import type { Box, CellRect, ViewState } from "../grid/geometry.js";
import type { SpillTransport, SpreadsheetSpillRange } from "./editTransport.js";

/** A 0-based inclusive selection rectangle. */
export interface SpillRect {
  firstRow: number;
  lastRow: number;
  firstCol: number;
  lastCol: number;
}

/** The spill that covers (row, col), 0-based, or null. */
export function spillAt(ranges: readonly SpreadsheetSpillRange[], row: number, col: number): SpreadsheetSpillRange | null {
  for (const r of ranges) if (row >= r.firstRow && row <= r.lastRow && col >= r.firstCol && col <= r.lastCol) return r;
  return null;
}

/** The cell is the spill's anchor (its top-left cell, which holds the formula). */
export const isSpillAnchor = (r: SpreadsheetSpillRange, row: number, col: number): boolean => row === r.firstRow && col === r.firstCol;

/**
 * The spill a selection lies wholly inside without its anchor, or null. Clearing such cells
 * would change only part of a spilled result, which Excel refuses; clearing the anchor clears
 * the whole spill.
 */
export function partOfSpill(ranges: readonly SpreadsheetSpillRange[], s: SpillRect): SpreadsheetSpillRange | null {
  const r = spillAt(ranges, s.firstRow, s.firstCol);
  if (!r || s.lastRow > r.lastRow || s.lastCol > r.lastCol) return null;
  const hasAnchor = s.firstRow <= r.firstRow && s.firstCol <= r.firstCol;
  return hasAnchor ? null : r;
}

/** The anchor's formula (with `=`) when `at` was spilled into by `r`, else null. */
export function spilledFormulaAt(r: SpreadsheetSpillRange | null, at: { row: number; col: number }): string | null {
  return r && !isSpillAnchor(r, at.row, at.col) ? `=${r.formula}` : null;
}

/** The geometry the outline needs (a `SheetGeometry` fits). */
export interface SpillGeometry {
  boxes(rect: CellRect, v: ViewState): Box[];
}

/** The outline of `r` in overlay coordinates; empty without a spill or a geometry. */
export function spillBoxes(geo: SpillGeometry | null, view: ViewState, r: SpreadsheetSpillRange | null): Box[] {
  if (!r || !geo) return [];
  return geo.boxes({ firstRow: r.firstRow, lastRow: r.lastRow, firstCol: r.firstCol, lastCol: r.lastCol }, view);
}

/** A key as the guard reads it (a DOM `KeyboardEvent` fits). */
export interface SpillKey {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  preventDefault(): void;
}

export interface SpillGuardState {
  /** The shown sheet's spills. */
  readonly ranges: readonly SpreadsheetSpillRange[];
}

export interface SpillGuardOptions {
  transport: SpillTransport;
  /** Whether the ranges can be read now (a file, a sheet and a version are known). */
  readable: () => boolean;
  sheetName: () => string | undefined;
  /**
   * Delete on spilled cells: the selection, every selected range (default: `selection()`; one that
   * is part of a spill refuses them all), whether the grid takes edits, and the refusal.
   */
  clear?: { selection: () => SpillRect; selections?: () => readonly SpillRect[]; editable: () => boolean; refuse: () => void };
}

export interface SpillGuard {
  state(): SpillGuardState;
  /** Calls `fn` after every change; returns the unsubscribe. */
  onChange(fn: (s: SpillGuardState) => void): () => void;
  /**
   * Reads the ranges again. `keep`: the same file and sheet at a new version, so the old ranges
   * stay until the answer comes; otherwise they go at once. An older answer that comes later is
   * dropped; a failed read (no host, a read-only file) leaves no outline.
   */
  load(keep: boolean): Promise<void>;
  /** The spill that covers `at`, or null. */
  at(at: { row: number; col: number }): SpreadsheetSpillRange | null;
  /** Delete on cells a formula spilled into (not its anchor): refused, true when handled. */
  handleKey(e: SpillKey): boolean;
}

export function createSpillGuard(o: SpillGuardOptions): SpillGuard {
  let s: SpillGuardState = { ranges: [] };
  const listeners = new Set<(s: SpillGuardState) => void>();
  function setRanges(ranges: readonly SpreadsheetSpillRange[]) {
    s = { ranges };
    for (const fn of listeners) fn(s);
  }
  let seq = 0;

  async function load(keep: boolean) {
    const mine = ++seq;
    if (!keep && s.ranges.length) setRanges([]);
    const sheet = o.sheetName();
    if (!o.readable() || !sheet) return;
    try {
      const got = await o.transport.readSpills(sheet);
      if (mine === seq) setRanges(Array.isArray(got) ? got : []);
    } catch {
      // No host (a mocked API, a read-only file): no outline.
    }
  }

  function handleKey(e: SpillKey): boolean {
    const c = o.clear;
    if (!c || e.key !== "Delete" || e.ctrlKey || e.metaKey || e.altKey || !c.editable()) return false;
    if (!s.ranges.length || !(c.selections?.() ?? [c.selection()]).some((r) => partOfSpill(s.ranges, r))) return false;
    e.preventDefault();
    c.refuse();
    return true;
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    load,
    at: (at) => (s.ranges.length ? spillAt(s.ranges, at.row, at.col) : null),
    handleKey,
  };
}
