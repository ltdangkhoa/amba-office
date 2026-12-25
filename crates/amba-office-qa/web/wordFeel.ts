/**
 * Word "feel" measuring (`w-hunt3-perf`, `w-hunt3-soak`): where a person waits
 * after the first painted frame. Besides `officePerf` (key → painted frame, host spans) it keeps
 *
 * - an IPC trace: every `invoke` with its start and end on the page clock, so an action's wait
 *   splits into "before the first call" (idle timers, queues), each command's round trip, and
 *   the paint after the last answer; the host's own span for a command is in `qa_spans`;
 * - jumps: frames where the drawn caret moves although no input came since the frame before
 *   (the optimistic caret differed from the relaid one);
 * - scrolling that also records, per page, the longest stretch it was in view but blank.
 */
import { frames, sleep } from "./dom";
import { nextPaint, r1 } from "./officePerf";
import { gaps, taskTicks } from "./openPerf";
import { placePoint, wordView } from "./word";
import { caretPt, type Pt } from "./wordHunt";

// ─── Frame-exact waits ───

/**
 * Checks `ok` once per animation frame (not `waitFor`'s 60 ms poll, which adds up to 60 ms to
 * every reading); resolves with ms from `t0` to the end of the first frame where it held.
 */
export function shownWhen(ok: () => boolean, what: string, t0: number, timeout = 20_000): Promise<number> {
  return new Promise((done, fail) => {
    const tick = () => {
      let hit = false;
      try {
        hit = ok();
      } catch {
        hit = false;
      }
      if (hit) return void setTimeout(() => done(r1(performance.now() - t0)), 0);
      if (performance.now() - t0 > timeout) return fail(new Error(`timed out waiting for ${what}`));
      requestAnimationFrame(tick);
    };
    tick();
  });
}

// ─── IPC trace ───

export interface Call {
  cmd: string;
  t0: number;
  t1: number;
  /** It was answered, and not with an error. */
  ok: boolean;
}

const calls: Call[] = [];
let traced = false;

const record = (cmd: string) => {
  const c: Call = { cmd, t0: performance.now(), t1: 0, ok: false };
  calls.push(c);
  if (calls.length > 20_000) calls.splice(0, 10_000);
  return c;
};

/**
 * Records every non-QA IPC call from now on (idempotent). `__TAURI_INTERNALS__.invoke` is
 * read-only, so the IPC transport (`fetch` of `ipc://localhost/<command>`) is wrapped instead;
 * returns how calls are traced.
 */
