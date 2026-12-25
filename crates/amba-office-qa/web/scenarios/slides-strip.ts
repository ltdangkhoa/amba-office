/**
 * A 300-slide deck (`qa_fixture` "strip-pptx": a title and three bullets on each
 * slide, no pictures) in the real app.
 *
 * - open: click → deck layout → current slide painted → the thumbnails in view painted, with the
 *   longest frame gap and script task, how many thumbnails are in the page (the strip is virtual),
 *   how many slides were decoded and the canvas count at rest;
 * - scroll: the strip scrolled 30 px per frame: frame interval p95 and blank thumbnails in view;
 * - far thumbnail: scroll to slide 200 and click its thumbnail with a real click;
 * - Tab: drag across two bullets of that slide, Tab (both go one level deeper in one write), Shift+Tab
 *   (back), then Tab and ⌘Z (one step undoes both: the file is byte-identical to before).
 *
 * `metrics` holds the numbers; budgets are in `BUDGET`.
 */
import { click, frames, press, sleep, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness } from "../harness";
import { blankFrames, cadence, fmtScroll, max, memory, paintedWhen, scrollRun, watch } from "../officePerf";
import { fileSlides, selectedThumbs, strip as stripEl, thumb, thumbs, viewer } from "../slides";
import type { Scenario } from "../scenario";

const SLIDES = 300;
const FILE = "perf/Strip.pptx";
const FAR = 200;
const SCROLL_STEP = 30;
const SCROLL_FRAMES = 240;

/** Budgets (debug build, hidden window). */
export const BUDGET = {
  slideMs: 1500,
  thumbsInViewMs: 2500,
  openTaskMs: 150,
  /** Thumbnails in the page after open: the window, not the deck. */
  maxThumbsInPage: 40,
  maxDecoded: 45,
  scrollP95Ms: 40,
  scrollBlankFrames: 10,
};

interface SlideHook {
  el: HTMLElement;
  layout: { value: { fileVersion: string; slideCount: number; width: number; texts: Array<{ slide: number; shape: string; shapePara?: number | null; rect: { x: number; y: number; w: number; h: number } }> } | null };
  lists: { value: Map<number, unknown> };
  current: { value: number };
}
const hooks = () => (window as unknown as { __ambaSlideViewers?: SlideHook[] }).__ambaSlideViewers ?? [];
function sv(): SlideHook {
  const v = [...hooks()].reverse().find((x) => x.el?.isConnected);
  if (!v) throw new Error("no slide view mounted (dev hook __ambaSlideViewers missing)");
  return v;
}
const main = () => sv().el.querySelector<HTMLElement>('[data-testid="slides-main"]');

function blankThumbInView(s: HTMLElement): boolean {
  let shown = 0;
  const b = s.getBoundingClientRect();
  for (const t of Array.from(s.querySelectorAll<HTMLElement>(".sdv-thumb"))) {
    const r = t.getBoundingClientRect();
    if (r.bottom < b.top || r.top > b.bottom) continue;
    shown++;
    if (t.querySelector('[data-painted="false"]')) return true;
  }
  // A strip without any thumbnail in view is blank, too.
  return !shown;
}

function pointer(type: string, x: number, y: number, target: EventTarget) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
  target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
}

/** Scrolls the strip until thumbnail `i` is in the page, as the user's wheel would. */
async function scrollToThumb(i: number): Promise<HTMLElement> {
  const st = stripEl()!;
  const first = thumb(Number(thumbs()[0]?.dataset.slide ?? 0)) ?? thumbs()[0];
  const each = first ? first.getBoundingClientRect().height + 10 : 84;
  st.scrollTop = Math.max(0, i * each - 80);
  return waitFor(() => thumb(i), `thumbnail ${i + 1} in the strip`, 5000);
}

const lvlCount = (xml: string, lvl: number) => (xml.match(new RegExp(`<a:pPr[^>]*\\blvl="${lvl}"`, "g")) ?? []).length;

