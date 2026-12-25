/**
 * Word page view driving: characters found on the painted pages through the view's test
 * interface (`WordProbe`, on the dev-only `window.__ambaWordViewers` hook), pointer clicks at
 * them, keys and typed text on the view's hidden input as a person's keyboard sends them, and
 * `word/document.xml` of the file on disk read back.
 */
import type { DocxFragmentInfo, DocxPageLayout, DocxStoryInfo, WordProbe } from "amba-office-vue/word";
import { byTestId, frames, sleep, testId, waitFor } from "./dom";
import { zipPart } from "./files";

interface Ref<T> {
  value: T;
}

interface TextChar {
  ch: string;
  x0: number;
  x1: number;
  /** The CSS font it is drawn in. */
  font?: string;
}

/** The text of a painted page, line by line, page points. */
export interface WordPageText {
  lines: Array<{ baseline: number; top: number; bottom: number; chars: TextChar[]; text: string; box?: { x0: number; x1: number } }>;
}

interface WordHook {
  el: HTMLElement;
  probe: WordProbe;
  layout: Ref<DocxPageLayout | null>;
  /** Decoded pages of `layout` (word-perf). */
  lists: Ref<Map<number, unknown>>;
  /** Top of each page in the body, CSS px. */
  tops: Ref<number[]>;
  textOf: (page: number) => WordPageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  scale: Ref<number>;
  selection: { range: Ref<unknown> };
  editor: { undoStack: Ref<Array<{ kind: string }>>; redoStack: Ref<Array<{ kind: string }>>; saving: Ref<boolean>; notice: Ref<{ text: string } | null> };
  typing: { session: Ref<unknown> };
  /** Header/footer mode. */
  stories: { hfMode: Ref<boolean> };
}

export function wordView(): WordHook {
  const all = (window as unknown as { __ambaWordViewers?: WordHook[] }).__ambaWordViewers ?? [];
  const v = [...all].reverse().find((x) => x.el?.isConnected);
  if (!v) throw new Error("no Word page view mounted (dev hook __ambaWordViewers missing)");
  return v;
}

/** Waits for the Word page view of a newly opened file with its first page's text. */
export async function wordReady(timeout = 30_000): Promise<WordHook> {
  await testId("word-pages-viewer", document, timeout);
  return waitFor(() => {
    const v = wordView();
    return v.layout.value && v.textOf(0)?.lines.length ? v : null;
  }, "the Word pages laid out and painted", timeout);
}

export const layoutVersion = () => wordView().layout.value?.fileVersion ?? "";

/** The text of every paragraph of the layout, by its index. */
export function paragraphs(): Map<number, string> {
  const v = wordView();
  if (!v.layout.value) throw new Error("no layout");
  return v.probe.paragraphs();
}

/** The layout's paragraph index whose text starts with `start`. */
export function paraIndex(start: string): number {
  for (const [i, text] of paragraphs()) if (text.normalize("NFC").startsWith(start.normalize("NFC"))) return i;
  throw new Error(`no paragraph starting "${start}" in the layout`);
}

export function paraText(i: number): string {
  return paragraphs().get(i) ?? "";
}

/** The header, footer, text box or note that layout paragraph `i` is in; null for the body. */
export function storyOf(i: number): DocxStoryInfo | null {
  const l = wordView().layout.value;
  if (!l?.stories || l.storyBase === undefined || i < l.storyBase) return null;
  return l.stories[i - l.storyBase] ?? null;
}

type Refusal = ReturnType<WordProbe["refusals"]>[number];
let lastForgotten: Refusal | undefined;

/** The edits refused and the notices shown since `forgetRefusals`, newest last. */
export function refusals(): Refusal[] {
  const all = wordView().probe.refusals();
  // Not found: the view has dropped it from its log since, so every entry is newer.
  return all.slice(lastForgotten ? all.lastIndexOf(lastForgotten) + 1 : 0);
}

export function forgetRefusals(): void {
  const all = wordView().probe.refusals();
  lastForgotten = all[all.length - 1];
}

/** Client point of the place before code point `offset` of `paragraph`, and its page. */
export async function placePoint(paragraph: number, offset: number): Promise<{ page: number; x: number; y: number }> {
  const v = wordView();
  return waitFor(() => v.probe.point(paragraph, offset), `the place ${paragraph}:${offset} on a painted page`, 10_000);
}

