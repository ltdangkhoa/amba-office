/**
 * Tracked changes in the Word page view: the "All markup" / "Final" switch
 * (remembered for every Word viewer), the review pane's items with Previous/Next, and accept
 * or reject of a change, of the changes the selection touches, or of all of them. Each action
 * is one write (`docx_review_changes` through `useWordEditor`) and one undo step.
 *
 * An item is selected on the page from its paragraph offsets (`caretOfOffset`): the page is
 * scrolled to it and, once its text is decoded, its characters are selected (a deletion in
 * the final view, a paragraph mark, is a caret at its place).
 */
import { computed, ref, shallowRef, watch, type Ref } from "vue";
import type { WordPort, WordMenuItem } from "./port";
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import type { WordTextKey } from "./wordMessages";
import { caretAt, type PageText } from "./pageText";
import { caretToOffset } from "./paraOffset";
import { byText, rangeSeen, type At } from "./rangeSeen";
import { caretOfOffset } from "./useWordEditView";
import { paragraphTexts } from "./wordDoc";
import { itemsIn, reviewItems, type ReviewItem } from "./reviewItems";
import type { DocCaret } from "./caretNav";
import type { useWordEditor } from "./useWordEditor";
import type { useWordSelection } from "./useWordSelection";

/** The stored view: "All markup" unless "final" was chosen. */
export function storedMarkup(port: Pick<WordPort, "setting">): boolean {
  return port.setting.load("markup") !== "final";
}

export interface WordReviewOptions {
  port: Pick<WordPort, "setting">;
  /** "All markup" (true) or "Final"; starts as `storedMarkup()`. */
  markup: Ref<boolean>;
  layout: Ref<DocxPageLayout | null>;
  /** Changes when pages are decoded. */
  lists: Ref<unknown>;
  editor: ReturnType<typeof useWordEditor>;
  selection: ReturnType<typeof useWordSelection>;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  reveal: (page: number, yPt: number) => void;
  ensure: (page: number) => void;
  t: (key: WordTextKey) => string;
}

type Action = "accept" | "reject";

