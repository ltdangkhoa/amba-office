/**
 * The Slides text editing sweep: how well ordinary typing works on decks that look
 * like real ones. The synthetic corpus (`pptx-edit-*` fixtures, 13 mixed Vietnamese company
 * decks) is opened one deck at a time; on every text paragraph
 * (capped per deck, the cap is logged) a person double-clicks it on the slide canvas (the real
 * entry path: `SlideDeckViewer` dblclick -> `useSlideTyping`), then, on the typing textarea as
 * the keyboard and the browser send them, types "x" at the start, middle and end and presses
 * Backspace, presses Enter in the middle and Backspace at the start of the new paragraph (a
 * join), presses Delete at the end (a join with the next paragraph) and replaces a selection in
 * the middle. Each action is recorded as done / refused-specific (the viewer's notice says why:
 * field, frame, math ...) / refused-generic / nothing (no text change and no notice, e.g.
 * paragraphs the canvas cannot enter at all) / error (a restore that failed). After each done
 * action the file passes the Office verifier; per deck a kept edit is saved, the deck is
 * reopened from the file tree and the text is read back. Every action goes to `metrics.rows`;
 * `metrics.summary` has the totals and a table by reason. Notes are not swept (the notes pane has its
 * own editor). Table cells and group children are swept like any paragraph (they are
 * addressed by their own text body, `editShape` + `cell`). Backspace at a shape's first
 * paragraph start and Delete at its last paragraph end must do nothing: done, reason "noop".
 * Format: per paragraph, select all and press ⌘B; the slide's bold flags change, the file
 * verifies and one ⌘Z restores them (table cells, group children and field paragraphs included).
 * Level and caret: per paragraph, Tab at the paragraph start then Shift+Tab (in a
 * table cell Alt+Shift+→ then Alt+Shift+←, since Tab moves between cells there; the
 * `lvl` attributes change and come back), ⌘B with the caret inside a word (only that word turns
 * bold, as in PowerPoint, one ⌘Z undoes it), and, outside typing, a pointer selection over the
 * paragraph + Tab (`slide_shift_levels`: table cells and group children included) + one ⌘Z.
 * Run it with `--verify-layout --timeout 2700`.
 */
import { caretWord } from "amba-office-vue";
import type { PptxSlideLayout, SlideProbe, SlideProbeParagraph } from "amba-office-vue/slides";
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileSlides, pickThumb, stripShows, viewer } from "../slides";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

/** The corpus: fixture names (`pptx-edit-<name>`). */
const DECKS = [
  "tieu-de-noi-dung",
  "da-cap-bullet",
  "hop-chu-nhat",
  "hinh-nhom",
  "bang-so-lieu",
  "ghi-chu-dien-gia",
  "lien-ket",
  "truong-so-trang",
  "dinh-dang-tron",
  "tu-dong-co-chu",
  "chu-doc-cjk",
  "master-ke-thua",
  "bao-cao-tong-hop",
];
const ENV = (import.meta as unknown as { env?: Record<string, string> }).env ?? {};
/** Editable paragraphs swept per deck (evenly spread); 0 = all. */
const CAP = Number(ENV.VITE_PEDIT_CAP ?? 10);
/** Paragraphs the canvas cannot enter that are tried per deck. */
const NO_ENTRY_CAP = 3;
const ONLY = (ENV.VITE_PEDIT_DECKS ?? "").split(",").filter(Boolean);
/** Notices that do not say why. */
const GENERIC = new Set(["slides_text_refused_unsupported", "canvas_edit_failed"]);

type Result = "done" | "refused-specific" | "refused-generic" | "nothing" | "error";
interface Outcome {
  action: string;
  result: Result;
  key?: string;
  reason?: string;
  detail?: string;
  verify?: string[];
}
interface Row extends Outcome {
  doc: string;
  slide: number;
  p: number;
  text: string;
  tags: string[];
}
interface Par {
  slide: number;
  shape: string;
  /** The text body: the shape holding it and the table cell (`editShape|cell`). */
  body: string;
  para: number | null;
  text: string;
  editable: boolean;
  /** The paragraph's index in the layout's paragraph list (stable for a restored deck). */
  index: number;
}
interface Ref<T> {
  value: T;
}
interface Hook {
  el: HTMLElement;
  probe: SlideProbe;
  layout: Ref<PptxSlideLayout | null>;
  current: Ref<number>;
}

const cps = (s: string) => Array.from(s);
const NFC = (s: string) => s.normalize("NFC");
const u16 = (s: string, cp: number) => cps(s).slice(0, cp).join("").length;

function hook(): Hook {
  const v = viewer();
  const all = (window as unknown as { __ambaSlideViewers?: Hook[] }).__ambaSlideViewers ?? [];
  const h = all.find((x) => x.el === v) ?? [...all].reverse().find((x) => x.el?.isConnected);
  if (!h) throw new Error("no slide view mounted (dev hook __ambaSlideViewers missing)");
  return h;
}
const layout = () => hook().layout.value!;
const main = () => hook().el.querySelector<HTMLElement>('[data-testid="slides-main"]');
const input = () => hook().el.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]');
const overlay = () => hook().el.querySelector('[data-testid="slide-typing-overlay"]');
const warnNow = () => (hook().el.querySelector<HTMLElement>('[data-testid="slides-edit-notice"].warn')?.textContent ?? "").trim();

