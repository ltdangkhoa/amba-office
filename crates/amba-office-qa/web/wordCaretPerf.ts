/**
 * Click → caret and arrow key → caret for `word-perf`.
 *
 * One sample is the time from the input event to the end of the first painted frame whose DOM
 * has the caret bar (`[data-caret="true"]`) at its new place. The place is checked in each
 * frame's animation callback, so before that frame paints; the frame's end is a `setTimeout(0)`
 * after it, as `officePerf.nextPaint`. Inputs are not aligned to a frame (a pause comes before
 * each one), so a sample includes the wait for the next frame, as a real input's does.
 * `domMs` is when the DOM first had the caret there (right after Vue's flush, else at the frame).
 * Every IPC call the input started inside the timed window is listed (`wordFeel.traceIpc`).
 */
import { sleep, waitFor } from "./dom";
import { fmtSpans, hostSpans, max, median, p95, r1, spanSummary } from "./officePerf";
import { placePoint, wordView } from "./word";
import { callsIn, fireKey, pagesInView, traceIpc } from "./wordFeel";

/** The caret bar on the pages, page points (top and height); null when none is drawn. */
export interface Bar {
  page: number;
  x: number;
  y: number;
  h: number;
}

export function caretBar(): Bar | null {
  const el = wordView().el.querySelector<HTMLElement>('[data-caret="true"]');
  const page = el?.closest<HTMLElement>(".wpv-page");
  if (!el || !page) return null;
  const s = wordView().scale.value;
  return { page: Number(page.dataset.page ?? 0), x: parseFloat(el.style.left) / s, y: parseFloat(el.style.top) / s, h: parseFloat(el.style.height) / s };
}

export interface Sample {
  kind: string;
  ms: number;
  domMs: number;
  /** When the frame that shows it began (its animation callback); `ms - rafMs` is that frame's
   * style, layout and paint. */
  rafMs: number;
  /** Non-QA IPC calls started between the input and the painted frame. */
  ipc: string[];
}

/** Sends `fire` and waits for the painted frame where `ok` holds (see the file comment). */
export async function inputToCaret(kind: string, fire: () => void, ok: () => boolean, what: string, timeout = 5000): Promise<Sample> {
  const t0 = performance.now();
  fire();
  // Vue patches the DOM in a microtask the handler queued; these two run after it.
  await Promise.resolve();
  await Promise.resolve();
  let domMs = ok() ? r1(performance.now() - t0) : -1;
  for (;;) {
    const tRaf = await new Promise<number>((done) => requestAnimationFrame(() => done(ok() ? performance.now() : -1)));
    if (tRaf >= 0) {
      if (domMs < 0) domMs = r1(tRaf - t0);
      const t1 = await new Promise<number>((done) => setTimeout(() => done(performance.now()), 0));
      return { kind, ms: r1(t1 - t0), domMs, rafMs: r1(tRaf - t0), ipc: callsIn(t0, t1).map((c) => c.cmd) };
    }
    if (performance.now() - t0 > timeout) throw new Error(`timed out waiting for ${what}`);
  }
}

const body = () => wordView().el.querySelector<HTMLElement>('[data-testid="word-pages-body"]')!;
const painted = (page: number) => !!wordView().el.querySelector(`.wpv-page[data-page="${page}"] .word-page[data-painted="true"]`) && !!wordView().textOf(page);

/** Brings `page` into view and waits until it is painted with its text (never timed). */
export async function showPage(page: number): Promise<void> {
  if (!pagesInView().includes(page) || !painted(page)) {
    body().scrollTop = Math.max(0, wordView().tops.value[page] - 40);
  }
  await waitFor(() => painted(page), `page ${page + 1} painted`, 15_000);
  await sleep(200);
}

/** The page of a paragraph's character `offset`. */
export function pageOf(paragraph: number, offset: number): number {
  const frags = wordView().layout.value!.fragments.filter((f) => f.paragraph === paragraph);
  const f = frags.find((x) => offset >= x.start && offset < x.end) ?? frags[0];
  if (!f) throw new Error(`paragraph ${paragraph} is not in the layout`);
  return f.page;
}