export function useWordReview(o: WordReviewOptions) {
  const markup = o.markup;
  const paneOpen = ref(false);
  const current = ref(-1);
  const items = computed(() => reviewItems(o.layout.value?.revisions));
  /** An item to select once its page has text: in the pages it was chosen in, and only while the caret
   * stays where it was. */
  const pending = shallowRef<{ item: ReviewItem; version: string; moves: number } | null>(null);

  const hasChanges = computed(() => items.value.length > 0);
  const canReview = computed(() => o.editor.canEdit.value && !o.editor.saving.value);

  function setMarkup(on: boolean) {
    markup.value = on;
    o.port.setting.save("markup", on ? "all" : "final");
  }

  const textLength = (p: number) => Array.from(paragraphTexts(o.layout.value!).get(p)?.text ?? "").length;

  function placeSelection(it: ReviewItem): boolean {
    const l = o.layout.value;
    if (!l) return true;
    const from = caretOfOffset(l, it.paragraph, it.whole ? 0 : it.start, o.textOf, o.fragmentsOf);
    const to = caretOfOffset(l, it.endParagraph, it.whole ? textLength(it.endParagraph) : it.end, o.textOf, o.fragmentsOf);
    if (from === "missing" || to === "missing") return true;
    if (!from || !to) return false;
    o.selection.sel.value = { anchor: from as DocCaret, focus: to as DocCaret };
    return true;
  }

  /** Scrolls to item `i` and selects it on the page. */
  function select(i: number) {
    const it = items.value[i];
    const l = o.layout.value;
    if (!it || !l) return;
    current.value = i;
    const frags = paragraphTexts(l).get(it.paragraph)?.frags ?? [];
    const frag = frags.find((f) => it.start >= f.start && it.start <= f.end) ?? frags[0];
    if (frag) {
      o.reveal(frag.page, frag.rect.y);
      o.ensure(frag.page);
    }
    pending.value = placeSelection(it) ? null : { item: it, version: l.fileVersion, moves: o.editor.aims.moves() };
  }

  watch([o.lists, o.layout], () => {
    const p = pending.value;
    if (!p) return;
    const still = p.version === o.layout.value?.fileVersion && o.editor.layoutCurrent() && p.moves === o.editor.aims.moves();
    if (!still || placeSelection(p.item)) pending.value = null;
  });

  // The list changes with every layout: keep the index in range.
  watch(items, (list) => {
    if (current.value >= list.length) current.value = list.length - 1;
  });

  const step = (dir: 1 | -1) => {
    const n = items.value.length;
    if (!n) return;
    select(current.value < 0 ? (dir > 0 ? 0 : n - 1) : (current.value + dir + n) % n);
  };
  const next = () => step(1);
  const prev = () => step(-1);

  /** The selection (or the caret) as paragraph offsets. */
  function selectionPlaces(): [[number, number], [number, number]] | null {
    const r = o.selection.range.value;
    const s = o.selection.sel.value;
    const [a, b] = r ?? (s ? [s.focus, s.focus] : [null, null]);
    if (!a || !b) return null;
    const pa = caretToOffset(o.textOf(a.page), a, o.fragmentsOf(a.page));
    const pb = caretToOffset(o.textOf(b.page), b, o.fragmentsOf(b.page));
    return pa && pb ? [[pa.paragraph, pa.offset], [pb.paragraph, pb.offset]] : null;
  }

  /** Whether the pages mark what the selection holds of `it`: the rest is not accepted or rejected unseen. */
  function shown(l: DocxPageLayout, it: ReviewItem, [from, to]: [At, At]): boolean {
    const r = o.selection.range.value;
    if (!r) return true;
    const a = { paragraph: it.paragraph, offset: it.whole ? 0 : it.start };
    const b = { paragraph: it.endParagraph, offset: it.whole ? textLength(it.endParagraph) : it.end };
    return rangeSeen(l, o.selection.pagesOf(r), from, to, [byText(a, from) < 0 ? from : a, byText(b, to) > 0 ? to : b]);
  }

  /** Items the selection touches. */
  const selected = computed(() => {
    void o.lists.value;
    const l = o.layout.value;
    const p = l ? selectionPlaces() : null;
    if (!l || !p) return [];
    const ends = p.map(([paragraph, offset]) => ({ paragraph, offset })) as [At, At];
    return itemsIn(items.value, p[0], p[1], textLength).filter((it) => shown(l, it, ends));
  });

  /** What the pane's Accept / Reject act on: the selection's changes, else the current one. */
  const targets = computed(() => (selected.value.length ? selected.value : items.value[current.value] ? [items.value[current.value]] : []));

  async function review(action: Action, which: ReviewItem[] | "all"): Promise<boolean> {
    if (!canReview.value || (which !== "all" && !which.length)) return false;
    const ids = which === "all" ? "all" : [...new Set(which.flatMap((it) => it.ids))];
    const res = await o.editor.writeReview(action, ids);
    if (!res) return false;
    if (res.revisionId) o.editor.push({ kind: "review", action, ids, revisionId: res.revisionId });
    o.editor.notify(action === "accept" ? "word_review_accepted" : "word_review_rejected", false, { n: String(res.count) });
    pending.value = null;
    return true;
  }

  const accept = (which: ReviewItem[] | "all" = targets.value) => review("accept", which);
  const reject = (which: ReviewItem[] | "all" = targets.value) => review("reject", which);

  /** The item at a point of a page (for the place menu). */
  function itemAtPoint(page: number, x: number, y: number): ReviewItem | null {
    const pt = o.textOf(page);
    const c = pt ? caretAt(pt, x, y) : null;
    const at = c ? caretToOffset(pt, c, o.fragmentsOf(page)) : null;
    if (!at || !o.layout.value) return null;
    return itemsIn(items.value, [at.paragraph, at.offset], [at.paragraph, at.offset], textLength)[0] ?? null;
  }

  /** Accept / Reject entries of the place menu on a change. */
  function menuItems(page: number, x: number, y: number): WordMenuItem[] {
    if (!canReview.value) return [];
    const sel = selected.value;
    const at = itemAtPoint(page, x, y);
    const which = at && !sel.some((s) => s === at) ? [at] : sel;
    if (!which.length) return [];
    return [
      { id: "review-accept", label: o.t("word_review_accept"), icon: "mdi:check", run: () => void accept(which) },
      { id: "review-reject", label: o.t("word_review_reject"), icon: "mdi:close", run: () => void reject(which) },
    ];
  }

  return { markup, setMarkup, paneOpen, items, current, hasChanges, canReview, selected, targets, select, next, prev, accept, reject, menuItems, itemAtPoint };
}
