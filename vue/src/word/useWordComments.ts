/**
 * Comments in the Word page view: the margin beside the pages with one
 * card per thread, aligned to its range and pushed down so cards never overlap; the ranges
 * lightly highlighted on the pages. Clicking a card selects its range; a caret in a range
 * focuses its card. The bar's toggle shows or hides the margin (remembered for every Word
 * viewer); a file without comments shows none.
 *
 * The user adds a comment on the selection (right-click "Add comment", ⌘⌥M), replies,
 * resolves or reopens a thread and deletes a comment: each is one write
 * (`docx_add_comment` …) and one undo step. A read-only file shows the cards without actions.
 */
import { computed, ref, shallowReactive, shallowRef, triggerRef, watch, type Ref } from "vue";
import type { WordTextKey } from "./wordMessages";
import type { WordMenuRequest, WordMenuItem, WordCommentBox, WordHost, WordPort } from "./port";
import type { DocxCommentResult, DocxFragmentInfo, DocxPageLayout, DocxRange } from "./types";
import { placed } from "./placedEdit";
import { rangeRects, type PageMark, type PageText } from "./pageText";
import { MARKS_MAX } from "../text/find";
import { paragraphLines } from "./paraOffset";
import { tellPlace, type AimEnd } from "./caretAim";
import { caretOfOffset } from "./useWordEditView";
import { paragraphTexts } from "./wordDoc";
import { storyAt } from "./storyTarget";
import { commentThreads, stackCards, threadAt, type CommentThread } from "./commentCards";
import { commentKey, commentsLike, commentStands, commentWords, repliesLike, replyKeys, type CommentPlace } from "./commentPlace";
import type { DocCaret } from "./caretNav";
import type { useWordEditor } from "./useWordEditor";
import type { useWordSelection } from "./useWordSelection";

/** Gap between two cards, px. */
const CARD_GAP = 8;
/** A card's height before it is measured, px. */
const CARD_GUESS = 72;

export interface WordCommentsOptions {
  port: Pick<WordPort, "setting" | "unsent">;
  editor: ReturnType<typeof useWordEditor>;
  exclusive: (job: () => Promise<unknown>) => Promise<unknown>;
  layout: Ref<DocxPageLayout | null>;
  /** The pages that are decoded. */
  lists: Ref<Map<number, unknown>>;
  selection: ReturnType<typeof useWordSelection>;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  /** The selection, or the caret, as paragraph offsets (`useWordFormat.span`). */
  span: () => DocxRange | null;
  caretPosition: () => { paragraph: number | null; offset: number | null } | null;
  /** Page tops in the scrolled content and the zoom (px per pt). */
  tops: () => number[];
  scale: () => number;
  reveal: (page: number, yPt: number) => void;
  ensure: (page: number) => void;
  emitMenu: (req: WordMenuRequest) => void;
  t: (key: WordTextKey) => string;
}

