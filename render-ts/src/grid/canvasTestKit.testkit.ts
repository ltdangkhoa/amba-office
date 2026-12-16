/*
 * Copy of the AMBA app file `src/components/spreadsheet/canvas/canvasTestKit.ts` at commit 71782aa38.
 * Changes here: `.js` import specifiers, the package's layout type (no sheet names). Test helper only.
 */
/**
 * Test helpers for the canvas grid (TASK-753, specs only): a recording 2D context (jsdom has
 * no canvas) and an in-memory workbook served as sheet layouts and binary tiles.
 */
import type { SheetLayoutJson } from "./sheetLayout.js";
import type { TileStyle } from "./tileCodec.js";
import { encodeTile, type EncCell } from "./tileEncoder.testkit.js";
import type { Ctx2D } from "./paintCells.js";

export interface DrawCall {
  op: string;
  args: unknown[];
  fillStyle?: string;
  font?: string;
}

/** A 2D context that records draw calls; text is 7 px per character. */
export function recordingContext(charWidth = 7) {
  const calls: DrawCall[] = [];
  const stack: Array<{ font: string; fillStyle: string }> = [];
  const ctx = {
    font: "10px sans-serif",
    fillStyle: "#000",
    strokeStyle: "#000",
    lineWidth: 1,
    textAlign: "left",
    textBaseline: "alphabetic",
    save() {
      stack.push({ font: ctx.font as string, fillStyle: ctx.fillStyle as string });
      calls.push({ op: "save", args: [] });
    },
    restore() {
      const s = stack.pop();
      if (s) Object.assign(ctx, s);
      calls.push({ op: "restore", args: [] });
    },
    measureText: (t: string) => ({ width: [...t].length * charWidth }),
  } as Record<string, unknown>;
  // The grid's own calls, plus what the display-list painter uses for charts (TASK-807).
  for (const op of ["beginPath", "rect", "clip", "fillRect", "moveTo", "lineTo", "stroke", "setLineDash", "translate", "rotate", "setTransform", "clearRect", "fill", "strokeRect", "transform", "closePath", "bezierCurveTo", "quadraticCurveTo", "drawImage"]) {
    ctx[op] = (...args: unknown[]) => calls.push({ op, args, fillStyle: ctx.fillStyle as string });
  }
  ctx.fillText = (...args: unknown[]) => calls.push({ op: "fillText", args, fillStyle: ctx.fillStyle as string, font: ctx.font as string });
  return { ctx: ctx as unknown as Ctx2D & { measureText(t: string): { width: number } }, calls };
}

export const texts = (calls: DrawCall[]) => calls.filter((c) => c.op === "fillText").map((c) => String(c.args[0]));

export interface FakeSheet {
  name: string;
  layout?: Partial<SheetLayoutJson>;
  cells: EncCell[];
  styles?: Array<Partial<TileStyle>>;
}

/** Serves `sheets` the way the Rust commands do (layout JSON, tile bytes). */
export function fakeWorkbook(sheets: FakeSheet[]) {
  const find = (name: string | null) => sheets.find((s) => s.name === name) ?? sheets[0];
  const layout = (name: string | null): SheetLayoutJson => {
    const s = find(name);
    const lastRow = s.cells.reduce((m, c) => Math.max(m, c.row), -1);
    const lastCol = s.cells.reduce((m, c) => Math.max(m, c.col), -1);
    return {
      lastRow,
      lastCol,
      defaultRowHeight: 15,
      defaultColWidth: 9.140625,
      defaultColWidthPx: 64,
      rowsHiddenByDefault: false,
      rows: [],
      cols: [],
      frozen: null,
      showGridLines: true,
      merges: [],
      ...s.layout,
    };
  };
  const tile = (name: string | null, row: number, col: number, rows: number, cols: number) => {
    const s = find(name);
    const l = layout(name);
    const runSize = (runs: SheetLayoutJson["rows"], i: number) => runs.find((r) => i >= r.first && i <= r.last);
    return encodeTile({
      row0: row,
      col0: col,
      rowCount: rows,
      colCount: cols,
      styles: s.styles ?? [{}],
      cells: s.cells.filter((c) => c.row >= row && c.row < row + rows && c.col >= col && c.col < col + cols),
      merges: l.merges.filter((m) => m.lastRow >= row && m.firstRow < row + rows && m.lastCol >= col && m.firstCol < col + cols),
      frozenRows: l.frozen?.rows,
      frozenCols: l.frozen?.cols,
      rowHeight: (r) => runSize(l.rows, r)?.size ?? 15,
      rowHidden: (r) => !!runSize(l.rows, r)?.hidden,
      colWidth: (c) => runSize(l.cols, c)?.size ?? 9.140625,
      colHidden: (c) => !!runSize(l.cols, c)?.hidden,
    });
  };
  /** `spreadsheet_find` (TASK-875): shown text (or the value) and `=formula`, row-major. */
  const search = (name: string | null, query: string) => {
    const q = query.trim().toLocaleLowerCase();
    const cells = [...find(name).cells].sort((a, b) => a.row - b.row || a.col - b.col);
    const out: number[] = [];
    for (const c of cells) {
      const shown = (c.text ?? (c.value === null || typeof c.value === "object" ? "" : String(c.value))).toLocaleLowerCase();
      if (q && (shown.includes(q) || (!!c.formula && `=${c.formula}`.toLocaleLowerCase().includes(q)))) out.push(c.row, c.col);
    }
    return { cells: out, truncated: false };
  };
  return { layout, tile, search };
}
