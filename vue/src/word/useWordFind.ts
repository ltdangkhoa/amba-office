/**
 * Find in the Word page view: hits over the whole document from the layout's
 * paragraph text (count, next/previous, the page to scroll to), and their exact boxes on each
 * painted page from the page's glyph runs. The n-th hit of the document on a page is the n-th
 * match on that page in reading order. "Match case" and "Whole word" narrow both.
 */
import { computed, ref, watch } from "vue";
import type { DocxPageLayout } from "./types";
import type { FindOptions } from "../text/quote";
import { findInDocument, type DocHit } from "./wordDoc";
import { findOnPage, type PageText } from "./pageText";
import type { PageMark } from "./pageText";

export interface WordFindOptions {
  layout: () => DocxPageLayout | null;
  /** The page's text once it is decoded. */
  textOf: (page: number) => PageText | null;
  /** Scrolls a hit into view. */
  reveal: (hit: DocHit) => void;
}

export function useWordFind(o: WordFindOptions) {
  const open = ref(false);
  const query = ref("");
  const index = ref(0);
  const matchCase = ref(false);
  const wholeWord = ref(false);
  const options = (): FindOptions => ({ matchCase: matchCase.value, wholeWord: wholeWord.value });
  /** After a replace, the hit that takes the replaced one's place stays current. */
  let held: number | null = null;

  // Before the hits' watcher: a new query starts from the first hit again.
  watch([query, matchCase, wholeWord], () => (held = null));

  const hits = computed<DocHit[]>(() => {
    const l = o.layout();
    const q = query.value.trim();
    return l && q && open.value ? findInDocument(l, q, options()) : [];
  });

  watch(hits, (h) => {
    index.value = held === null ? 0 : Math.min(held, Math.max(h.length - 1, 0));
    if (h.length) o.reveal(h[index.value]);
  });

  function go(delta: number) {
    held = null;
    const n = hits.value.length;
    if (!n) return;
    index.value = (index.value + delta + n) % n;
    o.reveal(hits.value[index.value]);
  }

  /** Keeps hit `i` current once the layout after a replace is shown. */
  function hold(i: number) {
    held = i;
  }

  function close() {
    open.value = false;
    held = null;
  }

  /** The find boxes of a page: every match, the current one marked. */
  function marksFor(page: number): PageMark[] {
    const all = hits.value;
    if (!all.length) return [];
    const pt = o.textOf(page);
    if (!pt) return [];
    const onPage = findOnPage(pt, query.value.trim(), options());
    const cur = all[index.value];
    const ordinal = cur && cur.page === page ? all.filter((h) => h.page === page).indexOf(cur) : -1;
    return onPage.flatMap((m, i) => m.rects.map((rect) => ({ rect, kind: i === ordinal ? ("current" as const) : ("find" as const) })));
  }

  return { open, query, index, hits, matchCase, wholeWord, options, next: () => go(1), prev: () => go(-1), hold, close, marksFor };
}