interface Snap {
  slide: number;
  shape: string;
  body: string;
  para: number | null;
  text: string;
}
interface DeckParagraph extends SlideProbeParagraph {
  slide: number;
  /** Its number on the slide, the layout's and the master's text counted too. */
  number: number;
}
/** The paragraphs of the deck, in slide and drawing order. */
function paragraphs(): DeckParagraph[] {
  const { probe, layout } = hook();
  if (!layout.value) throw new Error("no layout");
  // A paragraph has one entry per line, one after another.
  const numbers = layout.value.texts.filter((t, i, all) => t.slide !== all[i - 1]?.slide || t.paragraph !== all[i - 1].paragraph).map((t) => t.paragraph);
  return Array.from({ length: probe.slideCount() }, (_, slide) => probe.paragraphs(slide).map((p) => ({ ...p, slide }))).flat().map((p, i) => ({ ...p, number: numbers[i] }));
}
/** A paragraph a person can type in: one of a text shape or of a table cell. */
const isEditable = (p: DeckParagraph) => p.paragraph !== null && /^\d+$/.test(p.shape);
const bodyOf = (p: DeckParagraph) => `${p.shape}|${p.cell ?? ""}`;
const snap = (): Snap[] => paragraphs().map((p) => ({ slide: p.slide, shape: p.outer, body: bodyOf(p), para: p.paragraph, text: NFC(p.text) }));
const sig = (s: Snap[]) => s.map((x) => `${x.slide}|${x.body}|${x.para}|${x.text}`).join("\n");
const find = (s: Snap[], p: Par) => s.find((x) => x.slide === p.slide && x.body === p.body && x.para === p.para);

/** The app's text keys of the notices that refuse an edit. */
let noticeKeys: readonly string[] = [];

/** The key and reason of the notice text on screen (a text key found by its wording in any language). */
function noticeKey(text: string): { key: string; detail?: string } {
  for (const k of noticeKeys) {
    for (const raw of host().texts(k)) {
      const [head] = raw.split("{");
      if (raw.includes("{") ? text.startsWith(head) : text === raw) return { key: k, detail: raw.includes("{") ? text.slice(head.length) : undefined };
    }
  }
  return { key: "unknown_notice", detail: text };
}
const short = (key: string) => key.replace(/^slides_text_refused_/, "refused-").replace(/^canvas_edit_/, "");

/** `now` around where it first differs from `was`. */
function changed(now: Snap[], was: Snap[]): string {
  if (now.length !== was.length) return `${now.length}/${was.length} paragraphs`;
  const k = now.findIndex((x, i) => x.text !== was[i].text);
  return k < 0 ? "no text changed" : `p${k} now ${JSON.stringify(cps(now[k].text).slice(0, 40).join(""))} (was ${JSON.stringify(cps(was[k].text).slice(0, 40).join(""))})`;
}

/** Waits for an earlier warning to go, so the next one is the action's own. */
const noWarn = () => waitFor(() => !warnNow(), "the previous notice to clear", 12_000).catch(() => undefined);

/** Runs `act` and tells what happened: `ok()` holds (the file caught up), a warning was shown, or neither. */
async function attempt(action: string, ok: () => boolean, act: () => Promise<void> | void, quick = false): Promise<Outcome> {
  await noWarn();
  const before = snap();
  try {
    await act();
  } catch (e) {
    return { action, result: "error", detail: String(e instanceof Error ? e.message : e).slice(0, 140) };
  }
  const got = await waitFor(() => (ok() ? "done" : warnNow() ? "refused" : null), "the edit", quick ? 1000 : 5000).catch(() => "none");
  if (got === "done") {
    await waitFor(() => !overlay(), "the file to catch up with the text", 5000).catch(() => undefined);
    return { action, result: "done" };
  }
  if (got === "refused") {
    const n = noticeKey(warnNow());
    return { action, result: GENERIC.has(n.key) ? "refused-generic" : "refused-specific", key: n.key, reason: short(n.key), detail: n.detail };
  }
  return { action, result: "nothing", detail: changed(snap(), before) };
}

// ─── The pointer and keyboard ───

function pointer(type: string, x: number, y: number, target: Element) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
  target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
}

/** A double-click on the paragraph's first line, as the WebView sends it; true when the typing textarea appears. */
async function begin(p: Par): Promise<boolean> {
  const l = layout();
  const para = paragraphs().find((q) => q.slide === p.slide && q.outer === p.shape && bodyOf(q) === p.body && q.paragraph === p.para && (p.para !== null || q.number === p.index));
  const line = para?.lines[0];
  const m = main();
  if (!line || !m) return false;
  const r = m.getBoundingClientRect();
  const k = r.width / l.width;
  const x = r.left + (line.x + Math.min(line.w / 4, 40)) * k;
  const y = r.top + (line.y + line.h / 2) * k;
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
  return !!(await waitFor(() => input(), "the typing textarea", 1500).catch(() => null));
}

