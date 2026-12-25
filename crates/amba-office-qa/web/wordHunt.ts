/**
 * Whole tasks in the Word page view, one recorded row per action with three readings: the caret drawn right after the key (optimistic), the
 * caret on the relaid page (truth, with `--verify-layout`), and Word's result as a check on the
 * file's text. Each row also records the notice the app shows (a refusal) and the Office
 * verifier's verdict. Pointer, IME and selection helpers the journeys share live here too.
 */
import { invoke } from "@tauri-apps/api/core";
import { frames, sleep, testId, waitFor } from "./dom";
import { officeVerify, zipPart } from "./files";
import type { Harness, StepContext } from "./harness";
import { documentXml, layoutVersion, noNotice, notice, placePoint, wordIdle, wordView } from "./word";

export { recordClipboard, type Clip } from "./clipboard";

const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const TOL = 2;

export interface Pt {
  page: number;
  x: number;
  y: number;
}

export interface Row {
  id: string;
  journey: string;
  action: string;
  opt: Pt | null;
  truth: Pt | null;
  notice: string;
  verifier: boolean;
  red: string[];
  shot: string | null;
  /** The page showed nothing before the file had the change: the caret drawn at once was not compared. */
  waited: Wait | null;
}

/**
 * The only actions after which the page may show nothing until the file has the change, and why. An action
 * names its own (`ActOptions.waits`); any other wait is red.
 */
export const WAITS = {
  enter: "where the new paragraph stands is only known from the new pages",
  tab: "a list item's new level, with its marker and indent, is only known from the new pages",
  undo: "what comes back is the file's, not what was typed: only the new pages show it",
  pages: "the text depends on the pages (a page number): its lines alone are not exact",
  command: "a command, or a paste of several paragraphs or cells, is written first and shown from the new pages",
  edge: "at the page's lower edge, and in a note, which grows upwards, only the new pages tell where a new line stands: it is typed without a caret",
} as const;
export type Wait = keyof typeof WAITS;

/** At the page's edge the caret has to be back after this long, milliseconds from the last input. */
export const EDGE_MS = 1000;

const near = (a: Pt, b: Pt, tol: number) => a.page === b.page && Math.abs(a.x - b.x) <= tol && Math.abs(a.y - b.y) <= tol;

/**
 * Judges the caret drawn at once (`opt`) by the one on the new pages (`truth`); `pre` stood before the last
 * input, `drawn` tells whether typed text was drawn before the new pages. For the reason `edge`: `seen` are all
 * carets drawn since the last input, `back` the milliseconds until one stood there again (null: not in time).
 */
export function judgeCaret(c: { pre: Pt | null; opt: Pt | null; truth: Pt | null; drawn: boolean; seen?: Pt[]; back?: number | null }, named?: Wait): { red: string | null; waited: Wait | null } {
  const { pre, opt, truth } = c;
  // No caret on the new pages: a selection, or red for another reason.
  if (!truth) return { red: null, waited: null };
  if (named === "edge") {
    // None is allowed for a while, a wrong one never: also not for a moment.
    const wrong = c.seen?.find((p) => !near(p, truth, TOL) && !(pre && near(p, pre, 0.5)));
    if (wrong) return { red: `a caret at a wrong place before the new pages: ${wrong.page}:${wrong.x.toFixed(1)},${wrong.y.toFixed(1)}`, waited: null };
    if (!opt && c.back === null) return { red: `no caret for ${EDGE_MS} ms after the last input`, waited: null };
  }
  const off = opt && (opt.page !== truth.page || Math.abs(opt.x - truth.x) > TOL || Math.abs(opt.y - truth.y) > TOL);
  if (opt && !off) return { red: null, waited: null };
  const still = !opt || (!!pre && pre.page === opt.page && Math.abs(pre.x - opt.x) < 0.5 && Math.abs(pre.y - opt.y) < 0.5);
  const waits = (!c.drawn && still) || (named === "edge" && !opt);
  if (waits && named) return { red: null, waited: named };
  const where = opt
    ? `optimistic caret off by x ${Math.abs(opt.x - truth.x).toFixed(1)} y ${Math.abs(opt.y - truth.y).toFixed(1)} pt (page ${opt.page}→${truth.page})`
    : "no caret drawn before the new pages";
  return { red: waits ? `the page waited for the file, and no reason is named: ${where}` : where, waited: null };
}

