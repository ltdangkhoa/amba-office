/**
 * Slide view perf on an 80-slide synthetic deck (`qa_fixture` "perf-pptx": a title and four
 * bullets on every slide, an 800 × 600 picture on every fourth). Measured against the real app:
 *
 * - open: click → deck layout → current slide painted → every thumbnail painted, with the
 *   longest frame gap and script task (median of REPS fresh copies);
 * - strip scroll: frame interval p95 and blank thumbnails in view while the strip scrolls;
 * - typing: input → painted frame for 50 characters typed in the title of slide 1, with a pause
 *   after 25 so the second half lands while the first is written and the deck read again; then
 *   the time until the deck read back from the file shows the text, and until every thumbnail
 *   is painted again;
 * - Bold on a word (⌘B): key → the slide repainted from the file's new version;
 * - memory after open (JS heap when the engine reports it, canvas backing stores);
 * - host memory (`qa_memory`: phys_footprint and RSS of the core and the WebKit helpers, caches)
 *   idle before the first open and after the opens (`metrics.hostMemory`; not budgeted),
 *   with no reading after closing.
 *
 * Host spans (`qa_spans`) go with each step; medians and p95s go to `metrics`.
 */
import type { PptxSlideLayout } from "amba-office-vue/slides";
import { frames, press, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { blankFrames, cadence, fmtHostMemory, fmtScroll, fmtSpans, hostMemory, hostSpans, inputToPaint, max, median, memory, nextPaint, p95, paintedWhen, scrollRun, spanSummary, watch } from "../officePerf";
import type { Scenario } from "../scenario";

const REPS = 3;
const SLIDES = 80;
const FILE = (i: number) => `perf/Deck-${i}.pptx`;
const TYPED = Array.from(" nhanh và mượt trên bộ slide tám mươi trang có ảnh minh hoạ").slice(0, 50).join("");
const KEY_GAP_MS = 70;
const MID_PAUSE_MS = 1200;
const SCROLL_STEP = 30;
const SCROLL_FRAMES = 240;

/** Budgets (debug build, hidden window). */
export const BUDGET = {
  layoutMs: 1500,
  slideMs: 1500,
  allThumbsMs: 2500,
  openTaskMs: 150,
  scrollP95Ms: 40,
  scrollBlankFrames: 10,
  keyP95Ms: 50,
  keyMaxMs: 150,
  typingSettleMs: 1500,
  thumbsBackMs: 1500,
  boldMs: 1000,
  /** Frames showing the current slide or a thumbnail in view unpainted, from the first key
   * until the deck is read back (a new version must swap in drawn). */
  typingBlankFrames: 0,
  boldBlankFrames: 0,
  /** Slides fetched again for the two writes of the typing step, and for ⌘B. */
  typingSlideFetches: 6,
  boldSlideFetches: 3,
};

/** The current slide or a thumbnail in the strip's view is shown unpainted. */
function blankShown(): boolean {
  if (main()?.dataset.painted === "false") return true;
  const st = strip();
  return !!st && blankThumbInView(st);
}

interface Ref<T> {
  value: T;
}

interface SlideHook {
  el: HTMLElement;
  layout: Ref<PptxSlideLayout | null>;
  lists: Ref<Map<number, unknown>>;
  current: Ref<number>;
}

const hooks = () => (window as unknown as { __ambaSlideViewers?: SlideHook[] }).__ambaSlideViewers ?? [];
function sv(): SlideHook {
  const v = [...hooks()].reverse().find((x) => x.el?.isConnected);
  if (!v) throw new Error("no slide view mounted (dev hook __ambaSlideViewers missing)");
  return v;
}

const strip = () => sv().el.querySelector<HTMLElement>('[data-testid="slides-thumbs"]');
const main = () => sv().el.querySelector<HTMLElement>('[data-testid="slides-main"]');
const textarea = () => sv().el.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]');

function blankThumbInView(s: HTMLElement): boolean {
  const b = s.getBoundingClientRect();
  for (const t of Array.from(s.querySelectorAll<HTMLElement>(".sdv-thumb"))) {
    const r = t.getBoundingClientRect();
    if (r.bottom < b.top || r.top > b.bottom) continue;
    if (t.querySelector('[data-painted="false"]')) return true;
  }
  return false;
}

