// The tile decode pool with an in-process fake worker (jsdom has no Worker).
import { describe, expect, it, vi } from "vitest";
import { decodeTile, isTileSoA, type Tile, type TileSoA } from "./tileCodec.js";
import { defaultTileWorkerFactory, TileDecodePool } from "./tileDecodePool.js";
import { encodeTile } from "./tileEncoder.testkit.js";
import { FakeTileWorker, type FakeWorkerOptions } from "./tileWorker.testkit.js";

const tileBytes = (row0: number) =>
  new Uint8Array(
    encodeTile({
      row0,
      col0: 0,
      rowCount: 4,
      colCount: 3,
      cells: [
        { row: row0, col: 0, value: `r${row0}` },
        { row: row0 + 1, col: 2, value: row0 * 1.5, formula: "A1*2" },
      ],
    }),
  );
const plain = (t: Tile | TileSoA) => JSON.parse(JSON.stringify(isTileSoA(t) ? t.toTile() : t)) as unknown;
const tick = () => new Promise((r) => setTimeout(r, 0));

function pool(opts: FakeWorkerOptions = {}, size = 1, bootMs = 50) {
  const workers: FakeTileWorker[] = [];
  const p = new TileDecodePool(() => {
    const w = new FakeTileWorker(opts);
    workers.push(w);
    return w;
  }, { size, bootMs });
  return { p, workers };
}

describe("TileDecodePool (X5 P4)", () => {
  it("decodes in the worker into struct-of-arrays tiles equal to decodeTile, leaving the host's bytes usable", async () => {
    const { p, workers } = pool();
    const bytes = tileBytes(64);
    const t = await p.decode(bytes);
    expect(isTileSoA(t)).toBe(true);
    expect(plain(t)).toEqual(plain(decodeTile(bytes)));
    expect(bytes.byteLength).toBeGreaterThan(0);
    expect(decodeTile(bytes).row0).toBe(64);
    expect(workers).toHaveLength(1);
    expect(p.stats).toEqual({ worker: 1, fallback: 0 });
    expect(p.usingWorkers).toBe(true);
    p.destroy();
    expect(workers[0].terminated).toBe(true);
  });

  it("runs one job per worker and drops a queued job whose signal aborts before a worker sees it", async () => {
    const { p, workers } = pool({}, 1);
    const a = new AbortController();
    const b = new AbortController();
    const first = p.decode(tileBytes(0), a.signal);
    const second = p.decode(tileBytes(64), b.signal);
    const third = p.decode(tileBytes(128));
    expect(workers[0].jobs).toEqual([1]);
    b.abort();
    await expect(second).rejects.toMatchObject({ name: "AbortError" });
    expect((await first).row0).toBe(0);
    expect((await third).row0).toBe(128);
    // Job 2 never reached the worker.
    expect(workers[0].jobs).toEqual([1, 3]);
  });

  it("drops the answer of a job aborted while in the worker and goes on with the next", async () => {
    const { p, workers } = pool();
    const a = new AbortController();
    const first = p.decode(tileBytes(0), a.signal);
    const next = p.decode(tileBytes(64));
    a.abort();
    await expect(first).rejects.toMatchObject({ name: "AbortError" });
    expect((await next).row0).toBe(64);
    expect(workers[0].jobs).toEqual([1, 2]);
    expect(p.stats.worker).toBe(1);
  });

  it("spreads jobs over up to `size` workers", async () => {
    const { p, workers } = pool({}, 2);
    const all = await Promise.all([0, 64, 128, 192].map((r) => p.decode(tileBytes(r))));
    expect(all.map((t) => t.row0)).toEqual([0, 64, 128, 192]);
    expect(workers).toHaveLength(2);
    expect(workers.map((w) => w.jobs.length)).toEqual([2, 2]);
  });

  it("rejects a bad tile with the decoder's error, and keeps using the worker", async () => {
    const { p } = pool();
    await expect(p.decode(new Uint8Array([1, 2, 3, 4]))).rejects.toThrow(/magic/);
    expect(isTileSoA(await p.decode(tileBytes(0)))).toBe(true);
    expect(p.usingWorkers).toBe(true);
  });

  it("falls back to the main thread when the worker cannot be created", async () => {
    const p = new TileDecodePool(() => {
      throw new Error("Refused to create a worker: CSP worker-src");
    });
    const t = await p.decode(tileBytes(0));
    expect(isTileSoA(t)).toBe(false);
    expect(t.row0).toBe(0);
    expect(p.usingWorkers).toBe(false);
    expect(p.stats).toEqual({ worker: 0, fallback: 1 });
  });

  it("falls back when the worker script fails to load, decoding the jobs waiting", async () => {
    const { p, workers } = pool({ failToLoad: true });
    const jobs = [p.decode(tileBytes(0)), p.decode(tileBytes(64))];
    const tiles = await Promise.all(jobs);
    expect(tiles.map((t) => [isTileSoA(t), t.row0])).toEqual([[false, 0], [false, 64]]);
    expect(workers[0].terminated).toBe(true);
    expect(p.usingWorkers).toBe(false);
    // Later tiles are decoded on the main thread without another worker.
    expect((await p.decode(tileBytes(128))).row0).toBe(128);
    expect(workers).toHaveLength(1);
  });

  it("falls back when the worker never says it is ready (boot timeout)", async () => {
    vi.useFakeTimers();
    try {
      const { p } = pool({ silent: true }, 1, 2000);
      const job = p.decode(tileBytes(0));
      await vi.advanceTimersByTimeAsync(1999);
      expect(p.usingWorkers).toBe(true);
      await vi.advanceTimersByTimeAsync(1);
      expect((await job).row0).toBe(0);
      expect(p.usingWorkers).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("decodes on the main thread with no factory, and the default factory is null without Worker", async () => {
    expect(typeof Worker).toBe("undefined");
    expect(defaultTileWorkerFactory()).toBeNull();
    const p = new TileDecodePool(null);
    expect(p.usingWorkers).toBe(false);
    expect(isTileSoA(await p.decode(tileBytes(0)))).toBe(false);
  });

  it("destroy rejects what is waiting", async () => {
    const { p } = pool();
    const a = p.decode(tileBytes(0));
    const b = p.decode(tileBytes(64));
    p.destroy();
    await expect(a).rejects.toMatchObject({ name: "AbortError" });
    await expect(b).rejects.toMatchObject({ name: "AbortError" });
    await tick();
  });
});
