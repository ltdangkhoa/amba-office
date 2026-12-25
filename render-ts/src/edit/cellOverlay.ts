/**
 * Optimistic cell values of a grid. A commit (or undo/redo) shows the written inputs over the
 * shown tiles at once, so the old value never flashes while the host writes the file and the
 * grid reloads. A batch is dropped when a reload shows the file that holds it (or anything
 * newer), or at once when the write is refused.
 *
 * Framework-free: `wrap` puts the pending values over any `CellSource`; the host repaints from
 * the `changed` callback of `add` and reports each finished load to `shown`. A batch is the
 * history's `EditPreview` (pass `add` as its `preview` option, with the host's cell reader).
 */
import { DEFAULT_STYLE, type CellRef, type CellSource } from "../grid/cellSource.js";
import type { TileCell } from "../grid/tileCodec.js";
import type { EditPreview, PendingCell } from "./editHistory.js";
import { NUMBERS_EN_US, numbersOf, readTyped, type NumberLocale, type OfficeLocale } from "./numberLocale.js";

/**
 * How `input` shows until the file's tile arrives: as typed, aligned like Excel would (numbers
 * right, TRUE/FALSE centred, text left); the cell keeps its style. A formula's result is not
 * known here: null (the tile's value stays until the reload). `numbers`: the signs it was typed with.
 */
export function optimisticCell(base: CellRef | null, row: number, col: number, input: string, numbers: NumberLocale = NUMBERS_EN_US): CellRef | null {
  if (input.startsWith("=")) return null;
  const t = input.trim();
  const cell: TileCell = { row, col, flags: 0, style: base?.cell.style ?? 0, value: { kind: "empty" }, text: null, formula: null, color: null, align: "left", fill: null };
  const style = base?.style ?? DEFAULT_STYLE;
  // Over another write under way: the cell under that one.
  const was = base?.was === undefined ? base : base.was;
  if (input === "") return { cell, style, was };
  const number = readTyped(t, numbers);
  if (number !== null) {
    cell.value = { kind: "number", value: number };
    cell.align = "right";
    cell.text = t;
    // An editor on it shows what was typed, with the signs that it has.
    if (t !== String(number)) cell.edit = t;
  } else if (/^(true|false)$/i.test(t)) {
    cell.value = { kind: "bool", value: t.toUpperCase() === "TRUE" };
    cell.align = "center";
    cell.text = t.toUpperCase();
  } else {
    cell.value = { kind: "text", value: input };
    cell.text = input;
    // A line break turns wrapping on, as the write does: its lines show at once.
    if (input.includes("\n") && !style.wrap) return { cell, style: { ...style, wrap: true }, was };
  }
  return { cell, style, was };
}

/** The pending values of a grid's writes. */
export interface CellOverlay {
  /**
   * Shows `inputs` over the cells as `base` has them now. `seq` reads the grid's load counter:
   * a load numbered past it at `settle` time reads the file with the values in. `changed` is
   * called when the shown values changed (repaint).
   */
  add(inputs: readonly PendingCell[], base: (row: number, col: number) => CellRef | null, seq: () => number, changed: () => void): EditPreview;
  /** Load `seq` finished, showing the file `version`: the settled batches it holds go. True when any did. */
  shown(seq: number, version: string | null | undefined): boolean;
  /** Drops every batch. */
  clear(): void;
  /** `base` with the pending values on top. */
  wrap(base: CellSource): CellSource;
  /** Cells shown from pending writes. */
  size(): number;
}

type Batch = { version: string | null; afterSeq: number };

/** `locale`: how the person of the grid types numbers, for the values that do not say it. */
export function createCellOverlay(locale?: () => OfficeLocale): CellOverlay {
  const cells = new Map<string, { ref: CellRef; batch: Batch }>();
  const batches = new Set<Batch>();
  const key = (r: number, c: number) => `${r}:${c}`;

  function remove(b: Batch) {
    batches.delete(b);
    for (const [k, v] of cells) if (v.batch === b) cells.delete(k);
  }

  function add(inputs: readonly PendingCell[], base: (r: number, c: number) => CellRef | null, seq: () => number, changed: () => void): EditPreview {
    const b: Batch = { version: null, afterSeq: Infinity };
    batches.add(b);
    for (const i of inputs) {
      const ref = optimisticCell(base(i.row, i.col), i.row, i.col, i.value, i.numbers ?? numbersOf(locale?.()));
      if (ref) cells.set(key(i.row, i.col), { ref, batch: b });
    }
    changed();
    return {
      settle(version) {
        b.version = version;
        b.afterSeq = seq();
      },
      drop() {
        if (!batches.has(b)) return;
        remove(b);
        changed();
      },
    };
  }

  function shown(seq: number, version: string | null | undefined): boolean {
    let dropped = false;
    for (const b of [...batches]) {
      if (b.version !== null && (seq > b.afterSeq || (version != null && version === b.version))) {
        remove(b);
        dropped = true;
      }
    }
    return dropped;
  }

  function clear() {
    batches.clear();
    cells.clear();
  }

  function wrap(base: CellSource): CellSource {
    return {
      loaded: (r, c) => base.loaded(r, c),
      cellAt: (r, c) => (cells.size ? cells.get(key(r, c))?.ref : undefined) ?? base.cellAt(r, c),
      forRow(row, c0, c1, fn) {
        const mine: CellRef[] = [];
        if (cells.size) for (const v of cells.values()) if (v.ref.cell.row === row && v.ref.cell.col >= c0 && v.ref.cell.col <= c1) mine.push(v.ref);
        if (!mine.length) return base.forRow(row, c0, c1, fn);
        mine.sort((a, b) => a.cell.col - b.cell.col);
        let i = 0;
        base.forRow(row, c0, c1, (ref) => {
          while (i < mine.length && mine[i].cell.col < ref.cell.col) fn(mine[i++]);
          if (i < mine.length && mine[i].cell.col === ref.cell.col) fn(mine[i++]);
          else fn(ref);
        });
        while (i < mine.length) fn(mine[i++]);
      },
    };
  }

  return { add, shown, clear, wrap, size: () => cells.size };
}