/** The strip is virtual: "every thumbnail" means every one in the page, painted. */
function thumbsPainted(): boolean {
  const st = strip();
  return !!st && st.querySelector(".sdv-thumb") !== null && !blankThumbInView(st);
}

function pointer(type: string, x: number, y: number, target: Element) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
  target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
}

/** A double-click on slide 1's title as the WebView sends it. */
async function dblClickTitle() {
  const l = sv().layout.value!;
  const line = l.texts.find((x) => x.slide === 0 && x.shapePara === 0);
  if (!line) throw new Error("no title line on slide 1");
  const m = main()!;
  const r = m.getBoundingClientRect();
  const k = r.width / l.width;
  const x = r.left + (line.rect.x + Math.min(line.rect.w / 4, 40)) * k;
  const y = r.top + (line.rect.y + line.rect.h / 2) * k;
  await sleep(600);
  for (let i = 0; i < 2; i++) {
    pointer("pointerdown", x, y, m);
    pointer("mousedown", x, y, m);
    pointer("pointerup", x, y, window as unknown as Element);
    pointer("mouseup", x, y, m);
    pointer("click", x, y, m);
    await sleep(40);
  }
  pointer("dblclick", x, y, m);
  await frames(2);
}

/** Slide 1's title text as the deck read from the file lays it out. */
const titleText = () => (sv().layout.value?.texts ?? []).filter((t) => t.slide === 0 && t.shapePara !== null && t.shape === sv().layout.value!.texts.find((x) => x.slide === 0 && x.shapePara === 0)?.shape).map((t) => t.text).join("");

