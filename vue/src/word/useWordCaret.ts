/**
 * The text caret of the Word page view: a blinking bar at the selection's
 * focus while the viewer has the focus, moved by the keys as in Word on a Mac:
 * ←/→ a character, ⌥←/⌥→ a word, ⌘←/⌘→ and Home/End the line's ends, ↑/↓ a line at a sticky
 * column, ⌘↑/⌘↓ (and ⌘/Ctrl+Home/End) the document's ends, PageUp/PageDown a view height.
 * With Shift the move extends the selection from its anchor, across pages too; without it an
 * arrow on a selection collapses it to the side it points at. The view scrolls to the caret.
 * Read-only: nothing here edits text (typing uses the positions, see `caretNav`).
 *
 * Off unless `enabled` (default `WORD_CARET_ENABLED`, off for now): no bar is drawn
 * and the keys scroll the view as in a document viewer (arrows a step, PageUp/PageDown a view,
 * Home/End and ⌘↑/⌘↓ the document's ends), never moving the selection. `position` still
 * answers from the selection's focus (a click), so the double-click editor opens where clicked.
 */
import { computed, ref } from "vue";
import type { DocxFragmentInfo } from "./types";
import type { PageText } from "./pageText";
import { askStep, caretBox, caretParagraphOffset, caretX, clampCaret, docEdge, lineEdge, sameCaret, stepChar, stepLine, stepWord, way, type CaretNav, type DocCaret } from "./caretNav";
import { isCaretKey } from "./typingKeys";
import type { useWordSelection } from "./useWordSelection";
import { WORD_CARET_ENABLED } from "./wordFeatures";

export interface WordCaretView {
  /** Top of a page in the scroll area and its left edge, CSS px. */
  pageTop: (page: number) => number;
  pageLeft: (page: number) => number;
  scale: () => number;
  viewH: () => number;
  viewW: () => number;
  scrollTop: () => number;
  scrollLeft: () => number;
  scrollTo: (top: number, left: number) => void;
}

export interface WordCaretOptions {
  selection: ReturnType<typeof useWordSelection>;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  pageCount: () => number;
  view: WordCaretView;
  /** The visible caret and its keys; defaults to `WORD_CARET_ENABLED`. */
  enabled?: boolean;
  /** Asks the layout for a step the lines do not tell. The key waits for the answer (`missing`), as it does for a page
   * that is not read. */
  ask?: CaretNav["ask"];
}

/** Space kept between the caret and the view's edge when scrolling to it, CSS px. */
const MARGIN = 24;
/** One arrow key's scroll while the caret is off, CSS px. */
export const SCROLL_STEP = 40;

