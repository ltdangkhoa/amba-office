/**
 * The canvas grid's scroll perf against the real app. Four synthetic workbooks
 * (`qa_fixture`): a BCTC-like report (300 × 20, formats, merges), a long sheet (20,000 × 15),
 * a wide sheet (300 × 200) and the bloated report (`bloated-xlsx`) (70 % zoom, 7 frozen columns).
 *
 * Each file runs REPS rounds of: cold reset (tiles and measured widths dropped, as on open) →
 * vertical fling from A1 → horizontal fling → far jump → back to A1 → the same vertical fling
 * warm. Every pass reports its numbers (`scrollPerf.ts#fmt`) in the step note and the medians
 * over the rounds in the report's `metrics` (run.mjs appends them to `trend.jsonl`).
 *
 * The harness window is hidden; WebKit may throttle its rAF. Step gsp-0 measures the idle
 * cadence first; when it is throttled, cadence numbers (dropped frames) are reported but not
 * budgeted, and only the work and latency numbers are.
 */
import { frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { grid, zoomPicker } from "../grid";
import type { Harness, StepContext } from "../harness";
import { fling, trackpadFling, wheelStep, fmt, idleCadence, installRecorder, longTaskSupported, measure, medianOf, rasterProbe, settleAt, type PassMetrics } from "../scrollPerf";
import { budgetFor, budgetOk, qaRun } from "../perfBudget";
import type { Scenario } from "../scenario";

const REPS = 5;
const STEP_DEADLINE_MS = 90_000;
/** Idle watch with every tab open, and the largest frame gap it may show. */
const IDLE_MS = 10_000;
const IDLE_GAP_BUDGET_MS = 100;

interface Fixture {
  id: string;
  kind: string;
  file: string;
  /** The far jump's target cell (0-based). */
  jump: [row: number, col: number];
  /** First delta of the horizontal fling (px). */
  hFirst: number;
  /** Copies opened once each for the open-then-scroll pass (a first open happens once per file). */
  copies: number;
  /** Zoom (%) chosen after opening: 50 % paints four times the cells, like a large screen. */
  zoom?: number;
  /** Fast 120 Hz trackpad flings on this axis, first delta (px). */
  trackpad?: { axis: "y" | "x"; first: number };
}

const FIXTURES: Fixture[] = [
  { id: "bctc", kind: "perf-bctc-xlsx", file: "perf/BCTC.xlsx", jump: [260, 2], hFirst: 50, copies: REPS },
  { id: "long", kind: "perf-long-xlsx", file: "perf/Long.xlsx", jump: [15_000, 0], hFirst: 30, copies: REPS, trackpad: { axis: "y", first: 160 } },
  { id: "wide", kind: "perf-wide-xlsx", file: "perf/Wide.xlsx", jump: [200, 150], hFirst: 120, copies: REPS, trackpad: { axis: "x", first: 70 } },
  { id: "bloated", kind: "bloated-xlsx", file: "perf/Bloated.xlsx", jump: [500, 40], hFirst: 80, copies: 0 },
  { id: "bctc-big", kind: "perf-bctc-xlsx", file: "perf/BCTC-big.xlsx", jump: [260, 2], hFirst: 50, copies: 0, zoom: 50 },
];

const copyOf = (f: Fixture, i: number) => f.file.replace(/\.xlsx$/, `-open${i}.xlsx`);

/** The user's reaction time between seeing the sheet and starting to scroll. */
const REACT_MS = 250;

type PassName = "coldV" | "horizontal" | "jump" | "warmV";
const PASSES: PassName[] = ["coldV", "horizontal", "jump", "warmV"];

/**
 * Budgets (debug build, hidden window), checked on the medians over REPS rounds. Measured
 * medians: input → moved 5–16 ms (the next frame), first frame
 * work 1–3 ms, median frame work 1–2 ms, 0 placeholder frames and 0 dropped frames in flings,
 * far jump complete in 31–38 ms. Relative budgets compare passes of the same run; the absolute
 * ones leave 3–5× headroom so debug-build noise never fails them.
 */
export const BUDGET = {
  /** Scroll input → first frame at the new position: at most three frames. */
  firstMovedMs: 50,
  /** Work of that first frame (paint + the viewer's re-render): within one frame. */
  firstFrameWorkMs: 16,
  /** The first frame costs at most k × the pass's median frame + slack (no scroll-start spike). */
  firstVsMedian: 4,
  firstSlackMs: 6,
  /** Median work per frame during a fling. */
  workMedianMs: 8,
  /** A warm pass starts no slower than k × its cold pass + slack. */
  warmVsCold: 1.5,
  warmSlackMs: 6,
  /** Frames painted with placeholder tiles during a fling (prefetch keeps up). */
  flingPlaceholderFrames: 2,
  /** A far jump shows every visible tile within this. */
  jumpCompleteMs: 250,
  /** rAF gaps > 20 ms in the first 500 ms of a fling; checked only when the idle cadence is not throttled. */
  dropped500: 2,
  /** Frame interval p95 during a fling (perf only; null: not checked). Checked only when the cadence is valid. */
  flingIntervalP95Ms: null as number | null,
};

/**
 * Perf-profile overrides (the `perf` profile): the perf median + 25 %, rounded up. Source: three runs
 * without MallocSpaceEfficient ( medians over the five files' passes,
 * [min–max] of the run medians) and later runs for BCTC-big at 50 %. Left at the debug value:
 * first frame work (2–8 ms across runs, too wide), the warm/cold and first/median ratios.
 */
export const PERF_BUDGET: Partial<typeof BUDGET> = {
  firstMovedMs: 25, // 16–19 [15–20]: one frame
  workMedianMs: 5, // 1–3 [1–3]
  flingPlaceholderFrames: 0, // 0 [0–0]
  jumpCompleteMs: 25, // 16–18 [15–18]
  flingIntervalP95Ms: 45, // 33–35 [33–35]: the fling paints every other frame
};

/**
 * Budgets of the fast trackpad flings (120 Hz pixel deltas, `trackpadFling`).
 * Drift is the scroller's lead over the painted frame at frame start (`scrollPerf.ts#driftNow`).
 */
export const SMOOTH_BUDGET = {
  /** Interval between painted frames while the view moves, p95; checked only when the cadence is valid. */
  frameIntervalP95Ms: 20,
  /** The scroller never leads the cells by a frame of motion (p95 over the pass). */
  driftP95Frames: 0.5,
  /** Frames painted with a placeholder tile, after the sheet is warm. */
  warmPlaceholderPct: 1,
  /** Paint time per frame, p95. */
  paintP95Ms: 8,
};
/** Perf-profile overrides (same sources as `PERF_BUDGET`). Frame interval p95 stays 20 (measured 18 [18–18]). */
export const PERF_SMOOTH_BUDGET: Partial<typeof SMOOTH_BUDGET> = {
  paintP95Ms: 5, // 1–2 [1–2]
  warmPlaceholderPct: 0, // 0 [0–0]
};
const budget = () => budgetFor(BUDGET, PERF_BUDGET);
const smoothBudget = () => budgetFor(SMOOTH_BUDGET, PERF_SMOOTH_BUDGET);
const TP_REPS = 3;
/** Idle time after a cold fling (the background warm-up runs here). */
const WARM_IDLE_MS = 1500;

type TpPass = "tpCold" | "tpWarm";

/** A cold fast fling from A1, then, after an idle pause, a second one onward from where it stopped. */
async function trackpadRound(f: Fixture): Promise<Record<TpPass, PassMetrics>> {
  const tp = f.trackpad!;
  await settleAt(0, 0);
  grid().resetCold?.();
  await settleAt(0, 0);
  const tpCold = await measure(() => trackpadFling(tp.axis, tp.first));
  await sleep(WARM_IDLE_MS);
  const tpWarm = await measure(() => trackpadFling(tp.axis, tp.first));
  return { tpCold, tpWarm };
}

function checkSmooth(s: StepContext, label: string, x: PassMetrics, warm: boolean, cadenceValid: boolean) {
  const B = smoothBudget();
  if (cadenceValid) budgetOk(s, x.frameIntervalP95 <= B.frameIntervalP95Ms, `${label}: frame interval p95 ${x.frameIntervalP95} ms ≤ ${B.frameIntervalP95Ms}`);
  budgetOk(s, x.driftP95Frames <= B.driftP95Frames, `${label}: drift p95 ${x.driftP95Frames} frames (${x.driftP95Px} px) ≤ ${B.driftP95Frames}`);
  budgetOk(s, x.paintP95 <= B.paintP95Ms, `${label}: paint p95 ${x.paintP95} ms ≤ ${B.paintP95Ms}`);
  if (warm) budgetOk(s, x.placeholderPct <= B.warmPlaceholderPct, `${label}: ${x.placeholderPct} % frames with placeholders ≤ ${B.warmPlaceholderPct}`);
}

const mounted = () => ((window as unknown as { __ambaCanvasGrids?: unknown[] }).__ambaCanvasGrids ?? []).length;

async function openGrid(file: string) {
  const before = mounted();
  await openFromTree(file);
  await waitFor(() => mounted() > before, `a grid for ${file}`, 60_000);
  await waitFor(() => grid().geometry.value && grid().fileVersion(), `the layout of ${file}`, 120_000);
  await settleAt(0, 0, 20_000);
}

/**
 * Opens a copy never opened before, waits until its first screen is painted, then
 * REACT_MS, and flings down: the scroll start the user feels right after opening a file.
 */
async function openThenScroll(file: string): Promise<PassMetrics & { openMs: number }> {
  const before = mounted();
  const t0 = performance.now();
  await openFromTree(file);
  await waitFor(() => mounted() > before && grid().geometry.value && grid().fileVersion(), `the layout of ${file}`, 120_000);
  await waitFor(() => (grid().el.isConnected && (grid().stats() as { frames: number }).frames > 0 ? true : null), `the first frame of ${file}`, 30_000);
  const openMs = Math.round(performance.now() - t0);
  await sleep(REACT_MS);
  return { ...(await measure(() => fling("y", 150))), openMs };
}

async function round(f: Fixture): Promise<Record<PassName, PassMetrics>> {
  const g = grid();
  await settleAt(0, 0);
  g.resetCold?.();
  await settleAt(0, 0);
  const coldV = await measure(() => fling("y", 150));
  await settleAt(0, 0);
  const horizontal = await measure(() => fling("x", f.hFirst));
  await settleAt(0, 0);
  const jump = await measure(async () => {
    const geo = grid().geometry.value!;
    const v = grid().view.value;
    const to = geo.reveal(f.jump[0], f.jump[1], v);
    grid().el.scrollLeft = to.scrollLeft * (grid().zoom?.value ?? 1);
    grid().el.scrollTop = to.scrollTop * (grid().zoom?.value ?? 1);
    await sleep(16);
  });
  await settleAt(0, 0);
  const warmV = await measure(() => fling("y", 150));
  return { coldV, horizontal, jump, warmV };
}

/** Budgets every scroll pass shares (the first moved frame and the frame work). */
function checkPass(s: StepContext, label: string, x: PassMetrics, fling: boolean, cadenceValid: boolean) {
  const B = budget();
  budgetOk(s, x.firstMovedMs >= 0 && x.firstMovedMs <= B.firstMovedMs, `${label}: input → first moved frame ${x.firstMovedMs} ms ≤ ${B.firstMovedMs}`);
  budgetOk(s, x.firstFrameWorkMs <= B.firstFrameWorkMs, `${label}: first frame work ${x.firstFrameWorkMs} ms ≤ ${B.firstFrameWorkMs}`);
  if (!fling) return;
  const spike = B.firstVsMedian * x.workMedian + B.firstSlackMs;
  budgetOk(s, x.firstFrameWorkMs <= spike, `${label}: first frame ${x.firstFrameWorkMs} ms ≤ ${B.firstVsMedian} × median ${x.workMedian} + ${B.firstSlackMs}`);
  budgetOk(s, x.workMedian <= B.workMedianMs, `${label}: median frame work ${x.workMedian} ms ≤ ${B.workMedianMs}`);
  budgetOk(s, x.placeholderFrames <= B.flingPlaceholderFrames, `${label}: ${x.placeholderFrames} frames with placeholders ≤ ${B.flingPlaceholderFrames}`);
  if (cadenceValid) budgetOk(s, x.dropped500 <= B.dropped500, `${label}: ${x.dropped500} dropped frames in the first 500 ms ≤ ${B.dropped500}`);
  if (cadenceValid && B.flingIntervalP95Ms != null) budgetOk(s, x.frameIntervalP95 <= B.flingIntervalP95Ms, `${label}: frame interval p95 ${x.frameIntervalP95} ms ≤ ${B.flingIntervalP95Ms}`);
}

/** Checks the budgets on one file's medians. */
function checkBudgets(s: StepContext, id: string, m: Record<PassName, PassMetrics>, cadenceValid: boolean) {
  const B = budget();
  for (const p of PASSES) checkPass(s, `${id} ${p}`, m[p], p !== "jump", cadenceValid);
  budgetOk(s, m.jump.firstCompleteMs >= 0 && m.jump.firstCompleteMs <= B.jumpCompleteMs, `${id} jump: complete in ${m.jump.firstCompleteMs} ms ≤ ${B.jumpCompleteMs}`);
  const lim = m.coldV.firstFrameWorkMs * B.warmVsCold + B.warmSlackMs;
  budgetOk(s, m.warmV.firstFrameWorkMs <= lim, `${id}: warm first frame ${m.warmV.firstFrameWorkMs} ms ≤ ${B.warmVsCold} × cold ${m.coldV.firstFrameWorkMs} + ${B.warmSlackMs}`);
}

function chooseZoom(pct: number) {
  const sel = zoomPicker();
  if (!sel) throw new Error("no zoom picker");
  sel.value = String(pct);
  sel.dispatchEvent(new Event("change", { bubbles: true }));
}

const scenario: Scenario = {
  ref: "grid-scroll-perf",
  title: "Canvas grid scroll perf: scroll-start latency, frame work, tiles",
  async run(h: Harness) {
    const metrics: Record<string, unknown> = { reps: REPS, budget: budget(), smoothBudget: smoothBudget(), run: qaRun() };
    h.metrics = metrics;
    // A step takes 30–45 s; a stalled grid fails its step with a report, not a killed run.
    h.stepDeadlineMs = STEP_DEADLINE_MS;
    const files: Array<[string, string]> = [];
    for (const f of FIXTURES) {
      files.push([f.kind, f.file]);
      for (let i = 1; i <= f.copies; i++) files.push([f.kind, copyOf(f, i)]);
    }
    const p = await projectWith(h, "Perf QA", files);
    void p;
    installRecorder();

    await h.step("gsp-0", "Idle rAF cadence of the hidden window", "Measure the rAF delta over 90 idle frames: about 16.7 ms means cadence numbers are valid; more means the hidden window is throttled and only work and latency numbers count.", async (s) => {
      await frames(5);
      const c = await idleCadence(90);
      metrics.idleRaf = { ...c, longTaskSupported: longTaskSupported(), hidden: document.hidden, visibility: document.visibilityState };
      const throttled = c.median > 20;
      metrics.cadenceValid = !throttled;
      s.note(`idle rAF median ${c.median} ms, p95 ${c.p95}, max ${c.max}; ${throttled ? "THROTTLED: cadence needs a visible window" : "not throttled"}; longtask observer ${longTaskSupported() ? "supported" : "not supported"}; document.hidden=${document.hidden}`);
      s.check(c.median > 0, "rAF runs in the hidden window");
    });

    for (const f of FIXTURES) {
      await h.step(`gsp-${f.id}`, `Scroll perf: ${f.file}${f.zoom ? ` at ${f.zoom} %` : ""}`, `Open ${f.file}${f.zoom ? ` and zoom to ${f.zoom} % (four times the cells, like a large screen)` : ""}; ${REPS} rounds of cold vertical fling from A1, horizontal fling, far jump to R${f.jump[0] + 1}C${f.jump[1] + 1}, warm vertical fling; the medians stay within the budgets.`, async (s) => {
        const opens: Array<PassMetrics & { openMs: number }> = [];
        for (let i = 1; i <= f.copies; i++) opens.push(await openThenScroll(copyOf(f, i)));
        if (opens.length) {
          const om = medianOf(opens) as PassMetrics & { openMs: number };
          s.note(`[openV median of ${opens.length} first opens, fling ${REACT_MS} ms after the first frame; open ${om.openMs} ms] ${fmt(om)}`);
          s.note(`[openV first] open ${opens[0].openMs} ms; ${fmt(opens[0])}`);
          metrics[`${f.id}Open`] = { median: om, all: opens };
          checkPass(s, `${f.id} openV`, om, true, metrics.cadenceValid === true);
        }
        const t0 = performance.now();
        await openGrid(f.file);
        if (f.zoom) {
          chooseZoom(f.zoom);
          const want = f.zoom / 100;
          await waitFor(() => Math.abs((grid().zoom?.value ?? 1) - want) < 0.001, `zoom ${f.zoom} % on the grid in front`, 5000);
          await settleAt(0, 0);
        }
        s.note(`opened in ${Math.round(performance.now() - t0)} ms (zoom ${grid().zoom?.value ?? 1}, dpr ${window.devicePixelRatio}, view ${Math.round(grid().view.value.width)}×${Math.round(grid().view.value.height)})`);
        const blocking = ((window as unknown as { __qaBlockingListenersNow?: () => Array<{ type: string; target: string; passive?: boolean; shown: boolean; stack: string }> }).__qaBlockingListenersNow?.() ?? []).filter((b) => b.shown);
        metrics[`${f.id}BlockingListeners`] = blocking;
        s.note(`non-passive wheel/touch listeners on shown targets: ${blocking.length ? blocking.map((b) => `${b.type}@${b.target}${b.passive === false ? " (passive:false)" : ""}`).join(", ") : "none"}`);
        const rounds: Array<Record<PassName, PassMetrics>> = [];
        const roundMs: number[] = [];
        for (let i = 0; i < REPS; i++) {
          const r0 = performance.now();
          rounds.push(await round(f));
          roundMs.push(Math.round(performance.now() - r0));
        }
        s.note(`rounds took ${roundMs.join(" / ")} ms`);
        const med = Object.fromEntries(PASSES.map((pn) => [pn, medianOf(rounds.map((r) => r[pn]))])) as Record<PassName, PassMetrics>;
        metrics[f.id] = { median: med, first: rounds[0] };
        for (const pn of PASSES) s.note(`[${pn} median] ${fmt(med[pn])}`);
        s.note(`[coldV round 1] ${fmt(rounds[0].coldV)}`);
        // Not budgeted: a probe pass where every frame waits for its rasterization.
        await settleAt(0, 0);
        grid().resetCold?.();
        await settleAt(0, 0);
        rasterProbe(true);
        const raster = await measure(() => fling("y", 150));
        rasterProbe(false);
        metrics[`${f.id}Raster`] = raster;
        s.note(`[raster probe, cold fling] ${fmt(raster)}`);
        await s.shot();
        checkBudgets(s, f.id, med, metrics.cadenceValid === true);
      });
      const tp = f.trackpad;
      if (!tp) continue;
      await h.step(`gsp-tp-${f.id}`, `Fast trackpad flings: ${f.file}`, `${TP_REPS} rounds of a cold ${tp.axis === "y" ? "vertical" : "horizontal"} 120 Hz fling from A1 (first delta ${tp.first} px, momentum decay), ${WARM_IDLE_MS} ms idle, then the same fling onward; frame interval, drift between the scroller and the painted cells, paint time and placeholder frames stay within the budgets.`, async (s) => {
        const rounds: Array<Record<TpPass, PassMetrics>> = [];
        for (let i = 0; i < TP_REPS; i++) rounds.push(await trackpadRound(f));
        const med = { tpCold: medianOf(rounds.map((r) => r.tpCold)), tpWarm: medianOf(rounds.map((r) => r.tpWarm)) };
        metrics[`${f.id}Trackpad`] = { median: med, all: rounds };
        s.note(`[tpCold median] ${fmt(med.tpCold)}`);
        s.note(`[tpWarm median] ${fmt(med.tpWarm)}`);
        checkSmooth(s, `${f.id} tpCold`, med.tpCold, false, metrics.cadenceValid === true);
        checkSmooth(s, `${f.id} tpWarm`, med.tpWarm, true, metrics.cadenceValid === true);
      });
    }

    await h.step("gsp-axis", "A sideways swipe turns vertical at once", "On the last open sheet: a 120 Hz horizontal trackpad fling for 400 ms, then with no pause vertical deltas; the sheet moves down within 2 frames of the first vertical delta (no axis lock that holds the gesture sideways until its momentum ends), and a diagonal swipe moves both ways.", async (s) => {
      const g = grid();
      await settleAt(0, 0);
      const t0 = performance.now();
      while (performance.now() - t0 < 400) {
        wheelStep("x", 12);
        await sleep(8);
      }
      const top0 = g.el.scrollTop;
      const left0 = g.el.scrollLeft;
      wheelStep("y", 40);
      await frames(2);
      const movedDown = g.el.scrollTop - top0;
      s.note(`after 400 ms sideways: left ${left0} px; first vertical delta 40 px → down ${movedDown} px within 2 frames`);
      s.check(left0 > 0, `the horizontal fling moved the sheet sideways (${left0} px)`);
      s.check(movedDown > 0, `the vertical delta right after it moved the sheet down (${movedDown} px)`);
      await settleAt(0, 0);
      const e = new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaX: 30, deltaY: 30, deltaMode: 0 });
      g.el.dispatchEvent(e);
      await frames(2);
      s.note(`diagonal 30/30 → left ${g.el.scrollLeft}, top ${g.el.scrollTop}`);
      s.check(g.el.scrollLeft > 0 && g.el.scrollTop > 0, "a diagonal swipe moves both ways");
      // Leave the sheet painted and its tile loads done, so gsp-idle measures idle frames.
      await settleAt(0, 0);
      await sleep(1000);
    });

    await h.step("gsp-idle", "Main thread idle with many sheets open", `With every file above open in its tab, watch ${IDLE_MS / 1000} s of idle frames: no frame gap over ${IDLE_GAP_BUDGET_MS} ms (a busy main thread when a gesture starts delays its first frame).`, async (s) => {
      const c = await idleCadence(Math.round(IDLE_MS / 16.7));
      const jank = (window as unknown as { __AMBA_JANK__?: { records: readonly unknown[] } }).__AMBA_JANK__?.records ?? [];
      metrics.idleWithTabs = { ...c, jankRecords: jank.length };
      s.note(`idle rAF with ${mounted()} grids mounted: median ${c.median} ms, p95 ${c.p95}, max ${c.max}; jank monitor records (gaps > 100 ms, whole run): ${jank.length}`);
      budgetOk(s, c.max <= IDLE_GAP_BUDGET_MS, `largest idle frame gap ${c.max} ms ≤ ${IDLE_GAP_BUDGET_MS}`);
    });
  },
};

export default scenario;
