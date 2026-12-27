/**
 * Tile client for a canvas grid. Splits the sheet into fixed
 * tiles, loads the ones a viewport needs plus a prefetch around them, keeps an LRU of decoded
 * tiles, and drops requests that a newer viewport no longer needs: queued ones are never sent,
 * results of in-flight ones are discarded (a host's calls may not be abortable).
 *
 * The LRU is sized by a memory budget (`tileBudget.ts`), the prefetch looks
 * ahead in the direction and speed of the scroll, and `warm` loads a whole small sheet in the
 * background, one tile at a time and only while nothing the viewport needs is loading.
 */
import { BudgetLru } from "./budgetLru.js";
import { TILE_BUDGET_BYTES, TileMotion, estimateTileBytes, prefetchPlan, type TileBox } from "./tileBudget.js";
import { decodeTile, type Tile } from "./tileCodec.js";
import type { PerfRequest, PerfTile } from "./gridPerf.js";

export interface TileRequest {
  /** First sheet row and column (0-based) and the tile size. */
  row: number;
  col: number;
  rows: number;
  cols: number;
}

/** Inclusive, 0-based sheet coordinates. */
export interface Viewport {
  firstRow: number;
  lastRow: number;
  firstCol: number;
  lastCol: number;
}

export interface TileClientOptions {
  fetchTile: (req: TileRequest) => Promise<ArrayBuffer | Uint8Array>;
  tileRows?: number;
  tileCols?: number;
  /** Estimated bytes of decoded tiles kept (default `TILE_BUDGET_BYTES`). */
  budgetBytes?: number;
  /**
   * Cells in use beside those on screen (an open edit, a selection that may be copied): their
   * tiles, once loaded, are not evicted. Asked only when the cache is over its budget.
   */
  inUse?: () => Viewport[];
  /** Requests in flight at once. */
  concurrency?: number;
  /** Called after a tile requested by `setViewport` arrives (visible or prefetched). */
  onTile?: () => void;
  /** Excel's limits: no tile starts past them. */
  maxRows?: number;
  maxCols?: number;
  /** Called once for each tile this client decoded (a host's count of live objects). */
  onDecoded?: (tile: Tile) => void;
  /** Timing hooks (`gridPerf.ts`); leave out in production. */
  trace?: {
    tile(t: PerfTile): void;
    request(r: PerfRequest): void;
  };
}

export interface TileClient {
  /** Loads the viewport's tiles (and prefetches around it). Resolves with the visible tiles,
   * or null when a newer viewport replaced this one first. Several rectangles (frozen panes
   * and the scrolled pane) share one viewport. */
  setViewport(vp: Viewport | Viewport[]): Promise<Tile[] | null>;
  /** The tile holding a cell, loaded on demand outside the viewport (data edges, copy). */
  load(row: number, col: number): Promise<Tile>;
  /** Tile size, rows and columns. */
  readonly tileRows: number;
  readonly tileCols: number;
  /** The cached tile holding a cell, if loaded. */
  tileAt(row: number, col: number): Tile | undefined;
  /**
   * Loads these tiles (tile row, tile column) in the background, in order, one at a time while
   * no viewport tile is loading, until the cache's budget is nearly full. A new call replaces
   * the list; `clear` and `stopWarm` cancel it.
   */
  warm(order: Array<[number, number]>): void;
  stopWarm(): void;
  /** Drops every cached tile (the file changed). */
  clear(): void;
  stats(): { cached: number; bytes: number; inFlight: number; queued: number; sent: number; discarded: number; warmLeft: number };
}

// Numeric keys: tile columns stay below 2^16 (16,384 columns / tile width).
type Key = number;
const keyOf = (tr: number, tc: number): Key => tr * 65536 + tc;