function setSel(ta: HTMLTextAreaElement, a: number, b: number) {
  ta.focus({ preventScroll: true });
  ta.setSelectionRange(u16(ta.value, a), u16(ta.value, b));
  ta.dispatchEvent(new Event("select", { bubbles: true }));
  ta.dispatchEvent(new KeyboardEvent("keyup", { key: "ArrowRight", bubbles: true }));
}
function typeChar(ta: HTMLTextAreaElement, ch: string) {
  ta.dispatchEvent(new KeyboardEvent("keydown", { key: ch, bubbles: true, cancelable: true }));
  ta.setRangeText(ch, ta.selectionStart, ta.selectionEnd, "end");
  ta.dispatchEvent(new InputEvent("input", { inputType: "insertText", data: ch, bubbles: true }));
}
/** Backspace / Delete: the view's keydown, then the browser's own default on the textarea. */
function deleteKey(ta: HTMLTextAreaElement, key: "Backspace" | "Delete") {
  const proceed = ta.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  if (!proceed) return;
  let [s, e] = [ta.selectionStart, ta.selectionEnd];
  if (s === e) {
    if (key === "Backspace" && s > 0) s -= Array.from(ta.value.slice(0, s)).pop()!.length;
    else if (key === "Delete" && e < ta.value.length) e += Array.from(ta.value.slice(e))[0].length;
    else return; // the textarea does nothing at its ends: the view has no join
  }
  ta.setRangeText("", s, e, "end");
  ta.dispatchEvent(new InputEvent("input", { inputType: key === "Backspace" ? "deleteContentBackward" : "deleteContentForward", bubbles: true }));
}

/** Backspace at the first paragraph's start / Delete at the last one's end: done
 * ("noop") when nothing changed, no notice showed and the session is still open. */
async function edgeNoop(action: string, ta: HTMLTextAreaElement, at: number, key: "Backspace" | "Delete"): Promise<Outcome> {
  await noWarn();
  const before = sig(snap());
  const value = ta.value;
  setSel(ta, at, at);
  deleteKey(ta, key);
  await sleep(700);
  if (warnNow()) {
    const n = noticeKey(warnNow());
    return { action, result: GENERIC.has(n.key) ? "refused-generic" : "refused-specific", key: n.key, reason: short(n.key), detail: n.detail };
  }
  if (sig(snap()) !== before || input()?.value !== value) return { action, result: "error", reason: "edge-changed", detail: "the text changed at the shape's first/last paragraph" };
  return { action, result: "done", reason: "noop" };
}

/** Esc leaves edit mode (writing what is typed), a refused text is discarded; ⌘Z walks back until
 * the deck reads as `orig`. */
async function restore(orig: string): Promise<boolean> {
  const discard = hook().el.querySelector<HTMLElement>('[data-testid="slides-held-discard"]');
  if (discard) click(discard);
  await frames(1);
  const ta = input();
  if (ta) press("Escape", {}, ta);
  await waitFor(() => !input() && !overlay(), "edit mode to end", 6000).catch(() => undefined);
  await sleep(250);
  for (let k = 0; k < 8 && sig(snap()) !== orig; k++) {
    const was = sig(snap());
    (document.activeElement as HTMLElement | null)?.blur();
    hook().el.focus({ preventScroll: true });
    press("z", { meta: true }, hook().el);
    await waitFor(() => sig(snap()) !== was, "the undo", 2500).catch(() => undefined);
    await sleep(150);
  }
  return sig(snap()) === orig;
}

// ─── What each paragraph is (tags from the file) ───

interface Entry {
  shapeTags: string[];
  paras: Array<{ key: string; tags: string[] }>;
}
const A = "http://schemas.openxmlformats.org/drawingml/2006/main";
const P = "http://schemas.openxmlformats.org/presentationml/2006/main";
const tkey = (s: string) => NFC(s).replace(/[^\p{L}\p{N}]/gu, "");

async function slideTags(abs: string, deck: string): Promise<Map<string, Entry>> {
  const out = new Map<string, Entry>();
  const slides = await fileSlides(abs);
  for (let i = 0; i < slides.length; i++) {
    const xml = (await zipPart(abs, slides[i].part)) ?? "";
    const doc = new DOMParser().parseFromString(xml, "application/xml");
    const tree = doc.getElementsByTagNameNS(P, "spTree")[0];
    for (const c of Array.from(tree?.children ?? [])) {
      if (!["sp", "grpSp", "graphicFrame", "pic", "cxnSp"].includes(c.localName)) continue;
      const id = c.getElementsByTagNameNS(P, "cNvPr")[0]?.getAttribute("id") ?? "";
      const tags: string[] = [];
      const phEl = c.getElementsByTagNameNS(P, "ph")[0];
      if (c.localName === "grpSp") tags.push("group");
      else if (c.localName === "graphicFrame") tags.push(c.getElementsByTagNameNS(A, "tbl").length ? "table" : "object");
      else if (phEl) tags.push(`ph-${phEl.getAttribute("type") ?? "body"}`);
      else if (c.getElementsByTagNameNS(P, "cNvSpPr")[0]?.getAttribute("txBox")) tags.push("textbox");
      else tags.push("shape");
      const bp = c.getElementsByTagNameNS(A, "bodyPr")[0];
      if (bp?.getAttribute("vert")) tags.push(`vert:${bp.getAttribute("vert")}`);
      if (bp?.getAttribute("numCol")) tags.push("columns");
      for (const f of ["normAutofit", "spAutoFit", "noAutofit"]) if (bp?.getElementsByTagNameNS(A, f).length) tags.push(f);
      if (c.getElementsByTagNameNS(A, "xfrm")[0]?.getAttribute("rot")) tags.push("rotated");
      if (deck === "master-ke-thua") tags.push("inherited-styles");
      const paras = Array.from(c.getElementsByTagNameNS(A, "p")).map((p) => {
        const t: string[] = [];
        const pPr = Array.from(p.children).find((x) => x.localName === "pPr");
        const lvl = Number(pPr?.getAttribute("lvl") ?? 0);
        if (lvl) t.push(`lvl${lvl}`);
        for (const b of ["buChar", "buAutoNum", "buNone"]) if (pPr?.getElementsByTagNameNS(A, b).length) t.push(b);
        if (p.getElementsByTagNameNS(A, "hlinkClick").length) t.push("hyperlink");
        for (const f of Array.from(p.getElementsByTagNameNS(A, "fld"))) t.push(`field:${f.getAttribute("type")}`);
        if (p.getElementsByTagNameNS(A, "br").length) t.push("line-break");
        const rprs = new Set(Array.from(p.getElementsByTagNameNS(A, "rPr")).map((r) => Array.from(r.attributes).filter((a) => !["lang", "dirty", "altLang"].includes(a.name)).map((a) => `${a.name}=${a.value}`).join(",") + r.children.length));
        if (rprs.size > 1) t.push("mixed-runs");
        if (p.getElementsByTagNameNS(A, "rPr")[0]?.getAttribute("baseline")) t.push("script");
        const txt = Array.from(p.getElementsByTagNameNS(A, "t")).map((x) => x.textContent ?? "").join("");
        if (/[぀-ヿ㐀-鿿가-힯]/u.test(txt)) t.push("cjk");
        return { key: tkey(txt), tags: t };
      });
      out.set(`${i}|${id}`, { shapeTags: tags, paras });
    }
  }
  return out;
}

