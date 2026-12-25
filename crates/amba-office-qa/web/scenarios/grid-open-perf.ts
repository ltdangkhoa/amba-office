/**
 * Opening a large workbook in the canvas grid must not freeze the app. Four synthetic
 * workbooks (`qa_fixture`): a long sheet (20,000 × 15), a wide sheet (300 × 200), a BCTC-like
 * report (300 × 20) and the bloated report (`bloated-xlsx`). Each is opened REPS times, a fresh copy each
 * time (nothing cached in the WebView or the host), and measured from the click
 * (`app/openPerf.ts`): the longest frame gap and script task, the first painted frame, and the
 * first frame after a scroll sent the moment the sheet appears. Medians go to `metrics`
 * (run.mjs appends them to `trend.jsonl`). Host memory (`qa_memory`) is read idle before
 * the first open and after the budgeted opens (`metrics.hostMemory`; not budgeted). The harness
 * has no close path yet, so there is no reading after closing.
 */
import { openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { fmtHostMemory, hostMemory } from "../officePerf";
import { fmtOpen, idleGaps, measureOpen, medianOpen, type OpenMetrics } from "../openPerf";
import { sleep } from "../dom";
import type { Scenario } from "../scenario";

const REPS = 5;

interface Fixture {
  id: string;
  kind: string;
  file: string;
}

const FIXTURES: Fixture[] = [
  { id: "long", kind: "perf-long-xlsx", file: "open/Long.xlsx" },
  { id: "wide", kind: "perf-wide-xlsx", file: "open/Wide.xlsx" },
  { id: "bctc", kind: "perf-bctc-xlsx", file: "open/BCTC.xlsx" },
  { id: "bloated", kind: "bloated-xlsx", file: "open/Bloated.xlsx" },
];

const copyOf = (f: Fixture, i: number) => f.file.replace(/\.xlsx$/, `-${i}.xlsx`);

/**
 * Budgets (debug build, hidden window), on the medians of REPS opens. While the host parsed the whole workbook
 * into JSON on the app's main thread, the app drew no frame for 650–900 ms (20,000 rows) and 210–250 ms (300 × 200) while the host parsed
 * the whole workbook into JSON on the app's main thread. The freeze budget is relative to the
 * idle frame cadence (k × its largest idle gap + slack) under an absolute cap.
 */
export const BUDGET = {
  /** Longest gap between two frames while opening: ≤ min(cap, k × idle max gap + slack). */
  gapVsIdle: 2,
  gapSlackMs: 50,
  gapCapMs: 100,
  /** Longest script task while opening. */
  taskCapMs: 100,
  /** Click → first painted frame. */
  firstFrameMs: 2500,
  /** First frame → the frame after the first scroll (the sheet answers at once). */
  scrollAfterFirstMs: 120,
};

function check(s: StepContext, id: string, m: OpenMetrics, idleMax: number) {
  const gapLimit = Math.min(BUDGET.gapCapMs, BUDGET.gapVsIdle * idleMax + BUDGET.gapSlackMs);
  s.check(m.longestFrameGapMs <= gapLimit, `${id}: longest frame gap ${m.longestFrameGapMs} ms ≤ min(${BUDGET.gapCapMs}, ${BUDGET.gapVsIdle} × idle ${idleMax} + ${BUDGET.gapSlackMs}) = ${gapLimit}`);
  s.check(m.longestTaskMs <= BUDGET.taskCapMs, `${id}: longest script task ${m.longestTaskMs} ms ≤ ${BUDGET.taskCapMs}`);
  s.check(m.firstFrameMs > 0 && m.firstFrameMs <= BUDGET.firstFrameMs, `${id}: first frame ${m.firstFrameMs} ms ≤ ${BUDGET.firstFrameMs}`);
  s.check(m.scrollAfterFirstMs <= BUDGET.scrollAfterFirstMs, `${id}: first scroll moves ${m.scrollAfterFirstMs} ms after the first frame ≤ ${BUDGET.scrollAfterFirstMs}`);
}

const scenario: Scenario = {
  ref: "grid-open-perf",
  title: "Canvas grid open perf: frame gaps, first frame, first scroll",
  async run(h: Harness) {
    const metrics: Record<string, unknown> = { reps: REPS, budget: BUDGET };
    h.metrics = metrics;
    const files: Array<[string, string]> = [];
    for (const f of FIXTURES) for (let i = 1; i <= REPS + 1; i++) files.push([f.kind, copyOf(f, i)]);
    await projectWith(h, "Open QA", files);

    const hostMem: Record<string, unknown> = {};
    metrics.hostMemory = hostMem;
    let idleMax = 0;
    await h.step("gop-0", "Idle frames before opening", "Watch the app for 1 s with the project open and nothing loading: its largest frame gap is the noise floor the open budget is relative to.", async (s) => {
      await sleep(500);
      const idle = await idleGaps(1000);
      idleMax = idle.frameMax;
      metrics.idle = idle;
      s.note(`idle: largest frame gap ${idle.frameMax} ms (median ${idle.frameMedian}), largest task gap ${idle.taskMax} ms`);
      s.check(idle.frameMax < 100, `the idle app draws steadily (largest frame gap ${idle.frameMax} ms < 100)`);
      const m = await hostMemory();
      hostMem.idle = m;
      s.note(`host memory idle: ${fmtHostMemory(m)}`);
    });

    for (const f of FIXTURES) {
      await h.step(`gop-${f.id}`, `Open ${f.file} without freezing`, `Open ${REPS} fresh copies of ${f.file} from the file tree and scroll the moment the sheet appears; the medians of the longest frame gap and script task, the first frame and the first scroll stay within the budgets.`, async (s) => {
        const runs: OpenMetrics[] = [];
        for (let i = 1; i <= REPS; i++) {
          runs.push(await measureOpen(() => openFromTree(copyOf(f, i))));
          await sleep(400);
        }
        const med = medianOpen(runs);
        metrics[f.id] = { median: med, all: runs };
        s.note(`[median of ${REPS}] ${fmtOpen(med)}`);
        runs.forEach((r, i) => s.note(`[open ${i + 1}] ${fmtOpen(r)}`));
        await s.shot();
        check(s, f.id, med, idleMax);
      });
    }

    await h.step("gop-mem", "Host memory after the opens (not budgeted)", `Read the app's memory after the ${REPS} opens of each workbook: phys_footprint and RSS of the core and the WebKit helpers, and the cache sizes.`, async (s) => {
      const m = await hostMemory();
      hostMem.open = m;
      s.note(`host memory after ${REPS * FIXTURES.length} opens: ${fmtHostMemory(m)}`);
    });

    await h.step("gop-where", "Where the longest open task goes (not budgeted)", "Open one more fresh copy of each file with Vue's performance marks on and list the slowest component mounts and patches.", async (s) => {
      const app = (document.querySelector("#app") as unknown as { __vue_app__?: { config: { performance: boolean } } } | null)?.__vue_app__;
      if (!app) return s.note("no Vue app handle (production build?)");
      // Vue clears each measure right after making it: an observer keeps them.
      const seen: PerformanceEntry[] = [];
      const obs = new PerformanceObserver((l) => seen.push(...l.getEntries()));
      obs.observe({ type: "measure" });
      app.config.performance = true;
      try {
        for (const f of FIXTURES) {
          seen.length = 0;
          const m = await measureOpen(() => openFromTree(copyOf(f, REPS + 1)));
          const top = seen
            .filter((e) => /^<.*> (mount|patch|render|init)/.test(e.name))
            .sort((a, b) => b.duration - a.duration)
            .slice(0, 6)
            .map((e) => `${e.name} ${Math.round(e.duration)} ms`);
          s.note(`${f.id}: ${fmtOpen(m)} · slowest: ${top.join(", ")}`);
        }
      } finally {
        app.config.performance = false;
        obs.disconnect();
      }
    });
  },
};

export default scenario;
