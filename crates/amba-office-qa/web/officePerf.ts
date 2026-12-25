/**
 * Perf measuring for the Word and Slides viewers (`word-perf`, `slides-perf`): the time from an
 * input to the frame that shows it, frame intervals while a view scrolls, the host's timed spans
 * (`qa_spans`: layouts, page encodes, edit commands) and a memory readout.
 *
 * "Painted" is the end of the frame after the change: a `requestAnimationFrame` callback, then a
 * `setTimeout(0)` that runs once that frame's style, layout and paint work is done. The hidden
 * QA window may throttle its frames, so idle cadence is reported next to every number.
 */
import { invoke } from "@tauri-apps/api/core";
import { sleep, waitFor } from "./dom";
import { gaps, q, rafTicks, taskTicks } from "./openPerf";

export const r1 = (x: number) => Math.round(x * 10) / 10;
export const p95 = (xs: number[]) => r1(q(xs, 0.95));
export const median = (xs: number[]) => r1(q(xs, 0.5));
export const max = (xs: number[]) => r1(Math.max(0, ...xs));

/** Resolves when the next frame has been painted; returns that time. */
export function nextPaint(): Promise<number> {
  return new Promise((done) => requestAnimationFrame(() => setTimeout(() => done(performance.now()), 0)));
}

/** Runs `fire` (it sends one input) and returns the ms until the frame after it is painted. */
export async function inputToPaint(fire: () => void): Promise<number> {
  const t0 = performance.now();
  fire();
  return r1((await nextPaint()) - t0);
}

/** Waits (polling once a frame) until `ok`; returns the ms since `t0` at the painted frame after. */
export async function paintedWhen(ok: () => boolean, what: string, t0: number, timeout = 60_000): Promise<number> {
  await waitFor(() => ok(), what, timeout);
  return r1((await nextPaint()) - t0);
}

export interface Watch {
  /** Frame intervals and script-task gaps since start. */
  stop: () => { frameGaps: number[]; taskGaps: number[] };
}

/** Frame and script-task watchers from now on (the longest freeze and the longest task). */
export function watch(): Watch {
  const f = rafTicks();
  const k = taskTicks();
  return { stop: () => ({ frameGaps: gaps(f.stop()), taskGaps: gaps(k.stop()) }) };
}

export interface ScrollMetrics {
  frames: number;
  intervalP95: number;
  intervalMax: number;
  /** Frames where a page or slide in view had no picture yet (a blank sheet). */
  blankFrames: number;
  longestTask: number;
}

/**
 * Scrolls `el` by `step` px once per frame for `n` frames and records the frame intervals, the
 * longest script task and the frames where `blank()` says something in view is still unpainted.
 */
