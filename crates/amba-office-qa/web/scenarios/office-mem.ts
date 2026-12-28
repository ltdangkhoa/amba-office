/**
 * Memory given back on close: does the app return memory when Office files are closed, and
 * does it grow across rounds? A closed preview must
 * drop the runtime's workbook / Word layout / drawn deck and the WebView's canvases, bitmaps
 * and dev hooks.
 *
 * The five fixtures (`big-xlsx-10`, `big-docx-300`, `big-pptx-200`, `big-xls`, `big-doc`)
 * are generated once into one project. Step 0 reads the host memory (`qa_memory`) idle. Each of
 * rounds 1 to 3 then opens the five files from the file tree one by one, waits until each viewer
 * is idle (Word: the whole layout and `wordIdle()`), scrolls it a little (grid ~2
 * screens, Word ~10 pages, slides ~10 thumbnails), reads the memory, closes all five with the
 * tab's close button (`closeFile`), waits 10 s and reads `afterClose[round]`.
 *
 * Step 0 also exports the small `deck-pptx` to `Deck.pdf` (before the idle
 * reading); each round opens that PDF after the five files and closes it with them. After the
 * close, `holdersAfterCollect()` forces a collection and every live-object count (viewers, their
 * documents, layouts, tiles; `__ambaMemStats` `live.*`) and cache entry must be 0, on every
 * build. The web footprint after close (read before that collection, whose own garbage it
 * would count) is held to `idle + webAfterCloseSlackMb`, and round 3 to `webGrowthMb` above
 * round 1 (noted only off the perf profile, like the core budgets).
 *
 * Metrics: `metrics.mem = { idle, perFile[round][kind], afterClose[round], holders[round], afterCollect[round] }`; `perFile` holds the
 * higher of the readings after open and after scroll. Budgets (`MEM_BUDGET`) apply to the
 * core footprint on the perf profile with `MallocSpaceEfficient=1`, which run.mjs sets for this
 * scenario on macOS (the shipped app's setting). On debug, or with `--env MallocSpaceEfficient=`
 * `--env AMBA_NO_MALLOC_REEXEC=1` (A/B without it), the same checks are only noted, never failed.
 */
import { invoke } from "@tauri-apps/api/core";
import { byTestId, click, frames, sleep, waitFor } from "../dom";
import { closeAll, closeFile, openFromTree, projectWith } from "../files";
import { grid } from "../grid";
import type { Harness, StepContext } from "../harness";
import { fmtHolders, holdersAfterCollect } from "../liveObjects";
import { fmtHostMemory, hostMemory, r1, type HostMemory } from "../officePerf";
import { budgetCheck, qaRun } from "../perfBudget";
import { stripShows, viewTestId, viewer } from "../slides";
import { wordIdle, wordView } from "../word";
import type { Scenario } from "../scenario";

const TIMEOUT_MS = 120_000;
const ROUNDS = 3;
const SETTLE_AFTER_CLOSE_MS = 10_000;
const PROJECT = "Office Memory QA";
const DECK = "mem/Deck.pptx";
const PDF = "Deck.pdf"; // the slide view exports into the project root

/**
 * Budgets, core phys_footprint in MB, perf profile with `MallocSpaceEfficient=1`.
 * Source: three runs with it (perf, 06/12):
 * idle 33 [33–103]; after close 43 / 43 / 43 [43–45] on every round; peak per type in round 1
 * (medians; files stay open within a round, so each peak includes the files opened before it).
 */
