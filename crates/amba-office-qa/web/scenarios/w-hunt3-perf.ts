/**
 * Where a person waits in Word after the first painted frame. On synthetic reports of
 * about 1, 10, 30 and 100 pages (`perf-docx-<sections>`: headings, paragraphs, a bullet list and
 * a table per section, pictures, header and footer), three runs each:
 *
 * - typing and Enter: last key → the relaid page shown, caret jumps per 100 keys, keys pressed
 *   while a write is in flight;
 * - open: click → first page painted, click → every page laid out;
 * - scroll: frame time and blank pages while flinging through 30 and 100 pages;
 * - click → caret; Bold, centre, bullets, Table ▸ row below, page break → change shown; ⌘Z/⌘⇧Z;
 * - an IME composition update → painted; zoom in/out and a narrower window → pages repainted;
 * - save: how long the file stays busy after a burst.
 *
 * Every step asserts the limits, so a fix proves itself here. The slowest sample of each
 * item carries its breakdown (wait before the first IPC call, each call's round trip, paint after
 * the last answer; host spans from `qa_spans`). Run without `--verify-layout` (it adds a full
 * layout per edit). The ten-minute mixed-typing run is `w-hunt3-soak`.
 */
import { byTestId, click, frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { control, pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import { fmtSpans, hostSpans, nextPaint, r1, spanSummary } from "../officePerf";
import { clickText, paragraphs, paraIndex, wordReady, wordView } from "../word";
import { breakdown, callsIn, clickToCaret, shownWhen, fireChar, fireKey, fling, fmtStat, pagesInView, stat, traceIpc, typingInput, viewPainted, watchJumps, type Stat } from "../wordFeel";
import { reveal, settled } from "../wordHunt";
import type { Scenario } from "../scenario";

/** Limits (ms unless named). */
export const LIMIT = {
  final: 150,
  jumpsPer100: 2,
  openFirst: 800,
  openWhole30: 3000,
  scrollFrame: 20,
  blankMs: 200,
  click: 50,
  action: 150,
  undo: 150,
  ime: 30,
  zoom: 300,
  saveBlock: 100,
};

/** Sizes: label, sections of `perf-docx-<n>` (about 1.4 pages each), the section typed in. */
export const SIZES = [
  { label: "1p", sections: 1, at: 1 },
  { label: "10p", sections: 7, at: 4 },
  { label: "30p", sections: 21, at: 11 },
  { label: "100p", sections: 71, at: 36 },
];
const RUNS = 3;
const EDIT = (l: string) => `desk/Edit-${l}.docx`;
const OPEN = (l: string, r: number) => `desk/Open-${l}-${r}.docx`;
const TEXT = "Hợp đồng được ký kết giữa hai bên theo quy định pháp luật hiện hành và có hiệu lực ngay. ";
const KEY_GAP_MS = 90;
/** A pause inside a burst longer than the 400 ms write idle: the next keys land during a write. */
const HESITATE_MS = 450;
/** A pause after a burst: the relaid page has long landed (it once took 1.5 s). */
const PAUSE_MS = 2200;

interface Row {
  item: string;
  size: string;
  stat: Stat;
  limit: number;
  pass: boolean;
  slowest?: string;
}

export const rows: Row[] = [];
const extra: Record<string, unknown> = {};

function record(s: StepContext, item: string, size: string, xs: number[], limit: number, slow?: Array<{ ms: number; why: string }>): Stat {
  const st = stat(xs.filter((x) => Number.isFinite(x)));
  const failed = xs.length - st.n;
  const worst = slow?.length ? slow.reduce((a, b) => (b.ms > a.ms ? b : a)) : undefined;
  const pass = failed === 0 && st.p95 <= limit;
  rows.push({ item, size, stat: st, limit, pass, slowest: worst?.why });
  s.note(`${item} [${size}]: ${fmtStat(st)}${failed ? `, ${failed} timed out` : ""}${worst ? ` · slowest ${worst.ms} ms: ${worst.why}` : ""}`);
  s.check(pass, `${item} [${size}] p95 ${st.p95} ms ≤ ${limit}${failed ? ` (${failed} samples never showed)` : ""}`);
  return st;
}

const body = () => byTestId("word-pages-body", wordView().el)!;
const anchor = (sec: number, k: number) => `Mục ${sec}, đoạn ${k}:`;
const paraCount = () => paragraphs().size;
const hasText = (t: string) => {
  const want = t.normalize("NFC");
  for (const text of paragraphs().values()) if (text.normalize("NFC").includes(want)) return true;
  return false;
};

/** Snapshot of the decoded pages, those in view and those kept beside them. */
function shownPages(): { v0: string; lists: Map<number, unknown> } {
  const v = wordView();
  return { v0: v.layout.value?.fileVersion ?? "", lists: new Map(v.lists.value) };
}

/**
 * Runs `act` and returns ms until a page has a new picture from a new file version and every page in
 * view has one. Not only a page in view may change: an empty row put above an equal one at the foot of
 * a page leaves that page as it was and adds the row to the next. This rests on the viewer setting the
 * layout and all its changed pages in one step (`useWordPages`): if pages ever come one by one, only a
 * change of a page in view may count, unless the list of changed pages names none in view.
 */
async function toChange(act: () => void | Promise<void>, what: string): Promise<{ ms: number; why: string }> {
  await settled();
  const before = shownPages();
  await hostSpans();
  await nextPaint();
  const t0 = performance.now();
  await act();
  const v = wordView();
  try {
    const ms = await shownWhen(() => {
      const l = v.layout.value;
      if (!l || l.fileVersion === before.v0 || v.editor.saving.value) return false;
      const inView = pagesInView();
      return [...v.lists.value].some(([p, list]) => list !== before.lists.get(p)) && inView.every((p) => v.lists.value.has(p));
    }, what, t0, 6000);
    return { ms, why: `${breakdown(t0, ms).text} · host ${fmtSpans(spanSummary(await hostSpans()))}` };
  } catch {
    const l = v.layout.value;
    const inView = pagesInView();
    const state = `version ${l?.fileVersion === before.v0 ? "same" : "new"}, saving ${v.editor.saving.value}, in view ${inView.map((p) => `${p + 1}${v.lists.value.get(p) !== before.lists.get(p) ? "*" : ""}${v.lists.value.has(p) ? "" : "?"}`).join(" ")}`;
    return { ms: NaN, why: `${what}: no change shown in 6 s (${state}); notice "${(byTestId("word-edit-notice", v.el)?.textContent ?? "").trim()}"; ${breakdown(t0, 6000).text}` };
  }
}

/** Scrolls `paragraph`'s page into view and waits until it is painted (reveal() can stop at a
 * paragraph that is laid out but whose page is not mounted). */
async function show(paragraph: number): Promise<void> {
  const v = wordView();
  const f = v.layout.value!.fragments.find((x) => x.paragraph === paragraph);
  if (!f) return reveal(paragraph);
  body().scrollTop = Math.max(0, (v.tops.value[f.page] ?? 0) - 40);
  await waitFor(() => v.el.querySelector(`.wpv-page[data-page="${f.page}"] .word-page[data-painted="true"]`), `page ${f.page + 1} painted`, 10_000);
  await frames(2);
}

// ─── Typing and Enter ───

/**
 * One run of 100 inputs in five bursts of 20 (bursts 2 and 4 end with Enter), with a hesitation
 * inside each burst so keys land during a write; after each burst the time until the relaid page
 * is shown. Returns per-burst finals, per-key latencies (and those sent during a write), jumps.
 */
async function typingRun(sec: number, k: number, offset: number) {
  const para = paraIndex(anchor(sec, k));
  await reveal(para);
  await clickText(para, offset);
  await settled();
  await hostSpans();
  const v = wordView();
  const chars = Array.from(TEXT.repeat(3));
  let ci = 0;
  const typing: Array<{ ms: number; why: string }> = [];
  const enters: Array<{ ms: number; why: string }> = [];
  const keys: number[] = [];
  const duringWrite: number[] = [];
  const jw = watchJumps();
  const started = performance.now();
  for (let b = 0; b < 5; b++) {
    const enter = b === 1 || b === 3;
    let last = "";
    let n0 = paraCount();
    let tLast = 0;
    for (let i = 0; i < 20; i++) {
      const isEnter = enter && i === 19;
      const writing = v.editor.saving.value;
      jw.input(`burst ${b + 1} key ${i + 1}${isEnter ? " (Enter)" : ""}`);
      if (!isEnter) n0 = paraCount();
      const t0 = performance.now();
      if (isEnter) fireKey("Enter");
      else {
        const ch = chars[ci++ % chars.length];
        last = (last + ch).slice(-8);
        fireChar(ch);
      }
      tLast = t0;
      const ms = r1((await nextPaint()) - t0);
      keys.push(ms);
      if (writing) duringWrite.push(ms);
      await sleep(i === 9 ? HESITATE_MS : Math.max(0, KEY_GAP_MS - ms));
    }
    const ok = enter ? () => paraCount() > n0 : () => hasText(last);
    let ms = NaN;
    try {
      ms = await shownWhen(() => !v.editor.saving.value && !v.el.querySelector('svg[data-patch="true"]') && ok() && viewPainted(), "the relaid page", tLast, 20_000);
    } catch {
      /* never shown */
    }
    (enter ? enters : typing).push({ ms, why: Number.isFinite(ms) ? breakdown(tLast, ms).text : "never shown" });
    await sleep(Math.max(0, PAUSE_MS - (Number.isFinite(ms) ? ms : 0)));
  }
  const j = jw.stop();
  await settled();
  return { typing, enters, keys, duringWrite, typedSec: (performance.now() - started) / 1000, jumps: j.jumps, swaps: j.swaps, details: j.details, host: spanSummary(await hostSpans()) };
}

export async function typingStep(h: Harness, size: (typeof SIZES)[number]) {
  await h.step(`h3-type-${size.label}`, `Typing and Enter, ${size.label}`, `Three runs of 100 inputs (5 bursts of 20, two ending with Enter; a ${HESITATE_MS} ms hesitation in each so keys land during a write): last key → relaid page shown p95 ≤ ${LIMIT.final} ms for typing and Enter; ≤ ${LIMIT.jumpsPer100} caret jumps per 100 keys; a key sent during a write paints within ${LIMIT.saveBlock} ms.`, async (s) => {
    const all = { typing: [] as Array<{ ms: number; why: string }>, enters: [] as Array<{ ms: number; why: string }>, keys: [] as number[], during: [] as number[], jumps: [] as number[] };
    const offsets = [40, 22, 60];
    // Writes and Doc-Ops revisions per minute of typing (how often the idle writes).
    const per = { writes: 0, revisions: 0, sec: 0 };
    for (let r = 0; r < RUNS; r++) {
      const m = await typingRun(size.at, [2, 4, 6][r], offsets[r]);
      all.typing.push(...m.typing);
      all.enters.push(...m.enters);
      all.keys.push(...m.keys);
      all.during.push(...m.duringWrite);
      all.jumps.push(m.jumps);
      per.writes += (m.host["docx.edit"]?.n ?? 0) + (m.host["docx.split"]?.n ?? 0);
      per.revisions += m.host["docx.edit.revision"]?.n ?? 0;
      per.sec += m.typedSec;
      s.note(`[run ${r + 1}] jumps ${m.jumps} (relayout swaps ${m.swaps}) ${m.details.join("; ")} · host ${fmtSpans(m.host)}`);
    }
    record(s, "key → relaid page (typing)", size.label, all.typing.map((x) => x.ms), LIMIT.final, all.typing);
    record(s, "Enter → relaid page", size.label, all.enters.map((x) => x.ms), LIMIT.final, all.enters);
    const ks = stat(all.keys);
    const perMin = (n: number) => r1((n * 60) / Math.max(per.sec, 1));
    s.note(`writes ${per.writes} (${perMin(per.writes)}/min), revisions ${per.revisions} (${perMin(per.revisions)}/min) in ${r1(per.sec)} s of typing`);
    extra[`writesPerMin-${size.label}`] = { writes: perMin(per.writes), revisions: perMin(per.revisions) };
    s.note(`key → first paint: ${fmtStat(ks)}`);
    record(s, "key during a write → paint", size.label, all.during, LIMIT.saveBlock);
    const jumps = Math.max(...all.jumps);
    rows.push({ item: "caret jumps per 100 keys", size: size.label, stat: { n: RUNS, p50: stat(all.jumps).p50, p95: jumps, max: jumps }, limit: LIMIT.jumpsPer100, pass: jumps <= LIMIT.jumpsPer100 });
    s.check(jumps <= LIMIT.jumpsPer100, `caret jumps per 100 keys ${all.jumps.join(", ")} ≤ ${LIMIT.jumpsPer100}`);
    await s.shot();
  });
}

// ─── Click, format, undo ───

async function clickStep(h: Harness, size: (typeof SIZES)[number]) {
  await h.step(`h3-click-${size.label}`, `Click → caret, ${size.label}`, `Twelve clicks on text in view (four per run): pointer down → caret drawn there p95 ≤ ${LIMIT.click} ms.`, async (s) => {
    const xs: number[] = [];
    for (let r = 0; r < RUNS; r++) {
      const p = paraIndex(anchor(size.at, 1 + r));
      await reveal(p);
      for (const [dp, off] of [[0, 5], [1, 30], [0, 50], [1, 2]] as const) {
        const target = paraIndex(anchor(size.at, 1 + r + dp));
        xs.push(await clickToCaret(target, off).catch(() => NaN));
      }
    }
    record(s, "click → caret", size.label, xs, LIMIT.click);
  });
}

/** Clicks an item of a format bar menu opened beforehand (the timing starts at the item). */
function clickItem(id: string) {
  const el = byTestId(id);
  if (!el) throw new Error(`no menu item ${id}`);
  click(el);
}

/** The first table cell paragraph "Năm nay" after section `sec`'s last paragraph. */
function tableCell(sec: number): number {
  const after = paraIndex(anchor(sec, 6));
  for (const [i, text] of paragraphs()) if (i > after && text.startsWith("Năm nay")) return i;
  throw new Error(`no table after section ${sec}`);
}

async function formatStep(h: Harness, size: (typeof SIZES)[number]) {
  await h.step(`h3-format-${size.label}`, `Format bar, Table menu, page break, ⌘Z/⌘⇧Z, ${size.label}`, `Three runs of Bold on a word, centre, bullets, Table ▸ row below and a page break, each followed by ⌘Z and ⌘⇧Z: action → change shown p95 ≤ ${LIMIT.action} ms; ⌘Z and ⌘⇧Z → change shown p95 ≤ ${LIMIT.undo} ms.`, async (s) => {
    const acts: Array<{ ms: number; why: string }> = [];
    const undos: Array<{ ms: number; why: string }> = [];
    const redos: Array<{ ms: number; why: string }> = [];
    const per: Record<string, number[]> = {};
    for (let r = 0; r < RUNS; r++) {
      const k = [3, 5, 1][r];
      const p = () => paraIndex(anchor(size.at, k));
      const list: Array<[string, () => Promise<void>, () => void | Promise<void>]> = [
        ["Bold", async () => (await show(p()), await clickText(p(), 0), await clickText(p(), 3, true)), () => pressControl("bold")],
        ["centre", async () => (await show(p()), await clickText(p(), 8), click(await control("align"))), () => clickItem("fb-align-center")],
        ["bullets", async () => (await show(p()), await clickText(p(), 8)), () => pressControl("bullets")],
        ["row below", async () => (await show(tableCell(size.at)), await clickText(tableCell(size.at), 2), click(await control("table"))), () => clickItem("fb-table-rowBelow")],
        ["page break", async () => (await show(p()), await clickText(p(), 20)), () => pressControl("pageBreak")],
      ];
      for (const [name, prep, act] of list) {
        try {
          await prep();
        } catch (e) {
          s.note(`[run ${r + 1}] ${name}: could not place the caret (${String(e)})`);
          continue;
        }
        const a = await toChange(act, name);
        acts.push({ ms: a.ms, why: `${name}: ${a.why}` });
        (per[name] ??= []).push(a.ms);
        const u = await toChange(() => fireKey("z", { meta: true }), `⌘Z ${name}`);
        undos.push({ ms: u.ms, why: `⌘Z ${name}: ${u.why}` });
        const d = await toChange(() => fireKey("z", { meta: true, shift: true }), `⌘⇧Z ${name}`);
        redos.push({ ms: d.ms, why: `⌘⇧Z ${name}: ${d.why}` });
        for (const [k, x] of [[name, a], [`⌘Z ${name}`, u], [`⌘⇧Z ${name}`, d]] as const) if (!Number.isFinite(x.ms) || x.ms > LIMIT.action) s.note(`[run ${r + 1}] ${k} ${x.ms} ms: ${x.why.slice(0, 400)}`);
      }
    }
    s.note(`per action: ${Object.entries(per).map(([k, xs]) => `${k} ${fmtStat(stat(xs.filter(Number.isFinite)))}`).join("; ")}`);
    record(s, "format/table/page break → shown", size.label, acts.map((x) => x.ms), LIMIT.action, acts);
    record(s, "⌘Z → shown", size.label, undos.map((x) => x.ms), LIMIT.undo, undos);
    record(s, "⌘⇧Z → shown", size.label, redos.map((x) => x.ms), LIMIT.undo, redos);
    await s.shot();
  });
}

// ─── IME, zoom, save ───

const WORDS: string[][] = [
  ["v", "vi", "vie", "viê", "viêt", "việt"],
  ["đ", "đu", "đuo", "đươ", "đươc", "được"],
  ["n", "ng", "ngh", "nghi", "nghiê", "nghiên"],
];

async function imeStep(h: Harness, size: (typeof SIZES)[number]) {
  await h.step(`h3-ime-${size.label}`, `IME composition, ${size.label}`, `Three Telex words per run (marked text, WebKit event order): each composition update → the marked text painted p95 ≤ ${LIMIT.ime} ms.`, async (s) => {
    const xs: number[] = [];
    for (let r = 0; r < RUNS; r++) {
      const p = paraIndex(anchor(size.at, [2, 4, 6][r]));
      await reveal(p);
      await clickText(p, 25);
      await settled();
      for (const w of WORDS) {
        const t = typingInput();
        t.dispatchEvent(new CompositionEvent("compositionstart", { data: "", bubbles: true }));
        for (const u of w) {
          const t0 = performance.now();
          t.dispatchEvent(new KeyboardEvent("keydown", { key: "Process", keyCode: 229, isComposing: true, bubbles: true, cancelable: true } as KeyboardEventInit));
          t.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertCompositionText", data: u, isComposing: true, bubbles: true, cancelable: true }));
          t.value = u;
          t.dispatchEvent(new CompositionEvent("compositionupdate", { data: u, bubbles: true }));
          t.dispatchEvent(new InputEvent("input", { inputType: "insertCompositionText", data: u, isComposing: true, bubbles: true }));
          const comp = () => Array.from(wordView().el.querySelectorAll('[data-comp="true"]')).map((e) => e.textContent ?? "").join("").normalize("NFC");
          xs.push(await shownWhen(() => comp() === u.normalize("NFC"), `marked "${u}"`, t0, 3000).catch(() => NaN));
          await sleep(80);
        }
        t.dispatchEvent(new CompositionEvent("compositionend", { data: w[w.length - 1], bubbles: true }));
        t.dispatchEvent(new KeyboardEvent("keyup", { key: "Process", keyCode: 229, bubbles: true } as KeyboardEventInit));
        fireChar(" ");
        await frames(2);
      }
      await settled();
    }
    record(s, "IME update → painted", size.label, xs, LIMIT.ime);
  });
}

async function zoomStep(h: Harness, size: (typeof SIZES)[number]) {
  await h.step(`h3-zoom-${size.label}`, `Zoom and resize, ${size.label}`, `Three runs of zoom in, zoom out, fit, and the window 40% narrower then back: action → every page in view repainted at the new size p95 ≤ ${LIMIT.zoom} ms.`, async (s) => {
    const v = wordView();
    const zooms: number[] = [];
    const resizes: number[] = [];
    const host = v.el;
    const relaid = async (act: () => void, what: string) => {
      await waitFor(() => viewPainted(), "pages in view painted", 10_000);
      const s0 = v.scale.value;
      await nextPaint();
      const t0 = performance.now();
      act();
      return shownWhen(() => v.scale.value !== s0 && viewPainted(), what, t0, 10_000).catch(() => NaN);
    };
    // The zoom sits in the preview header, one for each open tab: the last one is the tab opened last.
    const btn = (id: string) => byTestId(id, v.el) ?? [...document.querySelectorAll<HTMLElement>(`[data-testid="${id}"]`)].pop()!;
    click(btn("word-pages-zoom-fit"));
    await sleep(500);
    for (let r = 0; r < RUNS; r++) {
      zooms.push(await relaid(() => click(btn("word-pages-zoom-in")), "zoom in"));
      zooms.push(await relaid(() => click(btn("word-pages-zoom-out")), "zoom out"));
      zooms.push(await relaid(() => click(btn("word-pages-zoom-fit")), "fit"));
      await sleep(300);
      const w0 = host.style.width;
      resizes.push(await relaid(() => void (host.style.width = `${Math.round(host.clientWidth * 0.6)}px`), "narrower"));
      resizes.push(await relaid(() => void (host.style.width = w0), "back"));
      await sleep(300);
    }
    record(s, "zoom → relaid", size.label, zooms, LIMIT.zoom);
    record(s, "resize → relaid", size.label, resizes, LIMIT.zoom);
  });
}

async function saveStep(h: Harness, size: (typeof SIZES)[number]) {
  await h.step(`h3-save-${size.label}`, `Save after a burst, ${size.label}`, `Three bursts of 60 keys 40 ms apart, then keys every 100 ms for 3 s: the file busy time after each burst, and every key sent while a write is in flight paints within ${LIMIT.saveBlock} ms.`, async (s) => {
    const v = wordView();
    const busy: number[] = [];
    const during: number[] = [];
    for (let r = 0; r < RUNS; r++) {
      const p = paraIndex(anchor(size.at, [1, 3, 5][r]));
      await reveal(p);
      await clickText(p, 25);
      await settled();
      for (const ch of Array.from(TEXT.slice(0, 60))) {
        fireChar(ch);
        await nextPaint();
        await sleep(40);
      }
      const tLast = performance.now();
      await sleep(1000);
      await waitFor(() => !v.editor.saving.value, "the write done", 20_000).catch(() => null);
      const w = callsIn(tLast, performance.now()).find((c) => c.cmd === "docx_edit_paragraph");
      if (w) busy.push(r1(w.t1 - w.t0));
      s.note(`[run ${r + 1}] write started ${w ? r1(w.t0 - tLast) : "—"} ms after the last key, busy ${w ? r1(w.t1 - w.t0) : "—"} ms`);
      const tEnd = performance.now() + 3000;
      while (performance.now() < tEnd) {
        const writing = v.editor.saving.value;
        const t0 = performance.now();
        fireChar("x");
        const ms = r1((await nextPaint()) - t0);
        if (writing) during.push(ms);
        await sleep(100);
      }
      await settled();
    }
    const b = stat(busy);
    extra[`saveBusy-${size.label}`] = b;
    s.note(`file busy after a burst: ${fmtStat(b)}`);
    record(s, "key during a write → paint (save)", size.label, during, LIMIT.saveBlock);
  });
}

// ─── Open, scroll ───

async function openStep(h: Harness, size: (typeof SIZES)[number]) {
  await h.step(`h3-open-${size.label}`, `Open, ${size.label}`, `Open three fresh copies: click → first page painted p95 ≤ ${LIMIT.openFirst} ms; click → every page laid out ≤ ${LIMIT.openWhole30} ms (30 pages and fewer).`, async (s) => {
    const first: number[] = [];
    const whole: number[] = [];
    const views = () => (window as unknown as { __ambaWordViewers?: unknown[] }).__ambaWordViewers?.length ?? 0;
    for (let r = 1; r <= RUNS; r++) {
      await hostSpans();
      const before = views();
      // An app without a control to click is timed from the call that opens the file.
      const row = await host().openControl?.(OPEN(size.label, r));
      await nextPaint();
      const t0 = performance.now();
      const opened = row ? click(row) : openFromTree(OPEN(size.label, r));
      await waitFor(() => views() > before, "the new Word view", 30_000);
      first.push(await shownWhen(() => !!wordView().el.querySelector('.wpv-page[data-page="0"] .word-page[data-painted="true"]'), "page 1 painted", t0, 60_000));
      whole.push(await shownWhen(() => !!wordView().layout.value && !wordView().layout.value!.partial, "every page laid out", t0, 60_000));
      await opened;
      const sp = spanSummary(await hostSpans());
      s.note(`[open ${r}] first page ${first[first.length - 1]} ms, all laid out ${whole[whole.length - 1]} ms, ${wordView().layout.value?.pageCount} pages · host ${fmtSpans(sp)} · ${breakdown(t0, whole[whole.length - 1]).text}`);
      await sleep(400);
    }
    extra[`pages-${size.label}`] = wordView().layout.value?.pageCount;
    record(s, "open → first page", size.label, first, LIMIT.openFirst);
    if (size.sections <= 21) record(s, "open → all laid out", size.label, whole, LIMIT.openWhole30);
    else {
      const st = stat(whole);
      rows.push({ item: "open → all laid out", size: size.label, stat: st, limit: NaN, pass: true });
      s.note(`open → all laid out [${size.label}] ${fmtStat(st)} (no limit set)`);
    }
  });
}

async function scrollStep(h: Harness, size: (typeof SIZES)[number]) {
  await h.step(`h3-scroll-${size.label}`, `Fling through ${size.label}`, `Three flings from the top to the end at 250 px a frame: frame interval p95 ≤ ${LIMIT.scrollFrame} ms; no page in view blank longer than ${LIMIT.blankMs} ms.`, async (s) => {
    const intervals: number[] = [];
    const blank: number[] = [];
    await waitFor(() => !wordView().layout.value?.partial, "whole layout", 60_000);
    for (let r = 0; r < RUNS; r++) {
      body().scrollTop = 0;
      await waitFor(() => viewPainted(), "the top painted", 10_000);
      await sleep(500);
      await hostSpans();
      const f = await fling(250);
      intervals.push(f.intervalP95);
      blank.push(f.blankMaxMs);
      s.note(`[run ${r + 1}] ${f.frames} frames, interval p95 ${f.intervalP95} ms max ${f.intervalMax} ms, longest task ${f.longestTask} ms; ${f.blankFrames} frames with a blank page, longest blank ${f.blankMaxMs} ms, ${f.blankLong} pages blank > ${LIMIT.blankMs} ms · host ${fmtSpans(spanSummary(await hostSpans()))}`);
    }
    record(s, "fling frame interval (p95 per run)", size.label, intervals, LIMIT.scrollFrame);
    record(s, "page blank in view (longest per run)", size.label, blank, LIMIT.blankMs);
  });
}

const scenario: Scenario = {
  ref: "w-hunt3-perf",
  title: "Word feel: where the user waits after the first paint",
  async run(h: Harness) {
    h.stepDeadlineMs = 600_000;
    rows.length = 0;
    const files: Array<[string, string]> = [];
    for (const z of SIZES) {
      if (z.sections <= 21) files.push([`perf-docx-${z.sections}`, EDIT(z.label)]);
      for (let r = 1; r <= RUNS; r++) files.push([`perf-docx-${z.sections}`, OPEN(z.label, r)]);
    }
    const ok = await h.step("h3-0", "Open the project", "Fifteen synthetic reports of 1, 10, 30 and 100 pages.", async () => {
      await projectWith(h, "Word Hunt 3", files);
      traceIpc();
    });
    if (!ok) return;
    for (const z of SIZES) {
      await openStep(h, z);
      // The last opened copy is the view in front (a reopened tab would find an older viewer).
      if (z.label === "30p" || z.label === "100p") await scrollStep(h, z);
    }
    for (const z of SIZES.filter((x) => x.sections <= 21)) {
      const opened = await h.step(`h3-edit-${z.label}`, `Open ${EDIT(z.label)}`, "The document opens laid out.", async () => {
        await openFromTree(EDIT(z.label));
        await wordReady(60_000);
        await waitFor(() => !wordView().layout.value?.partial, "whole layout", 60_000);
        await settled();
      });
      if (!opened) continue;
      await typingStep(h, z);
      await clickStep(h, z);
      await imeStep(h, z);
      await saveStep(h, z);
      await formatStep(h, z);
      await zoomStep(h, z);
    }
    h.metrics = { limits: LIMIT, rows, extra };
  },
};

export default scenario;