export function useWordCaret(o: WordCaretOptions) {
  const enabled = o.enabled ?? WORD_CARET_ENABLED;
  let missing: number | "answer" | null = null;
  const nav: CaretNav = { textOf: o.textOf, pageCount: o.pageCount, missing: (what) => void (missing = what), ask: o.ask };
  const focused = ref(false);
  /** Bumped on every move so the bar restarts its blink visible. */
  const blink = ref(0);
  /** The sticky column of ↑/↓ and the caret it belongs to. */
  let goal: { x: number; at: DocCaret } | null = null;

  const caret = computed<DocCaret | null>(() => {
    const s = o.selection.sel.value;
    return s ? clampCaret(s.focus, nav) : null;
  });

  /** The bar on `page` (page points), when the caret is there, shown and not a range. */
  function boxFor(page: number): { x: number; y: number; h: number } | null {
    const c = caret.value;
    if (!enabled || !focused.value || !c || c.page !== page) return null;
    const at = o.selection.caretOn(page);
    return at && caretBox(at.pt, at.c);
  }

  function goalX(c: DocCaret): number {
    if (goal && sameCaret(goal.at, c)) return goal.x;
    const line = o.textOf(c.page)?.lines[c.line];
    return line ? caretX(line, c.index) : 0;
  }

  /** Scrolls the least needed to show the caret (its page's top while its text is unknown). */
  function keepVisible(c: DocCaret) {
    const v = o.view;
    const s = v.scale();
    const box = caretBox(o.textOf(c.page), c) ?? { x: 0, y: 0, h: 0 };
    const top = v.pageTop(c.page) + box.y * s;
    const bottom = top + box.h * s;
    const x = v.pageLeft(c.page) + box.x * s;
    let st = v.scrollTop();
    let sl = v.scrollLeft();
    if (top < st + MARGIN) st = top - MARGIN;
    else if (bottom > st + v.viewH() - MARGIN) st = bottom - v.viewH() + MARGIN;
    if (x < sl + MARGIN) sl = x - MARGIN;
    else if (x > sl + v.viewW() - MARGIN) sl = x - v.viewW() + MARGIN;
    if (st !== v.scrollTop() || sl !== v.scrollLeft()) v.scrollTo(Math.max(0, st), Math.max(0, sl));
  }

  /** The caret's page had no text yet when it was revealed: reveal it again once it has. */
  let revealing = false;
  /** Scrolls the least needed to show the caret, as typing does in Word. */
  function reveal() {
    const c = caret.value;
    if (!c) return;
    revealing = !o.textOf(c.page);
    keepVisible(c);
  }
  /** A page's text arrived. */
  function pagesChanged() {
    if (revealing) reveal();
  }

  /** A view height up or down at the sticky column; the view scrolls by as much. */
  function stepPage(c: DocCaret, dir: 1 | -1, x: number): DocCaret {
    const v = o.view;
    const s = v.scale();
    const next = askStep(c, nav, { by: "page", dir: way(dir), goalX: x, distance: v.viewH() / s });
    if (!next) return c;
    if (missing === null) v.scrollTo(Math.max(0, v.scrollTop() + dir * v.viewH()), v.scrollLeft());
    return next;
  }

  /** Scrolls the view for a key while the caret is off; false when the key is not one. */
  function scrollKey(e: KeyboardEvent): boolean {
    const v = o.view;
    const mod = e.metaKey || e.ctrlKey;
    const end = Math.max(0, v.pageTop(o.pageCount()) - v.viewH());
    const page = Math.max(SCROLL_STEP, v.viewH() - 2 * MARGIN);
    let top = v.scrollTop();
    let left = v.scrollLeft();
    switch (e.key) {
      case "ArrowUp":
        top = mod ? 0 : top - SCROLL_STEP;
        break;
      case "ArrowDown":
        top = mod ? end : top + SCROLL_STEP;
        break;
      case "ArrowLeft":
        left -= SCROLL_STEP;
        break;
      case "ArrowRight":
        left += SCROLL_STEP;
        break;
      case "PageUp":
        top -= page;
        break;
      case "PageDown":
        top += page;
        break;
      case "Home":
        top = 0;
        break;
      case "End":
        top = end;
        break;
      default:
        return false;
    }
    v.scrollTo(Math.min(end, Math.max(0, top)), Math.max(0, left));
    return true;
  }

  /** The document's end; a selection goes to the end of the text it began in. */
  function toEdge(at: DocCaret, dir: 1 | -1, extend: boolean): DocCaret {
    return docEdge(dir, nav, at, extend ? o.selection.story() : null);
  }

  /** Moves the caret for a key; false when the key is not a caret key (nothing changed). */
  function onKey(e: KeyboardEvent): boolean {
    if (!enabled) return scrollKey(e);
    missing = null;
    const s = o.selection.sel.value;
    const cur = caret.value;
    if (!s || !cur) return false;
    if (isCaretKey(e) && !o.textOf(cur.page)?.lined) return nav.missing!(cur.page), true;
    const mod = e.metaKey || e.ctrlKey;
    const dir: 1 | -1 = ["ArrowRight", "ArrowDown", "End", "PageDown"].includes(e.key) ? 1 : -1;
    const range = o.selection.range.value;
    let next: DocCaret;
    let vertical = false;
    switch (e.key) {
      case "ArrowLeft":
      case "ArrowRight":
        if (mod) next = lineEdge(cur, dir, nav);
        else if (e.altKey) next = stepWord(cur, dir, nav);
        else if (range && !e.shiftKey) next = dir > 0 ? range[1] : range[0];
        else next = stepChar(cur, dir, nav);
        break;
      case "ArrowUp":
      case "ArrowDown":
        if (mod) next = toEdge(cur, dir, e.shiftKey);
        else {
          const from = range && !e.shiftKey ? range[dir > 0 ? 1 : 0] : cur;
          const x = goalX(from);
          next = stepLine(from, dir, x, nav);
          if (missing === null || o.textOf(from.page)) goal = { x, at: next };
          vertical = true;
        }
        break;
      case "Home":
      case "End":
        next = mod ? toEdge(cur, dir, e.shiftKey) : lineEdge(cur, dir, nav);
        break;
      case "PageUp":
      case "PageDown": {
        const x = goalX(cur);
        next = stepPage(cur, dir, x);
        goal = { x, at: next };
        vertical = true;
        break;
      }
      default:
        return false;
    }
    if (!vertical) goal = null;
    if (missing !== null) return true;
    o.selection.setFocus(next, e.shiftKey);
    blink.value++;
    keepVisible(next);
    return true;
  }

  /** The caret as paragraph + code-point offset of the layout (for editing). */
  function position(): (DocCaret & { paragraph: number | null; offset: number | null }) | null {
    const c = caret.value;
    if (!c) return null;
    const po = caretParagraphOffset(o.textOf(c.page), c, o.fragmentsOf(c.page));
    return { ...c, paragraph: po?.paragraph ?? null, offset: po?.offset ?? null };
  }

  return { enabled, focused, blink, caret, boxFor, onKey, missing: () => missing, position, reveal, pagesChanged, /** The caret was put somewhere, or something was typed: the kept column goes. */ touch: () => ((goal = null), blink.value++) };
}
