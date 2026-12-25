// The tile client's timing hooks, for a host's scroll measurements.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it, vi } from "vitest";
import { createTileClient, type TileRequest } from "./tileClient.js";

const GOLDEN = new Uint8Array(readFileSync(resolve(import.meta.dirname, "../../../tests/fixtures/tile_v1.bin")));
const flush = () => new Promise((r) => setTimeout(r, 0));

describe("tile client trace", () => {
  it("reports each viewport request and each tile answer, visible or prefetched", async () => {
    const tile = vi.fn();
    const request = vi.fn();
    const client = createTileClient({ fetchTile: async (_r: TileRequest) => GOLDEN, tileRows: 200, tileCols: 30, trace: { tile, request } });
    await client.setViewport({ firstRow: 250, lastRow: 290, firstCol: 0, lastCol: 12 });
    await flush();
    expect(request).toHaveBeenCalledTimes(1);
    expect(request.mock.calls[0][0]).toMatchObject({ visible: 1, queued: 4 });
    expect(tile).toHaveBeenCalledTimes(4);
    const visible = tile.mock.calls.map(([t]) => t).filter((t) => t.visible);
    expect(visible).toHaveLength(1);
    for (const [t] of tile.mock.calls) {
      expect(t.dropped).toBe(false);
      expect(t.bytes).toBe(GOLDEN.byteLength);
      expect(t.arrived).toBeGreaterThanOrEqual(t.sent);
      expect(t.decoded).toBeGreaterThanOrEqual(t.arrived);
    }

    // Cached: a request with nothing queued, no tile answers.
    tile.mockClear();
    await client.setViewport({ firstRow: 200, lastRow: 210, firstCol: 0, lastCol: 5 });
    expect(request.mock.calls[1][0]).toMatchObject({ visible: 1, queued: 0 });
    expect(tile).not.toHaveBeenCalled();
  });

  it("marks answers a newer viewport no longer wants as dropped", async () => {
    const pending: Array<() => void> = [];
    const tile = vi.fn();
    const client = createTileClient({
      fetchTile: (_r: TileRequest) => new Promise<Uint8Array>((res) => pending.push(() => res(GOLDEN))),
      tileRows: 100,
      tileCols: 10,
      concurrency: 1,
      trace: { tile, request: () => {} },
    });
    void client.setViewport({ firstRow: 0, lastRow: 50, firstCol: 0, lastCol: 5 });
    void client.setViewport({ firstRow: 5000, lastRow: 5040, firstCol: 0, lastCol: 5 });
    pending[0]();
    await flush();
    expect(tile).toHaveBeenCalledWith(expect.objectContaining({ dropped: true, visible: false }));
  });
});
