/**
 * How far the width a typed word is given is from the one the layout gives it, points: the words of a document in
 * the common fonts, sizes and styles stand on the page as the layout has them, and each is measured again as if it
 * was typed. The page takes a typed word to the next line only where it runs past the end by more than this may be.
 * Red when 99 % of the words do not stay within that; the words that do not are named.
 */
import { frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { FALLBACK, fallbackStatus, holdFallback, mustBeUnloaded, watchFallbackRuns, type DrawnRun } from "../fallbackFont";
import { inkOf, type Ink } from "../inkPlace";
import type { Scenario } from "../scenario";
import { wordReady, wordView } from "../word";
import { viewPainted } from "../wordFeel";

export interface TypeWidthsApp {
  /** The width the page gives `word`, typed letter by letter in the CSS font `font`; `marksLast`: its marks are typed when all letters are there. */
  typed: (word: string, font: string, marksLast: boolean) => number;
  /** How far a typed word may be off, points: closer to the margin the page waits for the layout. */
  band: number;
}

const FILE = "desk/Be rong cua chu.docx";
/** The document has about 140 paragraphs of 60 words; fewer than this were not read. */
const FEW = 6000;
/** So many of the words over the band are named, the farthest first. */
const NAMED = 60;

interface Word {
  text: string;
  font: string;
  laid: number;
}

/** The words and the spaces of the pages read so far that are in one font, as the layout has them. */
function wordsOn(page: number, words: Word[], spaces: Map<string, number>): void {
  for (const { chars } of wordView().textOf(page)?.lines ?? []) {
    let from = 0;
    for (let i = 0; i <= chars.length; i++) {
      if (i < chars.length && chars[i].ch.trim()) continue;
      const own = chars.slice(from, i);
      const font = own[0]?.font;
      if (font && own.every((c) => c.font === font)) words.push({ text: own.map((c) => c.ch).join(""), font, laid: own[own.length - 1].x1 - own[0].x0 });
      // The space at the end of a line may be cut off there.
      const space = chars[i];
      if (space?.ch === " " && space.font && i + 1 < chars.length) spaces.set(space.font, space.x1 - space.x0);
      from = i + 1;
    }
  }
}

const at = (sorted: number[], part: number) => sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * part) - 1)];
const pt = (x: number) => `${x.toFixed(3)} pt`;

/** `offs` in short: how many, the largest either way, and what 99 % of them stay within. */
function summary(offs: number[]) {
  const sizes = offs.map(Math.abs).sort((a, b) => a - b);
  return { n: offs.length, p50: at(sizes, 0.5), p99: at(sizes, 0.99), max: at(sizes, 1), wider: Math.max(0, ...offs), narrower: Math.min(0, ...offs) };
}
const line = (s: ReturnType<typeof summary>) => `${s.n} words, 99 % within ${pt(s.p99)}, largest ${pt(s.max)} (up to ${pt(s.wider)} wider and ${pt(-s.narrower)} narrower than laid out)`;

function by<T>(all: T[], key: (t: T) => string): Map<string, T[]> {
  const out = new Map<string, T[]>();
  for (const t of all) out.set(key(t), [...(out.get(key(t)) ?? []), t]);
  return out;
}

/** Part of the ink of `a` and `b` that is not in both. */
function otherInk(a: Ink, b: Ink): number {
  let [apart, all] = [0, 0];
  for (let i = 0; i < a.of.length; i++) {
    apart += Math.abs(a.of[i] - b.of[i]);
    all += Math.max(a.of[i], b.of[i]);
  }
  return all ? apart / all : 0;
}

/** The first letters of the font that a page needs: how they are drawn before it is in, and at the end. */
async function fallbackPainted(s: StepContext) {
  await holdFallback(s);
  mustBeUnloaded(s);
  const view = wordView();
  const body = view.el.querySelector<HTMLElement>('[data-testid="word-pages-body"]')!;
  const inkIn = (r: DrawnRun) => inkOf(r.canvas.getContext("2d")!, ...r.area);
  let first: { run: DrawnRun; ink: Ink; at: number } | null = null;
  const paintedAgain: number[] = [];
  const unwatch = watchFallbackRuns((run, status) => {
    if (!run.canvas.classList.contains("word-page-canvas")) return;
    if (!first && status !== "loaded") {
      const mine = (first = { run, ink: inkIn(run), at: performance.now() });
      // The rest of its page is drawn in the same turn, over it or beside it.
      queueMicrotask(() => (mine.ink = inkIn(run)));
    } else if (first && status === "loaded" && run.canvas === first.run.canvas && run.text === first.run.text) paintedAgain.push(performance.now() - first.at);
  });
  try {
    for (let page = 0; page < view.layout.value!.pageCount && !first; page++) {
      body.scrollTop = view.tops.value[page];
      await frames(2);
      await waitFor(() => first || (viewPainted() && !!view.lists.value.get(page)), `page ${page + 1} painted`, 20_000);
    }
    s.must(!!first, `a page draws letters its font lacks before ${FALLBACK} is in`);
    const { run } = first!;
    await waitFor(() => fallbackStatus() === "loaded", `${FALLBACK} fetched by the browser`, 15_000);
    await sleep(600);
    s.must(run.canvas.isConnected, "the page is still there");
    const other = otherInk(first!.ink, inkIn(run));
    s.note(`"${run.text.trim()}", given the font ${run.font}`);
    s.check(paintedAgain.length > 0, `the page is painted again once ${FALLBACK} is in${paintedAgain.length ? ` (${paintedAgain[0].toFixed(0)} ms after its first painting)` : ""}`);
    s.check(other > 0.1, `the letters look different then: ${Math.round(100 * other)} % of the ink is another`);
    await s.shot();
  } finally {
    unwatch();
  }
}

