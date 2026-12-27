/**
 * Slide view helpers: the deck's slide order as
 * written in the file (`ppt/presentation.xml` → its relationships → each slide's text), the
 * thumbnail strip's state as shown, and waits for a strip edit to land on disk and in the view.
 */
import { click, frames, press, sleep, waitFor } from "./dom";
import { fileBytes, sameBytes, zipPart } from "./files";
import { host } from "./host";

export interface FileSlide {
  part: string;
  /** N of the fixture's "Slide QA số N", or null (a new, empty slide). */
  n: number | null;
  hidden: boolean;
  text: string;
}

function attr(tag: string, name: string): string | null {
  return new RegExp(`\\b${name}="([^"]*)"`).exec(tag)?.[1] ?? null;
}

/** The slides of the deck at `abs`, in presentation order, read from the package on disk. */
export async function fileSlides(abs: string): Promise<FileSlide[]> {
  // A part that is not there is an error: as "" a slide would be one without text.
  const pres = await zipPart(abs, "ppt/presentation.xml");
  if (!pres) throw new Error("the file has no ppt/presentation.xml");
  const rels = (await zipPart(abs, "ppt/_rels/presentation.xml.rels")) ?? "";
  const targets = new Map<string, string>();
  for (const m of rels.match(/<Relationship\b[^>]*>/g) ?? []) {
    const id = attr(m, "Id");
    const target = attr(m, "Target");
    if (id && target) targets.set(id, target.startsWith("/") ? target.slice(1) : `ppt/${target}`);
  }
  const out: FileSlide[] = [];
  for (const tag of pres.match(/<p:sldId\b[^>]*>/g) ?? []) {
    const rid = attr(tag, "r:id");
    const part = rid ? targets.get(rid) : undefined;
    if (!part) throw new Error(`slide relationship ${rid} not found`);
    const xml = await zipPart(abs, part);
    if (!xml) throw new Error(`the file has no ${part}`);
    const text = (xml.match(/<a:t>([^<]*)<\/a:t>/g) ?? []).map((t) => t.replace(/<\/?a:t>/g, "")).join(" ");
    const n = /Slide QA số (\d+)/.exec(text)?.[1];
    out.push({ part, n: n ? Number(n) : null, hidden: /<p:sld\b[^>]*\bshow="0"/.test(xml), text });
  }
  return out;
}

/** "1,2,new,3": the order of the fixture slides (`new` for an added empty slide). */
export const order = (s: FileSlide[]) => s.map((x) => (x.n === null ? "new" : String(x.n))).join(",");

/** The slide view on screen (open tabs keep their hidden viewers in the page). */
export function viewer(): HTMLElement | null {
  const all = Array.from(document.querySelectorAll<HTMLElement>('[data-testid="slide-deck-viewer"]')).filter((v) => v.isConnected && v.getClientRects().length > 0);
  // A kept-alive tab may still have a box: the one on top at its own centre is the shown one.
  const top = all.find((v) => {
    const r = v.getBoundingClientRect();
    const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    return !!hit && v.contains(hit);
  });
  return top ?? all[all.length - 1] ?? null;
}
/** `[data-testid=id]` inside the slide view on screen. */
export const inView = (id: string) => viewer()?.querySelector<HTMLElement>(`[data-testid="${id}"]`) ?? null;
export function viewTestId(id: string, timeout = 10_000): Promise<HTMLElement> {
  return waitFor(() => inView(id), `[data-testid=${id}] in the slide view`, timeout);
}
/** A command of the toolbar on screen is there and can be used, or is there and grey. False without it. */
export const isOn = (id: string) => (inView(id) as HTMLButtonElement | null)?.disabled === false;
export const isGrey = (id: string) => (inView(id) as HTMLButtonElement | null)?.disabled === true;
/** What the Insert tab offers for the slide, grey as a whole. */
export const insertIsGrey = () => ["slides-insert-table", "slides-insert-chart", "slides-add-textbox"].every(isGrey);
/** Shows what can be inserted: the toolbar's Insert tab with the table grid and the chart kinds open. */
export async function openInsert() {
  click(await viewTestId("tool-tab-insert", 5000));
  await frames(2);
  // No pointer: it would close the first one when the second opens.
  for (const id of ["slides-insert-table", "slides-insert-chart"]) {
    const button = await viewTestId(id, 5000);
    if (button.getAttribute("aria-expanded") !== "true") button.click();
  }
  await frames(2);
}
export const strip = () => inView("slides-thumbs");
export const thumbs = () => Array.from(strip()?.querySelectorAll<HTMLElement>(".sdv-thumb") ?? []);
export const thumb = (i: number) => strip()?.querySelector<HTMLElement>(`.sdv-thumb[data-slide="${i}"]`) ?? null;
/** Selected thumbnails (0-based). */
export const selectedThumbs = () => thumbs().filter((t) => t.dataset.selected === "true").map((t) => Number(t.dataset.slide));

/** The slide view is open with `n` thumbnails. */
export async function stripShows(n: number, timeout = 15_000): Promise<void> {
  // The strip is virtual: it reports the deck's slide count; the thumbnails in the page are a window.
  await waitFor(() => strip()?.dataset.slideCount === String(n) && thumbs().length > 0 && !(inView("slides-add") as HTMLButtonElement | null)?.disabled, `the strip showing ${n} slides`, timeout);
  await frames(2);
}

/** Clicks thumbnail `i` (shift / ⌘ for multi-selection). */
export async function pickThumb(i: number, m: { shift?: boolean; meta?: boolean } = {}) {
  const t = await waitFor(() => thumb(i), `thumbnail ${i + 1}`);
  click(t, m);
  await frames(2);
}

/** A key on the strip (it holds the focus after a thumbnail click); it bubbles to the view. */
export async function stripKey(key: string, m: { meta?: boolean; shift?: boolean; alt?: boolean } = {}) {
  const s = strip() ?? (await viewTestId("slides-thumbs"));
  s.focus({ preventScroll: true });
  press(key, m, s);
  await frames(2);
}

/** Waits until the file at `abs` differs from `before` and the strip shows `n` slides. */
export async function written(abs: string, before: Uint8Array, n: number, what: string, timeout = 15_000): Promise<Uint8Array> {
  const now = await waitFor(async () => {
    const b = await fileBytes(abs);
    return sameBytes(b, before) ? null : b;
  }, `${what} written to the file`, timeout);
  await stripShows(n);
  await sleep(150);
  return now;
}

/** The UI text of `key` in every language the app accepts, its `{name}` places filled from `params`. */
export function texts(key: string, params: Record<string, string | number> = {}): string[] {
  return host().texts(key).map((s) => Object.entries(params).reduce((acc, [k, v]) => acc.split(`{${k}}`).join(String(v)), s));
}
