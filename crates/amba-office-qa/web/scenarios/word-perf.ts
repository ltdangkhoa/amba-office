/**
 * Word page view perf on a 151-page synthetic report (`qa_fixture` "perf-docx": headings, bullet
 * lists, tables, pictures, a header and a footer on every page). Measured against the real app:
 *
 * - open: click → first pages laid out (the host lays out the first pages ahead, the rest
 *   follows as an update) → first page painted → whole layout, with the longest frame gap and
 *   script task while opening (median of REPS fresh copies);
 * - scroll: frame interval p95 and blank pages in view while the body scrolls ~20 pages;
 * - typing: input → painted frame for 50 characters typed mid-document (page ~75), with a pause
 *   after 25 so the second half lands while the first half is written and laid out again; then
 *   the time until the layout read back from the file has the text;
 * - Bold on a word: click → the page repainted from the file's new layout;
 * - layout payload per edit: the largest layout answer while typing and for Bold (incremental
 *   layout sends the changed pages only, not the whole layout JSON);
 * - click → caret: 20 clicks, pointer down → the painted frame with the caret bar at
 *   the clicked place, in the same paragraph, another paragraph on the page, a page ~20 pages
 *   away (scrolled to first, untimed), a table cell, a heading or list item; and plain ←/→ in a
 *   line, ↓ to the next line and ↓ across a page break (`wordCaretPerf.ts`);
 * - memory after open (JS heap when the engine reports it, canvas backing stores);
 * - host memory (`qa_memory`: phys_footprint and RSS of the core and the WebKit helpers, caches)
 *   idle before the first open and at the end of the run (`metrics.hostMemory`; not budgeted).
 *   The second reading is not taken right after opening: a `mem:collect` round trip during the
 *   background whole layout made typing lay out again on every key (1 MB answer). The harness has
 *   no close path yet, so there is no reading after closing.
 *
 * The host's timed spans (`qa_spans`: layout, page encode, edit and format commands) go with
 * each step. Medians and p95s go to `metrics` (run.mjs appends them to `trend.jsonl`).
 */