export function useWordComments(o: WordCommentsOptions) {
  const ed = o.editor;
  const mac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform || navigator.userAgent || "");
  const shown = ref(o.port.setting.load("comments") !== "hidden");
  const threads = computed(() => commentThreads(o.layout.value?.comments));
  const active = ref<string | null>(null);
  /** The comment being written on a selection (its card shows an input). */
  const draft = shallowRef<DocxRange | null>(null);
  /** The new comment's place and the pages it is told in; a sent one keeps its own while another is begun. */
  interface Card { id: number; range: DocxRange; pages: DocxPageLayout | null }
  let card: Card | null = null;
  let cards = 0;
  /** The new comment's paragraph: its text waits for that one only. */
  const place = shallowRef<CommentPlace | null>(null);
  /** Those of the comments on their way to the file. */
  const adding = new Set<CommentPlace>();
  function show(c: Card | null) {
    draft.value = c && c.range;
    if (!c) return void (place.value = null);
    const now: CommentPlace = { id: c.id, key: c.pages ? commentKey(c.range, c.pages) : "", words: commentWords(c.range) };
    const last = place.value;
    if (last?.id !== c.id) {
      place.value = shallowReactive(now);
      // The one before it may have kept text whose paragraph is another one by now.
      return dropStrays();
    }
    // The user typed in its paragraph: the text goes along before anybody looks for the old one.
    if (last.key !== now.key) o.port.unsent?.().move({ kind: "comment", key: last.key, words: last.words }, { kind: "comment", key: now.key, words: now.words });
    Object.assign(last, now);
  }
  const heights = shallowRef(new Map<string, number>());

  const canWrite = computed(() => ed.editable.value && !ed.locked.value);
  const visible = computed(() => shown.value && (threads.value.length > 0 || !!draft.value));

  function toggle() {
    shown.value = !shown.value;
    o.port.setting.save("comments", shown.value ? "shown" : "hidden");
  }

  /** The page and y (pt) of a place, from its paragraph's fragments. */
  function placeY(at: [number, number] | null): { page: number; y: number } | null {
    const l = o.layout.value;
    if (!l || !at) return null;
    const frags = paragraphTexts(l).get(at[0])?.frags ?? [];
    const f = frags.find((x) => at[1] >= x.start && at[1] <= x.end) ?? frags[0];
    return f ? { page: f.page, y: f.rect.y } : null;
  }

  /** Card tops in the scrolled content (px), keyed by thread id; `draft` for the new comment. */
  const cardTops = computed(() => {
    const tops = o.tops();
    const s = o.scale();
    const want = (at: [number, number] | null, last: number) => {
      const p = placeY(at);
      return p ? (tops[p.page] ?? 0) + p.y * s : last;
    };
    let last = 0;
    const cards: { id: string; want: number; height: number }[] = [];
    const d = draft.value;
    const items: { id: string; at: [number, number] | null }[] = threads.value.map((th) => ({ id: th.root.id, at: th.start }));
    if (d) items.push({ id: "draft", at: [d.from, d.fromOffset] });
    items.sort((a, b) => (a.at && b.at ? a.at[0] - b.at[0] || a.at[1] - b.at[1] : a.at ? -1 : 1));
    for (const it of items) {
      last = want(it.at, last);
      cards.push({ id: it.id, want: last, height: heights.value.get(it.id) ?? CARD_GUESS });
    }
    return stackCards(cards, CARD_GAP, d ? "draft" : active.value);
  });

  function measured(id: string, h: number) {
    if (Math.abs((heights.value.get(id) ?? 0) - h) <= 1) return;
    heights.value.set(id, h);
    triggerRef(heights);
  }

  /** The boxes of the text `from`..`to` on `page`. By paragraph, line by line: a cell beside, or a header row drawn
   * again, stands between two lines of one cell and is no part of it. */
  function commentRects(page: number, from: [number, number], to: [number, number]) {
    const [pt, frags] = [o.textOf(page), o.fragmentsOf(page)];
    return [...new Set(frags.map((f) => f.paragraph))].flatMap((p) => {
      if (!pt || p < from[0] || p > to[0]) return [];
      return (paragraphLines(pt, frags, p) ?? []).flatMap(({ line, at }) => {
        const index = (offset: number) => (offset > at[at.length - 1] ? at.length - 1 : at.findIndex((n) => n >= offset));
        return rangeRects(pt, { line, index: p === from[0] ? index(from[1]) : 0 }, { line, index: p === to[0] ? index(to[1]) : at.length - 1 });
      });
    });
  }

  /** The highlighted ranges by page: the decoded ones. */
  const marks = computed(() => {
    const l = o.layout.value;
    const out = new Map<number, PageMark[]>();
    if (!l || !visible.value) return out;
    const open = threads.value.filter((th) => th.start && th.end && !th.root.done);
    for (const page of o.lists.value.keys()) {
      const on = [...new Set(o.fragmentsOf(page).map((f) => f.paragraph))];
      const list: PageMark[] = [];
      for (const th of open) {
        const now = th.root.id === active.value;
        if ((list.length >= MARKS_MAX && !now) || !on.some((p) => p >= th.start![0] && p <= th.end![0])) continue;
        for (const rect of commentRects(page, th.start!, th.end!)) list.push({ rect, kind: now ? "commentActive" : "comment" });
      }
      out.set(page, list);
    }
    return out;
  });
  const marksFor = (page: number): PageMark[] => marks.value.get(page) ?? [];

  /** Focuses thread `id`: its range is scrolled to and selected. */
  function select(id: string) {
    const th = threads.value.find((x) => x.root.id === id);
    const l = o.layout.value;
    active.value = id;
    if (!th?.start || !th.end || !l) return;
    const p = placeY(th.start);
    if (p) {
      o.reveal(p.page, p.y);
      o.ensure(p.page);
    }
    const a = caretOfOffset(l, th.start[0], th.start[1], o.textOf, o.fragmentsOf);
    const b = caretOfOffset(l, th.end[0], th.end[1], o.textOf, o.fragmentsOf);
    if (a && b && a !== "missing" && b !== "missing") o.selection.sel.value = { anchor: a as DocCaret, focus: b as DocCaret };
  }

  // A caret inside a range focuses its card.
  watch(
    () => JSON.stringify(o.caretPosition()),
    () => {
      const c = o.caretPosition();
      if (!c || c.paragraph === null || c.offset === null) return;
      const th = threadAt(threads.value, c.paragraph, c.offset);
      if (th) active.value = th.root.id;
    },
  );

  /** Takes the new comment's place to the pages shown now; false while it is not told there. */
  function carry(c: Card | null): boolean {
    const [d, was, l] = [c?.range, c?.pages, o.layout.value];
    if (!c || !d || !l) return false;
    if (l === was || !was) return true;
    const end = (paragraph: number, offset: number): AimEnd => ({ l: was, paragraph, offset, page: 0 });
    const to = end(d.to, d.toOffset);
    const told = tellPlace(ed, l, d.from === d.to && d.fromOffset === d.toOffset ? [to, to] : [to, end(d.from, d.fromOffset)]);
    if (!told) return false;
    const [b, a] = told;
    const text = (p: number) => paragraphTexts(l).get(p)?.text ?? "";
    c.range = { from: a.paragraph, fromText: text(a.paragraph), fromOffset: a.offset, to: b.paragraph, toText: text(b.paragraph), toOffset: b.offset };
    c.pages = l;
    if (card === c && draft.value) show(c);
    return true;
  }
  watch(o.layout, () => carry(card), { flush: "sync" });
  /** The boxes whose answer this view still waits for: it empties them itself. */
  const underWay = new Set<WordCommentBox>();
  /** How often the file has `text` by `author` where `box` belongs; null when nobody can tell. */
  function inFile(box: Pick<WordCommentBox, "kind" | "key">, text: string, author: string | null): number | null {
    const l = o.layout.value;
    if (!l || !box.key || !author) return null;
    return box.kind === "comment" ? commentsLike(box.key, text, author, threads.value, l) : repliesLike(box.key, text, author, threads.value, replies.value.keys, l);
  }
  /** Says that the text of `box` is sent; the answer ends it, and one that never comes leaves that with the text. */
  async function sending(box: WordCommentBox, text: string, job: () => Promise<boolean>): Promise<boolean> {
    const texts = o.port.unsent?.();
    const author = texts?.author?.() ?? null;
    const before = texts?.sent?.(box, { text, author, before: inFile(box, text, author) });
    underWay.add(box);
    const done = await job();
    // Refused for sure; one sent earlier may have landed. The box empties right after this answer.
    texts?.sent?.(box, done ? undefined : before);
    setTimeout(() => {
      underWay.delete(box);
      if (!done) dropLanded(texts);
    });
    return done;
  }
  // First: the text of a comment that did land is not offered as one without a place.
  function dropLanded(texts = o.port.unsent?.()) {
    for (const kind of ["comment", "reply"] as const)
      texts?.landed?.(kind, (key, text, author) => ([...underWay].some((b) => b.kind === kind && b.key === key) ? null : inFile({ kind, key }, text, author)));
  }
  // Text whose paragraph is gone, changed by someone else or no longer the only one has no box.
  function dropStrays() {
    const l = o.layout.value;
    if (l && !l.partial) o.port.unsent?.().only("comment", (key) => key === place.value?.key || [...adding].some((p) => p.key === key) || commentStands(key, l));
  }
  /** What a typed reply is kept by; `whole`: every paragraph is read, so one without a comment has none. */
  const replies = computed(() => {
    const l = o.layout.value;
    return { keys: l ? replyKeys(threads.value, l) : new Map<string, string>(), whole: !!l && !l.partial };
  });
  watch(o.layout, () => (dropLanded(), dropStrays()), { immediate: true });

  /** One write and one undo step; the result, or null when refused (shown). `ready` is asked once what
   * was typed is written. */
  async function write(call: (host: WordHost, base: string) => Promise<DocxCommentResult>, ready = () => true): Promise<DocxCommentResult | null> {
    if (!canWrite.value) return null;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return null;
    }
    let res: DocxCommentResult | null = null;
    await o.exclusive(async () => {
      if (!ready()) return;
      const again = () => ed.writeOwner<DocxCommentResult>(call, () => null, false, false, undefined, () => []);
      res = await again();
      if (res?.revisionId) ed.push({ kind: "owner", again, revisionId: res.revisionId });
    });
    return res;
  }

  /** Opens the new comment's card on the selection (a caret comments the place). */
  function startAdd(): boolean {
    if (!canWrite.value) return false;
    const s = o.span();
    if (!s) {
      ed.notify("wcm_need_selection", true);
      return false;
    }
    if (storyAt(o.layout.value, s.from) || storyAt(o.layout.value, s.to)) {
      ed.notify("wcm_need_body", true);
      return false;
    }
    const was = o.layout.value;
    const c: Card = (card = { id: ++cards, range: s, pages: was });
    show(c);
    // What was typed just before is not on these pages yet: the place is read again once it is.
    void o.exclusive(async () => {
      const now = o.layout.value !== was && ed.onlyOwn(was, o.layout.value) ? o.span() : null;
      if (now) [c.range, c.pages] = [now, o.layout.value];
      if (now && card === c && draft.value) show(c);
    });
    if (!shown.value) toggle();
    return true;
  }

  async function submitAdd(text: string): Promise<boolean> {
    if (!draft.value || !text.trim()) return false;
    const p = place.value;
    // By its key of then and of now: the user may type in its paragraph meanwhile.
    return p ? sending({ kind: "comment", words: p.words, get key() { return p.key; } }, text, () => add(text)) : add(text);
  }

  async function add(text: string): Promise<boolean> {
    if (!draft.value) return false;
    const c = card;
    let range = draft.value;
    const mine = place.value;
    if (mine) adding.add(mine);
    const res = await write(
      placed([range.from, range.to], (host, base) => host.addComment(range, text, base)),
      () => {
        if (!c || !carry(c)) return ed.notify("word_edit_refused_caret", true), false;
        range = c.range;
        return true;
      },
    );
    // Its box empties right after this answer.
    if (mine) setTimeout(() => adding.delete(mine));
    if (!res) return false;
    if (card === c) show(null);
    active.value = res.id;
    return true;
  }

  const cancelAdd = () => show(null);
  const reply = async (id: string, text: string) =>
    !!text.trim() && sending({ kind: "reply", key: replies.value.keys.get(id) ?? id }, text, async () => !!(await write((host, base) => host.replyComment(id, text, base))));
  const resolve = async (id: string, done: boolean) => !!(await write((host, base) => host.resolveComment(id, done, base)));
  const remove = async (id: string) => !!(await write((host, base) => host.deleteComment(id, base)));

  /** The card's menu: the host's own entries for `#comment=id`, then the user's actions. */
  function openMenu(th: CommentThread, x: number, y: number) {
    const items: WordMenuItem[] = canWrite.value
      ? [
          { id: "comment-resolve", label: o.t(th.root.done ? "wcm_reopen" : "wcm_resolve"), icon: th.root.done ? "mdi:restore" : "mdi:check", run: () => void resolve(th.root.id, !th.root.done) },
          { id: "comment-delete", label: o.t("wcm_delete"), icon: "mdi:delete-outline", run: () => void remove(th.root.id) },
        ]
      : [];
    const text = [th.root, ...th.replies].map((c) => `${c.author}: ${c.text}`).join("\n");
    o.emitMenu({ x, y, place: { kind: "comment", comment: th.root.id }, text, items });
  }

  /** ⌘⌥M (Ctrl+Alt+M): a comment on the selection; true when the key was taken. */
  function handleKey(e: KeyboardEvent): boolean {
    const mod = mac ? e.metaKey : e.ctrlKey;
    if (!mod || !e.altKey || e.shiftKey || e.code !== "KeyM" || !canWrite.value) return false;
    e.preventDefault();
    startAdd();
    return true;
  }

  /** The right-click menu's item. */
  function menuItems(): WordMenuItem[] {
    if (!canWrite.value) return [];
    return [{ id: "add-comment", label: o.t("wcm_add"), icon: "mdi:comment-plus-outline", shortcut: mac ? "⌥⌘M" : "Ctrl+Alt+M", disabled: ed.readOnly.value, separatorBefore: true, run: () => void startAdd() }];
  }

  return { shown, visible, threads, replies, active, draft, place, canWrite, cardTops, toggle, measured, marksFor, select, startAdd, submitAdd, cancelAdd, reply, resolve, remove, openMenu, handleKey, menuItems };
}
