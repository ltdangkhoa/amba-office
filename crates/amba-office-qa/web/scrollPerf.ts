/**
 * Scroll perf measuring for the canvas grid: a recorder installed as
 * `window.__ambaGridPerf` (the grid reports scrolls, painted frames, tile requests and tile
 * answers to it in dev builds, `canvas/gridPerf.ts`), an independent rAF loop for the frame
 * cadence, long tasks where WebKit has them, and the host's own time per tile
 * (`qa_tile_timings`). `measure` runs one scroll and turns it into numbers.
 */
import { invoke } from "@tauri-apps/api/core";
import type { PerfFrame, PerfRequest, PerfTile } from "amba-office-render";
import { frames, sleep } from "./dom";
import { grid } from "./grid";

interface Recording {
  scrolls: number[];
  frames: PerfFrame[];
  tiles: PerfTile[];
  requests: PerfRequest[];
  raf: number[];
  longTasks: Array<{ start: number; ms: number }>;
  /** At each rAF start: how far the scroller's position runs ahead of the last painted frame (px). */
  drift: number[];
}

const rec: Recording = { scrolls: [], frames: [], tiles: [], requests: [], raf: [], longTasks: [], drift: [] };
let rafOn = false;
/** The painted position when a pass starts (before its first frame). */
let paintedAtStart = { left: 0, top: 0 };

export const longTaskSupported = () => typeof PerformanceObserver !== "undefined" && (PerformanceObserver.supportedEntryTypes ?? []).includes("longtask");

/** Turns the grid's raster probe on or off (`gridPerf.ts#rasterProbe`). */
export function rasterProbe(on: boolean) {
  const sink = (window as unknown as { __ambaGridPerf?: { rasterProbe?: boolean } }).__ambaGridPerf;
  if (sink) sink.rasterProbe = on;
}

/** Installs the recorder (idempotent). */
export function installRecorder() {
  const w = window as unknown as { __ambaGridPerf?: unknown; __qaLongTasks?: boolean };
  w.__ambaGridPerf = {
    scroll: (t: number) => rec.scrolls.push(t),
    frame: (f: PerfFrame) => rec.frames.push(f),
    tile: (t: PerfTile) => rec.tiles.push(t),
    request: (r: PerfRequest) => rec.requests.push(r),
  };
  if (longTaskSupported() && !w.__qaLongTasks) {
    w.__qaLongTasks = true;
    new PerformanceObserver((l) => {
      for (const e of l.getEntries()) rec.longTasks.push({ start: e.startTime, ms: e.duration });
    }).observe({ type: "longtask", buffered: false } as PerformanceObserverInit);
  }
}

function clear() {
  for (const k of Object.keys(rec) as Array<keyof Recording>) rec[k].length = 0;
}

function startRaf() {
  rafOn = true;
  const tick = (t: number) => {
    if (!rafOn) return;
    rec.raf.push(t);
    rec.drift.push(driftNow());
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

export const quantile = (xs: number[], p: number) => {
  if (!xs.length) return 0;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.floor(p * s.length))];
};
export const median = (xs: number[]) => quantile(xs, 0.5);
const max = (xs: number[]) => (xs.length ? Math.max(...xs) : 0);
const r1 = (x: number) => Math.round(x * 10) / 10;

/** rAF deltas over `n` idle frames: tells whether the hidden window's rAF is throttled. */
export async function idleCadence(n = 90): Promise<{ median: number; p95: number; max: number }> {
  clear();
  startRaf();
  await frames(n);
  rafOn = false;
  const d = deltas(rec.raf);
  return { median: r1(median(d)), p95: r1(quantile(d, 0.95)), max: r1(max(d)) };
}

/**
 * The distance between the scroller's position and the last painted frame,
 * read at the start of a frame before the grid paints. On WebKit's async scrolling path the
 * scrolling thread presents the scroller at its new position at this vsync while the canvas
 * still shows the last main-thread paint, so this is the drift the user sees between the
 * scrollbar (and the sticky stage) and the cells. A grid that owns the wheel moves the scroller
 * inside its own paint, so the two never differ.
 */
function driftNow(): number {
  const all = (window as unknown as { __ambaCanvasGrids?: unknown[] }).__ambaCanvasGrids;
  if (!all?.length) return 0;
  const g = grid();
  const z = g.zoom?.value ?? 1;
  const f = rec.frames[rec.frames.length - 1];
  const painted = f ? { left: f.left, top: f.top } : paintedAtStart;
  return Math.max(Math.abs(g.el.scrollLeft / z - painted.left), Math.abs(g.el.scrollTop / z - painted.top));
}

