/**
 * Big Office files: open each of the big synthetic fixtures (`qa_fixture`) once from
 * the file tree and record what it costs. On the perf profile, first paint and interactive must
 * stay within `PERF_BUDGET`; on debug they are noted only. A step also fails when its file
 * does not open within OPEN_TIMEOUT_MS.
 *
 * Fixtures: `big-xlsx-10` (200k × 8), `big-xlsx-50` (1M × 8), `wide-styled-xlsx` (2,000 × 120,
 * every cell styled), `big-docx-300` (~300 pages), `big-pptx-200` (200 slides), `big-xls`
 * (BIFF8, ~5 MB) and `big-doc` (Word 97, ~2 MB). Each step generates its file into the
 * project (the project watcher puts it in the tree), opens it and records:
 *
 * - click → first paint and click → interactive: grid, the first painted frame and the first
 *   frame after a scroll sent at it (`measureOpen`); Word, page 1 painted and the first pages
 *   laid out (then the whole layout); slides, the deck layout painted and the current slide
 *   painted (then every thumbnail in view);
 * - the longest frame gap and the longest script task from the click;
 * - host memory (`qa_memory`) once the viewer is idle. A Word reading waits for the whole
 *   layout and `wordIdle()`: a `mem:collect` round trip during the background
 *   layout makes later typing lay out again on every key.
 *
 * Numbers go to `metrics.big.<kind>` and the step notes. The harness has no close path yet,
 * so every viewer stays open and memory readings accumulate over the run.
 */