/** A click at a place of the text (shift: extends the selection), as a person's pointer. */
export async function clickText(paragraph: number, offset: number, shift = false): Promise<void> {
  // Clicks in a row at one spot count as a double click: keep them apart.
  await sleep(550);
  const p = await placePoint(paragraph, offset);
  const page = wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
  const init = { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true, shiftKey: shift };
  page.dispatchEvent(new PointerEvent("pointerdown", init));
  window.dispatchEvent(new PointerEvent("pointerup", { ...init, buttons: 0 }));
  await frames(2);
  await sleep(120);
}

/** Where keys go: the hidden typing input at the caret, else the viewer. */
function keyTarget(): HTMLElement {
  const v = wordView().el;
  return byTestId("word-type-input", v) ?? v;
}

export async function wordKey(key: string, m: { meta?: boolean; shift?: boolean; alt?: boolean } = {}): Promise<void> {
  const init = { key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key, bubbles: true, cancelable: true, composed: true, metaKey: !!m.meta, shiftKey: !!m.shift, altKey: !!m.alt };
  const t = keyTarget();
  t.dispatchEvent(new KeyboardEvent("keydown", init));
  t.dispatchEvent(new KeyboardEvent("keyup", init));
  await frames(2);
}

/** Types `text` on the hidden input (one `beforeinput` per character, as the keyboard sends). */
export async function typeText(text: string): Promise<void> {
  const t = keyTarget();
  for (const ch of Array.from(text)) t.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: ch, bubbles: true, cancelable: true }));
  await frames(2);
}

/** The notice of the Word view in front (another open tab keeps its own viewer). */
export const notice = () => (byTestId("word-edit-notice", wordView().el)?.textContent ?? "").trim();

/** Waits until an earlier notice ("Undone" …) has gone, so the next one is the action's own. */
export async function noNotice(timeout = 8000): Promise<void> {
  await waitFor(() => !notice(), "the previous notice to clear", timeout);
}

// ─── The file on disk ───

export interface BodyPara {
  text: string;
  /** The paragraph's XML. */
  xml: string;
  el: Element;
}

const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

export async function documentXml(abs: string): Promise<string> {
  const x = await zipPart(abs, "word/document.xml");
  if (x === null) throw new Error("word/document.xml missing");
  return x;
}

/** The body's top-level paragraphs (tables not entered), with their visible text. */
export function bodyParas(xml: string): BodyPara[] {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const body = doc.getElementsByTagNameNS(W, "body")[0];
  if (!body) throw new Error("no w:body");
  const ser = new XMLSerializer();
  return Array.from(body.children)
    .filter((e) => e.localName === "p")
    .map((p) => ({ el: p, xml: ser.serializeToString(p), text: Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("").normalize("NFC") }));
}

/** The runs of a paragraph: text and whether their rPr has `prop` on (`b`, `i`). */
export function runs(p: Element, prop: string): Array<{ text: string; on: boolean }> {
  return Array.from(p.getElementsByTagNameNS(W, "r")).map((r) => {
    const rPr = Array.from(r.children).find((c) => c.localName === "rPr");
    const el = rPr && Array.from(rPr.children).find((c) => c.localName === prop);
    const val = el?.getAttributeNS(W, "val") ?? el?.getAttribute("w:val");
    return { text: Array.from(r.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("").normalize("NFC"), on: !!el && val !== "0" && val !== "false" };
  });
}

/** An attribute of the first `pPr/<child>` of a paragraph (`jc`/`val`, `spacing`/`line`). */
export function pPrAttr(p: Element, child: string, attr: string): string | null {
  const pPr = Array.from(p.children).find((c) => c.localName === "pPr");
  const el = pPr && Array.from(pPr.children).find((c) => c.localName === child);
  return el ? (el.getAttributeNS(W, attr) ?? el.getAttribute(`w:${attr}`)) : null;
}

/** Polls the file's document.xml until `ok` holds; returns the paragraphs then. */
export async function fileShows(abs: string, ok: (paras: BodyPara[], xml: string) => boolean, what: string, timeout = 10_000): Promise<{ paras: BodyPara[]; xml: string }> {
  return waitFor(async () => {
    const xml = await documentXml(abs);
    const paras = bodyParas(xml);
    return ok(paras, xml) ? { paras, xml } : null;
  }, what, timeout);
}

/** Waits until the viewer has written what it owes (no write in flight, no typing session). */
export async function wordIdle(timeout = 10_000): Promise<void> {
  await waitFor(() => !wordView().editor.saving.value, "the Word writes to settle", timeout);
  await sleep(300);
  await waitFor(() => !wordView().editor.saving.value, "the Word writes to settle", timeout);
}