const deltas = (ts: number[]) => ts.slice(1).map((t, i) => t - ts[i]);

export interface PassMetrics {
  /** First scroll input → first painted frame at a new position (ms). */
  firstMovedMs: number;
  /** First scroll input → first frame at a new position with no placeholder tile. */
  firstCompleteMs: number;
  /** Last scroll input → the frame where every visible tile is painted. */
  settleMs: number;
  /** Work of the first moved frame: rAF start → end of its microtasks (paint + Vue). */
  firstFrameWorkMs: number;
  firstFramePaintMs: number;
  framesPainted: number;
  placeholderFrames: number;
  workMedian: number;
  workP95: number;
  workMax: number;
  paintMedian: number;
  paintP95: number;
  paintMax: number;
  /** Microtasks after the paint (Vue re-rendering the viewer for `view`), median and max. */
  afterPaintMedian: number;
  afterPaintMax: number;
  canvasResizes: number;
  /** rAF deltas > 20 ms in the first 500 ms and over the whole scroll. */
  dropped500: number;
  droppedAll: number;
  rafMedian: number;
  longTasks: number;
  longTaskMs: number;
  /** setViewport calls that queued tiles, tiles sent, of them visible ones. */
  requests: number;
  tilesSent: number;
  tilesVisible: number;
  tilesDropped: number;
  ipcMedian: number;
  ipcMax: number;
  decodeMedian: number;
  decodeMax: number;
  /** Host time per tile (µs → ms), from the Rust command. */
  hostMedian: number;
  hostMax: number;
  measureMisses: number;
  /** Raster probe passes only: time the canvas took to draw a frame (1-pixel read), median and max. */
  rasterMedian: number;
  rasterMax: number;
  /** Interval between painted frames while the view moves (ms), p50 and p95. */
  frameIntervalP50: number;
  frameIntervalP95: number;
  /** Scroller ahead of the painted frame at frame start (`driftNow`), px and frames of motion. */
  driftP50Px: number;
  driftP95Px: number;
  driftMaxPx: number;
  driftP95Frames: number;
  driftMaxFrames: number;
  /** Share of painted frames with a placeholder tile (%). */
  placeholderPct: number;
}

/**
 * Runs `drive` (it scrolls the grid) and measures it: waits until the grid painted every
 * visible tile at the final position and nothing is in flight, at most `timeout` ms.
 */