function tagsOf(map: Map<string, Entry>, p: Par): string[] {
  const e = map.get(`${p.slide}|${p.shape}`);
  if (!e) return ["untagged"];
  const k = tkey(p.text);
  const para = (p.para !== null && e.paras[p.para]?.key === k ? e.paras[p.para] : e.paras.find((x) => x.key === k)) ?? null;
  return [...e.shapeTags, ...(para?.tags ?? [])];
}

// ─── One paragraph ───

/** Paragraph indexes to sweep: at most `cap`, evenly spread (0 = all). */
function pick<T>(all: T[], cap: number): T[] {
  if (!cap || all.length <= cap) return all;
  return Array.from(new Set(Array.from({ length: cap }, (_, k) => Math.round((k * (all.length - 1)) / (cap - 1))))).map((k) => all[k]);
}

async function sweep(p: Par, orig: string, abs: string): Promise<Outcome[]> {
  const out: Outcome[] = [];
  const t0 = p.text;
  const c0 = cps(t0);
  const n = c0.length;
  const here = () => find(snap(), p)?.text ?? null;
  const count = () => snap().length;
  const total = count();
  const verified = async (o: Outcome) => {
    if (o.result !== "done") return o;
    const v = await officeVerify(abs);
    return v.problems.length ? { ...o, verify: v.problems } : o;
  };
  const back = async (what: string) => {
    if (sig(snap()) === orig && !warnNow()) return;
    if (!(await restore(orig))) out.push({ action: "restore", result: "error", detail: `the text did not come back after ${what} and undo: ${snap().length} paragraphs now, ${orig.split("\n").length} before` });
  };
  /** The typing textarea, beginning a session when none is open. */
  const session = async (action: string): Promise<HTMLTextAreaElement | null> => {
    const have = input();
    if (have) return have;
    if (await begin(p)) return input();
    out.push({ action, result: "nothing", reason: "begin-failed", detail: "the double-click did not open the typing textarea" });
    return null;
  };

  // Type "x" at the start / middle / end, then Backspace.
  for (const [where, at] of [["start", 0], ["middle", Math.floor(n / 2)], ["end", n]] as Array<[string, number]>) {
    if (where !== "start" && n < 2) continue;
    const typed = [...c0.slice(0, at), "x", ...c0.slice(at)].join("");
    const ta = await session(`type@${where}`);
    if (!ta) return out;
    const a = await attempt(`type@${where}`, () => here() === typed, () => {
      setSel(ta, at, at);
      typeChar(ta, "x");
    });
    out.push(await verified(a));
    if (a.result === "done") {
      const t2 = input();
      if (t2) out.push(await attempt(`backspace@${where}`, () => here() === t0, () => deleteKey(t2, "Backspace")));
    }
    await back(`type@${where}`);
  }
  // Delete at the end joins the next paragraph of the shape (the textarea has nothing to delete there).
  const next = snap().find((x) => x.slide === p.slide && x.body === p.body && x.para === (p.para ?? -2) + 1);
  if (next) {
    const ta = await session("delete@end");
    if (ta) {
      out.push(await attempt("delete@end", () => count() === total - 1 && here() === t0 + next.text, () => {
        setSel(ta, n, n);
        deleteKey(ta, "Delete");
      }, true));
    }
    await back("delete@end");
  } else if (p.para !== null) {
    // The shape's last paragraph: Delete at the end has nothing to join and must do nothing
    // (no write, no notice, still editing). That is the right result: done, reason "noop".
    const ta = await session("delete@end(last)");
    if (ta) out.push(await edgeNoop("delete@end(last)", ta, n, "Delete"));
    await back("delete@end(last)");
  }
  if (p.para === 0) {
    const ta = await session("backspace@start(first)");
    if (ta) out.push(await edgeNoop("backspace@start(first)", ta, 0, "Backspace"));
    await back("backspace@start(first)");
  }
  // Enter in the middle, Backspace at the start of the new paragraph to join.
  if (n >= 2) {
    const at = Math.floor(n / 2);
    const [first, second] = [c0.slice(0, at).join(""), c0.slice(at).join("")];
    const ta = await session("enter");
    if (ta) {
      const e = await attempt("enter", () => count() === total + 1 && here() === first && snap().find((x) => x.slide === p.slide && x.body === p.body && x.para === (p.para ?? -2) + 1)?.text === second, () => {
        setSel(ta, at, at);
        press("Enter", {}, ta);
      });
      out.push(await verified(e));
      const t2 = input();
      if (e.result === "done" && t2) {
        setSel(t2, 0, 0);
        out.push(await attempt("join(backspace)", () => count() === total && here() === t0, () => deleteKey(t2, "Backspace"), true));
      }
    }
    await back("enter");
  }
  // Select across the middle and replace it.
  if (n >= 6) {
    const a = Math.floor(n / 2) - 2;
    const want = [...c0.slice(0, a), "x", ...c0.slice(a + 4)].join("");
    const ta = await session("select+replace");
    if (ta) {
      const r = await attempt("select+replace", () => here() === want, () => {
        setSel(ta, a, a + 4);
        typeChar(ta, "x");
      });
      out.push(await verified(r));
    }
    await back("select+replace");
  }
  // Format: select the whole paragraph and press ⌘B on the typing textarea (the real
  // format-bar path: `useSlideFormat.formatKey`); the slide part's explicit bold flags must
  // change (on or off), the file passes the verifier, and one ⌘Z brings them back.
  if (n >= 1) {
    const part = (await fileSlides(abs))[p.slide]?.part ?? "";
    const bolds = async () => ((await zipPart(abs, part)) ?? "").match(/\bb="[01]"/g)?.join("") ?? "";
    const was = await bolds();
    const ta = await session("format:bold");
    if (ta) {
      setSel(ta, 0, n);
      await sleep(150);
      await noWarn();
      let f: Outcome = { action: "format:bold", result: "done" };
      try {
        press("b", { meta: true }, ta);
      } catch (e) {
        f = { action: "format:bold", result: "error", detail: String(e instanceof Error ? e.message : e).slice(0, 140) };
      }
      if (f.result === "done") {
        const got = await waitFor(async () => ((await bolds()) !== was ? "done" : warnNow() ? "refused" : null), "the format", 5000).catch(() => "none");
        if (got === "refused") {
          const k = noticeKey(warnNow());
          f = { action: "format:bold", result: GENERIC.has(k.key) ? "refused-generic" : "refused-specific", key: k.key, reason: short(k.key), detail: k.detail };
        } else if (got !== "done") f = { action: "format:bold", result: "nothing", detail: `the slide's bold flags did not change (${was} -> ${await bolds()}; selected 0..${n})` };
      }
      out.push(await verified(f));
      if (f.result === "done") {
        press("Escape", {}, ta);
        await waitFor(() => !input() && !overlay(), "edit mode to end", 6000).catch(() => undefined);
        await sleep(250);
        (document.activeElement as HTMLElement | null)?.blur();
        hook().el.focus({ preventScroll: true });
        press("z", { meta: true }, hook().el);
        const back1 = await waitFor(async () => ((await bolds()) === was ? "done" : null), "one undo", 4000).catch(() => "none");
        out.push(back1 === "done" ? { action: "format:undo", result: "done" } : { action: "format:undo", result: "error", reason: "undo-steps", detail: "one ⌘Z did not restore the bold flags" });
      }
    }
    await back("format:bold");
  }
  // Level and caret.
  if (n >= 1) {
    const part = (await fileSlides(abs))[p.slide]?.part ?? "";
    const xml = async () => (await zipPart(abs, part)) ?? "";
    const lvls = async () => (await xml()).match(/\blvl="\d"/g)?.join("") ?? "";
    /** One code per character of the part's runs and fields: its explicit bold ("1", "0" or "-" for
     * inherited; a field's characters are uppercase). A title is bold by inheritance, so the caret
     * toggle writes b="0": a count of explicit b="1" would not move. */
    const boldSig = async () => {
      const doc = new DOMParser().parseFromString(await xml(), "application/xml");
      let sig = "";
      for (const r of Array.from(doc.getElementsByTagNameNS(A, "*"))) {
        if (r.localName !== "r" && r.localName !== "fld") continue;
        const b = r.getElementsByTagNameNS(A, "rPr")[0]?.getAttribute("b");
        const code = b === "1" ? "1" : b === "0" ? "0" : "-";
        const field = r.localName === "fld";
        sig += (field ? ({ "1": "B", "0": "Z", "-": "n" } as Record<string, string>)[code] : code).repeat(cps(r.getElementsByTagNameNS(A, "t")[0]?.textContent ?? "").length);
      }
      return sig;
    };
    /** Characters whose bold flag differs, and whether one of them is in a field (a field takes the format whole). */
    const boldDiff = (a: string, b: string) => {
      let n = 0;
      let fld = false;
      for (let i = 0; i < Math.max(a.length, b.length); i++) {
        if (a[i] === b[i]) continue;
        n++;
        if (/[BZn]/.test(a[i] ?? "")) fld = true;
      }
      return { n, fld };
    };
    const undoTo = async (get: () => Promise<string>, was: string) => {
      for (let k = 0; k < 3 && (await get()) !== was; k++) {
        (document.activeElement as HTMLElement | null)?.blur();
        hook().el.focus({ preventScroll: true });
        press("z", { meta: true }, hook().el);
        await waitFor(async () => ((await get()) === was ? "ok" : null), "an undo", 3000).catch(() => undefined);
      }
      return (await get()) === was;
    };
    const watch = async (action: string, get: () => Promise<string>, was: string, go: () => void, want: (now: string) => boolean): Promise<Outcome> => {
      await noWarn();
      try {
        go();
      } catch (e) {
        return { action, result: "error", detail: String(e instanceof Error ? e.message : e).slice(0, 140) };
      }
      const got = await waitFor(async () => (want(await get()) ? "done" : warnNow() ? "refused" : null), "the change", 5000).catch(() => "none");
      if (got === "refused") {
        const k = noticeKey(warnNow());
        return { action, result: GENERIC.has(k.key) ? "refused-generic" : "refused-specific", key: k.key, reason: short(k.key), detail: k.detail };
      }
      return got === "done" ? { action, result: "done" } : { action, result: "nothing", detail: `the file did not change as expected (was ${was.slice(0, 40)})` };
    };
    const leave = async (ta: HTMLTextAreaElement) => {
      press("Escape", {}, ta);
      await waitFor(() => !input() && !overlay(), "edit mode to end", 6000).catch(() => undefined);
      await sleep(250);
    };

    // Tab at the start, Shift+Tab back. In a table cell Tab moves between cells, so
    // the level keys there are PowerPoint's Alt+Shift+→ / Alt+Shift+←.
    const inCell = !p.body.endsWith("|");
    const deeper = () => (inCell ? press("ArrowRight", { alt: true, shift: true }, ta1!) : press("Tab", {}, ta1!));
    const shallower = () => (inCell ? press("ArrowLeft", { alt: true, shift: true }, ta1!) : press("Tab", { shift: true }, ta1!));
    const l0 = await lvls();
    const ta1 = await session("level:tab");
    if (ta1) {
      setSel(ta1, 0, 0);
      await sleep(150);
      const t = await watch("level:tab", lvls, l0, deeper, (now) => now !== l0);
      out.push(await verified(t));
      if (t.result === "done") {
        const st = await watch("level:shift-tab", lvls, l0, shallower, (now) => now === l0);
        out.push(await verified(st));
        if (st.result !== "done") {
          await leave(input() ?? ta1);
          if (!(await undoTo(lvls, l0))) out.push({ action: "level:undo", result: "error", reason: "undo-steps", detail: "undo did not restore the levels" });
        }
      }
      if (input()) await leave(input()!);
      if (!(await undoTo(lvls, l0))) out.push({ action: "level:undo", result: "error", reason: "undo-steps", detail: "the levels did not come back" });
    }
    await back("level:tab");

    // Caret inside a word: only the word gets bold.
    const at = Array.from({ length: n }, (_, i) => i).find((i) => caretWord(t0, i));
    if (at !== undefined) {
      const [wa, wb] = caretWord(t0, at)!;
      const b0 = await boldSig();
      const ta2 = await session("format:caret");
      if (ta2) {
        setSel(ta2, at, at);
        await sleep(150);
        const w = await watch("format:caret", boldSig, b0, () => press("b", { meta: true }, ta2), (now) => now !== b0);
        let r = w;
        if (w.result === "done") {
          const { n: diff, fld } = boldDiff(b0, await boldSig());
          if (!(diff > 0 && (fld || diff <= wb - wa))) r = { ...w, result: "error", reason: "caret-scope", detail: `bold changed by ${diff} characters, the word has ${wb - wa}` };
        }
        out.push(await verified(r));
        await leave(input() ?? ta2);
        if (!(await undoTo(boldSig, b0))) out.push({ action: "format:caret-undo", result: "error", reason: "undo-steps", detail: "the bold did not come back" });
      }
      await back("format:caret");
    }

    // Outside typing: select the paragraph on the canvas, Tab, ⌘Z.
    const para = paragraphs().find((q) => q.slide === p.slide && q.outer === p.shape && bodyOf(q) === p.body && q.paragraph === p.para && (p.para !== null || q.number === p.index));
    const first = para?.lines[0];
    const last = para?.lines[para.lines.length - 1];
    const m = main();
    if (first && last && m && !input()) {
      const l = layout();
      const rect = m.getBoundingClientRect();
      const k = rect.width / l.width;
      const from = { x: rect.left + (first.x + 1) * k, y: rect.top + (first.y + first.h / 2) * k };
      const to = { x: rect.left + (last.x + last.w - 1) * k, y: rect.top + (last.y + last.h / 2) * k };
      await sleep(600);
      pointer("pointerdown", from.x, from.y, m);
      pointer("mousedown", from.x, from.y, m);
      pointer("pointermove", to.x, to.y, window as unknown as Element);
      pointer("pointerup", to.x, to.y, window as unknown as Element);
      pointer("mouseup", to.x, to.y, m);
      await sleep(250);
      const ls = await lvls();
      const t = await watch("level:select+tab", lvls, ls, () => press("Tab", {}, hook().el), (now) => now !== ls);
      out.push(await verified(t));
      if (t.result === "done") {
        if (!(await undoTo(lvls, ls))) out.push({ action: "level:select-undo", result: "error", reason: "undo-steps", detail: "one undo did not restore the levels" });
      } else if (input()) await leave(input()!);
      if (input()) await leave(input()!);
      await back("level:select+tab");
    }
  }
  const ta = input();
  if (ta) press("Escape", {}, ta);
  await waitFor(() => !input(), "edit mode to end", 4000).catch(() => undefined);
  return out;
}