const scenario: Scenario = {
  ref: "slides-strip",
  title: "Virtual slide strip on 300 slides; Tab on two paragraphs",
  async run(h: Harness) {
    h.stepDeadlineMs = 240_000;
    const metrics: Record<string, unknown> = { budget: BUDGET };
    h.metrics = metrics;
    const p = await projectWith(h, "Strip QA", [["strip-pptx", FILE]]);
    const abs = p.abs(FILE);

    const opened = await h.step("st-open", "Open a 300-slide deck", `Open the deck: the current slide and the thumbnails in view paint within budget, the page holds a window of thumbnails (not ${SLIDES}), few slides are decoded, no long script task.`, async (s) => {
      await sleep(500);
      const idle = await cadence(1000);
      metrics.idle = idle;
      const before = hooks().length;
      const w = watch();
      const blanks = blankFrames(() => !!stripEl() && blankThumbInView(stripEl()!));
      const t0 = performance.now();
      await openFromTree(FILE);
      await waitFor(() => hooks().length > before, "the new slide view", 30_000);
      const layoutMs = await paintedWhen(() => !!sv().layout.value, "the deck layout", t0, 120_000);
      const slideMs = await paintedWhen(() => sv().lists.value.has(sv().current.value), "the current slide painted", t0, 120_000);
      const thumbsInViewMs = await paintedWhen(() => {
        const st = stripEl();
        return !!st && thumbs().length > 0 && !blankThumbInView(st);
      }, "the thumbnails in view painted", t0, 120_000);
      await sleep(3000);
      const g = w.stop();
      const blank = blanks.stop();
      const mem = memory(sv().el);
      const m = { layoutMs, slideMs, thumbsInViewMs, frameGapMax: max(g.frameGaps), taskMax: max(g.taskGaps), blankFramesWhileOpening: blank, thumbsInPage: thumbs().length, decoded: sv().lists.value.size, canvases: mem.canvases, canvasMb: mem.canvasMb };
      metrics.open = m;
      s.note(`idle frame interval median ${idle.median} ms; layout ${layoutMs} ms, slide ${slideMs} ms, thumbnails in view ${thumbsInViewMs} ms, longest frame gap ${m.frameGapMax} ms, longest task ${m.taskMax} ms; ${m.thumbsInPage} thumbnails in the page, ${m.decoded} slides decoded, ${m.canvases} canvases (${m.canvasMb} MB)`);
      s.must(sv().layout.value?.slideCount === SLIDES, `the deck has ${sv().layout.value?.slideCount} slides`);
      s.check(slideMs <= BUDGET.slideMs, `click → slide painted ${slideMs} ms ≤ ${BUDGET.slideMs}`);
      s.check(thumbsInViewMs <= BUDGET.thumbsInViewMs, `click → thumbnails in view painted ${thumbsInViewMs} ms ≤ ${BUDGET.thumbsInViewMs}`);
      s.check(m.taskMax <= BUDGET.openTaskMs, `longest script task while opening ${m.taskMax} ms ≤ ${BUDGET.openTaskMs}`);
      s.check(m.thumbsInPage <= BUDGET.maxThumbsInPage, `${m.thumbsInPage} thumbnails in the page ≤ ${BUDGET.maxThumbsInPage}`);
      s.check(m.decoded <= BUDGET.maxDecoded, `${m.decoded} slides decoded ≤ ${BUDGET.maxDecoded}`);
      s.check(stripEl()?.dataset.slideCount === String(SLIDES), "the strip reports 300 slides (full scroll height kept)");
      await s.shot();
    });
    // A missed budget still leaves a deck on screen: the later steps run and report their own numbers.
    if (!opened && !hooks().length) return;

    await h.step("st-scroll", "Scroll the strip", `Scroll the strip ${SCROLL_STEP} px per frame for ${SCROLL_FRAMES} frames: frame interval p95 and blank thumbnails in view stay within budget.`, async (s) => {
      const st = stripEl()!;
      st.scrollTop = 0;
      await sleep(400);
      const m = await scrollRun(st, SCROLL_STEP, SCROLL_FRAMES, () => blankThumbInView(st));
      metrics.scroll = { ...m, thumbsInPage: thumbs().length, decoded: sv().lists.value.size };
      s.note(`${fmtScroll(m)}; ${thumbs().length} thumbnails in the page, ${sv().lists.value.size} slides decoded`);
      s.check(m.intervalP95 <= BUDGET.scrollP95Ms, `frame interval p95 ${m.intervalP95} ms ≤ ${BUDGET.scrollP95Ms}`);
      s.check(m.blankFrames <= BUDGET.scrollBlankFrames, `${m.blankFrames} frames with a blank thumbnail in view ≤ ${BUDGET.scrollBlankFrames}`);
      s.check(thumbs().length <= BUDGET.maxThumbsInPage, `${thumbs().length} thumbnails in the page after scrolling ≤ ${BUDGET.maxThumbsInPage}`);
      await s.shot();
    });

    const far = await h.step("st-far", "Click a far thumbnail", `Scroll the strip to slide ${FAR + 1} and click its thumbnail: it becomes the current, selected slide, painted, with its neighbours' thumbnails around it.`, async (s) => {
      const t = await scrollToThumb(FAR);
      await frames(2);
      await waitFor(() => !t.querySelector('[data-painted="false"]'), `thumbnail ${FAR + 1} painted`, 8000).catch(() => null);
      s.check(!t.querySelector('[data-painted="false"]'), `thumbnail ${FAR + 1} is painted when it arrives`);
      click(t);
      await waitFor(() => sv().current.value === FAR, `slide ${FAR + 1} current`, 5000);
      await waitFor(() => sv().lists.value.has(FAR) && main()?.dataset.painted !== "false", `slide ${FAR + 1} painted`, 8000);
      s.check(thumb(FAR)?.getAttribute("aria-current") === "true", "the far thumbnail is the current one");
      s.check(selectedThumbs().join() === String(FAR), `only that thumbnail is selected (${selectedThumbs().join()})`);
      s.check(thumbs().length <= BUDGET.maxThumbsInPage, `${thumbs().length} thumbnails in the page ≤ ${BUDGET.maxThumbsInPage}`);
      await s.shot();
    });
    if (!far) return;

    await h.step("st-tab", "Tab and Shift+Tab on two paragraphs", "Drag across two bullets of the slide: Tab makes both one level deeper in one write, Shift+Tab brings them back, Tab then ⌘Z undoes both at once (the file is byte-identical to before).", async (s) => {
      const slides = await fileSlides(abs);
      const part = slides[FAR].part;
      const level = async (lvl: number) => lvlCount((await zipPart(abs, part)) ?? "", lvl);
      const v = sv();
      const l = v.layout.value!;
      const title = l.texts.find((x) => x.slide === FAR && x.shapePara === 0);
      const body = l.texts.filter((x) => x.slide === FAR && x.shapePara != null && x.shape !== title?.shape);
      s.must(body.length >= 3, `slide ${FAR + 1} has three bullets (${body.length})`);
      const m = main()!;
      const r = m.getBoundingClientRect();
      const k = r.width / l.width;
      const pt = (line: { rect: { x: number; y: number; w: number; h: number } }, dx: number) => [r.left + (line.rect.x + dx) * k, r.top + (line.rect.y + line.rect.h / 2) * k] as const;
      const [x0, y0] = pt(body[0], 6);
      const [x1, y1] = pt(body[1], Math.min(60, body[1].rect.w / 2));
      pointer("pointerdown", x0, y0, m);
      pointer("mousedown", x0, y0, m);
      pointer("pointermove", x1, y1, window);
      pointer("pointerup", x1, y1, window);
      pointer("mouseup", x1, y1, m);
      await frames(3);
      const root = viewer()!;
      const marks = () => main()?.querySelectorAll('[data-mark="sel"]').length ?? 0;
      s.must(marks() > 0, `the drag selected text (${marks()} selection marks)`);
      s.check((await level(1)) === 0, "no paragraph is indented yet");

      const ver = () => sv().layout.value?.fileVersion;
      /** The next key goes in once the view has read the deck the last write made (else it is a stale write). */
      const viewCaughtUp = async (was: string | undefined) => {
        await waitFor(() => ver() !== was, "the view reading the new version", 20_000);
        await sleep(300);
      };
      const original = await fileBytes(abs);
      let was = ver();
      press("Tab", {}, root);
      const deeper = await waitFor(async () => ((await level(1)) === 2 ? await fileBytes(abs) : null), "both paragraphs one level deeper in the file", 15_000);
      s.check((await level(1)) === 2 && (await level(2)) === 0, "Tab: exactly two paragraphs have lvl=1");
      s.check(!!deeper && !sameBytes(deeper, original), "the file changed once");
      const v1 = await officeVerify(abs);
      s.check(!v1.problems.length, `qa_office_check passes after Tab${v1.problems.length ? `: ${v1.problems.join("; ")}` : ""}`);
      await viewCaughtUp(was);
      s.check(marks() > 0, `the two paragraphs stay selected after Tab (${marks()} selection marks)`);
      await s.shot("tab");

      was = ver();
      press("Tab", { shift: true }, root);
      await waitFor(async () => ((await level(1)) === 0 ? true : null), "both paragraphs back to the top level", 15_000);
      s.check((await level(2)) === 0, "Shift+Tab: no paragraph is indented");
      await viewCaughtUp(was);

      const beforeUndo = await fileBytes(abs);
      was = ver();
      press("Tab", {}, root);
      await waitFor(async () => ((await level(1)) === 2 ? true : null), "both paragraphs deeper again", 15_000);
      await viewCaughtUp(was);
      press("z", { meta: true }, root);
      await waitFor(async () => ((await level(1)) === 0 ? true : null), "⌘Z took both back", 15_000);
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), beforeUndo), "one ⌘Z undid both paragraphs: the file is byte-identical to before the Tab");
      const v2 = await officeVerify(abs);
      s.check(!v2.problems.length, "qa_office_check passes after the undo");
      await s.shot("undo");
    });
  },
};

export default scenario;