export async function measure(drive: () => Promise<void>, timeout = 8000): Promise<PassMetrics> {
  const g = grid();
  await invoke("qa_tile_timings").catch(() => []);
  clear();
  const start = { left: g.view.value.scrollLeft, top: g.view.value.scrollTop };
  paintedAtStart = start;
  const miss0 = (g.stats() as { measure?: { misses: number } | null }).measure?.misses ?? 0;
  startRaf();
  const t0 = performance.now();
  await drive();
  const tEnd = performance.now();
  const until = tEnd + timeout;
  while (performance.now() < until) {
    await sleep(50);
    const last = rec.frames[rec.frames.length - 1];
    const st = (g.stats() as { tiles?: { inFlight: number; queued: number } | null }).tiles;
    const idle = !st || (st.inFlight === 0 && st.queued === 0);
    if (last && last.t0 >= tEnd && last.missing === 0 && idle) break;
    if (last && last.missing === 0 && idle && rec.frames.every((f) => f.t0 < tEnd) && performance.now() - tEnd > 200) break;
  }
  await frames(2);
  rafOn = false;
  const host: Array<{ us: number }> = await invoke<Array<{ us: number }>>("qa_tile_timings").catch(() => []);

  const tInput = rec.scrolls.length ? Math.min(t0, rec.scrolls[0]) : t0;
  const moved = rec.frames.filter((f) => f.t0 >= t0 && (Math.abs(f.top - start.top) > 0.5 || Math.abs(f.left - start.left) > 0.5));
  const first = moved[0];
  const firstComplete = moved.find((f) => f.missing === 0);
  const lastFrame = rec.frames[rec.frames.length - 1];
  const settledAt = [...rec.frames].reverse().find((f, i, arr) => f.missing === 0 && (i === arr.length - 1 || arr[i + 1].missing > 0));
  const work = rec.frames.map((f) => (f.settled ?? f.t1) - f.t0);
  const paint = rec.frames.map((f) => f.paintMs);
  const after = rec.frames.map((f) => (f.settled ?? f.t1) - f.t1);
  const raf = deltas(rec.raf);
  let acc = rec.raf[0] ?? t0;
  const dropped500 = raf.filter((d) => {
    acc += d;
    return d > 20 && acc - t0 <= 500;
  }).length;
  const sent = rec.tiles;
  const kept = sent.filter((t) => !t.dropped);
  const lastMiss = lastFrame ? lastFrame.measureMisses : miss0;
  const raster = rec.frames.map((f) => f.rasterMs).filter((x): x is number => x !== undefined);
  const motion = movingFrames(rec.frames, start);
  const intervals = deltas(motion.map((f) => f.t0));
  // Drift samples from the first input to the last moved frame (idle frames before and after are not scrolling).
  const tLast = motion.length ? motion[motion.length - 1].t1 : tEnd;
  const inPass = rec.drift.map((d, i) => ({ d, t: rec.raf[i] })).filter((x) => x.t >= tInput && x.t <= tLast + 1);
  const drift = inPass.map((x) => x.d);
  // In frames: the lead over the motion of the frame painted next (1 = the scroller is a whole frame ahead).
  const driftFrames = inPass.map(({ d, t }) => {
    if (d < 0.5) return 0;
    const i = rec.frames.findIndex((f) => f.t0 >= t);
    if (i < 0) return 1;
    const prev = i ? rec.frames[i - 1] : start;
    const step = Math.max(Math.abs(rec.frames[i].top - prev.top), Math.abs(rec.frames[i].left - prev.left));
    return step >= 0.5 ? d / step : 1;
  });
  return {
    firstMovedMs: first ? r1(first.t1 - tInput) : -1,
    firstCompleteMs: firstComplete ? r1(firstComplete.t1 - tInput) : -1,
    settleMs: settledAt ? r1(Math.max(0, settledAt.t1 - tEnd)) : -1,
    firstFrameWorkMs: first ? r1((first.settled ?? first.t1) - first.t0) : -1,
    firstFramePaintMs: first ? r1(first.paintMs) : -1,
    framesPainted: rec.frames.length,
    placeholderFrames: rec.frames.filter((f) => f.missing > 0).length,
    workMedian: r1(median(work)),
    workP95: r1(quantile(work, 0.95)),
    workMax: r1(max(work)),
    paintMedian: r1(median(paint)),
    paintP95: r1(quantile(paint, 0.95)),
    paintMax: r1(max(paint)),
    afterPaintMedian: r1(median(after)),
    afterPaintMax: r1(max(after)),
    canvasResizes: rec.frames.filter((f) => f.canvasResized).length,
    dropped500,
    droppedAll: raf.filter((d) => d > 20).length,
    rafMedian: r1(median(raf)),
    longTasks: rec.longTasks.length,
    longTaskMs: r1(rec.longTasks.reduce((a, b) => a + b.ms, 0)),
    requests: rec.requests.filter((r) => r.queued > 0).length,
    tilesSent: sent.length,
    tilesVisible: sent.filter((t) => t.visible).length,
    tilesDropped: sent.filter((t) => t.dropped).length,
    ipcMedian: r1(median(sent.map((t) => t.arrived - t.sent))),
    ipcMax: r1(max(sent.map((t) => t.arrived - t.sent))),
    decodeMedian: r1(median(kept.map((t) => t.decoded - t.arrived))),
    decodeMax: r1(max(kept.map((t) => t.decoded - t.arrived))),
    hostMedian: r1(median(host.map((h) => h.us / 1000))),
    hostMax: r1(max(host.map((h) => h.us / 1000))),
    measureMisses: Math.max(0, lastMiss - miss0),
    rasterMedian: r1(median(raster)),
    rasterMax: r1(max(raster)),
    frameIntervalP50: r1(median(intervals)),
    frameIntervalP95: r1(quantile(intervals, 0.95)),
    driftP50Px: r1(median(drift)),
    driftP95Px: r1(quantile(drift, 0.95)),
    driftMaxPx: r1(max(drift)),
    driftP95Frames: r1(quantile(driftFrames, 0.95)),
    driftMaxFrames: r1(max(driftFrames)),
    placeholderPct: rec.frames.length ? r1((100 * rec.frames.filter((f) => f.missing > 0).length) / rec.frames.length) : 0,
  };
}

/** Painted frames from the first moved one to the last one whose position changed. */
function movingFrames(fs: PerfFrame[], start: { left: number; top: number }): PerfFrame[] {
  let prev = start;
  let first = -1;
  let last = -1;
  fs.forEach((f, i) => {
    if (Math.abs(f.top - prev.top) > 0.5 || Math.abs(f.left - prev.left) > 0.5) {
      if (first < 0) first = i;
      last = i;
    }
    prev = f;
  });
  return first < 0 ? [] : fs.slice(first, last + 1);
}

