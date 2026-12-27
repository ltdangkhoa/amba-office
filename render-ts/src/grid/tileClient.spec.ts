import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it, vi } from "vitest";
import { createTileClient, type TileRequest } from "./tileClient.js";
import type { Tile } from "./tileCodec.js";
import { encodeTile } from "./tileEncoder.testkit.js";

const GOLDEN = new Uint8Array(readFileSync(resolve(import.meta.dirname, "../../../tests/fixtures/tile_v1.bin")));

/** fetch whose replies the test releases one by one. */
function deferredFetch() {
  const pending: Array<{ req: TileRequest; release: () => void }> = [];
  const fetchTile = vi.fn(
    (req: TileRequest) => new Promise<Uint8Array>((res) => pending.push({ req, release: () => res(GOLDEN) })),
  );
  return { fetchTile, pending };
}

const flush = () => new Promise((r) => setTimeout(r, 0));

describe("tile client", () => {
  it("loads the visible tile and prefetches one tile on each side, then serves from cache", async () => {
    const fetchTile = vi.fn(async (_req: TileRequest) => GOLDEN);
    const client = createTileClient({ fetchTile, tileRows: 200, tileCols: 30 });
    const tiles = await client.setViewport({ firstRow: 250, lastRow: 290, firstCol: 0, lastCol: 12 });
    expect(tiles).toHaveLength(1);
    const asked = fetchTile.mock.calls.map(([r]) => `${r.row}:${r.col}`);
    // Visible first, then above, below and right (nothing left of column 0).
    expect(asked).toEqual(["200:0", "0:0", "400:0", "200:30"]);
    expect(fetchTile.mock.calls[0][0]).toEqual({ row: 200, col: 0, rows: 200, cols: 30 });
    await flush();
    expect(client.stats().cached).toBe(4);
    expect(client.tileAt(399, 29)).toBeDefined();

    fetchTile.mockClear();
    expect(await client.setViewport({ firstRow: 200, lastRow: 210, firstCol: 0, lastCol: 5 })).toHaveLength(1);
    expect(fetchTile).not.toHaveBeenCalled();
  });

  it("cancels queued requests and discards in-flight ones a newer viewport no longer needs", async () => {
    const { fetchTile, pending } = deferredFetch();
    const client = createTileClient({ fetchTile, tileRows: 100, tileCols: 10, concurrency: 1 });
    const first = client.setViewport({ firstRow: 0, lastRow: 50, firstCol: 0, lastCol: 5 });
    expect(fetchTile).toHaveBeenCalledTimes(1);
    expect(client.stats().queued).toBe(2);

    // The owner jumps far down before the first tile arrives.
    const second = client.setViewport({ firstRow: 5000, lastRow: 5040, firstCol: 0, lastCol: 5 });
    expect(await first).toBeNull();
    pending[0].release();
    await flush();
    expect(client.stats().discarded).toBe(1);
    expect(client.tileAt(0, 0)).toBeUndefined();

    // Only the new viewport's tiles are sent: visible, then its neighbours.
    for (let i = 1; i < 10 && i < pending.length + 1; i++) {
      await flush();
      pending[i]?.release();
    }
    const tiles = await second;
    expect(tiles).toHaveLength(1);
    const asked = fetchTile.mock.calls.map(([r]) => r.row);
    expect(asked[0]).toBe(0);
    expect(asked.slice(1).every((row) => row >= 4900)).toBe(true);
    expect(asked[1]).toBe(5000);
  });

  it("warms the rest of a sheet one tile at a time, only while the viewport is idle, and stops on clear", async () => {
    const { fetchTile, pending } = deferredFetch();
    const client = createTileClient({ fetchTile, tileRows: 100, tileCols: 10, concurrency: 2 });
    const first = client.setViewport({ firstRow: 0, lastRow: 50, firstCol: 0, lastCol: 5 });
    client.warm([
      [0, 0],
      [1, 0],
      [2, 0],
      [3, 0],
    ]);
    // Visible tile and ring (below, right) first; nothing warm while they load.
    expect(fetchTile).toHaveBeenCalledTimes(2);
    while (pending.length) pending.shift()!.release(), await flush();
    await first;
    await flush();
    await flush();
    // Then one warm tile at a time: (1, 0) is cached by the ring, so (2, 0) and (3, 0) come.
    const rows = () => fetchTile.mock.calls.map(([r]) => `${r.row}:${r.col}`);
    expect(pending).toHaveLength(1);
    pending.shift()!.release();
    await flush();
    await flush();
    expect(pending).toHaveLength(1);
    client.clear();
    pending.shift()!.release();
    await flush();
    await flush();
    expect(rows()).toEqual(["0:0", "100:0", "0:10", "200:0", "300:0"]);
    expect(client.stats().warmLeft).toBe(0);
    expect(client.tileAt(300, 0)).toBeUndefined();
  });

  it("keeps decoded tiles within its byte budget, never evicting the visible ones", async () => {
    const fetchTile = vi.fn(async (_req: TileRequest) => GOLDEN);
    const client = createTileClient({ fetchTile, tileRows: 100, tileCols: 10, budgetBytes: 1 });
    await client.setViewport({ firstRow: 0, lastRow: 50, firstCol: 0, lastCol: 5 });
    await flush();
    // Over budget: only the visible tile and the newest arrival stay.
    expect(client.tileAt(0, 0)).toBeDefined();
    expect(client.stats().cached).toBe(2);
  });

  it("keeps the tiles in use beside the visible ones, and lets those go that were on screen before", async () => {
    let used = [{ firstRow: 150, lastRow: 260, firstCol: 3, lastCol: 3 }];
    const client = createTileClient({ fetchTile: async () => GOLDEN, tileRows: 100, tileCols: 10, budgetBytes: 1, maxCols: 10, inUse: () => used });
    const at = (row: number) => ({ firstRow: row, lastRow: row + 20, firstCol: 0, lastCol: 5 });
    await client.setViewport({ ...at(0), lastRow: 399 });
    expect([0, 100, 200, 300].map((r) => !!client.tileAt(r, 0))).toEqual([true, true, true, true]);
    await client.setViewport(at(5000));
    expect([0, 100, 200, 300, 5000].map((r) => !!client.tileAt(r, 0))).toEqual([false, true, true, false, true]);
    used = [];
    await client.setViewport(at(5000));
    expect([100, 200, 5000].map((r) => !!client.tileAt(r, 0))).toEqual([false, false, true]);
  });

  it("loads tiles for several rectangles at once and on demand, and drops old answers after clear", async () => {
    const seen: string[] = [];
    let release: Array<() => void> = [];
    const client = createTileClient({
      tileRows: 10,
      tileCols: 5,
      fetchTile: (r) => {
        seen.push(`${r.row}:${r.col}`);
        return new Promise((res) => release.push(() => res(encodeTile({ row0: r.row, col0: r.col, rowCount: r.rows, colCount: r.cols, cells: [{ row: r.row, col: r.col, value: `${r.row}/${r.col}` }] }))));
      },
    });
    const done = client.setViewport([
      { firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 4 },
      { firstRow: 50, lastRow: 55, firstCol: 0, lastCol: 4 },
    ]);
    expect(seen.slice(0, 2)).toEqual(["0:0", "50:0"]);
    release.forEach((f) => f());
    release = [];
    await new Promise((r) => setTimeout(r, 0));
    release.forEach((f) => f());
    const tiles = await done;
    expect(tiles?.map((t) => t.row0)).toEqual([0, 50]);
    const far = client.load(500, 12);
    release[release.length - 1]();
    expect((await far).row0).toBe(500);
    expect(client.tileAt(503, 14)?.col0).toBe(10);

    // A file change: clear, and an answer already on its way is not cached.
    const again = client.setViewport({ firstRow: 900, lastRow: 900, firstCol: 0, lastCol: 0 });
    client.clear();
    release.forEach((f) => f());
    await new Promise((r) => setTimeout(r, 0));
    expect(client.tileAt(900, 0)).toBeUndefined();
    void again;
  });

  it("tells `onDecoded` once per decoded tile, viewport and on-demand ones, never a dropped or cached one", async () => {
    const { fetchTile, pending } = deferredFetch();
    const decoded: Tile[] = [];
    const client = createTileClient({ fetchTile, tileRows: 100, tileCols: 10, concurrency: 1, onDecoded: (t) => decoded.push(t) });
    void client.setViewport({ firstRow: 0, lastRow: 50, firstCol: 0, lastCol: 5 });
    void client.setViewport({ firstRow: 5000, lastRow: 5040, firstCol: 0, lastCol: 5 });
    pending[0].release();
    await flush();
    expect(decoded).toHaveLength(0);
    pending[1].release();
    await flush();
    expect(decoded).toEqual([client.tileAt(5000, 0)]);
    const far = client.load(9000, 0);
    pending[pending.length - 1].release();
    expect(await far).toBe(decoded[1]);
    await client.load(9000, 0);
    expect(decoded).toHaveLength(2);
  });
});