/** The caret bar drawn on the page, in page points (null when none is drawn). */
export function caretPt(): Pt | null {
  const el = wordView().el.querySelector<HTMLElement>('[data-caret="true"]');
  const page = el?.closest<HTMLElement>(".wpv-page");
  if (!el || !page) return null;
  const s = wordView().scale.value;
  return { page: Number(page.dataset.page ?? 0), x: parseFloat(el.style.left) / s, y: parseFloat(el.style.top) / s };
}

/** Waits until what was typed is written and laid out (no typing patch left). */
export async function settled() {
  await wordIdle(20_000).catch(() => null);
  await waitFor(() => !wordView().el.querySelector('svg[data-patch="true"]'), "the typed text laid out", 10_000).catch(() => null);
  await sleep(250);
}

/** Every paragraph of the file in document order (table cells included), NFC text. */
export function parasOf(xml: string): string[] {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const body = doc.getElementsByTagNameNS(W, "body")[0];
  return Array.from(body.getElementsByTagNameNS(W, "p")).map((p) =>
    Array.from(p.getElementsByTagNameNS(W, "*"))
      .map((e) => (e.localName === "t" ? (e.textContent ?? "") : e.localName === "tab" && e.parentElement?.localName === "r" ? "\t" : ""))
      .join("")
      .normalize("NFC"),
  );
}

/** A check of the file after an action: null when Word's result holds, else what is wrong. */
export type Expect = (paras: string[], xml: string) => string | null;

export interface ActOptions {
  expect?: Expect;
  /** A notice is the expected outcome (a refusal Word also makes). */
  refusal?: boolean;
  /** Skip the optimistic-vs-truth caret comparison (selections, pointer moves). */
  noCaret?: boolean;
  /** Why the page may wait for the file after this action. When it does not wait, its caret is judged like any other. */
  waits?: Wait;
  /** Notices that only inform (a mode change, "accepted 1 change"): not a refusal. */
  okNotice?: RegExp;
  /** A further check after the action (another part of the package, the page): null when it holds. */
  extra?: () => Promise<string | null>;
}

export class Journey {
  constructor(
    readonly h: Harness,
    readonly rows: Row[],
    readonly name: string,
    public abs: string,
  ) {}

  /**
   * Runs `act` as one checklist step and records its row. An action of several inputs calls
   * `mark()` just before its last one: the caret read after it is compared with the caret at the
   * mark, so the layouts the earlier inputs caused are not taken for the last input's.
   */
  async act(id: string, action: string, act: (mark: () => void) => Promise<void>, o: ActOptions = {}): Promise<boolean> {
    return this.h.step(id, `${this.name}: ${action}`, `${action}: the file holds Word's result, no unexpected notice, the Office verifier passes, the caret drawn at once matches the relaid one within ${TOL} pt${o.waits ? `, or the page waits: ${WAITS[o.waits]}` : ""}.`, async (s: StepContext) => {
      await noNotice(8000).catch(() => null);
      let v0 = layoutVersion();
      let pre = caretPt();
      await act(() => {
        v0 = layoutVersion();
        pre = caretPt();
      });
      let opt = caretPt();
      let drawn = false;
      const carets = opt ? [opt] : [];
      const t0 = performance.now();
      let seen = "";
      while (performance.now() - t0 < 700 && layoutVersion() === v0) {
        const now = caretPt();
        if (now) carets.push(now);
        opt = now ?? opt;
        seen ||= notice();
        drawn ||= !!wordView().el.querySelector('svg[data-patch="true"]');
        await frames(1);
      }
      let back: number | null = 0;
      if (o.waits === "edge" && !opt) {
        await waitFor(caretPt, "the caret back", Math.max(1, EDGE_MS - (performance.now() - t0))).catch(() => null);
        back = caretPt() ? performance.now() - t0 : null;
        s.note(`the caret was back ${back === null ? "too late" : `after ${back.toFixed(0)} ms`}`);
      }
      await settled();
      const truth = caretPt();
      const info = /^(Undone|Redone|Đã hoàn tác|Đã làm lại)$/;
      const raw = notice() || seen;
      const shown = info.test(raw) || o.okNotice?.test(raw) ? "" : raw;
      const red: string[] = [];
      if (shown && !o.refusal) red.push(`notice "${shown}"`);
      if (!shown && o.refusal) red.push("no notice for a refused action");
      const caret = o.noCaret ? { red: null, waited: null } : judgeCaret({ pre, opt, truth, drawn, seen: carets, back }, o.waits);
      if (caret.red) red.push(caret.red);
      if (caret.waited) s.note(`the page waited for the file: ${WAITS[caret.waited]}`);
      if (!o.noCaret && !truth && !wordView().selection.range.value) red.push("no caret after the action");
      let paras: string[] = [];
      let xml = "";
      try {
        xml = await documentXml(this.abs);
        paras = parasOf(xml);
      } catch (e) {
        red.push(`file unreadable: ${String(e)}`);
      }
      const bad = o.expect && paras.length ? o.expect(paras, xml) : null;
      if (bad) red.push(bad);
      const more = o.extra ? await o.extra().catch((e) => String(e)) : null;
      if (more) red.push(more);
      const problems = await officeVerify(this.abs).then(
        (r) => r.problems,
        (e) => [String(e)],
      );
      const v = { passed: !problems.length };
      if (problems.length) red.push(`verifier: ${problems.join(" | ").slice(0, 200)}`);
      if (red.length) s.note(`file: ${JSON.stringify(paras.slice(0, 30)).slice(0, 1500)}`);
      const f = (p: Pt | null) => (p ? `${p.page}:${p.x.toFixed(1)},${p.y.toFixed(1)}` : "none");
      await s.shot();
      this.rows.push({ id, journey: this.name, action, opt, truth, notice: shown, verifier: v.passed, red, shot: s.shots[0] ?? null, waited: caret.waited });
      s.check(!red.length, `opt ${f(opt)} truth ${f(truth)}${shown ? ` notice "${shown}"` : ""}${red.length ? `: ${red.join("; ")}` : ""}`);
    });
  }
}