export async function scrollRun(el: HTMLElement, step: number, n: number, blank: () => boolean): Promise<ScrollMetrics> {
  const k = taskTicks();
  const ts: number[] = [];
  let blankFrames = 0;
  await new Promise<void>((done) => {
    let i = 0;
    const tick = (t: number) => {
      ts.push(t);
      if (blank()) blankFrames++;
      if (++i > n) return done();
      el.scrollTop += step;
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  const fg = gaps(ts);
  return { frames: n, intervalP95: p95(fg), intervalMax: max(fg), blankFrames, longestTask: max(gaps(k.stop())) };
}

/** Counts the frames from now on where `blank()` holds (a page or slide shown unpainted). */
export function blankFrames(blank: () => boolean): { stop: () => number } {
  let n = 0;
  let on = true;
  const tick = () => {
    if (!on) return;
    if (blank()) n++;
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  return {
    stop: () => {
      on = false;
      return n;
    },
  };
}

export const fmtScroll =(m: ScrollMetrics) => `${m.frames} frames: interval p95 ${m.intervalP95} ms, max ${m.intervalMax} ms; ${m.blankFrames} frames with a blank page in view; longest task ${m.longestTask} ms`;

export interface Span {
  name: string;
  us: number;
  bytes: number;
}

/** The host's timed spans since the last call (cleared). */
export const hostSpans = () => invoke<Span[]>("qa_spans");

/** Per span name: count, total and largest ms, largest bytes. */
export function spanSummary(spans: Span[]): Record<string, { n: number; totalMs: number; maxMs: number; maxBytes: number }> {
  const out: Record<string, { n: number; totalMs: number; maxMs: number; maxBytes: number }> = {};
  for (const s of spans) {
    const e = (out[s.name] ??= { n: 0, totalMs: 0, maxMs: 0, maxBytes: 0 });
    e.n++;
    e.totalMs = r1(e.totalMs + s.us / 1000);
    e.maxMs = Math.max(e.maxMs, r1(s.us / 1000));
    e.maxBytes = Math.max(e.maxBytes, s.bytes);
  }
  return out;
}

export const fmtSpans = (s: ReturnType<typeof spanSummary>) =>
  Object.entries(s)
    .map(([k, v]) => `${k} ×${v.n} total ${v.totalMs} ms (max ${v.maxMs} ms${v.maxBytes ? `, ${Math.round(v.maxBytes / 1024)} KB` : ""})`)
    .join("; ") || "none";

/** JS heap in MB when the engine reports it (WebKit does not), and the canvas backing stores. */
export function memory(root: ParentNode): { heapMb: number | null; canvases: number; canvasMb: number } {
  const m = (performance as unknown as { memory?: { usedJSHeapSize: number } }).memory;
  const canvases = Array.from(root.querySelectorAll("canvas"));
  const px = canvases.reduce((a, c) => a + c.width * c.height, 0);
  return { heapMb: m ? r1(m.usedJSHeapSize / 1048576) : null, canvases: canvases.length, canvasMb: r1((px * 4) / 1048576) };
}

/** The host's memory readout (`qa_memory`): MB to 1 decimal, counts as numbers, null when unknown. */
export interface HostMemory {
  rssCoreMb: number | null;
  footprintCoreMb: number | null;
  rssWebMb: number | null;
  footprintWebMb: number | null;
  webProcs: number | null;
  viewCache: number | null;
  docx: number | null;
  pptx: number | null;
  windows: number | null;
  previewEntries: number | null;
  previewMb: number | null;
  tilesMb: number | null;
  slidesBitmaps: number | null;
}

interface MemReport {
  rssCore: number | null;
  footprintCore: number | null;
  rssWeb: number | null;
  footprintWeb: number | null;
  webProcs: number | null;
  viewCache: number | null;
  docx: number | null;
  pptx: number | null;
  windows: number | null;
  previewEntries: number | null;
  previewBytes: number | null;
  tilesBytes: number | null;
  slidesBitmaps: number | null;
}

/**
 * The app's real memory as the host reads it: phys_footprint (what Activity Monitor shows) and
 * RSS of the Rust core and of its WebKit helpers, the Rust view caches and the webview's cache
 * counters. Every field is null when the command fails.
 */
export async function hostMemory(): Promise<HostMemory> {
  const m = await invoke<MemReport>("qa_memory").catch(() => null);
  const mb = (b: number | null | undefined) => (b == null ? null : r1(b / 1048576));
  const n = (v: number | null | undefined) => v ?? null;
  return {
    rssCoreMb: mb(m?.rssCore),
    footprintCoreMb: mb(m?.footprintCore),
    rssWebMb: mb(m?.rssWeb),
    footprintWebMb: mb(m?.footprintWeb),
    webProcs: n(m?.webProcs),
    viewCache: n(m?.viewCache),
    docx: n(m?.docx),
    pptx: n(m?.pptx),
    windows: n(m?.windows),
    previewEntries: n(m?.previewEntries),
    previewMb: mb(m?.previewBytes),
    tilesMb: mb(m?.tilesBytes),
    slidesBitmaps: n(m?.slidesBitmaps),
  };
}

export const fmtHostMemory = (m: HostMemory) =>
  `core ${m.footprintCoreMb ?? "?"} MB footprint (RSS ${m.rssCoreMb ?? "?"} MB), web ${m.footprintWebMb ?? "?"} MB footprint (RSS ${m.rssWebMb ?? "?"} MB, ${m.webProcs ?? "?"} procs); caches: view ${m.viewCache ?? "?"}, docx ${m.docx ?? "?"}, pptx ${m.pptx ?? "?"}; preview ${m.previewEntries ?? "?"}/${m.previewMb ?? "?"} MB, tiles ${m.tilesMb ?? "?"} MB, slides ${m.slidesBitmaps ?? "?"} bmp; ${m.windows ?? "?"} windows`;

/** Idle frame cadence (median and largest interval) over `ms`: the throttling floor. */
export async function cadence(ms = 1000): Promise<{ median: number; max: number }> {
  const f = rafTicks();
  await sleep(ms);
  const g = gaps(f.stop());
  return { median: median(g), max: max(g) };
}