import { invoke } from "@tauri-apps/api/core";
import { sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { fmtHostMemory, hostMemory, max, paintedWhen, r1, watch, type HostMemory } from "../officePerf";
import { idleGaps, measureOpen } from "../openPerf";
import { budgetCheck, isPerf, qaRun } from "../perfBudget";
import { wordIdle, wordView } from "../word";
import type { Scenario } from "../scenario";

const OPEN_TIMEOUT_MS = 120_000;
const PROJECT = "Big Office QA";

interface Ref<T> {
  value: T;
}

type Viewer = "grid" | "word" | "slides";

interface Fixture {
  kind: string;
  file: string;
  viewer: Viewer;
  what: string;
  /** A known gap tracked on the PERF board: the step is skipped with this note instead of failing. */
  known?: string;
}

const FIXTURES: Fixture[] = [
  { kind: "big-xlsx-10", file: "big/Long-200k.xlsx", viewer: "grid", what: "a 200,000 × 8 workbook (~10 MB)" },
  { kind: "wide-styled-xlsx", file: "big/Wide-styled.xlsx", viewer: "grid", what: "a 2,000 × 120 workbook, every cell styled" },
  { kind: "big-xls", file: "big/Legacy-big.xls", viewer: "grid", what: "a BIFF8 .xls of three 17,000-row sheets (~5 MB)" },
  { kind: "big-docx-300", file: "big/Report-300.docx", viewer: "word", what: "a ~300-page Word document" },
  { kind: "big-doc", file: "big/Legacy-big.doc", viewer: "word", what: "a Word 97 .doc of ~2 MB text with tables" },
  { kind: "big-pptx-200", file: "big/Deck-200.pptx", viewer: "slides", what: "a 200-slide deck" },
  {
    kind: "big-xlsx-50",
    file: "big/Long-1M.xlsx",
    viewer: "grid",
    what: "a 1,000,000 × 8 workbook (~50 MB)",
  },
];

/**
 * Budgets, perf profile only: click → first paint / interactive in ms. Each run opens a
 * file once, so a budget is the slowest of the measured runs + 25 %, rounded up to 5 (10 above
 * 1 s), not the median. Source: three runs without MallocSpaceEfficient (perf,
 * 06/12) and one more run, median [min–max]; another run had Wide-styled interactive at
 * 171 ms. The 200k sheet still includes the harness's ~4 s wait for the collapsed `big/` folder,
 * which is steady, so the budget holds anyway.
 */
export const PERF_BUDGET: Record<string, { firstPaintMs: number; interactiveMs: number }> = {
  "big-xlsx-10": { firstPaintMs: 6050, interactiveMs: 6120 }, // 4777 [4738–4840] / 4842 [4799–4890]
  "wide-styled-xlsx": { firstPaintMs: 140, interactiveMs: 225 }, // 101 [99–112] / 127 [119–180]
  "big-xls": { firstPaintMs: 825, interactiveMs: 880 }, // 654 [603–660] / 699 [650–704]
  "big-docx-300": { firstPaintMs: 105, interactiveMs: 100 }, // 78 [71–81] / 68 [66–79]
  "big-doc": { firstPaintMs: 190, interactiveMs: 170 }, // 143 [123–152] / 126 [108–135]
  "big-pptx-200": { firstPaintMs: 225, interactiveMs: 250 }, // 174 [160–180] / 186 [161–198]
  "big-xlsx-50": { firstPaintMs: 3080, interactiveMs: 3100 }, // 2407 [2291–2458] / 2472 [2349–2474]
};

interface Opened {
  firstPaintMs: number;
  interactiveMs: number;
  frameGapMax: number;
  taskMax: number;
  /** Viewer-specific extras (whole layout, thumbnails, ...). */
  extra: Record<string, number>;
}

interface SlideHook {
  el: HTMLElement;
  layout: Ref<{ slideCount: number } | null>;
  lists: Ref<Map<number, unknown>>;
  current: Ref<number>;
}

const wordViews = () => (window as unknown as { __ambaWordViewers?: unknown[] }).__ambaWordViewers ?? [];
const slideViews = () => (window as unknown as { __ambaSlideViewers?: SlideHook[] }).__ambaSlideViewers ?? [];
function slideView(): SlideHook {
  const v = [...slideViews()].reverse().find((x) => x.el?.isConnected);
  if (!v) throw new Error("no slide view mounted (dev hook __ambaSlideViewers missing)");
  return v;
}
const pagePainted = (page: number) => !!wordView().el.querySelector(`.wpv-page[data-page="${page}"] .word-page[data-painted="true"]`);

function thumbsInViewPainted(): boolean {
  const st = slideView().el.querySelector<HTMLElement>('[data-testid="slides-thumbs"]');
  if (!st || !st.querySelector(".sdv-thumb")) return false;
  const b = st.getBoundingClientRect();
  return !Array.from(st.querySelectorAll<HTMLElement>(".sdv-thumb")).some((t) => {
    const r = t.getBoundingClientRect();
    return r.bottom >= b.top && r.top <= b.bottom && !!t.querySelector('[data-painted="false"]');
  });
}

async function openGrid(f: Fixture): Promise<Opened> {
  const m = await measureOpen(() => openFromTree(f.file), OPEN_TIMEOUT_MS);
  return { firstPaintMs: m.firstFrameMs, interactiveMs: m.interactiveMs, frameGapMax: m.longestFrameGapMs, taskMax: m.longestTaskMs, extra: { scrollAfterFirstMs: m.scrollAfterFirstMs, gapsOver50: m.gapsOver50, gridPaintMs: m.firstPaintMs } };
}

async function openWord(f: Fixture): Promise<Opened> {
  const before = wordViews().length;
  const w = watch();
  const t0 = performance.now();
  try {
    await openFromTree(f.file);
    await waitFor(() => wordViews().length > before, "the new Word view", OPEN_TIMEOUT_MS);
    const layoutMs = await paintedWhen(() => !!wordView().layout.value, "the first pages laid out", t0, OPEN_TIMEOUT_MS);
    const firstPaintMs = await paintedWhen(() => pagePainted(0), "page 1 painted", t0, OPEN_TIMEOUT_MS);
    const wholeMs = await paintedWhen(() => !!wordView().layout.value && !wordView().layout.value!.partial, "the whole layout", t0, OPEN_TIMEOUT_MS);
    await sleep(300);
    const g = w.stop();
    return { firstPaintMs, interactiveMs: layoutMs, frameGapMax: max(g.frameGaps), taskMax: max(g.taskGaps), extra: { wholeLayoutMs: wholeMs, pages: wordView().layout.value?.pageCount ?? 0 } };
  } finally {
    w.stop();
  }
}

async function openSlides(f: Fixture): Promise<Opened> {
  const before = slideViews().length;
  const w = watch();
  const t0 = performance.now();
  try {
    await openFromTree(f.file);
    await waitFor(() => slideViews().length > before, "the new slide view", OPEN_TIMEOUT_MS);
    const layoutMs = await paintedWhen(() => !!slideView().layout.value, "the deck layout", t0, OPEN_TIMEOUT_MS);
    const slideMs = await paintedWhen(() => slideView().lists.value.has(slideView().current.value), "the current slide painted", t0, OPEN_TIMEOUT_MS);
    const thumbsMs = await paintedWhen(thumbsInViewPainted, "every thumbnail in view painted", t0, OPEN_TIMEOUT_MS);
    await sleep(300);
    const g = w.stop();
    return { firstPaintMs: layoutMs, interactiveMs: slideMs, frameGapMax: max(g.frameGaps), taskMax: max(g.taskGaps), extra: { thumbsInViewMs: thumbsMs, slides: slideView().layout.value?.slideCount ?? 0 } };
  } finally {
    w.stop();
  }
}

/** Waits until the viewer just opened has nothing left to do, before reading memory. */
async function viewerIdle(v: Viewer): Promise<void> {
  if (v === "word") {
    await waitFor(() => !!wordView().layout.value && !wordView().layout.value!.partial, "the whole layout", OPEN_TIMEOUT_MS);
    await wordIdle(30_000);
  } else if (v === "slides") {
    await waitFor(thumbsInViewPainted, "every thumbnail in view painted", 30_000);
  }
  // Let the last frames, decodes and cache trims land.
  await sleep(1500);
}

const fmt = (o: Opened) =>
  `first paint ${o.firstPaintMs} ms, interactive ${o.interactiveMs} ms; longest frame gap ${o.frameGapMax} ms, longest task ${o.taskMax} ms; ${Object.entries(o.extra)
    .map(([k, v]) => `${k} ${v}`)
    .join(", ")}`;

const scenario: Scenario = {
  ref: "office-big",
  title: "Big Office files: open each once and record first paint, interactive, freezes and memory",
  async run(h: Harness) {
    h.stepDeadlineMs = 360_000;
    const big: Record<string, unknown> = {};
    const metrics: Record<string, unknown> = { openTimeoutMs: OPEN_TIMEOUT_MS, big, budget: PERF_BUDGET, budgetEnforced: isPerf(), run: qaRun() };
    h.metrics = metrics;
    const p = await projectWith(h, PROJECT, []);

    await h.step("big-0", "Host memory idle", "With the empty project open and nothing loading, read the app's memory (phys_footprint and RSS of the core and the WebKit helpers, cache sizes) and the idle frame cadence.", async (s) => {
      await sleep(500);
      const idle = await idleGaps(1000);
      metrics.idle = idle;
      const m = await hostMemory();
      metrics.hostMemoryIdle = m;
      s.note(`idle: largest frame gap ${idle.frameMax} ms (median ${idle.frameMedian}), largest task gap ${idle.taskMax} ms`);
      s.note(`host memory idle: ${fmtHostMemory(m)}`);
    });

    for (const f of FIXTURES) {
      if (f.known) {
        h.skip(`big-${f.kind}`, `Open ${f.file}`, `Generate ${f.what} into the project and open it from the file tree.`, f.known);
        continue;
      }
      await h.step(`big-${f.kind}`, `Open ${f.file}`, `Generate ${f.what} into the project, open it from the file tree and record click → first paint, click → interactive, the longest frame gap and script task, then the host memory once the viewer is idle. On the perf profile first paint ≤ ${PERF_BUDGET[f.kind]?.firstPaintMs ?? "?"} ms and interactive ≤ ${PERF_BUDGET[f.kind]?.interactiveMs ?? "?"} ms (noted only on debug); the file opens within ${OPEN_TIMEOUT_MS / 1000} s.`, async (s: StepContext) => {
        const g0 = performance.now();
        try {
          await invoke("qa_fixture", { kind: f.kind, path: p.abs(f.file) });
        } catch (e) {
          big[f.kind] = { skipped: String(e) };
          s.note(`skipped: ${f.kind} could not be generated (${String(e)})`);
          return;
        }
        const genMs = r1(performance.now() - g0);
        s.note(`generated in ${genMs} ms`);
        // The watcher adds the file to the tree; let its sync settle before the click.
        await sleep(1000);
        let opened: Opened;
        try {
          opened = f.viewer === "grid" ? await openGrid(f) : f.viewer === "word" ? await openWord(f) : await openSlides(f);
        } catch (e) {
          big[f.kind] = { genMs, failed: String(e) };
          s.check(false, `${f.file} opens within ${OPEN_TIMEOUT_MS / 1000} s (${String(e)})`);
          await s.shot();
          return;
        }
        s.check(true, `${f.file} opened`);
        s.note(fmt(opened));
        const b = PERF_BUDGET[f.kind];
        if (b) {
          budgetCheck(s, isPerf(), opened.firstPaintMs <= b.firstPaintMs, `${f.kind}: click → first paint ${opened.firstPaintMs} ms ≤ ${b.firstPaintMs}`);
          budgetCheck(s, isPerf(), opened.interactiveMs <= b.interactiveMs, `${f.kind}: click → interactive ${opened.interactiveMs} ms ≤ ${b.interactiveMs}`);
        }
        await s.shot();
        await viewerIdle(f.viewer);
        const mem: HostMemory = await hostMemory();
        big[f.kind] = { genMs, ...opened, hostMemory: mem };
        s.note(`host memory with the viewer idle: ${fmtHostMemory(mem)}`);
      });
    }
  },
};

export default scenario;