export function createTileClient(opts: TileClientOptions): TileClient {
  const tileRows = opts.tileRows ?? 200;
  const tileCols = opts.tileCols ?? 30;
  const budget = opts.budgetBytes ?? TILE_BUDGET_BYTES;
  const concurrency = opts.concurrency ?? 4;
  const maxTr = Math.ceil((opts.maxRows ?? 1_048_576) / tileRows) - 1;
  const maxTc = Math.ceil((opts.maxCols ?? 16_384) / tileCols) - 1;

  const cache = new BudgetLru<Key, Tile>(budget);
  const motion = new TileMotion();
  /** Background warm-up: what is left to load, and its generation (`warm`/`stopWarm`). */
  let warmList: Array<[number, number]> = [];
  let warmGen = 0;
  let warmTimer: ReturnType<typeof setTimeout> | null = null;
  /** The warm-up stops once the cache holds this much, leaving room for the viewport. */
  const warmCap = budget * 0.85;
  /** Requests in flight, with the generation they were sent in. */
  const inFlight = new Map<Key, number>();
  let queue: Array<[number, number]> = [];
  let wanted = new Set<Key>();
  let visibleNow = new Set<Key>();
  const trace = opts.trace;
  const now = () => performance.now();
  let epoch = 0;
  /** Bumped by `clear`: answers to requests sent before it are dropped (old file). */
  let generation = 0;
  let sent = 0;
  let discarded = 0;
  const waiters: Array<{ keys: Key[]; epoch: number; resolve: (t: Tile[] | null) => void }> = [];

  function decode(bytes: ArrayBuffer | Uint8Array): Tile {
    const t = decodeTile(bytes);
    opts.onDecoded?.(t);
    return t;
  }

  /** Which tiles stay whatever the budget: those on screen and those in use. */
  function kept(): (k: Key) => boolean {
    let used: Viewport[] | null = null;
    return (k) => {
      if (visibleNow.has(k)) return true;
      used ??= opts.inUse?.() ?? [];
      const row = Math.floor(k / 65536) * tileRows;
      const col = (k % 65536) * tileCols;
      return used.some((u) => u.firstRow < row + tileRows && u.lastRow >= row && u.firstCol < col + tileCols && u.lastCol >= col);
    };
  }

  /** Stores a decoded tile as the most recent. */
  function store(k: Key, t: Tile) {
    cache.set(k, t, estimateTileBytes(t), kept());
  }

  function settle() {
    for (let i = waiters.length - 1; i >= 0; i--) {
      const w = waiters[i];
      if (w.epoch !== epoch) {
        waiters.splice(i, 1);
        w.resolve(null);
      } else if (w.keys.every((k) => cache.has(k))) {
        waiters.splice(i, 1);
        w.resolve(w.keys.map((k) => cache.get(k)!));
      }
    }
  }

  /** Sends one tile request; a warm-up request (`warmOf`: its generation) is kept even when no viewport wants it. */
  function send(tr: number, tc: number, warmOf: number | null) {
    const k = keyOf(tr, tc);
    const gen = generation;
    inFlight.set(k, gen);
    sent++;
    const done = () => {
      if (inFlight.get(k) === gen) inFlight.delete(k);
    };
    const sentAt = trace ? now() : 0;
    opts
      .fetchTile({ row: tr * tileRows, col: tc * tileCols, rows: tileRows, cols: tileCols })
      .then((bytes) => {
        done();
        const arrived = trace ? now() : 0;
        const keep = gen === generation && (wanted.has(k) || (warmOf !== null && warmOf === warmGen && cache.bytes < warmCap));
        if (keep) {
          store(k, decode(bytes));
          if (trace) trace.tile({ key: k, sent: sentAt, arrived, decoded: now(), bytes: bytes.byteLength, visible: visibleNow.has(k), dropped: false });
          if (wanted.has(k)) opts.onTile?.();
        } else {
          discarded++;
          if (trace) trace.tile({ key: k, sent: sentAt, arrived, decoded: arrived, bytes: bytes.byteLength, visible: false, dropped: true });
        }
      })
      .catch(() => {
        done();
        // A failed visible tile must not hang its viewport: give up on that viewport.
        if (wanted.has(k)) epoch++;
      })
      .finally(() => {
        settle();
        pump();
      });
  }

  function pump() {
    while (inFlight.size < concurrency && queue.length) {
      const [tr, tc] = queue.shift()!;
      const k = keyOf(tr, tc);
      if (cache.has(k) || inFlight.has(k)) continue;
      send(tr, tc, null);
    }
    if (!queue.length && !inFlight.size && warmList.length && !warmTimer) {
      // Idle priority: one warm tile per task, after the frame that may be waiting to paint.
      warmTimer = setTimeout(warmNext, 0);
    }
  }

  function warmNext() {
    warmTimer = null;
    // The viewport's own requests come first; their answers call `pump` again.
    if (queue.length || inFlight.size || loading.size) return;
    if (cache.bytes >= warmCap) {
      warmList = [];
      return;
    }
    while (warmList.length) {
      const [tr, tc] = warmList.shift()!;
      if (tr > maxTr || tc > maxTc || cache.has(keyOf(tr, tc))) continue;
      send(tr, tc, warmGen);
      return;
    }
  }

  function stopWarm() {
    warmGen++;
    warmList = [];
    if (warmTimer) clearTimeout(warmTimer);
    warmTimer = null;
  }

  function setViewport(input: Viewport | Viewport[]): Promise<Tile[] | null> {
    epoch++;
    const rects = Array.isArray(input) ? input : [input];
    const visibleKeys = new Set<Key>();
    const visible: Array<[number, number]> = [];
    const boxes: TileBox[] = [];
    for (const vp of rects) {
      const r0 = Math.max(0, Math.floor(vp.firstRow / tileRows));
      const r1 = Math.min(maxTr, Math.floor(Math.max(vp.firstRow, vp.lastRow) / tileRows));
      const c0 = Math.max(0, Math.floor(vp.firstCol / tileCols));
      const c1 = Math.min(maxTc, Math.floor(Math.max(vp.firstCol, vp.lastCol) / tileCols));
      boxes.push({ r0, r1, c0, c1 });
      for (let tr = r0; tr <= r1; tr++)
        for (let tc = c0; tc <= c1; tc++) {
          const k = keyOf(tr, tc);
          if (!visibleKeys.has(k)) (visibleKeys.add(k), visible.push([tr, tc]));
        }
    }
    // The scrolled pane comes first (`geometry.regions`): its motion steers the look-ahead.
    const lead = rects[0];
    const vel = lead ? motion.update(now(), lead.firstRow, lead.firstCol, tileRows, tileCols) : { rows: 0, cols: 0 };
    // The prefetch may fill half the budget, at the tiles' average size so far.
    const avg = cache.size ? cache.bytes / cache.size : 256 * 1024;
    const room = Math.max(4, Math.floor(budget / 2 / avg) - visible.length);
    const around = prefetchPlan(boxes, vel, { maxTr, maxTc }, room);
    const all = [...visible, ...around];
    wanted = new Set(all.map(([a, b]) => keyOf(a, b)));
    visibleNow = visibleKeys;
    // Stale queued requests are cancelled; visible tiles go first.
    queue = all.filter(([a, b]) => !cache.has(keyOf(a, b)) && !inFlight.has(keyOf(a, b)));
    if (trace) trace.request({ t: now(), visible: visible.length, queued: queue.length });
    for (const [a, b] of visible) cache.get(keyOf(a, b));
    const keys = visible.map(([a, b]) => keyOf(a, b));
    const done = new Promise<Tile[] | null>((resolve) => waiters.push({ keys, epoch, resolve }));
    settle();
    // What was on screen before may go now.
    cache.trim(kept());
    pump();
    return done;
  }

  const loading = new Map<Key, Promise<Tile>>();
  function load(row: number, col: number): Promise<Tile> {
    const tr = Math.floor(row / tileRows);
    const tc = Math.floor(col / tileCols);
    const k = keyOf(tr, tc);
    const hit = cache.get(k);
    if (hit) return Promise.resolve(hit);
    let p = loading.get(k);
    if (!p) {
      sent++;
      const gen = generation;
      p = opts
        .fetchTile({ row: tr * tileRows, col: tc * tileCols, rows: tileRows, cols: tileCols })
        .then((bytes) => {
          const t = cache.peek(k) ?? decode(bytes);
          if (gen === generation) store(k, t);
          return t;
        })
        .finally(() => loading.delete(k));
      loading.set(k, p);
    }
    return p;
  }

  return {
    tileRows,
    tileCols,
    load,
    setViewport,
    tileAt(row, col) {
      return cache.peek(keyOf(Math.floor(row / tileRows), Math.floor(col / tileCols)));
    },
    warm(order) {
      stopWarm();
      warmList = order.slice();
      pump();
    },
    stopWarm,
    clear() {
      generation++;
      stopWarm();
      motion.reset();
      cache.clear();
      loading.clear();
      inFlight.clear();
    },
    stats: () => ({ cached: cache.size, bytes: Math.round(cache.bytes), inFlight: inFlight.size, queued: queue.length, sent, discarded, warmLeft: warmList.length }),
  };
}