// ─── Expectations ───

const nfc = (t: string) => t.normalize("NFC");
/** Some paragraph equals `t`. */
export const has =
  (...ts: string[]): Expect =>
  (ps) => {
    const miss = ts.filter((t) => !ps.includes(nfc(t)));
    return miss.length ? `no paragraph ${miss.map((m) => JSON.stringify(m)).join(", ")}` : null;
  };
/** No paragraph contains `t`. */
export const lacks =
  (...ts: string[]): Expect =>
  (ps) => {
    const hit = ts.filter((t) => ps.some((p) => p.includes(nfc(t))));
    return hit.length ? `still holds ${hit.map((m) => JSON.stringify(m)).join(", ")}` : null;
  };
/** Paragraphs `ts` in a row, in this order. */
export const seq =
  (...ts: string[]): Expect =>
  (ps) => {
    const want = ts.map(nfc);
    for (let i = 0; i + want.length <= ps.length; i++) if (want.every((w, k) => ps[i + k] === w)) return null;
    const near = ps.findIndex((p) => p === want[0]);
    return `paragraphs ${JSON.stringify(want)} not in a row (from ${near}: ${JSON.stringify(ps.slice(Math.max(0, near), near + want.length + 1))})`;
  };
export const all =
  (...es: Expect[]): Expect =>
  (ps, x) =>
    es.map((e) => e(ps, x)).filter(Boolean).join("; ") || null;

// ─── Pointer and keyboard ───

function pointerInit(x: number, y: number, extra: PointerEventInit = {}): PointerEventInit {
  return { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true, ...extra };
}

function pageEl(page: number): HTMLElement {
  return wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${page}"]`)!;
}

/** Double click on code point `offset` of `paragraph` (selects the word). */
export async function dblclickText(paragraph: number, offset: number): Promise<void> {
  await sleep(550);
  const p = await placePoint(paragraph, offset);
  for (let i = 0; i < 2; i++) {
    pageEl(p.page).dispatchEvent(new PointerEvent("pointerdown", pointerInit(p.x, p.y)));
    window.dispatchEvent(new PointerEvent("pointerup", pointerInit(p.x, p.y, { buttons: 0 })));
    await frames(1);
  }
  await frames(2);
  await sleep(120);
}