/** A click at `paragraph:offset` as a person's pointer, timed to the caret drawn there. */
export async function clickCaret(kind: string, paragraph: number, offset: number): Promise<Sample> {
  await showPage(pageOf(paragraph, offset));
  // Clicks in a row at one spot count as a double click: keep them apart.
  await sleep(550);
  const p = await placePoint(paragraph, offset);
  const v = wordView();
  const page = v.el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
  const r = page.getBoundingClientRect();
  const want = { x: (p.x - r.left) / v.scale.value, y: (p.y - r.top) / v.scale.value };
  const there = () => {
    const c = caretBar();
    return !!c && c.page === p.page && Math.abs(c.x - want.x) < 3 && want.y >= c.y - 1 && want.y <= c.y + c.h + 1;
  };
  if (there()) throw new Error(`the caret is already at ${paragraph}:${offset}`);
  const init = { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true };
  return inputToCaret(kind, () => {
    page.dispatchEvent(new PointerEvent("pointerdown", init));
    window.dispatchEvent(new PointerEvent("pointerup", { ...init, buttons: 0 }));
  }, there, `the caret at ${paragraph}:${offset}`);
}

/** An untimed click that puts the caret at `paragraph:offset` (a case's starting place). */
export async function placeCaret(paragraph: number, offset: number): Promise<void> {
  await clickCaret("setup", paragraph, offset).catch(async (e) => {
    if (!String(e).includes("already")) throw e;
  });
  await sleep(150);
}

/** One arrow key, timed to the caret drawn where `moved(before, after)` says it should be. */
export async function arrowCaret(kind: string, key: string, moved: (before: Bar, after: Bar) => boolean): Promise<Sample> {
  await sleep(90);
  const before = caretBar();
  if (!before) throw new Error("no caret before the key");
  const fmt = (b: Bar | null) => (b ? `page ${b.page + 1} x ${r1(b.x)} y ${r1(b.y)}` : "none");
  return inputToCaret(kind, () => fireKey(key), () => {
    const c = caretBar();
    return !!c && (c.page !== before.page || c.x !== before.x || c.y !== before.y) && moved(before, c);
  }, `the caret moved by ${key} (${kind})`).catch((e) => {
    throw new Error(`${String(e)}; caret before ${fmt(before)}, now ${fmt(caretBar())}`);
  });
}

export const sameLine = (a: Bar, b: Bar) => a.page === b.page && Math.abs(a.y - b.y) < 1;

export interface CaseStat {
  n: number;
  median: number;
  p95: number;
  max: number;
  domMedian: number;
  domMax: number;
  /** Input → start of the frame that shows it (waiting for the frame). */
  rafMedian: number;
  /** That frame's own work (style, layout, paint): `ms - rafMs`. */
  frameMedian: number;
  frameMax: number;
}

export function caseStat(xs: Sample[]): CaseStat {
  const ms = xs.map((x) => x.ms);
  const dom = xs.map((x) => x.domMs);
  const frame = xs.map((x) => r1(x.ms - x.rafMs));
  return { n: xs.length, median: median(ms), p95: p95(ms), max: max(ms), domMedian: median(dom), domMax: max(dom), rafMedian: median(xs.map((x) => x.rafMs)), frameMedian: median(frame), frameMax: max(frame) };
}

export const fmtCase = (k: string, c: CaseStat) => `${k}: median ${c.median} / p95 ${c.p95} / max ${c.max} ms (n ${c.n}; DOM had it at median ${c.domMedian}, max ${c.domMax} ms; its frame began at median ${c.rafMedian} ms and took median ${c.frameMedian}, max ${c.frameMax} ms)`;

/** Per kind and overall statistics, the IPC calls in the timed windows and the host's spans. */
export async function summarize(samples: Sample[]): Promise<{ all: CaseStat; byKind: Record<string, CaseStat>; ipc: Record<string, number>; host: ReturnType<typeof spanSummary>; text: string[] }> {
  const kinds = [...new Set(samples.map((x) => x.kind))];
  const byKind = Object.fromEntries(kinds.map((k) => [k, caseStat(samples.filter((x) => x.kind === k))]));
  const ipc: Record<string, number> = {};
  for (const x of samples) for (const c of x.ipc) ipc[c] = (ipc[c] ?? 0) + 1;
  const host = spanSummary(await hostSpans());
  const all = caseStat(samples);
  const text = [
    ...kinds.map((k) => fmtCase(k, byKind[k])),
    fmtCase("all", all),
    `IPC calls inside the timed windows: ${Object.entries(ipc).map(([k, n]) => `${k} ×${n}`).join(", ") || "none"} · host spans over the step (setup clicks and scrolling included): ${fmtSpans(host)}`,
  ];
  return { all, byKind, ipc, host, text };
}

/** Starts the IPC trace and clears the host's spans before a caret step. */
export async function caretStepStart(): Promise<void> {
  traceIpc();
  await hostSpans();
}