export const MEM_BUDGET = {
  /** After close, each round: ≤ idle × (1 + pct / 100) + slack. Measured idle + 10 MB; the slack is an allowance. */
  afterCloseIdlePct: 10,
  afterCloseSlackMb: 60,
  /** After close, round 3 − round 2: measured +0.1 [0–2]; allowance for noise. */
  growthR2R3Mb: 25,
  /** Web footprint after close: <= idle + this (debug measured +63 to +94). */
  webAfterCloseSlackMb: 100,
  /** Web footprint after close, round 3 - round 1 (debug measured -31 to -86). */
  webGrowthMb: 40,
  /** Peak per file type in any round: measured round-1 median + 25 %, rounded up to 5 MB. */
  peakMb: {
    "big-xlsx-10": 130, // 101 [99–101]
    "big-docx-300": 205, // 161 [157–162]
    "big-pptx-200": 205, // 163 [159–163]
    "big-xls": 210, // 168 [165–168]
    "big-doc": 300, // 237 [225–239]
  } as Record<string, number>,
};

/**
 * Budgets fail the step only on the build and allocator they were measured on. Without the
 * variable the app restarts itself with it unless `AMBA_NO_MALLOC_REEXEC=1`.
 */
function memEnforced(): boolean {
  const r = qaRun();
  const efficient = r.env.MallocSpaceEfficient === "1" || (!r.env.MallocSpaceEfficient && r.env.AMBA_NO_MALLOC_REEXEC !== "1");
  return r.profile === "perf" && efficient;
}

type Viewer = "grid" | "word" | "slides";

interface Fixture {
  kind: string;
  file: string;
  viewer: Viewer;
}

const FIXTURES: Fixture[] = [
  { kind: "big-xlsx-10", file: "big/Long-200k.xlsx", viewer: "grid" },
  { kind: "big-docx-300", file: "big/Report-300.docx", viewer: "word" },
  { kind: "big-pptx-200", file: "big/Deck-200.pptx", viewer: "slides" },
  { kind: "big-xls", file: "big/Legacy-big.xls", viewer: "grid" },
  { kind: "big-doc", file: "big/Legacy-big.doc", viewer: "word" },
];

interface Ref<T> {
  value: T;
}

interface SlideHook {
  el: HTMLElement;
  layout: Ref<{ slideCount: number } | null>;
  lists: Ref<Map<number, unknown>>;
  current: Ref<number>;
}

type Hooked = { el?: HTMLElement };
const hooks = (name: string) => (window as unknown as Record<string, Hooked[] | undefined>)[name] ?? [];
const live = (name: string) => hooks(name).filter((x) => x.el?.isConnected).length;
const slideView = (): SlideHook => {
  const v = [...(hooks("__ambaSlideViewers") as SlideHook[])].reverse().find((x) => x.el?.isConnected);
  if (!v) throw new Error("no slide view mounted (dev hook __ambaSlideViewers missing)");
  return v;
};

function thumbsInViewPainted(): boolean {
  const st = slideView().el.querySelector<HTMLElement>('[data-testid="slides-thumbs"]');
  if (!st || !st.querySelector(".sdv-thumb")) return false;
  const b = st.getBoundingClientRect();
  return !Array.from(st.querySelectorAll<HTMLElement>(".sdv-thumb")).some((t) => {
    const r = t.getBoundingClientRect();
    return r.bottom >= b.top && r.top <= b.bottom && !!t.querySelector('[data-painted="false"]');
  });
}

/** Opens `f` from the tree and waits until its viewer has nothing left to do. */
async function openIdle(f: Fixture): Promise<void> {
  const hook = f.viewer === "grid" ? "__ambaCanvasGrids" : f.viewer === "word" ? "__ambaWordViewers" : "__ambaSlideViewers";
  const before = hooks(hook).length;
  await openFromTree(f.file);
  await waitFor(() => hooks(hook).length > before, `the new ${f.viewer} view`, TIMEOUT_MS);
  if (f.viewer === "grid") {
    await waitFor(() => !!grid().geometry.value, "the sheet's geometry", TIMEOUT_MS);
  } else if (f.viewer === "word") {
    await waitFor(() => !!wordView().layout.value && !wordView().layout.value!.partial, "the whole layout", TIMEOUT_MS);
    await waitFor(() => !!wordView().el.querySelector('.wpv-page[data-page="0"] .word-page[data-painted="true"]'), "page 1 painted", TIMEOUT_MS);
    await wordIdle(30_000);
  } else {
    await waitFor(() => !!slideView().layout.value && slideView().lists.value.has(slideView().current.value), "the current slide painted", TIMEOUT_MS);
    await waitFor(thumbsInViewPainted, "every thumbnail in view painted", 30_000);
  }
  await sleep(1500);
}