export function traceIpc(): string {
  if (traced) return "fetch";
  const orig = window.fetch.bind(window);
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const m = /^(?:ipc:\/\/localhost|https?:\/\/ipc\.localhost)\/([^/?#]+)/.exec(url);
    const cmd = m ? decodeURIComponent(m[1]) : "";
    if (!cmd || cmd.startsWith("qa_") || cmd.startsWith("plugin")) return orig(input, init);
    const c = record(cmd);
    try {
      const res = await orig(input, init);
      // The answer's body is read by the caller; the call ends when the body is in.
      const body = await res.arrayBuffer();
      c.ok = res.headers.get("Tauri-Response") === "ok";
      return new Response(body, { status: res.status, statusText: res.statusText, headers: res.headers });
    } finally {
      c.t1 = performance.now();
    }
  };
  traced = true;
  return "fetch";
}

/** The calls that started in [t0, t1]. */
export const callsIn = (t0: number, t1: number) => calls.filter((c) => c.t0 >= t0 && c.t0 <= t1);

/** The commands that lay a document out, for `withPagesHeld`. */
const LAYOUT_COMMANDS = ["docx_page_layout", "docx_page_layout_update"] as const;
/** The command that answers with the lines of typed text. */
const TYPED_COMMAND = "docx_typed_lines";

/** What an app calls the commands a scenario waits for. */
export interface LayoutCalls {
  /** Those that lay a document out: their answers are kept back. */
  layoutCommands: readonly string[];
  /** The one that answers with the lines of typed text. */
  typedCommand: string;
}
/** The names used when an app gives none of its own. */
export const LAYOUT_CALLS: LayoutCalls = { layoutCommands: LAYOUT_COMMANDS, typedCommand: TYPED_COMMAND };

/**
 * Waits until the layout has answered for the text typed since `t0` and the page has drawn it; `each` runs
 * on every frame before. False when it did not answer in time: the caller has judged nothing then and says so.
 * Call `traceIpc` first, and keep the pages back, or they may come before the answer.
 */
export async function typedAnswered(t0: number, each: () => void = () => {}, command: string = TYPED_COMMAND, timeout = 10_000): Promise<boolean> {
  const there = () => {
    const asked = callsIn(t0, performance.now()).filter((c) => c.cmd === command);
    return asked.length > 0 && asked.every((c) => c.t1 > 0) && asked[asked.length - 1].ok;
  };
  while (!there()) {
    if (performance.now() - t0 > timeout) return false;
    each();
    await frames(1);
  }
  await frames(3);
  return true;
}

/**
 * Where an action's `total` ms went: the wait before the first call, each call (start offset and
 * round trip), and the paint after the last answer.
 */
export function breakdown(t0: number, total: number): { wait: number; ipc: Record<string, { n: number; ms: number; maxMs: number }>; paint: number; text: string } {
  const cs = callsIn(t0, t0 + total);
  const ipc: Record<string, { n: number; ms: number; maxMs: number }> = {};
  for (const c of cs) {
    const e = (ipc[c.cmd] ??= { n: 0, ms: 0, maxMs: 0 });
    const d = (c.t1 || t0 + total) - c.t0;
    e.n++;
    e.ms = r1(e.ms + d);
    e.maxMs = Math.max(e.maxMs, r1(d));
  }
  const wait = cs.length ? r1(cs[0].t0 - t0) : r1(total);
  const lastEnd = cs.reduce((a, c) => Math.max(a, c.t1 || 0), t0);
  const paint = cs.length ? r1(t0 + total - lastEnd) : 0;
  const text = `wait ${wait} ms before the first call; ${cs.map((c) => `${c.cmd} @${r1(c.t0 - t0)} +${r1((c.t1 || t0 + total) - c.t0)}`).join(", ") || "no IPC"}; paint after the last answer ${paint} ms`;
  return { wait, ipc, paint, text };
}

// ─── Pages ───

const patchShown = () => !!wordView().el.querySelector('svg[data-patch="true"]');

/** Pages that are in the body's view. */
export function pagesInView(): number[] {
  const v = wordView();
  const body = v.el.querySelector<HTMLElement>('[data-testid="word-pages-body"]');
  if (!body) return [];
  const b = body.getBoundingClientRect();
  const out: number[] = [];
  for (const p of Array.from(body.querySelectorAll<HTMLElement>(".wpv-page"))) {
    const r = p.getBoundingClientRect();
    if (r.bottom < b.top || r.top > b.bottom) continue;
    out.push(Number(p.dataset.page ?? -1));
  }
  return out;
}

/** Every page in view is painted. */
export function viewPainted(): boolean {
  const v = wordView();
  return pagesInView().every((p) => !!v.el.querySelector(`.wpv-page[data-page="${p}"] .word-page[data-painted="true"]`));
}

// ─── Jumps ───

export interface JumpWatch {
  /** Call right before sending an input (named in the jump details). */
  input: (what?: string) => void;
  stop: () => { jumps: number; swaps: number; details: string[] };
}

/**
 * Counts caret jumps: frames where the drawn caret moved more than `tol` pt (or changed page)
 * with no input sent since the frame before; and swaps (frames where the typing patch went).
 */
export function watchJumps(tol = 1): JumpWatch {
  let on = true;
  let inputs = 0;
  let seen = 0;
  let inputAt = 0;
  let label = "";
  let last: Pt | null = null;
  let patch = patchShown();
  let jumps = 0;
  let swaps = 0;
  const details: string[] = [];
  let state = typingState();
  const tick = () => {
    if (!on) return;
    const now = caretPt();
    const was = state;
    state = typingState();
    const p = patchShown();
    if (patch && !p) swaps++;
    if (now && last && inputs === seen) {
      const dx = Math.abs(now.x - last.x);
      const dy = Math.abs(now.y - last.y);
      if (now.page !== last.page || dx > tol || dy > tol) {
        jumps++;
        if (details.length < 12) details.push(`x ${r1(dx)} y ${r1(dy)} pt${now.page !== last.page ? ` page ${last.page + 1}→${now.page + 1}` : ""}${patch && !p ? " (at the relayout)" : ""} ${Math.round(performance.now() - inputAt)} ms after ${label || `input ${inputs}`} [${stateChange(was, state, now.x - last.x)}]`);
      }
    }
    seen = inputs;
    if (now) last = now;
    patch = p;
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  return {
    input: (what = "") => {
      inputs++;
      inputAt = performance.now();
      label = what;
    },
    stop: () => {
      on = false;
      return { jumps, swaps, details };
    },
  };
}

/** What the typing model held in a frame: what a jump is compared against. */
interface TypingState {
  text: number;
  caret: number;
  saving: boolean;
  version: string;
  /** The session owns the caret; code points not yet written; a caret waiting for its layout. */
  owned: boolean;
  unsaved: number;
  pending: boolean;
}

function typingState(): TypingState {
  const v = wordView();
  const s = v.typing.session.value as { text?: string; saved?: string; caret?: number; owned?: boolean } | null;
  const text = s?.text ? Array.from(s.text).length : -1;
  const pending = !!(v.editor as unknown as { pendingCaret?: { value: unknown } }).pendingCaret?.value;
  return { text, caret: s?.caret ?? -1, saving: v.editor.saving.value, version: v.layout.value?.fileVersion ?? "", owned: !!s?.owned, unsaved: s ? text - Array.from(s.saved ?? "").length : 0, pending };
}

/** The jump's cause, as far as the frame shows it: a key applied late moves the caret forward
 * with the text; anything else moved it without the text changing. */
function stateChange(a: TypingState, b: TypingState, dx: number): string {
  const parts = [`dx ${r1(dx)}`, `text ${b.text - a.text >= 0 ? "+" : ""}${b.text - a.text}`, `caret ${b.caret - a.caret >= 0 ? "+" : ""}${b.caret - a.caret}`];
  if (a.saving !== b.saving) parts.push(b.saving ? "write started" : "write answered");
  if (a.version !== b.version) parts.push("new layout");
  parts.push(`owned ${a.owned}→${b.owned}`, `unsaved ${a.unsaved}→${b.unsaved}`, `pending caret ${a.pending}→${b.pending}`);
  return parts.join(", ");
}

// ─── Inputs ───

/** The hidden typing input. */
export function typingInput(): HTMLTextAreaElement {
  const t = wordView().el.querySelector<HTMLTextAreaElement>('[data-testid="word-type-input"]');
  if (!t) throw new Error("no typing input");
  return t;
}

export const fireChar = (ch: string) => typingInput().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: ch, bubbles: true, cancelable: true }));