const scenario: Scenario = {
  ref: "slides-perf",
  title: "Slide view perf: open, strip scroll, typing, Bold, memory",
  async run(h: Harness) {
    h.stepDeadlineMs = 240_000;
    const metrics: Record<string, unknown> = { reps: REPS, budget: BUDGET };
    h.metrics = metrics;
    const files: Array<[string, string]> = [];
    for (let i = 1; i <= REPS; i++) files.push(["perf-pptx", FILE(i)]);
    await projectWith(h, "Slides Perf QA", files);

    const hostMem: Record<string, unknown> = {};
    metrics.hostMemory = hostMem;
    await h.step("sp-0", "Idle frame cadence", "Watch the idle app for 1 s: its frame cadence is the floor every number below sits on.", async (s) => {
      await sleep(500);
      const c = await cadence(1000);
      metrics.idle = c;
      s.note(`idle frame interval median ${c.median} ms, max ${c.max} ms`);
      const m = await hostMemory();
      hostMem.idle = m;
      s.note(`host memory idle: ${fmtHostMemory(m)}`);
    });

    const opened = await h.step("sp-open", "Open an 80-slide deck", `Open ${REPS} fresh copies: the medians of click → deck layout, → current slide painted, → every thumbnail painted and the longest script task stay within budget.`, async (s) => {
      const runs: Array<Record<string, number>> = [];
      for (let i = 1; i <= REPS; i++) {
        await hostSpans();
        const before = hooks().length;
        const w = watch();
        const t0 = performance.now();
        await openFromTree(FILE(i));
        await waitFor(() => hooks().length > before, "the new slide view", 30_000);
        const layoutMs = await paintedWhen(() => !!sv().layout.value, "the deck layout", t0, 120_000);
        const slideMs = await paintedWhen(() => sv().lists.value.has(sv().current.value), "the current slide painted", t0, 120_000);
        const allThumbsMs = await paintedWhen(thumbsPainted, "every thumbnail in view painted", t0, 120_000);
        await sleep(300);
        const g = w.stop();
        const spans = spanSummary(await hostSpans());
        const run = { layoutMs, slideMs, allThumbsMs, frameGapMax: max(g.frameGaps), taskMax: max(g.taskGaps), hostLayoutMs: spans["pptx.layout"]?.maxMs ?? 0, layoutKb: Math.round((spans["pptx.layoutCmd"]?.maxBytes ?? 0) / 1024) };
        runs.push(run);
        s.note(`[open ${i}] layout ${layoutMs} ms, slide ${slideMs} ms, all thumbnails ${allThumbsMs} ms, longest frame gap ${run.frameGapMax} ms, longest task ${run.taskMax} ms · host: ${fmtSpans(spans)}`);
        await sleep(400);
      }
      const med = Object.fromEntries(Object.keys(runs[0]).map((k) => [k, median(runs.map((r) => r[k]))]));
      metrics.open = { median: med, all: runs };
      s.note(`[median] ${JSON.stringify(med)}`);
      s.check(sv().layout.value?.slideCount === SLIDES, `the deck has ${sv().layout.value?.slideCount} slides`);
      s.check(med.layoutMs <= BUDGET.layoutMs, `click → layout ${med.layoutMs} ms ≤ ${BUDGET.layoutMs}`);
      s.check(med.slideMs <= BUDGET.slideMs, `click → slide painted ${med.slideMs} ms ≤ ${BUDGET.slideMs}`);
      s.check(med.allThumbsMs <= BUDGET.allThumbsMs, `click → every thumbnail ${med.allThumbsMs} ms ≤ ${BUDGET.allThumbsMs}`);
      s.check(med.taskMax <= BUDGET.openTaskMs, `longest script task while opening ${med.taskMax} ms ≤ ${BUDGET.openTaskMs}`);
      const mem = memory(sv().el);
      metrics.memory = mem;
      s.note(`memory after open: JS heap ${mem.heapMb ?? "n/a"} MB, ${mem.canvases} canvases (${mem.canvasMb} MB backing store)`);
      const hm = await hostMemory();
      hostMem.open = hm;
      s.note(`host memory after ${REPS} opens: ${fmtHostMemory(hm)}`);
      await s.shot();
    });
    if (!opened) return;

    await h.step("sp-scroll", "Scroll the thumbnail strip", `Scroll the strip ${SCROLL_STEP} px per frame for ${SCROLL_FRAMES} frames: the frame interval p95 and the frames showing a blank thumbnail stay within budget.`, async (s) => {
      const st = strip()!;
      st.scrollTop = 0;
      await sleep(400);
      const m = await scrollRun(st, SCROLL_STEP, SCROLL_FRAMES, () => blankThumbInView(st));
      metrics.scroll = m;
      s.note(fmtScroll(m));
      s.check(m.intervalP95 <= BUDGET.scrollP95Ms, `frame interval p95 ${m.intervalP95} ms ≤ ${BUDGET.scrollP95Ms}`);
      s.check(m.blankFrames <= BUDGET.scrollBlankFrames, `${m.blankFrames} frames with a blank thumbnail in view ≤ ${BUDGET.scrollBlankFrames}`);
      st.scrollTop = 0;
      await s.shot();
    });

    const typedOk = await h.step("sp-type", "Type 50 characters in a slide title", `Double-click slide 1's title and type ${TYPED.length} characters at its end, ${KEY_GAP_MS} ms apart, pausing ${MID_PAUSE_MS} ms after 25 (the first half is written and the deck read again meanwhile). Input → painted frame p95 and max stay within budget; the deck read back shows the text and every thumbnail is painted again soon after.`, async (s) => {
      await dblClickTitle();
      const el = await waitFor(() => textarea(), "the typing textarea", 5000);
      let value = el.value;
      el.setSelectionRange(value.length, value.length);
      await hostSpans();
      const lat: number[] = [];
      const w = watch();
      const blanks = blankFrames(blankShown);
      const chars = Array.from(TYPED);
      for (let i = 0; i < chars.length; i++) {
        const box = textarea() ?? el;
        value += chars[i];
        lat.push(
          await inputToPaint(() => {
            box.value = value;
            box.setSelectionRange(value.length, value.length);
            box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: chars[i] }));
          }),
        );
        await sleep(i === 24 ? MID_PAUSE_MS : KEY_GAP_MS);
      }
      const tLast = performance.now();
      const tail = TYPED.slice(-12).normalize("NFC");
      const settleMs = await paintedWhen(() => titleText().normalize("NFC").includes(tail) && sv().lists.value.has(0), "the typed title in the deck read back", tLast, 60_000);
      const thumbsBackMs = await paintedWhen(thumbsPainted, "every thumbnail in view painted again", tLast, 60_000);
      await sleep(300);
      const blank = blanks.stop();
      const g = w.stop();
      const spans = spanSummary(await hostSpans());
      const fetches = spans["pptx.slide"]?.n ?? 0;
      const m = { keyP95: p95(lat), keyMedian: median(lat), keyMax: max(lat), firstHalfP95: p95(lat.slice(0, 25)), secondHalfP95: p95(lat.slice(25)), settleMs, thumbsBackMs, blankFrames: blank, slideFetches: fetches, frameGapMax: max(g.frameGaps), taskMax: max(g.taskGaps) };
      metrics.typing = { ...m, all: lat, host: spans };
      s.note(`input → paint p95 ${m.keyP95} ms (median ${m.keyMedian}, max ${m.keyMax}; first half p95 ${m.firstHalfP95}, second half ${m.secondHalfP95}); title in the deck ${settleMs} ms after the last key, every thumbnail back ${thumbsBackMs} ms; ${blank} frames with the slide or a thumbnail unpainted, ${fetches} slides fetched again; longest frame gap ${m.frameGapMax} ms, longest task ${m.taskMax} ms · host: ${fmtSpans(spans)}`);
      s.check(m.keyP95 <= BUDGET.keyP95Ms, `keystroke → paint p95 ${m.keyP95} ms ≤ ${BUDGET.keyP95Ms}`);
      s.check(m.keyMax <= BUDGET.keyMaxMs, `slowest keystroke → paint ${m.keyMax} ms ≤ ${BUDGET.keyMaxMs}`);
      s.check(settleMs <= BUDGET.typingSettleMs, `last key → title read back ${settleMs} ms ≤ ${BUDGET.typingSettleMs}`);
      s.check(thumbsBackMs <= BUDGET.thumbsBackMs, `last key → every thumbnail painted ${thumbsBackMs} ms ≤ ${BUDGET.thumbsBackMs}`);
      s.check(blank <= BUDGET.typingBlankFrames, `${blank} frames showed the slide or a thumbnail unpainted ≤ ${BUDGET.typingBlankFrames}`);
      s.check(fetches <= BUDGET.typingSlideFetches, `${fetches} slides fetched again for the typing's writes ≤ ${BUDGET.typingSlideFetches}`);
      await s.shot();
    });
    if (!typedOk) return;

    await h.step("sp-bold", "⌘B on a title word", "Double-click a word of slide 1's title and press ⌘B: key → the slide repainted from the file's new version stays within budget.", async (s) => {
      const t = textarea();
      if (t) press("Escape", {}, t);
      await sleep(500);
      await dblClickTitle();
      const el = await waitFor(() => textarea(), "the typing textarea", 5000);
      s.must((el.selectionEnd ?? 0) > (el.selectionStart ?? 0), "a word of the title is selected");
      const v = sv();
      const v0 = v.layout.value!.fileVersion;
      await hostSpans();
      await nextPaint();
      const blanks = blankFrames(blankShown);
      const t0 = performance.now();
      press("b", { meta: true }, el);
      const ms = await paintedWhen(() => {
        const l = v.layout.value;
        return !!l && l.fileVersion !== v0 && v.lists.value.has(0);
      }, "slide 1 drawn again with the bold word", t0, 30_000);
      const thumbsMs = await paintedWhen(thumbsPainted, "every thumbnail in view painted again", t0, 60_000);
      await sleep(300);
      const blank = blanks.stop();
      const spans = spanSummary(await hostSpans());
      const fetches = spans["pptx.slide"]?.n ?? 0;
      metrics.bold = { ms, thumbsMs, blankFrames: blank, slideFetches: fetches, host: spans };
      s.note(`⌘B → slide repainted ${ms} ms, every thumbnail ${thumbsMs} ms; ${blank} frames with the slide or a thumbnail unpainted, ${fetches} slides fetched again · host: ${fmtSpans(spans)}`);
      s.check(ms <= BUDGET.boldMs, `⌘B round trip ${ms} ms ≤ ${BUDGET.boldMs}`);
      s.check(blank <= BUDGET.boldBlankFrames, `${blank} frames showed the slide or a thumbnail unpainted ≤ ${BUDGET.boldBlankFrames}`);
      s.check(fetches <= BUDGET.boldSlideFetches, `${fetches} slides fetched again for ⌘B ≤ ${BUDGET.boldSlideFetches}`);
      await s.shot();
    });
  },
};

export default scenario;