/** Scrolls the viewer in front a little: grid ~2 screens, Word ~10 pages, slides ~10 thumbnails. */
async function scrollSome(f: Fixture): Promise<string> {
  if (f.viewer === "grid") {
    const g = grid();
    const h = g.el.clientHeight || 600;
    for (let i = 1; i <= 8; i++) {
      g.scrollTo?.(0, (h * 2 * i) / 8);
      await frames(2);
    }
    await sleep(1000);
    return `grid scrolled to ${Math.round(g.view.value.scrollTop)} px`;
  }
  if (f.viewer === "word") {
    const v = wordView();
    const body = byTestId("word-pages-body", v.el);
    if (!body) throw new Error("no Word page body");
    const target = v.tops.value[Math.min(10, v.tops.value.length - 1)] ?? body.clientHeight * 10;
    for (let i = 1; i <= 10; i++) {
      body.scrollTop = (target * i) / 10;
      await frames(2);
    }
    await sleep(1500);
    await wordIdle(30_000);
    return `Word scrolled to ${Math.round(body.scrollTop)} px (page 10 at ${Math.round(target)} px)`;
  }
  const st = slideView().el.querySelector<HTMLElement>('[data-testid="slides-thumbs"]');
  if (!st) throw new Error("no thumbnail strip");
  const thumb = st.querySelector<HTMLElement>(".sdv-thumb");
  const target = (thumb?.offsetHeight ? thumb.offsetHeight + 8 : 120) * 10;
  for (let i = 1; i <= 10; i++) {
    st.scrollTop = (target * i) / 10;
    await frames(2);
  }
  await waitFor(thumbsInViewPainted, "every thumbnail in view painted after the scroll", 30_000).catch(() => {});
  await sleep(1000);
  return `strip scrolled to ${Math.round(st.scrollTop)} px`;
}

/** Exports the small deck to PDF once, then closes the deck (a PDF in every round). */
async function exportPdf(): Promise<void> {
  await openFromTree(DECK);
  await waitFor(() => viewer()?.querySelector('[data-testid="slides-indicator"]'), `${DECK} open`, TIMEOUT_MS);
  await stripShows(6, 30_000);
  click(await viewTestId("slides-export-pdf"));
  await waitFor(() => (document.querySelector('[data-testid="preview-export-notice"]')?.textContent ?? "").includes(PDF), `${PDF} written`, 60_000);
  await sleep(1500);
  await closeFile(DECK, TIMEOUT_MS);
}

/** Opens the PDF and waits for page 1 drawn with its text layer. */
async function openPdfIdle(): Promise<void> {
  await openFromTree(PDF);
  await waitFor(() => document.querySelector('.pdf-document-viewer .pdf-page[data-page-number="1"] .text-layer-body .endOfContent'), "PDF page 1 with its text layer", TIMEOUT_MS);
  await sleep(1500);
}

/** The higher of two readings, field by field. */
function peak(a: HostMemory, b: HostMemory): HostMemory {
  const out = { ...a } as Record<string, number | null>;
  for (const [k, v] of Object.entries(b) as Array<[string, number | null]>) {
    const cur = out[k];
    out[k] = cur == null ? v : v == null ? cur : Math.max(cur, v);
  }
  return out as unknown as HostMemory;
}

const diff = (a: number | null, b: number | null) => (a == null || b == null ? null : r1(a - b));
const signed = (x: number | null) => (x == null ? "?" : `${x >= 0 ? "+" : ""}${x}`);