export function fireKey(key: string, m: { meta?: boolean; shift?: boolean } = {}) {
  const init = { key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key, bubbles: true, cancelable: true, composed: true, metaKey: !!m.meta, shiftKey: !!m.shift };
  const t = wordView().el.querySelector<HTMLElement>('[data-testid="word-type-input"]') ?? wordView().el;
  t.dispatchEvent(new KeyboardEvent("keydown", init));
  t.dispatchEvent(new KeyboardEvent("keyup", init));
}

/** Clicks at `paragraph:offset`; ms from the pointer down to the frame with the caret moved there. */
export async function clickToCaret(paragraph: number, offset: number): Promise<number> {
  await sleep(550);
  const p = await placePoint(paragraph, offset);
  const v = wordView();
  const page = v.el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
  const r = page.getBoundingClientRect();
  const want = { x: (p.x - r.left) / v.scale.value, y: (p.y - r.top) / v.scale.value };
  const init = { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true };
  await nextPaint();
  const t0 = performance.now();
  page.dispatchEvent(new PointerEvent("pointerdown", init));
  window.dispatchEvent(new PointerEvent("pointerup", { ...init, buttons: 0 }));
  const ms = await shownWhen(() => {
    const c = caretPt();
    return !!c && c.page === p.page && Math.abs(c.x - want.x) < 6 && Math.abs(c.y - want.y) < 20;
  }, `the caret at ${paragraph}:${offset}`, t0, 5000);
  await frames(2);
  return ms;
}