export const wordTypeWidths = (app: TypeWidthsApp): Scenario => ({
  ref: "w-type-widths",
  title: "Word: how wide a typed word is measured, against the layout",
  async run(h: Harness) {
    h.stepDeadlineMs = 300_000;
    const words: Word[] = [];
    const spaces = new Map<string, number>();
    const there = await h.step("tw-open", "Open the document", "It is laid out to the last page.", async () => {
      await projectWith(h, "Word type widths QA", [["word-widths-docx", FILE]]);
      await openFromTree(FILE);
      await wordReady();
      // The first pages come before the rest is laid out.
      await waitFor(() => !!wordView().layout.value && !wordView().layout.value!.partial, "the whole document laid out", 60_000);
    });
    if (!there) return;
    await h.step("tw-fallback", "A page is painted again when the font for its missing letters is in", `${FALLBACK} is not loaded when the page with the first letters of it comes into view. It comes in, and the page is painted again: those letters look different, and no key was pressed. The layout names the font for them, so the page asks for it; a font the browser fetches unasked is looked at in w-letter-place.`, fallbackPainted);
    const read = await h.step("tw-0", "Read the words", "The same words in ten fonts, eight sizes and four styles are laid out to the last page; every page is painted, so that its fonts are there.", async (s) => {
      const view = wordView();
      const body = view.el.querySelector<HTMLElement>('[data-testid="word-pages-body"]')!;
      const pages = view.layout.value!.pageCount;
      for (let page = 0; page < pages; page++) {
        body.scrollTop = view.tops.value[page];
        await frames(2);
        await waitFor(() => !!wordView().textOf(page)?.lines.length && viewPainted(), `page ${page + 1} painted`, 20_000);
        wordsOn(page, words, spaces);
      }
      await document.fonts.ready;
      await sleep(500);
      s.note(`${pages} pages, ${words.length} words, ${new Set(words.map((w) => w.font)).size} fonts and sizes`);
      s.must(words.length >= FEW, `${words.length} words are read (at least ${FEW})`);
    });
    if (!read) return;
    await h.step("tw-1", "Measure each word as typed", "Each word is measured as the page does while it is typed, letter by letter, and with its marks typed last. 99 % of them stay within the band the page keeps to the margin. The largest difference and the words over the band are named.", async (s) => {
      const seen = [...by(words, (w) => `${w.font}\n${w.text}`).values()].map(([w]) => {
        const offs = [false, true].map((marksLast) => app.typed(w.text, w.font, marksLast) - w.laid);
        return { ...w, off: Math.abs(offs[1]) > Math.abs(offs[0]) ? offs[1] : offs[0] };
      });
      s.must(seen.every((w) => Number.isFinite(w.off)), "every word has a width");
      const face = (font: string) => font.replace(/[\d.]+px /, "");
      const size = (font: string) => parseFloat(/([\d.]+)px/.exec(font)?.[1] ?? "NaN");
      const all = summary(seen.map((w) => w.off));
      s.note(`all: ${line(all)}`);
      const faces = [...by(seen, (w) => face(w.font))].map(([name, own]) => ({ name, ...summary(own.map((w) => w.off)) })).sort((a, b) => b.max - a.max);
      const sizes = [...by(seen, (w) => `${size(w.font)} pt`)].map(([name, own]) => ({ name, ...summary(own.map((w) => w.off)) })).sort((a, b) => parseFloat(a.name) - parseFloat(b.name));
      for (const f of [...faces, ...sizes]) s.note(`${f.name}: ${line(f)}`);
      const far = [...seen].sort((a, b) => Math.abs(b.off) - Math.abs(a.off));
      const named = (w: (typeof seen)[number]) => `"${w.text}" ${w.font} ${w.off > 0 ? "+" : ""}${pt(w.off)} of ${pt(w.laid)}`;
      s.note(`largest: ${named(far[0])}`);
      const over = far.filter((w) => Math.abs(w.off) > app.band);
      const more = over.length > NAMED ? `; and ${over.length - NAMED} more` : "";
      s.note(`over the band of ${pt(app.band)}: ${over.length} of ${seen.length} words${over.length ? `: ${over.slice(0, NAMED).map(named).join("; ")}${more}` : ""}`);
      const space = summary([...spaces].map(([font, laid]) => app.typed(" ", font, false) - laid));
      s.note(`a space, once in each font and size: largest ${pt(space.max)}`);
      h.metrics = { band: app.band, all, faces, sizes, space, over: over.length, worst: far.slice(0, 15) };
      s.must(all.p99 <= app.band, `99 % of the words are within ${pt(all.p99)} of the layout (at most ${pt(app.band)}, the band of the page)`);
    });
  },
});
