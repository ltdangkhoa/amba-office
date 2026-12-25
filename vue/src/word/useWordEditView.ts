/**
 * The Word page view's side of a text edit: after a write the caret is
 * placed at its paragraph and offset once the new layout's page is painted, so it stays where
 * the user typed although lines and pages moved. A layout that lands while keys typed after
 * the write wait leaves the caret with them: the next write places it.
 */
import { watch, type Ref } from "vue";
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import type { PageText } from "./pageText";
import { offsetToCaret } from "./paraOffset";
import { paragraphTexts } from "./wordDoc";
import type { DocCaret } from "./caretNav";
import type { PendingCaret } from "./useWordEditor";

export interface WordEditViewOptions {
  pendingCaret: Ref<PendingCaret | null>;
  layout: Ref<DocxPageLayout | null>;
  /** Changes when pages are decoded. */
  lists: Ref<unknown>;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  /** Puts the page caret at a place and scrolls to it: collapsed, or selecting from `anchor`. */
  setCaret: (c: DocCaret, anchor?: DocCaret) => void;
  /** The caret goes into `paragraph`: header mode is on for a header or footer, off for the rest. */
  modeFor?: (paragraph: number) => void;
  /** Asks for a page to be decoded (the caret's, when not in view). */
  ensure: (page: number) => void;
  /** Keys were typed after the write: its caret is behind them and is not placed. */
  typedAhead?: () => boolean;
}

/** The page caret of a paragraph offset in a layout (null while its page has no text yet). */
export function caretOfOffset(l: DocxPageLayout, paragraph: number, offset: number, textOf: (p: number) => PageText | null, fragmentsOf: (p: number) => DocxFragmentInfo[]): DocCaret | "missing" | null {
  const frags = paragraphTexts(l).get(paragraph)?.frags ?? [];
  const frag = frags.find((f) => offset >= f.start && offset <= f.end) ?? frags[frags.length - 1];
  if (!frag) return "missing";
  const c = offsetToCaret(textOf(frag.page), fragmentsOf(frag.page), paragraph, offset);
  if (c) return { page: frag.page, ...c };
  // An empty paragraph has no painted line: the caret goes to the line nearest its box.
  const pt = textOf(frag.page);
  if (!pt) return null;
  let best = -1;
  let dist = Infinity;
  pt.lines.forEach((ln, i) => {
    const d = Math.abs((ln.top + ln.bottom) / 2 - (frag.rect.y + frag.rect.h / 2));
    if (d < dist) {
      dist = d;
      best = i;
    }
  });
  return best < 0 ? { page: frag.page, line: 0, index: 0 } : { page: frag.page, line: best, index: 0 };
}

export function useWordEditView(o: WordEditViewOptions) {
  /** The page caret of a paragraph offset; null while its page has no text (asked for). */
  function caretAt(l: DocxPageLayout, paragraph: number, offset: number): DocCaret | "missing" | null {
    const c = caretOfOffset(l, paragraph, offset, o.textOf, o.fragmentsOf);
    if (c === null) {
      const frag = paragraphTexts(l).get(paragraph)?.frags[0];
      if (frag) o.ensure(frag.page);
    }
    return c;
  }

  /** Places the caret (and selection) written by the last edit once its version's pages have
   * their text: by paragraph offsets, so a rewrapped selection covers the same characters. */
  function placePending() {
    const p = o.pendingCaret.value;
    const l = o.layout.value;
    if (!p || !l || l.fileVersion !== p.version) return;
    if (o.typedAhead?.()) {
      o.pendingCaret.value = null;
      return;
    }
    o.modeFor?.(p.paragraph);
    const c = caretAt(l, p.paragraph, p.offset);
    const a = p.anchor ? caretAt(l, p.anchor.paragraph, p.anchor.offset) : undefined;
    if (c === "missing") {
      o.pendingCaret.value = null;
      return;
    }
    if (!c || a === null) return;
    o.pendingCaret.value = null;
    o.setCaret(c, a === "missing" ? undefined : a);
  }

  watch([o.layout, o.lists, o.pendingCaret], placePending);

  return { placePending };
}