import { click, byTestId, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { budgetCheck, budgetFor, budgetOk, qaRun } from "../perfBudget";
import { cadence, fmtHostMemory, fmtScroll, fmtSpans, hostMemory, hostSpans, inputToPaint, max, median, memory, nextPaint, p95, paintedWhen, r1, scrollRun, spanSummary, watch } from "../officePerf";
import { clickText, paraIndex, paraText, wordIdle, wordView } from "../word";
import { arrowCaret, caretBar, caretStepStart, clickCaret, pageOf, placeCaret, sameLine, summarize, type Sample } from "../wordCaretPerf";
import type { Scenario } from "../scenario";

const REPS = 3;
const FILE = (i: number) => `perf/Report-${i}.docx`;
/** Starts the body paragraph typed into (section 54 of 108, about page 75). */
const TYPE_AT = "Mục 54, đoạn 3:";
const TYPED = Array.from("Hiệu năng gõ phím trên văn bản dài một trăm năm mươi trang").slice(0, 50).join("");
/** Gap between two typed characters, and the pause after the first half (past the relayout idle). */
const KEY_GAP_MS = 70;
const MID_PAUSE_MS = 1700;
const SCROLL_STEP = 60;
const SCROLL_FRAMES = 300;
/** One frame at 60 Hz: the line for interactive latencies on the perf profile (reported, not enforced). */
const FRAME_MS = 16.7;

/**
 * Budgets (debug build, hidden window). The numbers beside them
 * are the medians they were set from.
 */
export const BUDGET = {
  /** Click → the first pages laid out (incremental layout, 19/11: 106 ms median). */
  layoutMs: 400,
  firstPageMs: 450,
  /** Click → the whole layout (after the first pages; 499 ms). */
  wholeMs: 1500,
  openTaskMs: 150,
  scrollP95Ms: 40,
  scrollBlankFrames: 10,
  keyP95Ms: 50,
  keyMaxMs: 150,
  /** Last key → the layout read back has the text; typing asks for it once its write lands. */
  typingSettleMs: 2000,
  /** The longest layout request while typing: the host laid the written version out ahead. */
  typingLayoutWaitMs: 300,
  /** Bold click → page repainted (366 ms; 815 ms before incremental layout). */
  boldMs: 1000,
  /** The host's relayout after Bold (`docx.layout`, incremental: 69 ms; 530 ms whole). */
  relayoutMs: 300,
  /** The largest layout answer per edit: an update with the changed pages (7-13 KB; 1005 KB whole). */
  editPayloadKb: 64,
  /** Click → caret painted, p95 and max of 20 clicks (12/12 debug: p95 17–24, max 17–24 ms). */
  caretP95Ms: 50,
  caretMaxMs: 100,
  /** Plain ←/→/↓ → caret painted, p95 and max of 32 keys (debug: p95 15–21, max 16–23 ms). */
  arrowP95Ms: 50,
  arrowMaxMs: 100,
};

/**
 * Perf-profile budgets: the perf median + 25 %, rounded up to 5. Source: three runs
 * without MallocSpaceEfficient (perf, 06/12), median [min–max]. Where the
 * slowest run is above median + 25 % (first pages laid out and page 1 painted are bimodal),
 * the budget is the slowest run + 25 %. Left at the debug value: the longest open task, typing
 * layout wait and payload (no headroom or not a speed number).
 */
export const PERF_BUDGET: Partial<typeof BUDGET> = {
  layoutMs: 105, // 61 [59–82]: from the max
  firstPageMs: 125, // 71 [71–99]: from the max
  wholeMs: 335, // 266 [265–291]
  scrollP95Ms: 25, // 18 [18–19]
  scrollBlankFrames: 2, // 0 [0–0]
  keyP95Ms: 20, // 15 [14–15]
  keyMaxMs: 25, // 17 [15–17]
  typingSettleMs: 80, // 63 [62–63]
  boldMs: 170, // 134 [133–134]
  relayoutMs: 40, // 32 [31–34]
  // 12/12: the slowest perf run + 25 %, over 9 runs, not 3: the
  // first 3 gave 25/25/20/30 and 5 of the next 6 failed them (bimodal runs).
  caretP95Ms: 30, // 18 [17–22]: from the max
  caretMaxMs: 30, // 18 [17–22]: from the max
  arrowP95Ms: 30, // 21 [10–22]: from the max
  arrowMaxMs: 35, // 22 [10–26]: from the max
};

/** The largest layout answer the viewer got (full layout or update), KB. */
const layoutKb = (spans: ReturnType<typeof spanSummary>) => Math.round(Math.max(spans["docx.layoutCmd"]?.maxBytes ?? 0, spans["docx.layoutUpdate"]?.maxBytes ?? 0) / 1024);

const views = () => (window as unknown as { __ambaWordViewers?: Array<{ el: HTMLElement }> }).__ambaWordViewers ?? [];

/** A page in the body's view that has no picture yet. */
function blankInView(body: HTMLElement): boolean {
  const b = body.getBoundingClientRect();
  for (const p of Array.from(body.querySelectorAll<HTMLElement>(".wpv-page"))) {
    const r = p.getBoundingClientRect();
    if (r.bottom < b.top || r.top > b.bottom) continue;
    if (p.querySelector('.word-page[data-painted="false"]')) return true;
  }
  return false;
}

/** Click → caret: four clicks for each kind of place, 20 in all. */
async function caretClicks(): Promise<Sample[]> {
  const out: Sample[] = [];
  const same = paraIndex("Mục 54, đoạn 5:");
  await placeCaret(same, 0);
  for (const off of [200, 30, 330, 90]) out.push(await clickCaret("same paragraph", same, off));
  // Other body paragraphs on the page the caret is on.
  const page = caretBar()?.page ?? pageOf(same, 90);
  const l = wordView().layout.value!;
  const others = wordView()
    .fragmentsOf(page)
    .filter((f) => f.paragraph !== same && f.paragraph < (l.storyBase ?? Infinity) && !f.cell && f.end - f.start > 12 && paraText(f.paragraph).includes(", đoạn "));
  if (others.length < 2) throw new Error(`page ${page + 1} has ${others.length} other body paragraphs`);
  for (let i = 0; i < 4; i++) out.push(await clickCaret("other paragraph, same page", others[i % others.length].paragraph, others[i % others.length].start + 6));
  for (const sec of [68, 54, 40, 26]) out.push(await clickCaret("page ~20 away", paraIndex(`Mục ${sec}, đoạn 2:`), 8));
  // Cells of section 26's table ("<section·10 + row>.<…>", columns 2 and 3).
  await placeCaret(paraIndex("261.048"), 0);
  for (const [cell, off] of [["262.096", 4], ["263.122", 3], ["264.170", 5], ["261.048", 2]] as const) out.push(await clickCaret("table cell", paraIndex(cell), off));
  for (const [at, off] of [["Ý 1 của mục 26:", 6], ["Mục 27:", 5], ["Ý 3 của mục 26:", 10], ["Ý 2 của mục 27:", 8]] as const) out.push(await clickCaret("heading or list item", paraIndex(at), off));
  return out;
}

/** The last body line of `page` or a later one: a paragraph's last character there. */
function lastLineOf(page: number): { paragraph: number; offset: number; page: number } {
  const v = wordView();
  const base = v.layout.value!.storyBase ?? Infinity;
  for (let p = page; p < page + 10; p++) {
    const frags = v.fragmentsOf(p).filter((f) => f.paragraph < base && f.end > f.start);
    const last = frags.reduce<(typeof frags)[number] | null>((a, f) => (!a || f.rect.y + f.rect.h > a.rect.y + a.rect.h ? f : a), null);
    if (last && !last.cell && !last.objects?.length && last.end - last.start > 2) return { paragraph: last.paragraph, offset: last.end - 1, page: p };
  }
  throw new Error(`no page from ${page + 1} ends on body text`);
}

/** ←/→ in a line, ↓ to the next line, ↓ across a page break. */
async function caretArrows(stops: number[]): Promise<Sample[]> {
  const out: Sample[] = [];
  await placeCaret(paraIndex("Mục 40, đoạn 2:"), 20);
  for (let i = 0; i < 8; i++) out.push(await arrowCaret("→ in a line", "ArrowRight", (a, b) => sameLine(a, b) && b.x > a.x));
  for (let i = 0; i < 8; i++) out.push(await arrowCaret("← in a line", "ArrowLeft", (a, b) => sameLine(a, b) && b.x < a.x));
  for (let i = 0; i < 8; i++) {
    const from = caretBar()!.page;
    const x = await arrowCaret("↓ a line", "ArrowDown", (a, b) => b.page > a.page || (b.page === a.page && b.y > a.y));
    if (caretBar()!.page !== from) x.kind = "↓ across a page break";
    out.push(x);
  }
  for (const page of [40, 60, 90, 120]) {
    const at = lastLineOf(page);
    // The page break mid-view: both pages painted, as when the person reaches a page's end.
    const b = body();
    b.scrollTop = Math.max(0, wordView().tops.value[at.page + 1] - b.clientHeight / 2);
    await waitFor(() => pagePainted(at.page) && pagePainted(at.page + 1), `pages ${at.page + 1}-${at.page + 2} painted`, 15_000);
    await placeCaret(at.paragraph, at.offset);
    // ↓ from a page's last body line skips the footer's line and crosses at once;
    // `stops` counts the presses that stayed on the same page first, asserted 0 below.
    for (let k = 0; ; k++) {
      if (k === 4) throw new Error(`↓ from paragraph ${at.paragraph}:${at.offset} (page ${at.page + 1}) did not reach the next page in 4 presses`);
      const from = caretBar()!;
      const x = await arrowCaret("↓ a line", "ArrowDown", (a, c) => c.page > a.page || (c.page === a.page && c.y > a.y));
      const to = caretBar()!;
      if (to.page !== from.page) {
        x.kind = "↓ across a page break";
        out.push(x);
        stops.push(k);
        break;
      }
      x.kind = "↓ into the footer";
      out.push(x);
    }
  }
  return out;
}

const pagePainted = (page: number) => !!wordView().el.querySelector(`.wpv-page[data-page="${page}"] .word-page[data-painted="true"]`);
const body = () => byTestId("word-pages-body", wordView().el)!;

const scenario: Scenario = {
  ref: "word-perf",
  title: "Word page view perf: open, scroll, typing, Bold, caret, memory",
  async run(h: Harness) {
    h.stepDeadlineMs = 240_000;
    const B = budgetFor(BUDGET, PERF_BUDGET);
    const metrics: Record<string, unknown> = { reps: REPS, budget: B, run: qaRun() };
    h.metrics = metrics;
    const files: Array<[string, string]> = [];
    for (let i = 1; i <= REPS; i++) files.push(["perf-docx", FILE(i)]);
    await projectWith(h, "Word Perf QA", files);

    const hostMem: Record<string, unknown> = {};
    metrics.hostMemory = hostMem;
    await h.step("wp-0", "Idle frame cadence", "Watch the idle app for 1 s: its frame cadence is the floor every number below sits on (the hidden window may be throttled).", async (s) => {
      await sleep(500);
      const c = await cadence(1000);
      metrics.idle = c;
      s.note(`idle frame interval median ${c.median} ms, max ${c.max} ms`);
      const m = await hostMemory();
      hostMem.idle = m;
      s.note(`host memory idle: ${fmtHostMemory(m)}`);
    });

    const opened = await h.step("wp-open", "Open a 151-page document", `Open ${REPS} fresh copies from the file tree: the medians of click → layout (all pages laid out), click → first page painted and the longest script task stay within budget.`, async (s) => {
      const runs: Array<Record<string, number>> = [];
      for (let i = 1; i <= REPS; i++) {
        await hostSpans();
        const before = views().length;
        const w = watch();
        const t0 = performance.now();
        await openFromTree(FILE(i));
        await waitFor(() => views().length > before, "the new Word view", 30_000);
        const layoutMs = await paintedWhen(() => !!wordView().layout.value, "the layout", t0, 120_000);
        const firstPageMs = await paintedWhen(() => pagePainted(0), "page 1 painted", t0, 120_000);
        const wholeMs = await paintedWhen(() => !!wordView().layout.value && !wordView().layout.value!.partial, "the whole layout", t0, 120_000);
        await sleep(300);
        const g = w.stop();
        const spans = spanSummary(await hostSpans());
        const run = { layoutMs, firstPageMs, wholeMs, frameGapMax: max(g.frameGaps), taskMax: max(g.taskGaps), hostLayoutMs: spans["docx.layout"]?.maxMs ?? 0, layoutKb: Math.round((spans["docx.layoutCmd"]?.maxBytes ?? 0) / 1024) };
        runs.push(run);
        s.note(`[open ${i}] layout ${layoutMs} ms, first page ${firstPageMs} ms, whole layout ${wholeMs} ms, longest frame gap ${run.frameGapMax} ms, longest task ${run.taskMax} ms · host: ${fmtSpans(spans)}`);
        await sleep(400);
      }
      const med = Object.fromEntries(Object.keys(runs[0]).map((k) => [k, median(runs.map((r) => r[k]))]));
      metrics.open = { median: med, all: runs };
      const pages = wordView().layout.value?.pageCount ?? 0;
      s.note(`[median] ${JSON.stringify(med)} · ${pages} pages`);
      s.check(pages >= 140, `the document has ${pages} pages (≥ 140)`);
      budgetOk(s, med.layoutMs <= B.layoutMs, `click → layout ${med.layoutMs} ms ≤ ${B.layoutMs}`);
      budgetOk(s, med.wholeMs <= B.wholeMs, `click → whole layout ${med.wholeMs} ms ≤ ${B.wholeMs}`);
      budgetOk(s, med.firstPageMs <= B.firstPageMs, `click → first page painted ${med.firstPageMs} ms ≤ ${B.firstPageMs}`);
      budgetOk(s, med.taskMax <= B.openTaskMs, `longest script task while opening ${med.taskMax} ms ≤ ${B.openTaskMs}`);
      const mem = memory(wordView().el);
      metrics.memory = mem;
      s.note(`memory after open: JS heap ${mem.heapMb ?? "n/a"} MB, ${mem.canvases} canvases (${mem.canvasMb} MB backing store)`);
      await s.shot();
    });
    if (!opened) return;

    await h.step("wp-scroll", "Scroll through the document", `Scroll the body ${SCROLL_STEP} px per frame for ${SCROLL_FRAMES} frames from the top: the frame interval p95 and the frames showing a blank page stay within budget.`, async (s) => {
      const b = body();
      b.scrollTop = 0;
      await waitFor(() => pagePainted(0), "page 1 painted", 10_000);
      await sleep(500);
      await hostSpans();
      const m = await scrollRun(b, SCROLL_STEP, SCROLL_FRAMES, () => blankInView(b));
      const spans = spanSummary(await hostSpans());
      metrics.scroll = { ...m, host: spans };
      s.note(`${fmtScroll(m)} · host: ${fmtSpans(spans)}`);
      budgetOk(s, m.intervalP95 <= B.scrollP95Ms, `frame interval p95 ${m.intervalP95} ms ≤ ${B.scrollP95Ms}`);
      budgetOk(s, m.blankFrames <= B.scrollBlankFrames, `${m.blankFrames} frames with a blank page in view ≤ ${B.scrollBlankFrames}`);
      await s.shot();
    });

    let para = -1;
    await h.step("wp-type", "Type 50 characters mid-document", `Click into the paragraph "${TYPE_AT}" (about page 75) and type ${TYPED.length} characters ${KEY_GAP_MS} ms apart, pausing ${MID_PAUSE_MS} ms after 25 (the first half is written and laid out again meanwhile). Each key's input → painted frame p95 and max stay within budget, and the layout read back from the file has the text soon after.`, async (s) => {
      para = paraIndex(TYPE_AT);
      const v = wordView();
      const frag = v.layout.value!.fragments.find((f) => f.paragraph === para)!;
      body().scrollTop = Math.max(0, v.tops.value[frag.page] - 40);
      await waitFor(() => pagePainted(frag.page), `page ${frag.page + 1} painted`, 15_000);
      await clickText(para, 16);
      const input = await waitFor(() => byTestId("word-type-input", wordView().el), "the typing input", 5000);
      await hostSpans();
      const lat: number[] = [];
      const w = watch();
      const chars = Array.from(TYPED);
      for (let i = 0; i < chars.length; i++) {
        lat.push(await inputToPaint(() => input.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: chars[i], bubbles: true, cancelable: true }))));
        await sleep(i === 24 ? MID_PAUSE_MS : KEY_GAP_MS);
      }
      const tLast = performance.now();
      const settleMs = await paintedWhen(() => paraText(para).normalize("NFC").includes(TYPED.normalize("NFC")), "the typed text in the layout", tLast, 60_000);
      const g = w.stop();
      const spans = spanSummary(await hostSpans());
      const m = { keyP95: p95(lat), keyMedian: median(lat), keyMax: max(lat), firstHalfP95: p95(lat.slice(0, 25)), secondHalfP95: p95(lat.slice(25)), settleMs, frameGapMax: max(g.frameGaps), taskMax: max(g.taskGaps) };
      metrics.typing = { ...m, payloadKb: layoutKb(spans), relayoutMs: spans["docx.layout"]?.maxMs ?? 0, all: lat, host: spans };
      s.note(`input → paint p95 ${m.keyP95} ms (median ${m.keyMedian}, max ${m.keyMax}; first half p95 ${m.firstHalfP95}, second half ${m.secondHalfP95}); text in the layout ${settleMs} ms after the last key; longest frame gap ${m.frameGapMax} ms, longest task ${m.taskMax} ms · host: ${fmtSpans(spans)}`);
      budgetOk(s, m.keyP95 <= B.keyP95Ms, `keystroke → paint p95 ${m.keyP95} ms ≤ ${B.keyP95Ms}`);
      budgetOk(s, m.keyMax <= B.keyMaxMs, `slowest keystroke → paint ${m.keyMax} ms ≤ ${B.keyMaxMs}`);
      budgetOk(s, settleMs <= B.typingSettleMs, `last key → text laid out from the file ${settleMs} ms ≤ ${B.typingSettleMs}`);
      const wait = Math.max(spans["docx.layoutCmd"]?.maxMs ?? 0, spans["docx.layoutUpdate"]?.maxMs ?? 0);
      budgetOk(s, wait <= B.typingLayoutWaitMs, `the longest layout request while typing took ${wait} ms ≤ ${B.typingLayoutWaitMs} (laid out ahead by the host)`);
      budgetOk(s, layoutKb(spans) <= B.editPayloadKb, `the largest layout answer while typing ${layoutKb(spans)} KB ≤ ${B.editPayloadKb} KB`);
      await s.shot();
    });

    await h.step("wp-bold", "Bold on a word", "Select the paragraph's first word and press Bold in the bar: click → the page repainted from the file's new layout stays within budget.", async (s) => {
      if (para < 0) para = paraIndex(TYPE_AT);
      await wordIdle(30_000);
      await clickText(para, 0);
      await clickText(para, 3, true);
      const v = wordView();
      const page = v.layout.value!.fragments.find((f) => f.paragraph === para)!.page;
      const v0 = v.layout.value!.fileVersion;
      const btn = await waitFor(() => byTestId("fb-bold", wordView().el), "the Bold button", 5000);
      await hostSpans();
      await nextPaint();
      const t0 = performance.now();
      click(btn);
      const ms = await paintedWhen(() => {
        const l = v.layout.value;
        return !!l && l.fileVersion !== v0 && v.lists.value.has(page);
      }, "the page laid out again with the bold word", t0, 30_000);
      const spans = spanSummary(await hostSpans());
      const relayoutMs = spans["docx.layout"]?.maxMs ?? 0;
      const payloadKb = layoutKb(spans);
      metrics.bold = { ms, relayoutMs, payloadKb, host: spans };
      s.note(`Bold click → repainted page ${r1(ms)} ms; host relayout ${relayoutMs} ms; layout payload ${payloadKb} KB · host: ${fmtSpans(spans)}`);
      s.check(btn.getAttribute("aria-pressed") === "true" || (await waitFor(() => btn.getAttribute("aria-pressed") === "true", "Bold pressed", 5000).catch(() => false)) === true, "the Bold button shows pressed");
      budgetOk(s, ms <= B.boldMs, `Bold round trip ${ms} ms ≤ ${B.boldMs}`);
      budgetOk(s, relayoutMs <= B.relayoutMs, `host relayout after Bold ${relayoutMs} ms ≤ ${B.relayoutMs}`);
      budgetOk(s, payloadKb <= B.editPayloadKb, `layout answer after Bold ${payloadKb} KB ≤ ${B.editPayloadKb} KB`);
      await s.shot();
    });

    await h.step("wp-caret", "Click → caret", "Click 20 times, four for each kind of place: elsewhere in the same paragraph, another paragraph on the same page, a page about 20 pages away (scrolled to first; only the click is timed), a table cell, a heading or list item. Pointer down → the painted frame with the caret bar at the clicked place: median, p95 and max per kind and overall.", async (s) => {
      await wordIdle(30_000);
      await caretStepStart();
      const m = await summarize(await caretClicks());
      metrics.caretClick = m;
      for (const line of m.text) s.note(line);
      budgetOk(s, m.all.p95 <= B.caretP95Ms, `click → caret p95 ${m.all.p95} ms ≤ ${B.caretP95Ms}`);
      budgetOk(s, m.all.max <= B.caretMaxMs, `slowest click → caret ${m.all.max} ms ≤ ${B.caretMaxMs}`);
      budgetCheck(s, false, m.all.p95 <= FRAME_MS, `click → caret p95 ${m.all.p95} ms within one frame (${FRAME_MS} ms)`);
      await s.shot();
    });

    await h.step("wp-arrow", "Arrow key → caret", "Press → 8 times and ← 8 times in a line, ↓ 8 times line by line, and ↓ from the last line of four pages onto the next page. Key down → the painted frame with the caret bar moved: median, p95 and max per kind and overall.", async (s) => {
      await caretStepStart();
      const stops: number[] = [];
      const m = await summarize(await caretArrows(stops));
      metrics.caretArrow = { ...m, footerStops: stops };
      for (const line of m.text) s.note(line);
      s.note(`↓ from a page's last body line: ${stops.join(", ")} press(es) on the same page (the footer's line) before the one that reached the next page`);
      s.check(stops.length > 0 && stops.every((k) => k === 0), `one ↓ from a page's last body line reaches the next page, no stop on the footer (stops: ${stops.join(", ")})`);
      budgetOk(s, m.all.p95 <= B.arrowP95Ms, `arrow → caret p95 ${m.all.p95} ms ≤ ${B.arrowP95Ms}`);
      budgetOk(s, m.all.max <= B.arrowMaxMs, `slowest arrow → caret ${m.all.max} ms ≤ ${B.arrowMaxMs}`);
      budgetCheck(s, false, m.all.p95 <= FRAME_MS, `arrow → caret p95 ${m.all.p95} ms within one frame (${FRAME_MS} ms)`);
      await s.shot();
    });

    await h.step("wp-mem", "Host memory after the run (not budgeted)", `Read the host memory once the ${REPS} documents are open and the typing and Bold edits are done. It is read here, not right after opening, because a reading taken while the background whole layout is running changes what typing measures.`, async (s) => {
      await wordIdle(30_000);
      const hm = await hostMemory();
      hostMem.open = hm;
      s.note(`host memory after ${REPS} opens, typing and Bold: ${fmtHostMemory(hm)}`);
    });
  },
};

export default scenario;
