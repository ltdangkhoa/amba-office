/**
 * Open perf measuring for the canvas grid: how long the app stops drawing at a time
 * while a workbook opens, when its first screen is painted, and when the first scroll after
 * that moves the sheet.
 *
 * Two watchers run from the click: a rAF loop (the largest gap between two frames is the
 * longest freeze the user sees: a long script, or the app's main thread busy in a synchronous
 * host command, which stops the WebView's frames while its scripts still run) and a
 * `setTimeout(0)` heartbeat (the largest gap is the longest script task alone). Grid frames
 * come from the grid's perf sink (`canvas/gridPerf.ts`, dev builds).
 */
import type { PerfFrame } from "amba-office-render";
import { sleep, waitFor } from "./dom";
import { grid } from "./grid";

export interface OpenMetrics {
  /** Click → first painted frame of the new grid (ms). */
  firstFrameMs: number;
  /** Click → first painted frame at a scrolled position; the scroll is sent at the first frame. */
  interactiveMs: number;
  /** First frame → that moved frame. */
  scrollAfterFirstMs: number;
  /** Longest gap between two frames from the click until the moved frame (+ 300 ms). */
  longestFrameGapMs: number;
  /** Frame gaps over 50 ms in that window, and their sum. */
  gapsOver50: number;
  gapOver50Ms: number;
  /** Longest gap of the script heartbeat in that window (the longest task). */
  longestTaskMs: number;
  /** When that task ended (ms after the click): places it before or after the first frame. */
  longestTaskEndMs: number;
  /** Paint time of the grid's first frame. */
  firstPaintMs: number;
}

const r1 = (x: number) => Math.round(x * 10) / 10;

type Ticks = { stop: () => number[] };

export function rafTicks(): Ticks {
  const ts: number[] = [performance.now()];
  let on = true;
  const tick = (t: number) => {
    if (!on) return;
    ts.push(t);
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  return {
    stop: () => {
      on = false;
      ts.push(performance.now());
      return ts;
    },
  };
}

export function taskTicks(): Ticks {
  const ts: number[] = [performance.now()];
  let on = true;
  const beat = () => {
    if (!on) return;
    ts.push(performance.now());
    setTimeout(beat, 0);
  };
  setTimeout(beat, 0);
  return {
    stop: () => {
      on = false;
      ts.push(performance.now());
      return ts;
    },
  };
}

export function gaps(ts: number[]): number[] {
  const sorted = [...ts].sort((a, b) => a - b);
  return sorted.slice(1).map((t, i) => t - sorted[i]);
}

export function q(xs: number[], p: number): number {
  if (!xs.length) return 0;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.floor(p * s.length))];
}

/** Largest frame and task gaps of an idle app over `ms` (the noise floor). */
export async function idleGaps(ms = 1000): Promise<{ frameMax: number; frameMedian: number; taskMax: number }> {
  const f = rafTicks();
  const k = taskTicks();
  await sleep(ms);
  const fg = gaps(f.stop());
  const kg = gaps(k.stop());
  return { frameMax: r1(Math.max(0, ...fg)), frameMedian: r1(q(fg, 0.5)), taskMax: r1(Math.max(0, ...kg)) };
}

const grids = () => (window as unknown as { __ambaCanvasGrids?: unknown[] }).__ambaCanvasGrids ?? [];

/**
 * Runs `open` (it clicks a file never opened before) and measures it. The watchers and the
 * frame sink are installed before the click; the scroll goes in on the grid's first frame.
 */
export async function measureOpen(open: () => Promise<void>, timeout = 120_000): Promise<OpenMetrics> {
  const w = window as unknown as { __ambaGridPerf?: Record<string, unknown> };
  const prevSink = w.__ambaGridPerf;
  const painted: PerfFrame[] = [];
  w.__ambaGridPerf = { frame: (f: PerfFrame) => painted.push(f) };
  const before = grids().length;
  const frameWatch = rafTicks();
  const taskWatch = taskTicks();
  const t0 = performance.now();
  try {
    await open();
    await waitFor(() => grids().length > before && painted.length > 0, "the first frame of the new grid", timeout);
    const first = painted[0];
    const g = grid();
    const top0 = g.view.value.scrollTop;
    // The grid owns the wheel; the scroller is moved here only when it does not.
    const wheel = new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaY: 120, deltaMode: 0 });
    g.el.dispatchEvent(wheel);
    if (!wheel.defaultPrevented) g.el.scrollTop += 120;
    const moved = await waitFor(() => painted.find((f) => f.t0 >= first.t1 && Math.abs(f.top - top0) > 0.5) ?? null, "a frame after the first scroll", 30_000);
    await sleep(300);
    const fg = gaps(frameWatch.stop());
    const kts = [...taskWatch.stop()].sort((a, b) => a - b);
    const kg = gaps(kts);
    const big = fg.filter((x) => x > 50);
    const longestTask = Math.max(0, ...kg);
    const at = kg.indexOf(longestTask);
    return {
      firstFrameMs: r1(first.t1 - t0),
      interactiveMs: r1(moved.t1 - t0),
      scrollAfterFirstMs: r1(moved.t1 - first.t1),
      longestFrameGapMs: r1(Math.max(0, ...fg)),
      gapsOver50: big.length,
      gapOver50Ms: r1(big.reduce((a, b) => a + b, 0)),
      longestTaskMs: r1(longestTask),
      longestTaskEndMs: at >= 0 ? r1(kts[at + 1] - t0) : -1,
      firstPaintMs: r1(first.paintMs),
    };
  } finally {
    frameWatch.stop();
    taskWatch.stop();
    w.__ambaGridPerf = prevSink;
  }
}

/** Per metric, the median over repeated opens. */
export function medianOpen(runs: OpenMetrics[]): OpenMetrics {
  const out = {} as Record<string, number>;
  for (const k of Object.keys(runs[0]) as Array<keyof OpenMetrics>) out[k] = r1(q(runs.map((r) => r[k]), 0.5));
  return out as unknown as OpenMetrics;
}

export const fmtOpen = (m: OpenMetrics) =>
  `first frame ${m.firstFrameMs} ms, interactive ${m.interactiveMs} ms (scroll +${m.scrollAfterFirstMs} ms); longest frame gap ${m.longestFrameGapMs} ms, ` +
  `${m.gapsOver50} gaps > 50 ms (${m.gapOver50Ms} ms); longest task ${m.longestTaskMs} ms (ending at +${m.longestTaskEndMs} ms); first paint ${m.firstPaintMs} ms`;
