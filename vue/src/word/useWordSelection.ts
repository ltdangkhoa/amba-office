/**
 * Text selection on Word pages: press and drag selects the characters between two carets; a double click
 * selects a word and a triple click its paragraph; ⌘C / Ctrl+C copies them. The selection is an anchor and
 * a focus anywhere in one text of the document; the focus is the text caret, and a collapsed selection is
 * just the caret. What it takes in goes by the order of the text (`readingOrder`).
 * Its place for the host is the quote (short) or the paragraph the selection starts in (long).
 */
import { computed, ref, toRaw } from "vue";
import { QUOTE_PLACE_CHARS } from "../text/limits";
import type { WordPort, WordTarget } from "./port";
import type { DocxFragmentInfo, DocxPtRect } from "./types";
import { caretAt, charAt, compareCarets, lineParagraph, paragraphAt, pointOn, wordWithSpace, type Caret, type PageText } from "./pageText";
import type { PageMark } from "./pageText";
import { caretX, stepChar, clampCaret, compareDocCarets, END, hitCaret, type CaretNav, type DocCaret } from "./caretNav";
import { answeredCaret, areaOf, caretOfPlace, linkedPages, placeRef } from "./linedText";
import type { LineAnswers } from "./lineAnswers";
import { endOfStory, linesOfStory, storyOf } from "./storyLines";
import { isAsk, wordUnder, type TextPlace } from "./textLines";
import { compareEnds, drawnRects, endAt, numberedText, placeUnread, reaches, selectedRects, selectedText, type End, type Ends, type SelectedText } from "./readingOrder";
import { markOf } from "./copiedList";
import type { DrawnPage } from "./typedPage";
import type { Press, TypedPointer } from "./typedSpot";

/** A word and one blank behind it. */
const BLANK_BEHIND = /^(\S+)\s$/;

export interface Sel {
  anchor: DocCaret;
  focus: DocCaret;
}

export interface WordSelectionOptions {
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  pageCount?: () => number;
  /** Whether two paragraphs of the layout are in one text, for a page that is not read. */
  sameStory?: (a: number, b: number) => boolean;
  /** The text that is typed and not on the pages yet (`typedSpot`). */
  typed?: () => TypedPointer;
  /** Asks the layout for what the lines do not tell, and for the page of an answer. */
  answers?: Pick<LineAnswers, "hit" | "step">;
  readPage?: (page: number) => void;
  /** The page is drawn without its lines: nothing on it has a place (`useWordPages`). */
  unlined?: (page: number) => boolean;
  /** The user pressed on such a page. */
  onUnlined?: () => void;
  /** Remembers the list copied last. */
  setting?: WordPort["setting"];
}