/** Per metric, the median over repeated passes. */
export function medianOf(runs: PassMetrics[]): PassMetrics {
  const out = {} as Record<string, number>;
  for (const k of Object.keys(runs[0]) as Array<keyof PassMetrics>) out[k] = r1(median(runs.map((r) => r[k])));
  return out as unknown as PassMetrics;
}

/**
 * One wheel step as a gesture delivers it. Synthetic wheels do not scroll, so when the grid
 * leaves the event to the browser (not `defaultPrevented`) the scroller's position is set the
 * way WebKit's scrolling thread would, ahead of the main thread's next paint; a grid that owns
 * the wheel takes the event and scrolls in its own frame.
 */
export function wheelStep(axis: "y" | "x", step: number, target?: Element) {
  const el = grid().el;
  const e = new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaX: axis === "x" ? step : 0, deltaY: axis === "y" ? step : 0, deltaMode: 0 });
  (target ?? el).dispatchEvent(e);
  if (e.defaultPrevented) return;
  if (axis === "y") el.scrollTop += step;
  else el.scrollLeft += step;
}

/** A trackpad fling: `steps` wheel steps 16 ms apart with decaying deltas (`wheelStep`). */
export async function fling(axis: "y" | "x", first: number, steps = 70, decay = 0.96) {
  let d = first;
  for (let i = 0; i < steps; i++) {
    wheelStep(axis, Math.max(1, Math.round(d)));
    d *= decay;
    await sleep(16);
  }
}

/**
 * A fast trackpad fling at `hz` (macOS sends 60–120 wheel events per second, not aligned with
 * the display): many small pixel deltas whose momentum decays, about `ms` long.
 */
export async function trackpadFling(axis: "y" | "x", first: number, hz = 120, ms = 1500, decay = 0.985) {
  const every = 1000 / hz;
  const t0 = performance.now();
  let d = first;
  for (let i = 0; performance.now() - t0 < ms; i++) {
    wheelStep(axis, Math.max(1, Math.round(d)));
    d = Math.max(1, d * decay);
    const next = t0 + (i + 1) * every;
    await sleep(Math.max(0, next - performance.now()));
  }
}

/** Scrolls back to (left, top) and waits until every visible tile is painted (not measured). */
export async function settleAt(left: number, top: number, timeout = 8000) {
  const g = grid();
  g.scrollTo?.(left, top);
  const until = performance.now() + timeout;
  clear();
  while (performance.now() < until) {
    await frames(2);
    g.flush();
    const last = rec.frames[rec.frames.length - 1];
    const st = (g.stats() as { tiles?: { inFlight: number; queued: number } | null }).tiles;
    if (last && last.missing === 0 && (!st || (st.inFlight === 0 && st.queued === 0))) break;
    await sleep(40);
  }
  await sleep(150);
}

export const fmt = (m: PassMetrics) =>
  `start→moved ${m.firstMovedMs} ms, →complete ${m.firstCompleteMs} ms, settle ${m.settleMs} ms; first frame ${m.firstFrameWorkMs} ms (paint ${m.firstFramePaintMs}); ` +
  `work med/p95/max ${m.workMedian}/${m.workP95}/${m.workMax} ms (paint ${m.paintMedian}/${m.paintP95}/${m.paintMax}, after-paint ${m.afterPaintMedian}/${m.afterPaintMax}); ` +
  `frames ${m.framesPainted} (${m.placeholderFrames} with placeholders, ${m.canvasResizes} resizes); raf med ${m.rafMedian} ms, dropped ${m.dropped500} in 500 ms / ${m.droppedAll}; ` +
  `frame interval p50/p95 ${m.frameIntervalP50}/${m.frameIntervalP95} ms; drift p50/p95/max ${m.driftP50Px}/${m.driftP95Px}/${m.driftMaxPx} px (p95 ${m.driftP95Frames}, max ${m.driftMaxFrames} frames); placeholders ${m.placeholderPct} %; ` +
  `long tasks ${m.longTasks} (${m.longTaskMs} ms); tiles: ${m.requests} requests, ${m.tilesSent} sent (${m.tilesVisible} visible, ${m.tilesDropped} dropped), ` +
  `ipc med/max ${m.ipcMedian}/${m.ipcMax} ms, decode ${m.decodeMedian}/${m.decodeMax} ms, host ${m.hostMedian}/${m.hostMax} ms; measure misses ${m.measureMisses}${m.rasterMax ? `; raster med/max ${m.rasterMedian}/${m.rasterMax} ms` : ""}`;