/** A pointer drag from one text place to another (across paragraphs and pages). */
export async function dragText(from: [number, number], to: [number, number]): Promise<void> {
  await sleep(550);
  const a = await placePoint(from[0], from[1]);
  const b = await placePoint(to[0], to[1]);
  pageEl(a.page).dispatchEvent(new PointerEvent("pointerdown", pointerInit(a.x, a.y)));
  for (let i = 1; i <= 8; i++) {
    window.dispatchEvent(new PointerEvent("pointermove", pointerInit(a.x + ((b.x - a.x) * i) / 8, a.y + ((b.y - a.y) * i) / 8)));
    await frames(1);
  }
  window.dispatchEvent(new PointerEvent("pointerup", pointerInit(b.x, b.y, { buttons: 0 })));
  await frames(2);
  await sleep(120);
}

async function input(): Promise<HTMLTextAreaElement> {
  return (await testId("word-type-input", wordView().el, 5000)) as HTMLTextAreaElement;
}

/**
 * A word typed through a marked-text IME (macOS Telex/VNI, WebKit order): compositionstart,
 * then per keystroke keydown 229, beforeinput `insertCompositionText`, compositionupdate and
 * input with the marked text so far, then compositionend with the committed word.
 */
export async function imeCompose(updates: string[], commit = updates[updates.length - 1]): Promise<void> {
  const t = await input();
  t.dispatchEvent(new CompositionEvent("compositionstart", { data: "", bubbles: true }));
  for (const u of updates) {
    t.dispatchEvent(new KeyboardEvent("keydown", { key: "Process", keyCode: 229, isComposing: true, bubbles: true, cancelable: true } as KeyboardEventInit));
    t.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertCompositionText", data: u, isComposing: true, bubbles: true, cancelable: true }));
    t.value = u;
    t.dispatchEvent(new CompositionEvent("compositionupdate", { data: u, bubbles: true }));
    t.dispatchEvent(new InputEvent("input", { inputType: "insertCompositionText", data: u, isComposing: true, bubbles: true }));
    await frames(1);
  }
  t.dispatchEvent(new CompositionEvent("compositionend", { data: commit, bubbles: true }));
  t.dispatchEvent(new KeyboardEvent("keyup", { key: "Process", keyCode: 229, bubbles: true } as KeyboardEventInit));
  await frames(2);
}

/**
 * A word typed through a backspace-rewrite IME (as some Telex keyboards do): plain characters,
 * and for each rewrite a Backspace key per replaced character, then the new characters.
 * `plan` items are text to insert, or a number of Backspaces.
 */
export async function imeRewrite(plan: Array<string | number>): Promise<void> {
  const t = await input();
  for (const p of plan) {
    if (typeof p === "number") {
      for (let i = 0; i < p; i++) {
        const init = { key: "Backspace", code: "Backspace", bubbles: true, cancelable: true, composed: true };
        t.dispatchEvent(new KeyboardEvent("keydown", init));
        t.dispatchEvent(new KeyboardEvent("keyup", init));
      }
    } else for (const ch of Array.from(p)) t.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: ch, bubbles: true, cancelable: true }));
  }
  await frames(2);
}

/** ⌘V of `text` (and `html` when given) on the viewer's hidden input. */
export async function pasteClip(text: string, html?: string): Promise<void> {
  const t = await input();
  t.focus({ preventScroll: true });
  const data = new DataTransfer();
  if (html) data.setData("text/html", html);
  data.setData("text/plain", text);
  t.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  await frames(2);
}

/** Scrolls page by page until `paragraph` is on a painted page (long documents paint lazily). */
export async function reveal(paragraph: number): Promise<void> {
  const v = wordView();
  const found = () => !!v.probe.point(paragraph, 0);
  if (found()) return;
  const body = v.el.querySelector<HTMLElement>('[data-testid="word-pages-body"]');
  for (const top of v.tops.value) {
    if (body) body.scrollTop = top;
    for (let k = 0; k < 10 && !found(); k++) await sleep(60);
    if (found()) return;
  }
}

/** The file's bytes, for byte-equal undo checks. */
export async function bytesOf(abs: string): Promise<Uint8Array> {
  return new Uint8Array(await invoke<ArrayBuffer>("qa_file_bytes", { path: abs }));
}

// ─── Expectations on the paragraph's XML ───