// ─── Scrolling ───

export interface Fling {
  frames: number;
  intervalP95: number;
  intervalMax: number;
  longestTask: number;
  blankFrames: number;
  /** The longest time one page stayed blank while in view, ms. */
  blankMaxMs: number;
  /** Pages seen blank for longer than 200 ms. */
  blankLong: number;
}

/** Scrolls the body by `step` px per frame from the top to the bottom. */
export async function fling(step: number): Promise<Fling> {
  const v = wordView();
  const body = v.el.querySelector<HTMLElement>('[data-testid="word-pages-body"]')!;
  const k = taskTicks();
  const ts: number[] = [];
  const blankSince = new Map<number, number>();
  const longest = new Map<number, number>();
  let blankFrames = 0;
  await new Promise<void>((done) => {
    const tick = (t: number) => {
      ts.push(t);
      const inView = new Set(pagesInView());
      let blank = false;
      for (const p of inView) {
        const painted = !!v.el.querySelector(`.wpv-page[data-page="${p}"] .word-page[data-painted="true"]`);
        if (painted) {
          blankSince.delete(p);
          continue;
        }
        blank = true;
        if (!blankSince.has(p)) blankSince.set(p, t);
        longest.set(p, Math.max(longest.get(p) ?? 0, t - blankSince.get(p)!));
      }
      for (const p of Array.from(blankSince.keys())) if (!inView.has(p)) blankSince.delete(p);
      if (blank) blankFrames++;
      const end = body.scrollTop + body.clientHeight >= body.scrollHeight - 2;
      if (end || ts.length > 3000) return done();
      body.scrollTop += step;
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  const fg = gaps(ts);
  const sorted = [...fg].sort((a, b) => a - b);
  const blanks = Array.from(longest.values());
  return {
    frames: ts.length,
    intervalP95: r1(sorted[Math.min(sorted.length - 1, Math.floor(0.95 * sorted.length))] ?? 0),
    intervalMax: r1(Math.max(0, ...fg)),
    longestTask: r1(Math.max(0, ...gaps(k.stop()))),
    blankFrames,
    blankMaxMs: r1(Math.max(0, ...blanks)),
    blankLong: blanks.filter((b) => b > 200).length,
  };
}

// ─── Stats ───

export interface Stat {
  n: number;
  p50: number;
  p95: number;
  max: number;
}

export function stat(xs: number[]): Stat {
  const s = [...xs].sort((a, b) => a - b);
  const at = (p: number) => (s.length ? r1(s[Math.min(s.length - 1, Math.floor(p * s.length))]) : 0);
  return { n: s.length, p50: at(0.5), p95: at(0.95), max: r1(Math.max(0, ...s)) };
}

export const fmtStat = (s: Stat) => `p50 ${s.p50} / p95 ${s.p95} / max ${s.max} ms (n ${s.n})`;
