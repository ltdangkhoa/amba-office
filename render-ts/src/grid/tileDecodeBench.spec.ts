// X5 P4 bench: main-thread time per tile with and without worker decoding. Logged to stderr;
// only the per-call budget is asserted. `AMBA_TS_BENCH_TILES` sets N (default 120).
//
// What is measured (jsdom/Node have no Worker): the fake worker (`tileWorker.testkit.ts`) runs
// the real worker code (`runTileJob`) on a later macrotask, and its `structuredClone` of each
// answer, both halves of a real `postMessage`, is counted as main-thread time (a real worker
// serializes on its own thread, so this over-counts).
import { describe, expect, it } from "vitest";
import { tileCellSource } from "./cellSource.js";
import { decodeTile, decodeTileSoA } from "./tileCodec.js";
import { TileDecodePool } from "./tileDecodePool.js";
import { encodeTile, type EncCell } from "./tileEncoder.testkit.js";
import { FakeTileWorker } from "./tileWorker.testkit.js";
import { TILE_COLS, TILE_ROWS } from "./viewerTypes.js";

const N = Math.max(8, Number(process.env.AMBA_TS_BENCH_TILES ?? 120));
/** Main-thread budget of one synchronous call with workers on (one frame). */
const BUDGET_MS = 16;

/** A dense 64 × 32 tile: numbers with formats, unique texts, formulas, colours, dates. */
function synthTile(k: number): Uint8Array {
  const row0 = k * TILE_ROWS;
  const cells: EncCell[] = [];
  for (let r = row0; r < row0 + TILE_ROWS; r++) {
    for (let c = 0; c < TILE_COLS; c++) {
      const m = (r * 31 + c * 7) % 10;
      if (m < 4) cells.push({ row: r, col: c, value: r * 1.25 + c, text: (r * 1.25 + c).toFixed(2), style: 1 });
      else if (m < 7) cells.push({ row: r, col: c, value: `Khách hàng ${r}-${c} Tp. Hồ Chí Minh` });
      else if (m < 8) cells.push({ row: r, col: c, value: r + c, formula: `SUM(A${r + 1}:F${r + 1})*${c}`, color: 0xff0000ff });
      else if (m < 9) cells.push({ row: r, col: c, value: 45000 + r, text: "15/03/2023", edit: "15/03/2023", style: 2 });
      else cells.push({ row: r, col: c, value: r % 2 === 0 });
    }
  }
  return new Uint8Array(encodeTile({ row0, col0: 0, rowCount: TILE_ROWS, colCount: TILE_COLS, styles: [{}, { hAlign: "right" }, { italic: true }], cells }));
}

const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / xs.length;
const log = (s: string) => process.stderr.write(`[tile bench] ${s}\n`);

/** The cells one frame touches in a tile: 40 rows × 15 columns. */
function touch(source: ReturnType<typeof tileCellSource>, row0: number): number {
  let n = 0;
  for (let r = row0; r < row0 + 40; r++) source.forRow(r, 0, 14, () => n++);
  return n;
}

describe("tile decode bench (X5 P4)", () => {
  const tiles = Array.from({ length: N }, (_, k) => synthTile(k));

  it("main thread per tile: decodeTile vs worker decoding; no main-thread call over budget", async () => {
    for (const b of tiles.slice(0, 5)) (decodeTile(b), decodeTileSoA(b)); // warm up
    const sync: number[] = [];
    for (const b of tiles) {
      const t0 = performance.now();
      decodeTile(b);
      sync.push(performance.now() - t0);
    }
    const soa: number[] = [];
    for (const b of tiles) {
      const t0 = performance.now();
      decodeTileSoA(b);
      soa.push(performance.now() - t0);
    }

    const answers: number[] = [];
    const pool = new TileDecodePool(() => new FakeTileWorker({ onAnswer: (ms) => answers.push(ms) }));
    const posts: number[] = [];
    const jobs = tiles.map((b) => {
      const t0 = performance.now();
      const p = pool.decode(b);
      posts.push(performance.now() - t0);
      return p;
    });
    const decoded = await Promise.all(jobs);
    pool.destroy();
    expect(pool.stats.worker).toBe(N);

    // A frame's share: index the tile and build the 600 cells it paints.
    const frameSync: number[] = [];
    const frameSoA: number[] = [];
    tiles.forEach((b, k) => {
      const t = decodeTile(b);
      let t0 = performance.now();
      touch(tileCellSource(() => t, TILE_COLS), k * TILE_ROWS);
      frameSync.push(performance.now() - t0);
      const s = decoded[k];
      t0 = performance.now();
      touch(tileCellSource(() => s, TILE_COLS), k * TILE_ROWS);
      frameSoA.push(performance.now() - t0);
    });

    const cells = decodeTile(tiles[0]).cells.length;
    const before = mean(sync);
    const after = mean(posts) + mean(answers);
    log(`${N} tiles of ${cells} cells, ${tiles[0].byteLength} bytes each`);
    log(`before: decodeTile on the main thread ${before.toFixed(3)} ms/tile (max ${Math.max(...sync).toFixed(3)})`);
    log(`worker side: decodeTileSoA ${mean(soa).toFixed(3)} ms/tile`);
    log(`after: main thread with the worker ${after.toFixed(3)} ms/tile (post ${mean(posts).toFixed(3)}, answer ${mean(answers).toFixed(3)}; max call ${Math.max(...posts, ...answers).toFixed(3)})`);
    log(`decode work on the main thread: ${((100 * after) / before).toFixed(1)} % of decodeTile`);
    log(`frame share (index + 600 cells): ${mean(frameSync).toFixed(3)} ms with decodeTile tiles, ${mean(frameSoA).toFixed(3)} ms with SoA tiles (cells built lazily)`);

    for (const ms of [...posts, ...answers]) expect(ms).toBeLessThan(BUDGET_MS);
  });
});