const show = (o: Outcome) => `${o.action}: ${o.result}${o.reason ? ` ${o.reason}` : ""}${o.detail ? ` (${o.detail})` : ""}${o.verify ? ` VERIFY ${o.verify.join("; ")}` : ""}`;
/** Red: silent, errored or the file fails the verifier; "nothing" at a no-entry paragraph is the baseline, not a step failure. */
const red = (o: Outcome) => (o.result === "nothing" && o.reason !== "no-entry") || o.result === "error" || !!o.verify;

interface Reason {
  count: number;
  docs: Record<string, number>;
  constructs: Record<string, number>;
  actions: Record<string, number>;
  examples: string[];
}

function summarize(rows: Row[], caps: Array<{ doc: string; editable: number; swept: number; noEntry: number }>) {
  const byResult: Record<string, number> = {};
  const byAction: Record<string, Record<string, number>> = {};
  const reasons: Record<string, Reason> = {};
  let verifierFailures = 0;
  for (const r of rows) {
    byResult[r.result] = (byResult[r.result] ?? 0) + 1;
    const a = r.action.replace(/\(.*$/, "").replace(/@.*$/, "");
    ((byAction[a] ??= {})[r.result] = (byAction[a][r.result] ?? 0) + 1);
    if (r.verify) verifierFailures++;
    if (r.result === "done") continue;
    const k = `${r.result} | ${r.reason ?? "(no notice)"} | ${r.result === "nothing" || r.reason === "failed" ? (r.detail ?? "").replace(/p\d+ now .*/, "text differs").slice(0, 60) : "-"}`;
    const e = (reasons[k] ??= { count: 0, docs: {}, constructs: {}, actions: {}, examples: [] });
    e.count++;
    e.docs[r.doc] = (e.docs[r.doc] ?? 0) + 1;
    e.actions[r.action] = (e.actions[r.action] ?? 0) + 1;
    for (const t of r.tags) e.constructs[t] = (e.constructs[t] ?? 0) + 1;
    if (e.examples.length < 3) e.examples.push(`${r.doc} s${r.slide + 1} p${r.p} ${r.action}: ${JSON.stringify(cps(r.text).slice(0, 40).join(""))}`);
  }
  const total = rows.length;
  const top = (o: Record<string, number>) => Object.entries(o).sort((x, y) => y[1] - x[1]).slice(0, 4).map(([k, v]) => `${k}×${v}`).join(", ");
  const table = Object.entries(reasons)
    .sort((x, y) => y[1].count - x[1].count)
    .map(([reason, e]) => ({ reason, count: e.count, actions: top(e.actions), topConstructs: top(e.constructs), docs: top(e.docs), examples: e.examples }));
  return { total, doneRate: total ? Math.round((1000 * (byResult.done ?? 0)) / total) / 10 : 0, byResult, byAction, verifierFailures, caps, table };
}

/** `keys`: the text keys of the app's notices that refuse an edit (`slides_text_refused_…`, `canvas_edit_…`). */
export const editSweep = (keys: readonly string[]): Scenario => ({
  ref: "p-edit-sweep",
  title: "Slides editing sweep: ordinary typing on a corpus of realistic decks",
  async run(h: Harness) {
    h.stepDeadlineMs = 1_500_000;
    noticeKeys = keys;
    const rows: Row[] = [];
    const caps: Array<{ doc: string; editable: number; swept: number; noEntry: number }> = [];
    h.metrics = { cap: CAP, rows, summary: summarize(rows, caps) };
    const publish = () => ((h.metrics as { summary: unknown }).summary = summarize(rows, caps));
    let dir = "";
    const first = await h.step("pes-0", "Create the corpus project", "The corpus decks are written and pass the Office verifier.", async (s) => {
      const p = await projectWith(h, "Slides Edit QA", DECKS.map((d) => [`pptx-edit-${d}`, `desk/${d}.pptx`] as [string, string]));
      dir = p.abs("desk");
      for (const d of DECKS) {
        const v = await officeVerify(`${dir}/${d}.pptx`);
        s.check(!v.problems.length, `${d} passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
      }
    });
    if (!first) return;
    const list = DECKS.filter((x) => !ONLY.length || ONLY.includes(x));
    for (const d of list) {
      await h.step(`pes-${d}`, d, `Type, Enter, join, Delete and select-replace on the text paragraphs of ${d}, saved, verified and reopened.`, async (s: StepContext) => {
        const abs = `${dir}/${d}.pptx`;
        await openFromTree(`desk/${d}.pptx`);
        await testId("slide-deck-viewer", document, 20_000);
        const slides = await fileSlides(abs);
        await stripShows(slides.length, 20_000);
        await waitFor(() => hook().layout.value && main(), "the deck laid out", 20_000);
        await sleep(500);
        const base = snap();
        const orig = sig(base);
        const all: Par[] = paragraphs().map((q, index) => ({ slide: q.slide, shape: q.outer, body: bodyOf(q), para: q.paragraph, text: NFC(q.text), editable: isEditable(q), index }));
        const tags = await slideTags(abs, d);
        const editable = all.filter((x) => x.editable && x.text.trim());
        const chosen = pick(editable, CAP);
        s.must(chosen.length > 0, `${d} has text to type in`);
        const noEntry = pick(all.filter((x) => !x.editable && x.text.trim()), NO_ENTRY_CAP);
        caps.push({ doc: d, editable: editable.length, swept: chosen.length, noEntry: noEntry.length });
        s.note(`${d}: ${slides.length} slides, ${editable.length} editable paragraphs (swept ${chosen.length}, cap ${CAP || "none"}), ${all.length - editable.length} not enterable (tried ${noEntry.length})`);
        let fail = 0;
        for (const par of [...chosen, ...noEntry]) {
          if (hook().current.value !== par.slide) {
            await pickThumb(par.slide);
            await waitFor(() => hook().current.value === par.slide, `slide ${par.slide + 1} shown`, 5000);
            await sleep(400);
          }
          const label = `s${par.slide + 1} p${par.index} [${tagsOf(tags, par).join(",")}] ${JSON.stringify(cps(par.text).slice(0, 28).join(""))}`;
          let outcomes: Outcome[];
          if (par.editable) outcomes = await sweep(par, orig, abs);
          else {
            const began = await begin(par);
            const ta = input();
            if (ta) press("Escape", {}, ta);
            outcomes = ["type", "backspace", "enter", "delete", "select+replace"].map((action) => ({ action, result: "nothing" as Result, reason: "no-entry", detail: began ? "editing began on a paragraph the canvas calls not editable" : `double-click on ${tagsOf(tags, par).join("/")} text does not start editing` }));
          }
          const t = tagsOf(tags, par);
          for (const o of outcomes) rows.push({ ...o, doc: d, slide: par.slide, p: par.index, text: par.text, tags: t });
          const bad = outcomes.filter(red);
          if (bad.length) fail++;
          const known = outcomes.filter((o) => o.result !== "done" && !red(o));
          s.check(!bad.length, bad.length ? `${label} ${bad.map(show).join(" · ")}` : `${label} ok${known.length ? ` (refused: ${known.slice(0, 3).map(show).join(" · ")}${known.length > 3 ? ` +${known.length - 3}` : ""})` : ""}`);
          if (sig(snap()) !== orig) {
            s.note(`${d}: ${label} left the deck changed; stopping this deck`);
            s.check(false, `${label} the deck is not back to its original text`);
            break;
          }
        }
        // Save + reopen: one kept edit, the file verified, the deck opened again from the tree.
        const keep = chosen.find((x) => x.slide === 0) ?? chosen[0];
        if (keep) {
          if (hook().current.value !== keep.slide) await pickThumb(keep.slide);
          await sleep(400);
          let o: Outcome;
          if (await begin(keep)) {
            const ta = input()!;
            const want = `${keep.text}x`;
            o = await attempt("save+reopen", () => find(snap(), keep)?.text === want, () => {
              setSel(ta, cps(keep.text).length, cps(keep.text).length);
              typeChar(ta, "x");
            });
            press("Escape", {}, ta);
            await waitFor(() => !input() && !overlay(), "edit mode to end", 5000).catch(() => undefined);
            if (o.result === "done") {
              const v = await officeVerify(abs);
              if (v.problems.length) o = { ...o, verify: v.problems };
              else {
                const other = list.find((x) => x !== d) ?? DECKS.find((x) => x !== d)!;
                await openFromTree(`desk/${other}.pptx`);
                await sleep(800);
                await openFromTree(`desk/${d}.pptx`);
                await testId("slide-deck-viewer", document, 20_000);
                const back = await waitFor(() => (hook().layout.value && find(snap(), keep)?.text === want ? "ok" : null), "the reopened deck showing the saved text", 15_000).catch(() => "");
                if (!back) o = { action: "save+reopen", result: "error", detail: `the reopened deck does not show the saved text: ${changed(snap(), base)}` };
              }
            }
          } else o = { action: "save+reopen", result: "nothing", reason: "begin-failed", detail: "the double-click did not open the typing textarea" };
          rows.push({ ...o, doc: d, slide: keep.slide, p: keep.index, text: keep.text, tags: tagsOf(tags, keep) });
          // Here a refusal is no answer: nothing would have been saved.
          s.check(o.result === "done" && !red(o), `save + reopen: ${show(o)}`);
        }
        const typed = rows.filter((r) => r.doc === d && r.action.startsWith("type@"));
        const done = typed.filter((r) => r.result === "done").length;
        s.check(done > 0, `${done} of ${typed.length} typed letters were taken, the others refused`);
        const v = await officeVerify(abs);
        s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
        s.note(`${d}: ${fail} of ${chosen.length + noEntry.length} paragraphs red`);
        publish();
        await s.shot();
      });
    }
    publish();
  },
});