export function useWordSelection(o: WordSelectionOptions) {
  const sel = ref<Sel | null>(null);
  let dragging = false;
  let resolving = false;
  /** The page the user pressed on last, not to extend the selection. */
  let pressed: number | null = null;
  /** The word of a double click, while nothing else is selected: the blank behind it is not copied. */
  let doubled: Sel | null = null;
  const nav: CaretNav = { textOf: o.textOf, pageCount: o.pageCount ?? (() => Infinity) };

  /** The place and the text each caret stood in when its page was last read: a page far away is dropped. */
  const known = new WeakMap<DocCaret, { place: End; story: string }>();
  function placeFrom(c: DocCaret | undefined): { place: End; story: string } | null {
    if (!c) return null;
    const pt = o.textOf(c.page);
    const place = pt?.lined ? endAt(o.textOf, clampCaret(c, nav)) : null;
    const story = place && pt!.lined!.page.pieces[place.piece].story;
    if (place && story) known.set(toRaw(c), { place, story });
    return pt?.lined ? place && { place, story: story! } : (known.get(toRaw(c)) ?? null);
  }
  /** The text a caret stands in; null when the pages do not tell. */
  const storyFrom = (c: DocCaret | undefined): string | null => placeFrom(c)?.story ?? null;
  /** The text the selection began in. */
  const story = () => storyFrom(sel.value?.anchor);

  /** What the selection takes in, by the order of the text; null while the page of neither end was read. */
  const taken = computed(() => sel.value && takenBy([sel.value.anchor, sel.value.focus]));
  function takenBy(carets: readonly [DocCaret, DocCaret]) {
    const told = carets.map(placeFrom);
    const at = told[0] ?? told[1];
    if (!at) return null;
    const ownParagraph = (p: number) => p === at.place.paragraph || (o.sameStory?.(at.place.paragraph, p) ?? true);
    const [anchor, focus] = told.map((t, i) => t?.place ?? placeUnread(o.fragmentsOf(carets[i].page).filter((f) => ownParagraph(f.paragraph)), carets[i]));
    if (!anchor || !focus) return null;
    const back = compareEnds(anchor, focus) > 0;
    const ends: Ends = back ? [focus, anchor] : [anchor, focus];
    return { ends, back, ownParagraph, own: (p: { story: string }) => p.story === at.story };
  }

  /** The pages that mark a selection between the carets `r`; those that are not read, as the layout lists their text. */
  function pagesOf(r: [DocCaret, DocCaret]): (page: number) => boolean {
    const t = takenBy(r);
    if (!t) return () => false;
    return (page) => {
      const pt = o.textOf(page);
      if (pt?.lined) return reaches(pt, t.ends, t.own);
      if (o.unlined?.(page)) return false;
      return o.fragmentsOf(page).some((f) => f.paragraph >= t.ends[0].paragraph && f.paragraph <= t.ends[1].paragraph && t.ownParagraph(f.paragraph));
    };
  }

  /** The selection in document order, clamped to the pages' text; null when collapsed. */
  const range = computed<[DocCaret, DocCaret] | null>(() => {
    const s = sel.value;
    if (!s) return null;
    const a = clampCaret(s.anchor, nav);
    const b = clampCaret(s.focus, nav);
    const d = compareDocCarets(a, b);
    if (d === 0) return null;
    // The same two ends: known also when their page is dropped.
    for (const [c, own] of [[a, s.anchor], [b, s.focus]]) if (c !== own && known.has(toRaw(own))) known.set(c, known.get(toRaw(own))!);
    return (taken.value ? !taken.value.back : d < 0) ? [a, b] : [b, a];
  });

  /** The selection as `read` puts it in words; null without one. */
  function taking<T>(read: (o: SelectedText, ends: Ends) => T): T | null {
    const r = range.value;
    if (!r) return null;
    const t = taken.value;
    // Without the number of pages: to the last one with an end. A cell may go on beyond that only where the number is known.
    const pageCount = o.pageCount?.() ?? Math.max(r[0].page, r[1].page) + 1;
    return t && read({ textOf: o.textOf, fragmentsOf: o.fragmentsOf, pageCount, own: t.own, ownParagraph: t.ownParagraph }, t.ends);
  }
  /** The document's own text in the selection. */
  const text = computed(() => taking(selectedText) ?? "");

  function marksFor(page: number): PageMark[] {
    const mark = (rect: DocxPtRect): PageMark => ({ rect, kind: "sel" });
    const seen = drawn(page);
    const t = taken.value;
    const pt = o.textOf(page);
    if (!t || !pt?.lined) return [];
    const s = sel.value!;
    const on = (c: DocCaret) => (c.page === page ? o.typed!().on(seen!.d, c) : null);
    return (seen ? drawnRects(pt, seen.d, t.ends, t.back ? [on(s.focus), on(s.anchor)] : [on(s.anchor), on(s.focus)], t.own) : range.value ? selectedRects(pt, t.ends, t.own) : []).map(mark);
  }

  /** `page` as the user sees it, where typed text moved its lines, with the selection's ends on it. */
  function drawn(page: number): { d: DrawnPage; from: Caret; to: Caret } | null {
    const typed = o.typed?.();
    const s = sel.value;
    const d = s && typed?.page(page);
    if (!d) return null;
    const last = d.pt.lines.length - 1;
    const [a, b] = [s.anchor, s.focus].map((c) => (c.page < page ? { line: 0, index: 0 } : c.page > page ? { line: last, index: d.pt.lines[last]?.chars.length ?? 0 } : typed!.on(d, c)));
    return a && b && { d, from: a, to: b };
  }

  /** The caret on `page` as the user sees it, and the page it is on. */
  function caretOn(page: number): { pt: PageText | null; c: Caret } | null {
    const s = sel.value;
    if (!s || s.focus.page !== page) return null;
    const at = drawn(page);
    if (at) return compareCarets(at.from, at.to) ? null : { pt: at.d.pt, c: at.to };
    return range.value ? null : { pt: o.textOf(page), c: clampCaret(s.focus, nav) };
  }

  /** The caret at a point of a page, where the user sees the text; `within`: the nearest one in that text. */
  function hit(page: number, x: number, y: number, within: string | null = null): DocCaret | null {
    const typed = o.typed?.();
    const d = typed?.page(page);
    const pt = o.textOf(page);
    if (!d) return waiting({ page, x, y, story: within });
    const line = (i: number) => {
      const l = d.from[i];
      return "line" in l ? l.line : d.own;
    };
    const c = caretAt(d.pt, x, y, within === null ? undefined : (i) => storyOf(pt, line(i)) === within);
    return c && typed!.place(page, d, c, x, y);
  }

  /** The place under a point the user pressed, or the end of the word or paragraph there: by the lines, and where
   * they do not tell it by what the layout answers. Undefined while that is on its way. */
  function pointed({ page, x, y, story: own = null, end }: Press): DocCaret | null | undefined {
    const pt = o.textOf(page);
    if (!pt) return null;
    const ok = own === null ? undefined : (line: number) => storyOf(pt, line) === own;
    const p = pointOn(pt, x, y, ok);
    if (!p) return null;
    const area = areaOf(p.band);
    let told: ReturnType<LineAnswers["hit"]>;
    if (!end) {
      if (!p.asks) return { page, ...p.c };
      told = o.answers?.hit({ page, x, y, area });
    } else {
      const w = end.of === "word" ? wordUnder(linkedPages(o.textOf), page, x, y, p.band) : null;
      if (w && !isAsk(w)) return { page: w[end.at].page, ...caretOfPlace(o.textOf(w[end.at].page)!, w[end.at]) };
      told = o.answers?.step({ from: placeRef(p.letter), by: end.of === "word" ? "wordAt" : "paragraphAt", area });
    }
    if (!told) return told;
    const at = told[end?.at ?? "from"];
    const c = answeredCaret(o.textOf, at);
    if (c === undefined) {
      if (o.unlined?.(at.page)) return null;
      o.readPage?.(at.page);
    }
    // The nearest text to the point is another one than the one the selection stays in.
    return c && own !== null && storyFrom(c) !== own ? { page, ...p.c } : c;
  }

  /** The same as a caret, which waits at the nearest known place until it is told. */
  function waiting(press: Press): DocCaret | null {
    if (!o.textOf(press.page)) return null;
    const c = pointed(press);
    if (c !== undefined) return c;
    const { page, x, y, story: own } = press;
    const pt = o.textOf(page)!;
    const near = pointOn(pt, x, y, own ? (line) => storyOf(pt, line) === own : undefined);
    if (!near) return null;
    return o.typed ? o.typed().ask({ page, ...near.c }, press) : { page, ...near.c };
  }

  /** The place for the end of a selection from `anchor` that is drawn to a point: in the text it began in,
   * the nearest one; on a page that has nothing of it, its end towards there. Null: not told, the end stays. */
  function extended(anchor: DocCaret, page: number, x: number, y: number): DocCaret | null {
    const within = storyFrom(anchor);
    const pt = o.textOf(page);
    if (within === null || !pt?.lined) return hit(page, x, y);
    return linesOfStory(pt, within) ? hit(page, x, y, within) : endOfStory(o.textOf, within, page, anchor.page, page > anchor.page ? 1 : -1);
  }

  /** The point of the painted page that the user sees at `y`. */
  function painted(page: number, x: number, y: number): number {
    const d = o.typed?.().page(page);
    const l = d && d.from[caretAt(d.pt, x, y)?.line ?? -1];
    if (!l) return y;
    if ("dy" in l) return y - l.dy;
    const c = hit(page, x, y);
    const line = c && o.textOf(c.page)?.lines[c.line];
    return line ? (line.top + line.bottom) / 2 : y;
  }

  /** There is no caret, and the user pressed on a page drawn without its lines last. */
  const onUnlinedPage = () => !sel.value && pressed !== null && !!o.unlined?.(pressed);

  /** Whether the (non-empty) selection reaches `page`. */
  function covers(page: number): boolean {
    const r = range.value;
    return !!r && pagesOf(r)(page);
  }

  /** Places the caret at a page point, or moves the focus there (`extend`, a shift click);
   * false when the page has no text yet. */
  function start(page: number, x: number, y: number, extend = false): boolean {
    const from = extend ? (o.typed?.().caret() ?? sel.value?.anchor) : null;
    const c = from ? extended(from, page, x, y) : hit(page, x, y);
    if (!extend) pressed = page;
    if (!c) {
      if (!extend) sel.value = null;
      if (!extend && o.unlined?.(page)) o.onUnlined?.();
      return false;
    }
    sel.value = { anchor: from ?? c, focus: c };
    dragging = true;
    return true;
  }

  /** All of the paragraph a line belongs to is on this page. */
  function whole(pt: PageText, line: number): boolean {
    const own = pt.lines[line]?.laid;
    const pieces = pt.lined?.page.pieces;
    if (!own || !pieces) return true;
    const lines = pieces.filter((p) => p.paragraph === own.frag.paragraph && p.repeated === pieces[own.piece].repeated).flatMap((p) => p.lines);
    return lines[0]?.start === 0 && lines[lines.length - 1].ending === "end";
  }

  /** Selects the word (`clicks` 2) or the paragraph (3) at a page point, as Word does on a
   * double or triple click; false when there is no text there. */
  function selectAt(page: number, x: number, y: number, clicks: 2 | 3): boolean {
    const typed = o.typed?.();
    const d = typed?.page(page);
    const w = !d && clicks === 2 && wordUnder(linkedPages(o.textOf), page, x, y, !!o.textOf(page)?.lined?.band);
    if (w && !isAsk(w)) {
      dragging = false;
      const at = (p: TextPlace): DocCaret => ({ page: p.page, ...caretOfPlace(o.textOf(p.page)!, p) });
      sel.value = doubled = { anchor: at(w.from), focus: at(w.to) };
      return range.value !== null;
    }
    const [pt, frags] = d ? [d.pt, d.frags] : [o.textOf(page), o.fragmentsOf(page)];
    const c = pt ? charAt(pt, x, y) : null;
    if (!pt || !c) return false;
    // The word has places nobody knows, or the paragraph goes on where these lines do not tell.
    if (!d && o.answers && (w || (clicks === 3 && !whole(pt, c.line)))) {
      const end = (at: "from" | "to") => waiting({ page, x, y, end: { of: clicks === 2 ? "word" : "paragraph", at } });
      const [from, to] = [end("from"), end("to")];
      dragging = false;
      if (from && to) sel.value = { anchor: from, focus: to };
      return !!from && !!to;
    }
    const [anchor, focus] = clicks === 2 ? wordWithSpace(pt, c, frags) : paragraphAt(pt, c, frags);
    dragging = false;
    const end = (at: Caret) => (d ? typed!.place(page, d, at, x, y) : { page, ...at });
    const picked = { anchor: end(anchor), focus: end(focus) };
    sel.value = picked;
    if (clicks === 2) doubled = picked;
    return d ? compareCarets(anchor, focus) !== 0 : range.value !== null;
  }

  /** Whether the point is inside the (non-empty) selection (a right click there keeps it). */
  function containsPoint(page: number, x: number, y: number): boolean {
    const seen = drawn(page);
    if (seen) return marksFor(page).some(({ rect: q }) => x >= q.x && x <= q.x + q.w && y >= q.y && y <= q.y + q.h);
    const r = range.value;
    const c = r ? hitCaret(nav, page, x, y) : null;
    const [t, at] = [taken.value, c && placeFrom(c)];
    return !!r && !!t && !!at && t.own(at) && compareEnds(t.ends[0], at.place) <= 0 && compareEnds(at.place, t.ends[1]) <= 0;
  }

  /** Drags the focus to a point of any page. */
  function move(page: number, x: number, y: number) {
    const s = sel.value;
    if (!dragging || !s) return;
    const c = extended(s.anchor, page, x, y);
    if (c) sel.value = { ...s, focus: c };
  }

  function end() {
    dragging = false;
  }

  /** `c`, or where it is in another text than `anchor` the nearest place in that one. */
  function inside(anchor: DocCaret, c: DocCaret): DocCaret {
    const [own, at] = [storyFrom(anchor), storyFrom(c)];
    if (own === null || at === null || own === at) return c;
    const to = clampCaret(c, nav);
    const line = o.textOf(to.page)!.lines[to.line];
    return extended(anchor, to.page, caretX(line, to.index), (line.top + line.bottom) / 2) ?? sel.value?.focus ?? anchor;
  }

  /** Sets the focus (the caret); the anchor stays when `extend`, else it follows. */
  function setFocus(c: DocCaret, extend: boolean) {
    const anchor = extend && sel.value ? sel.value.anchor : c;
    sel.value = { anchor, focus: extend ? inside(anchor, c) : c };
  }

  /** Drops the highlighted range, keeping the caret at the focus. */
  function collapse() {
    const s = sel.value;
    if (s) sel.value = { anchor: s.focus, focus: s.focus };
  }

  function clear() {
    dragging = false;
    sel.value = null;
  }

  /** Resolves carets kept on pages whose text was not known yet. */
  function normalize() {
    const s = sel.value;
    if (!s) return;
    const a = clampCaret(s.anchor, nav);
    let f = clampCaret(s.focus, nav);
    const [own, at] = [storyFrom(a), storyFrom(f)];
    // The end of a page not read before: that of the text the selection began in.
    if (f !== s.focus && own !== null && at !== null && own !== at) f = endOfStory(o.textOf, own, f.page, a.page, f.page < a.page ? -1 : 1) ?? f;
    if (a === s.anchor && f === s.focus) return;
    resolving = true;
    sel.value = { anchor: a, focus: f };
    resolving = false;
  }

  /** The selection's place for the host (null without one). */
  const place = computed<WordTarget | null>(() => {
    const r = range.value;
    const t = text.value;
    if (!r || !t) return null;
    const quote = t.replace(/\s+/g, " ").trim();
    if (!quote) return null;
    if (quote.length <= QUOTE_PLACE_CHARS) return { kind: "quote", quote };
    const first = r[0];
    const line = o.textOf(first.page)?.lines[first.line === END ? 0 : first.line];
    const para = line ? lineParagraph(line, o.fragmentsOf(first.page)) : null;
    return para !== null ? { kind: "paragraph", paragraph: para + 1 } : { kind: "page", page: first.page + 1 };
  });

  const byWord = () => !!sel.value && toRaw(sel.value) === doubled;
  /** Before a cut: a word that a double click selected without the blank behind it, so that what is deleted is what is
   * copied. Where typed text moved its line the blank stays selected, and is copied. */
  function onlyWord() {
    const s = sel.value;
    if (!s || !byWord() || !BLANK_BEHIND.test(text.value)) return;
    doubled = null;
    if (o.typed?.().page(s.focus.page)) return;
    const focus = stepChar(s.focus, -1, nav);
    const was = text.value;
    sel.value = { anchor: s.anchor, focus };
    if (text.value !== was.slice(0, -1)) sel.value = s;
  }

  /** To the clipboard, a list with its numbers and dots: other programs have only this text. */
  async function copy(): Promise<boolean> {
    const t = taking(numberedText);
    if (!t?.text) return false;
    if (byWord()) t.text = t.text.replace(BLANK_BEHIND, "$1");
    try {
      await navigator.clipboard.writeText(t.text);
      o.setting?.save("copiedList", markOf(t.text, t.numbers));
      return true;
    } catch {
      return false;
    }
  }

  return { sel, range, story, pointed, text, place, caretOn, painted, marksFor, covers, onUnlinedPage, pagesOf, containsPoint, start, selectAt, move, end, setFocus, collapse, clear, normalize, copy, onlyWord, dragging: () => dragging, /** `normalize` runs: the caret stands where it stood. */ resolving: () => resolving };
}
