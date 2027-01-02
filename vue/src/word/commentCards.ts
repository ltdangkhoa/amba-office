/**
 * The comment margin's model: the layout's comments grouped into threads (a first
 * comment and its replies) in document order, the cards stacked beside their anchors so they
 * never overlap, and the thread whose range holds a place. Places are code points of the
 * layout's paragraph text.
 */
import type { DocxComment } from "./types";

export interface CommentThread {
  root: DocxComment;
  replies: DocxComment[];
  /** `[paragraph, offset]` of the range, null when the body has no marker. */
  start: [number, number] | null;
  end: [number, number] | null;
}

const before = (a: [number, number], b: [number, number]) => a[0] - b[0] || a[1] - b[1];

/** The comments as threads, in the order of their ranges (threads without one last). */
export function commentThreads(list: DocxComment[] | undefined): CommentThread[] {
  const all = list ?? [];
  const ids = new Set(all.map((c) => c.id));
  const replies = new Map<string, DocxComment[]>();
  for (const c of all) {
    if (!c.parent) continue;
    const list = replies.get(c.parent);
    if (list) list.push(c);
    else replies.set(c.parent, [c]);
  }
  const threads = all
    .filter((c) => !c.parent || !ids.has(c.parent))
    .map((root) => ({ root, replies: replies.get(root.id) ?? [], start: root.start, end: root.end ?? root.start }));
  return threads.sort((a, b) => (a.start && b.start ? before(a.start, b.start) : a.start ? -1 : b.start ? 1 : 0));
}

/** The innermost thread whose range holds `[paragraph, offset]`. */
export function threadAt(threads: CommentThread[], paragraph: number, offset: number): CommentThread | null {
  const at: [number, number] = [paragraph, offset];
  let best: CommentThread | null = null;
  for (const t of threads) {
    if (!t.start || !t.end || before(t.start, at) > 0 || before(at, t.end) > 0) continue;
    if (!best || before(t.start, best.start!) >= 0) best = t;
  }
  return best;
}

/**
 * Card tops: each card wants the top of its anchor and is pushed down below the card above it
 * (`gap` apart). With `focus`, that card keeps its wanted top and the cards above it move up as
 * Word's margin does, never above 0.
 */
export function stackCards(cards: { id: string; want: number; height: number }[], gap: number, focus?: string | null): Map<string, number> {
  const tops = cards.map((c) => c.want);
  const f = focus ? cards.findIndex((c) => c.id === focus) : -1;
  const from = Math.max(0, f);
  for (let i = from + 1; i < cards.length; i++) tops[i] = Math.max(tops[i], tops[i - 1] + cards[i - 1].height + gap);
  for (let i = from - 1; i >= 0; i--) tops[i] = Math.min(tops[i], tops[i + 1] - cards[i].height - gap);
  // Nothing above the top: push down again from there.
  if (tops[0] < 0) {
    tops[0] = 0;
    for (let i = 1; i < cards.length; i++) tops[i] = Math.max(tops[i], tops[i - 1] + cards[i - 1].height + gap);
  }
  return new Map(cards.map((c, i) => [c.id, tops[i]]));
}

/** A margin with no more cards than this has all of them in the page. */
export const CARDS_ALL = 200;
/** How far beside the view a card is in the page where there are more, px: a few views each way. */
const CARDS_NEAR = 3_000;

/** The threads whose cards are in the page: all of a few, else those near the view and the `active` one. */
export function cardsNear(threads: CommentThread[], tops: Map<string, number>, scrollTop: number, active: string | null): CommentThread[] {
  if (threads.length <= CARDS_ALL) return threads;
  return threads.filter(({ root: { id } }) => id === active || Math.abs((tops.get(id) ?? 0) - scrollTop) < CARDS_NEAR);
}

/** A comment's date as the card shows it (day and time in the viewer's locale), "" without one. */
export function commentDate(date: string | null, locale?: string): string {
  if (!date) return "";
  const d = new Date(date);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleString(locale, { day: "numeric", month: "numeric", year: "numeric", hour: "2-digit", minute: "2-digit" });
}