function paraEl(xml: string, start: string): Element | null {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const want = nfc(start);
  return (
    Array.from(doc.getElementsByTagNameNS(W, "p")).find((p) =>
      Array.from(p.getElementsByTagNameNS(W, "t"))
        .map((t) => t.textContent ?? "")
        .join("")
        .normalize("NFC")
        .startsWith(want),
    ) ?? null
  );
}
const val = (e: Element | undefined) => e?.getAttributeNS(W, "val") ?? e?.getAttribute("w:val") ?? null;

/** The paragraph starting `start` is a list item at `level` (null: not in a list). */
export const level =
  (start: string, lvl: number | null): Expect =>
  (_, xml) => {
    const p = paraEl(xml, start);
    if (!p) return `no paragraph starting ${JSON.stringify(start)}`;
    const num = p.getElementsByTagNameNS(W, "numPr")[0];
    const got = num ? Number(val(num.getElementsByTagNameNS(W, "ilvl")[0]) ?? 0) : null;
    const off = num && val(num.getElementsByTagNameNS(W, "numId")[0]) === "0";
    const now = off ? null : got;
    return now === lvl ? null : `${JSON.stringify(start)} at list level ${now} (Word ${lvl})`;
  };

/** Every text run of the paragraph starting `start` is bold. */
export const bold =
  (start: string): Expect =>
  (_, xml) => {
    const p = paraEl(xml, start);
    if (!p) return `no paragraph starting ${JSON.stringify(start)}`;
    const runs = Array.from(p.getElementsByTagNameNS(W, "r")).filter((r) => r.getElementsByTagNameNS(W, "t").length);
    const plain = runs.filter((r) => {
      const b = r.getElementsByTagNameNS(W, "rPr")[0]?.getElementsByTagNameNS(W, "b")[0];
      return !b || ["0", "false"].includes(val(b) ?? "");
    });
    return plain.length ? `${plain.length}/${runs.length} runs of ${JSON.stringify(start)} not bold` : null;
  };

/** The paragraph starting `start` is centred. */
export const centred =
  (start: string): Expect =>
  (_, xml) => {
    const p = paraEl(xml, start);
    const jc = p && val(p.getElementsByTagNameNS(W, "pPr")[0]?.getElementsByTagNameNS(W, "jc")[0]);
    return jc === "center" ? null : `${JSON.stringify(start)} aligned ${jc ?? "left"} (Word centre)`;
  };

/** A page break stands before the paragraph starting `start` (break run or pageBreakBefore). */
export const breakBefore =
  (start: string): Expect =>
  (_, xml) => {
    const i = xml.indexOf(start.normalize("NFC"));
    const before = i >= 0 ? xml.slice(Math.max(0, i - 800), i) : "";
    return /w:br w:type="page"|w:pageBreakBefore/.test(before) ? null : `no page break before ${JSON.stringify(start)}`;
  };

// ─── Other parts, the page and the clipboard ───

/** The paragraphs of package part `part` (a header, footer or notes part), NFC; null when absent. */
export async function partParas(abs: string, part: string): Promise<string[] | null> {
  const xml = await zipPart(abs, part);
  if (xml === null) return null;
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "p")).map((p) =>
    Array.from(p.getElementsByTagNameNS(W, "t"))
      .map((t) => t.textContent ?? "")
      .join("")
      .normalize("NFC"),
  );
}

/** A check that part `part` has a paragraph containing `text` (or none, with `absent`). */
export const partHas =
  (abs: () => string, part: string, text: string, absent = false) =>
  async (): Promise<string | null> => {
    const ps = await partParas(abs(), part);
    const hit = !!ps?.some((p) => p.includes(nfc(text)));
    if (hit === !absent) return null;
    return `${part} ${absent ? "still holds" : "lacks"} ${JSON.stringify(text)} (${ps ? JSON.stringify(ps.filter(Boolean)).slice(0, 300) : "no part"})`;
  };

/** A double click at page point (x, y) in pt of page `page` (enters a header or footer). */
export async function dblclickPage(page: number, x: number, y: number): Promise<void> {
  await sleep(550);
  const el = pageEl(page);
  const r = el.getBoundingClientRect();
  const k = wordView().scale.value;
  el.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, button: 0, clientX: r.left + x * k, clientY: r.top + y * k }));
  await frames(2);
  await sleep(200);
}
