/**
 * Memory budget and prefetch plan of the canvas grid's tile cache.
 *
 * - `estimateTileBytes`: what a decoded tile holds on the JS heap, roughly (objects per cell,
 *   UTF-16 strings, per-row and per-column arrays), so the cache is sized in bytes.
 * - `prefetchPlan`: the tiles to load around the visible ones. At rest it is the one-tile ring
 *   (above and below first, then left and right). While scrolling, the tiles ahead in the
 *   direction of motion come first, as many as the velocity covers in `LOOKAHEAD_S`, up to
 *   `MAX_AHEAD`, and the plan is capped to what the memory budget leaves.
 */
import type { Tile } from "./tileCodec.js";

/** Default cache budget: about 64 MB of decoded tiles. */
export const TILE_BUDGET_BYTES = 64 * 1024 * 1024;
/** Seconds of motion the prefetch covers ahead of the viewport. */
export const LOOKAHEAD_S = 0.6;
export const MAX_AHEAD = 4;

const CELL_BYTES = 120;
const STYLE_BYTES = 400;
const TILE_BYTES = 2048;

export function estimateTileBytes(t: Tile): number {
  let chars = 0;
  for (const c of t.cells) {
    chars += (c.text?.length ?? 0) + (c.formula?.length ?? 0) + (c.edit?.length ?? 0);
    if (c.value.kind === "text" || c.value.kind === "error") chars += c.value.value.length;
  }
  return TILE_BYTES + t.cells.length * CELL_BYTES + chars * 2 + t.styles.length * STYLE_BYTES + t.merges.length * 48 + (t.rowCount + t.colCount) * 9;
}

/** Tile indices (inclusive) of a visible rectangle. */
export interface TileBox {
  r0: number;
  r1: number;
  c0: number;
  c1: number;
}

/** Tiles per second, signed (down and right positive). */
export interface TileVelocity {
  rows: number;
  cols: number;
}

export function prefetchPlan(boxes: TileBox[], vel: TileVelocity, limit: { maxTr: number; maxTc: number }, maxTiles = Infinity): Array<[number, number]> {
  const out: Array<[number, number]> = [];
  const seen = new Set<number>();
  for (const b of boxes) for (let tr = b.r0; tr <= b.r1; tr++) for (let tc = b.c0; tc <= b.c1; tc++) seen.add(tr * 65536 + tc);
  const add = (tr: number, tc: number) => {
    if (tr < 0 || tc < 0 || tr > limit.maxTr || tc > limit.maxTc) return;
    const k = tr * 65536 + tc;
    if (seen.has(k)) return;
    seen.add(k);
    out.push([tr, tc]);
  };
  const ahead = (v: number) => (Math.abs(v) < 0.05 ? 0 : Math.min(MAX_AHEAD, Math.max(1, Math.ceil(Math.abs(v) * LOOKAHEAD_S))));
  const aheadRows = ahead(vel.rows);
  const aheadCols = ahead(vel.cols);
  for (const b of boxes) {
    // Ahead in the direction of motion first, nearest row of tiles first.
    for (let i = 1; i <= aheadRows; i++) for (let tc = b.c0; tc <= b.c1; tc++) add(vel.rows > 0 ? b.r1 + i : b.r0 - i, tc);
    for (let i = 1; i <= aheadCols; i++) for (let tr = b.r0; tr <= b.r1; tr++) add(tr, vel.cols > 0 ? b.c1 + i : b.c0 - i);
  }
  for (const b of boxes) {
    // Then the one-tile ring.
    for (let tc = b.c0; tc <= b.c1; tc++) {
      add(b.r0 - 1, tc);
      add(b.r1 + 1, tc);
    }
    for (let tr = b.r0; tr <= b.r1; tr++) {
      add(tr, b.c0 - 1);
      add(tr, b.c1 + 1);
    }
  }
  return out.length > maxTiles ? out.slice(0, Math.max(0, maxTiles)) : out;
}

/**
 * Tracks the viewport's motion in tiles per second (smoothed); a pause longer than
 * `RESET_MS`, or a jump of more than `JUMP_TILES` (go to cell, a scrollbar click), starts
 * from rest.
 */
export class TileMotion {
  static readonly RESET_MS = 250;
  static readonly JUMP_TILES = 3;
  private last: { t: number; row: number; col: number } | null = null;
  private v: TileVelocity = { rows: 0, cols: 0 };

  update(t: number, row: number, col: number, tileRows: number, tileCols: number): TileVelocity {
    const p = this.last;
    this.last = { t, row, col };
    const jump = !!p && (Math.abs(row - p.row) > TileMotion.JUMP_TILES * tileRows || Math.abs(col - p.col) > TileMotion.JUMP_TILES * tileCols);
    if (!p || jump || t - p.t > TileMotion.RESET_MS) {
      this.v = { rows: 0, cols: 0 };
      return this.v;
    }
    const dt = Math.max(1, t - p.t) / 1000;
    const k = 0.5;
    this.v = { rows: this.v.rows * (1 - k) + ((row - p.row) / tileRows / dt) * k, cols: this.v.cols * (1 - k) + ((col - p.col) / tileCols / dt) * k };
    return this.v;
  }

  reset() {
    this.last = null;
    this.v = { rows: 0, cols: 0 };
  }
}

/**
 * The order the background warm-up loads a sheet's tiles in: nearest the viewport first (by
 * tile distance, rows weighted as the cheaper axis to scroll).
 */
export function warmOrder(lastTr: number, lastTc: number, from: { tr: number; tc: number }): Array<[number, number]> {
  const all: Array<[number, number, number]> = [];
  for (let tr = 0; tr <= lastTr; tr++) for (let tc = 0; tc <= lastTc; tc++) all.push([tr, tc, Math.abs(tr - from.tr) + 2 * Math.abs(tc - from.tc)]);
  all.sort((a, b) => a[2] - b[2]);
  return all.map(([tr, tc]) => [tr, tc]);
}
