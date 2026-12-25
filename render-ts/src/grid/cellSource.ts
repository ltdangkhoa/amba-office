/*
 * A host may keep its own copy of this module; keep both in step.
 */
/**
 * Cell lookup over decoded tiles for the canvas grid. A tile's cells are
 * row-major; a per-tile row index gives a cell or a row segment by binary search.
 * Struct-of-arrays tiles are searched in their typed arrays; only the cells returned are built.
 */
import { isTileSoA, type Tile, type TileCell, type TileSoA, type TileStyle } from "./tileCodec.js";

export interface CellRef {
  cell: TileCell;
  style: TileStyle;
  /** Of a cell shown from a write that is still under way: the cell as the file had it (null: none). */
  was?: CellRef | null;
}

export interface CellSource {
  /** Whether the tile holding (row, col) is loaded. */
  loaded(row: number, col: number): boolean;
  /** The cell, null when the file has none there (or its tile is not loaded). */
  cellAt(row: number, col: number): CellRef | null;
  /** Cells of one row with c0 ≤ col ≤ c1, ascending, from loaded tiles. */
  forRow(row: number, c0: number, c1: number, fn: (ref: CellRef) => void): void;
}

export const DEFAULT_STYLE: TileStyle = {
  fontName: "Calibri",
  fontSize: 11,
  bold: false,
  italic: false,
  strike: false,
  underline: "none",
  vertAlign: "baseline",
  hAlign: "general",
  vAlign: "bottom",
  wrap: false,
  shrink: false,
  indent: 0,
  general: false,
  rotation: 0,
  fontColor: null,
  fill: null,
  borders: [
    { style: "none", color: null },
    { style: "none", color: null },
    { style: "none", color: null },
    { style: "none", color: null },
  ],
};

/** Cells of a decoded tile by index: `decodeTile`'s array or a struct-of-arrays tile. */
interface TileCells {
  readonly count: number;
  row(i: number): number;
  col(i: number): number;
  cell(i: number): TileCell;
}

const cellsOf = (t: Tile | TileSoA): TileCells =>
  isTileSoA(t)
    ? { count: t.cellCount, row: (i) => t.data.cellRow[i], col: (i) => t.data.cellCol[i], cell: (i) => t.cell(i) }
    : { count: t.cells.length, row: (i) => t.cells[i].row, col: (i) => t.cells[i].col, cell: (i) => t.cells[i] };

class TileIndex {
  /** Index of the first cell of each tile row (`rowCount + 1` entries). */
  private readonly rowStart: Int32Array;
  private readonly cells: TileCells;
  constructor(readonly tile: Tile | TileSoA) {
    const n = tile.rowCount;
    const cells = cellsOf(tile);
    this.cells = cells;
    this.rowStart = new Int32Array(n + 1);
    let i = 0;
    for (let r = 0; r <= n; r++) {
      while (i < cells.count && cells.row(i) - tile.row0 < r) i++;
      this.rowStart[r] = i;
    }
  }

  private ref(c: TileCell): CellRef {
    return { cell: c, style: this.tile.styles[c.style] ?? DEFAULT_STYLE };
  }

  /** First index in the row segment with col ≥ `col`. */
  private lower(r: number, col: number): number {
    let lo = this.rowStart[r];
    let hi = this.rowStart[r + 1];
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (this.cells.col(mid) < col) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  cellAt(row: number, col: number): CellRef | null {
    const r = row - this.tile.row0;
    if (r < 0 || r >= this.tile.rowCount) return null;
    const i = this.lower(r, col);
    return i < this.rowStart[r + 1] && this.cells.col(i) === col ? this.ref(this.cells.cell(i)) : null;
  }

  forRow(row: number, c0: number, c1: number, fn: (ref: CellRef) => void) {
    const r = row - this.tile.row0;
    if (r < 0 || r >= this.tile.rowCount) return;
    const end = this.rowStart[r + 1];
    for (let i = this.lower(r, c0); i < end; i++) {
      if (this.cells.col(i) > c1) break;
      fn(this.ref(this.cells.cell(i)));
    }
  }
}

const indexes = new WeakMap<Tile | TileSoA, TileIndex>();
function indexOf(t: Tile | TileSoA): TileIndex {
  let ix = indexes.get(t);
  if (!ix) {
    ix = new TileIndex(t);
    indexes.set(t, ix);
  }
  return ix;
}

/**
 * A cell source over `tileAt` (the tile client's cache), with tiles `tileCols` wide. Tiles may
 * be `decodeTile`'s or struct-of-arrays (`decodeTileSoA`, built only for the cells asked).
 */
export function tileCellSource(tileAt: (row: number, col: number) => Tile | TileSoA | undefined, tileCols: number): CellSource {
  return {
    loaded: (row, col) => tileAt(row, col) !== undefined,
    cellAt(row, col) {
      const t = tileAt(row, col);
      return t ? indexOf(t).cellAt(row, col) : null;
    },
    forRow(row, c0, c1, fn) {
      const from = Math.max(0, c0);
      for (let tc = Math.floor(from / tileCols); tc * tileCols <= c1; tc++) {
        const start = Math.max(from, tc * tileCols);
        const t = tileAt(row, start);
        if (t) indexOf(t).forRow(row, start, Math.min(c1, (tc + 1) * tileCols - 1), fn);
      }
    },
  };
}

export function hasValue(ref: CellRef | null): boolean {
  return !!ref && ref.cell.value.kind !== "empty";
}