const scenario: Scenario = {
  ref: "office-mem",
  title: "Office memory: open five big files, scroll, close them, three rounds; memory given back and growth",
  async run(h: Harness) {
    h.stepDeadlineMs = 900_000;
    const perFile: Array<Record<string, HostMemory>> = [];
    const afterClose: HostMemory[] = [];
    const holders: Array<Awaited<ReturnType<typeof holdersAfterCollect>>> = [];
    const afterCollect: HostMemory[] = [];
    const mem: { idle: HostMemory | null; perFile: typeof perFile; afterClose: typeof afterClose; holders: typeof holders; afterCollect: typeof afterCollect } = { idle: null, perFile, afterClose, holders, afterCollect };
    const enforce = memEnforced();
    h.metrics = { timeoutMs: TIMEOUT_MS, rounds: ROUNDS, settleAfterCloseMs: SETTLE_AFTER_CLOSE_MS, mem, budget: MEM_BUDGET, budgetEnforced: enforce, run: qaRun() };
    // An app that opens no such file names `mem-<kind>` or `mem-pdf` in its differences.
    const opens = FIXTURES.filter((f) => !h.differences[`mem-${f.kind}`]);
    const pdf = !h.differences["mem-pdf"];
    const p = await projectWith(h, PROJECT, [["deck-pptx", DECK]]);

    const ready = await h.step("mem-0", "Generate the files, host memory idle", "Generate the five big fixtures into the project once; with the project open and quiet (~3 s), read the app's memory: phys_footprint and RSS of the core and of the WebKit helpers, and the cache counters.", async (s) => {
      for (const f of opens) await invoke("qa_fixture", { kind: f.kind, path: p.abs(f.file) });
      // The watcher adds the files to the tree; let its sync and the app settle.
      await sleep(3000);
      if (pdf) await exportPdf();
      await sleep(3000);
      const m = await hostMemory();
      mem.idle = m;
      s.note(`idle: ${fmtHostMemory(m)}`);
    });
    if (!ready) return;

    for (let round = 1; round <= ROUNDS; round++) {
      const ok = await h.step(`mem-r${round}`, `Round ${round}: open, scroll and close the five files`, `Open the five big files from the file tree one by one, wait until each viewer is idle (Word: the whole layout and its writes settled), scroll it a little and read the host memory; then close all five with their tab's close button, wait ${SETTLE_AFTER_CLOSE_MS / 1000} s and read the memory again. Core footprint budgets (perf with MallocSpaceEfficient=1; noted only otherwise): each file's peak within its type's budget, after close ≤ idle + ${MEM_BUDGET.afterCloseIdlePct} % + ${MEM_BUDGET.afterCloseSlackMb} MB, and round 3 no more than ${MEM_BUDGET.growthR2R3Mb} MB above round 2.`, async (s: StepContext) => {
        const files: Record<string, HostMemory> = {};
        perFile.push(files);
        for (const f of opens) {
          try {
            await openIdle(f);
          } catch (e) {
            s.check(false, `${f.file} opens within ${TIMEOUT_MS / 1000} s (${String(e)})`);
            await s.shot();
            throw e;
          }
          const opened = await hostMemory();
          const how = await scrollSome(f);
          const scrolled = await hostMemory();
          files[f.kind] = peak(opened, scrolled);
          s.note(`${f.kind}: ${how}; peak core ${files[f.kind].footprintCoreMb ?? "?"} MB, web ${files[f.kind].footprintWebMb ?? "?"} MB footprint`);
          const pk = files[f.kind].footprintCoreMb;
          const cap = MEM_BUDGET.peakMb[f.kind];
          if (cap != null) budgetCheck(s, enforce, pk != null && pk <= cap, `${f.kind}: peak core footprint ${pk ?? "?"} MB ≤ ${cap}`);
        }
        if (pdf) {
          try {
            await openPdfIdle();
          } catch (e) {
            s.check(false, `${PDF} opens within ${TIMEOUT_MS / 1000} s (${String(e)})`);
            throw e;
          }
          s.note(`pdf: web ${(await hostMemory()).footprintWebMb ?? "?"} MB footprint`);
        }
        await s.shot();
        try {
          // Every tab, front first, with its close button (the PDF's tab is titled by the app, not by `PDF`).
          const closed = await closeAll(TIMEOUT_MS);
          s.note(`closed ${closed.length} tabs`);
        } catch (e) {
          s.check(false, `the tabs close within ${TIMEOUT_MS / 1000} s (${String(e)})`);
          throw e;
        }
        s.check(live("__ambaCanvasGrids") + live("__ambaWordViewers") + live("__ambaSlideViewers") === 0 && !document.querySelector(".pdf-document-viewer"), "no Office or PDF viewer left mounted after closing the tabs");
        await sleep(SETTLE_AFTER_CLOSE_MS);
        const m = await hostMemory();
        afterClose.push(m);
        const idle = mem.idle!;
        s.note(`after close: ${fmtHostMemory(m)}`);
        s.note(`after close − idle: core ${signed(diff(m.footprintCoreMb, idle.footprintCoreMb))} MB footprint (RSS ${signed(diff(m.rssCoreMb, idle.rssCoreMb))}), web ${signed(diff(m.footprintWebMb, idle.footprintWebMb))} MB footprint (RSS ${signed(diff(m.rssWebMb, idle.rssWebMb))})`);
        // Nothing in the WebView may still hold a closed viewer or its document.
        const held = await holdersAfterCollect(90_000);
        holders.push(held);
        const mc = await hostMemory();
        afterCollect.push(mc);
        s.note(`after a forced collection (${held.ms} ms): web ${mc.footprintWebMb ?? "?"} MB footprint (RSS ${mc.rssWebMb ?? "?"}); live ${fmtHolders(held.live)}`);
        if (held.ms > 30_000) s.note(`slow release: the closed viewers were held for ${r1(held.ms / 1000)} s, more than 30 s`);
        s.check(Object.keys(held.left).length === 0, `no viewer, document or cache entry left in the WebView after closing (left: ${fmtHolders(held.left)})`);
        if (round > 1) {
          const first = afterClose[0];
          s.note(`growth since round 1 after close: core ${signed(diff(m.footprintCoreMb, first.footprintCoreMb))} MB, web ${signed(diff(m.footprintWebMb, first.footprintWebMb))} MB footprint`);
        }
        const B = MEM_BUDGET;
        const cap = idle.footprintCoreMb == null ? null : r1(idle.footprintCoreMb * (1 + B.afterCloseIdlePct / 100) + B.afterCloseSlackMb);
        budgetCheck(s, enforce, cap != null && m.footprintCoreMb != null && m.footprintCoreMb <= cap, `after close: core footprint ${m.footprintCoreMb ?? "?"} MB ≤ idle ${idle.footprintCoreMb ?? "?"} + ${B.afterCloseIdlePct} % + ${B.afterCloseSlackMb} = ${cap ?? "?"} MB`);
        const webCap = idle.footprintWebMb == null ? null : r1(idle.footprintWebMb + B.webAfterCloseSlackMb);
        budgetCheck(s, enforce, webCap != null && m.footprintWebMb != null && m.footprintWebMb <= webCap, `after close: web footprint ${m.footprintWebMb ?? "?"} MB ≤ idle ${idle.footprintWebMb ?? "?"} + ${B.webAfterCloseSlackMb} = ${webCap ?? "?"} MB`);
        if (round === 3) {
          const webGrowth = diff(m.footprintWebMb, afterClose[0].footprintWebMb);
          budgetCheck(s, enforce, webGrowth != null && webGrowth <= B.webGrowthMb, `after close, round 3 − round 1: web ${signed(webGrowth)} MB ≤ ${B.webGrowthMb}`);
          const growth = diff(m.footprintCoreMb, afterClose[1].footprintCoreMb);
          budgetCheck(s, enforce, growth != null && growth <= B.growthR2R3Mb, `after close, round 3 − round 2: core ${signed(growth)} MB ≤ ${B.growthR2R3Mb}`);
        }
      });
      if (!ok) return;
    }
  },
};

export default scenario;
