/**
 * Moving between the cells of a slide table, as PowerPoint does (P-GAPS). The cells are the ones
 * the layout gives text for: a merged cell is there once (at its anchor) and the cells a merge
 * covers (`hMerge` / `vMerge`) are not there at all, so they are skipped.
 */

export type Cell = [number, number];
export type CellMove = "next" | "prev" | "up" | "down";

/** Where the cells of a table are, and the x a caret going up or down keeps. */
export interface Column {
  x: number;
  boxOf: (c: Cell) => { x: number; y: number; w: number; h: number } | null;
}

const same = (a: Cell, b: Cell) => a[0] === b[0] && a[1] === b[1];

/** The cells in reading order: left to right, then the next row. */
export function readingOrder(cells: Cell[]): Cell[] {
  return [...cells].sort((a, b) => a[0] - b[0] || a[1] - b[1]);
}

/** The cell `move` goes to from `cur`, or null at the table's edge.
 * - `next` / `prev`: reading order (Tab, Shift+Tab, → at the end, ← at the start).
 * - `up` / `down`: the nearest cell above or below that is under or over `column.x`, as the cells
 *   are drawn: a merge over several rows is met in each of its rows. Without boxes (a turned
 *   table) the numbers have to do: the nearest row with a cell starting at or left of `cur`'s
 *   column; of those, the rightmost. */
export function neighbourCell(cells: Cell[], cur: Cell, move: CellMove, column?: Column): Cell | null {
  const all = readingOrder(cells);
  if (move === "next" || move === "prev") {
    const i = all.findIndex((c) => same(c, cur));
    if (i < 0) return null;
    return all[move === "next" ? i + 1 : i - 1] ?? null;
  }
  const own = column?.boxOf(cur);
  if (column && own) return drawnNeighbour(all, own, move, column);
  const rows = [...new Set(all.map((c) => c[0]))].filter((r) => (move === "up" ? r < cur[0] : r > cur[0]));
  rows.sort((a, b) => (move === "up" ? b - a : a - b));
  for (const r of rows) {
    const left = all.filter((c) => c[0] === r && c[1] <= cur[1]);
    if (left.length) return left[left.length - 1];
  }
  return null;
}

/** Slack where two cells meet, points. */
const TOUCH = 0.5;

function drawnNeighbour(cells: Cell[], own: NonNullable<ReturnType<Column["boxOf"]>>, move: CellMove, { x, boxOf }: Column): Cell | null {
  // A caret beside the text of its cell is still in the cell's column.
  const at = Math.min(Math.max(x, own.x + TOUCH), own.x + own.w - TOUCH);
  let best: Cell | null = null;
  let least = Infinity;
  for (const c of cells) {
    const b = boxOf(c);
    if (!b || at < b.x || at >= b.x + b.w) continue;
    const far = move === "up" ? own.y - (b.y + b.h) : b.y - (own.y + own.h);
    if (far >= -TOUCH && far < least) [best, least] = [c, far];
  }
  return best;
}
