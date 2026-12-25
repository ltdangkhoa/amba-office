/**
 * The page caret and the selection when the file changed. They are a line and an index
 * of a page, where new pages may have another paragraph: they go along with the paragraph they stood
 * in, told by the rules of a kept text (`typingPlace`). Where that cannot be told there is no caret,
 * and a key writes nothing until the user clicks. A selection whose text is not what it was becomes a
 * caret at its focus. The view never scrolls for it.
 *
 * Pages of our own writes: the caret is placed by the write (`useWordEditView`) or held by the text
 * being typed. Without either (a click elsewhere, a format) it goes along too, told by what the
 * writes did (`ownTrail`). When a write took its paragraph out it stays on its line, a caret without a
 * selection, and goes back with the paragraph when that is undone.
 *
 * Every other change of the selection is the user's: no write takes it back, and what was asked for
 * before belongs to where the caret stood (`caretAim`).
 */
import { toRaw, watch, type Ref } from "vue";
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import { between, sides, tell, type AimEnd } from "./caretAim";
import { caretParagraphOffset, clampCaret, sameCaret, type DocCaret } from "./caretNav";
import { offsetToCaret } from "./paraOffset";
import type { PageText } from "./pageText";
import { GONE, movedOffset, type Side } from "./ownTrail";
import { storyKey } from "./storyTarget";
import { spotOf, type Press } from "./typedSpot";
import { cpLength } from "./typingModel";
import { caretOfOffset } from "./useWordEditView";
import type { useWordEditor } from "./useWordEditor";
import type { Sel } from "./useWordSelection";
import { paragraphTexts } from "./wordDoc";

export interface CaretFollowOptions {
  editor: Pick<ReturnType<typeof useWordEditor>, "saving" | "ours" | "onlyOwn" | "layoutCurrent" | "pendingCaret" | "aims" | "follow">;
  layout: Ref<DocxPageLayout | null>;
  lists: Ref<unknown>;
  sel: Ref<Sel | null>;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  pageCount: () => number;
  ensure: (page: number) => void;
  /** The page is drawn without its lines: it will not tell a place, so there is none to wait for. */
  unlined?: (page: number) => boolean;
  /** The caret is the one of the text being typed. */
  holdsCaret: () => boolean;
  /** A caret kept on a page that was not read is being told its line: it does not move. */
  resolving: () => boolean;
  /** The place under a point, undefined while the layout is asked for it; `answers` counts what it answered. */
  pointed: (press: Press) => DocCaret | null | undefined;
  answers?: Ref<number>;
  /** A caret that waited for an answer has its place. */
  onTold?: () => void;
}

export { movedOffset };

type End = AimEnd;
type Found = Omit<End, "l"> & { at: DocCaret };

export function useCaretFollow(o: CaretFollowOptions) {
  const { editor: ed, sel } = o;
  /** Focus and anchor in the last pages that told them. */
  let known: End[] | null = null;
  /** The same on their way to new pages: these are not whole yet, or not read. */
  let moving: End[] | null = null;
  /** The same as they were before a write of ours took their paragraph out. */
  let lost: End[] | null = null;
  let shown: string | null = null;
  let placing = false;

  function endOf(l: DocxPageLayout, at: DocCaret): End | null {
    const c = clampCaret(at, { textOf: o.textOf, pageCount: o.pageCount });
    const p = caretParagraphOffset(o.textOf(c.page), c, o.fragmentsOf(c.page));
    const n = o.textOf(c.page)?.lines[c.line]?.chars.length;
    const typed = spotOf(at);
    return p && { l, ...p, page: c.page, upper: typed ? typed.upper : !!n && c.index >= n, typed };
  }

  /** Remembers where the caret stands; a page that is not read (any more) says nothing new. */
  function remember() {
    const [l, s] = [o.layout.value, sel.value];
    const focus = l && s && endOf(l, s.focus);
    const anchor = focus && (sameCaret(s.anchor, s.focus) && (!onWay(s) || toRaw(s.anchor) === toRaw(s.focus)) ? focus : endOf(l, s.anchor));
    if (focus && anchor) known = [focus, anchor];
  }

  function put(s: Sel | null) {
    placing = true;
    sel.value = s;
    placing = false;
  }

  /** An end of `s` is in text the pages do not show. */
  const onWay = (s: Sel) => !!(spotOf(s.focus) ?? spotOf(s.anchor));
  ed.aims.onWaits(() => !!moving || (!!sel.value && onWay(sel.value)));

  /** The caret of `e` in `l`, with its paragraph and offset there, as `tell`; undefined also while its
   * page is not read. */
  function find(l: DocxPageLayout, e: End, side: Side): Found | typeof GONE | null | undefined {
    if (e.typed?.version === null && e.typed.press) return pressed(l, e.l, e.typed.press, e.typed.written(), !!e.typed.asks);
    const now = tell(ed, l, e, side);
    if (!now || now === GONE) return now;
    const { offset } = now;
    // A header is drawn on many pages: the caret stays on its own.
    const at = now.frags.filter((f) => offset >= f.start && offset <= f.end);
    const { page } = at.find((f) => f.page === e.page) ?? at[0] ?? now.frags[0];
    if (!o.textOf(page)) return o.unlined?.(page) ? null : void o.ensure(page);
    const c = offsetToCaret(o.textOf(page), o.fragmentsOf(page), now.paragraph, offset, e.upper);
    return c && { at: { page, ...c }, paragraph: now.paragraph, offset, page };
  }

  /** The place under a point the user pressed on the pages `was`: once `l` are the pages of all that was typed.
   * Null when someone else wrote in between: another text can stand there. */
  function pressed(l: DocxPageLayout, was: DocxPageLayout, press: Press, written: boolean, asks: boolean): Found | null | undefined {
    // Only the layout is asked: that can be the one it was pressed on.
    if ((l.partial && !(asks && was === l)) || !written || !ed.layoutCurrent()) return undefined;
    if (!ed.onlyOwn(was, l)) return null;
    const p = Math.min(press.page, l.pageCount - 1);
    if (!o.textOf(p)) return o.unlined?.(p) ? null : void o.ensure(p);
    const at = o.pointed({ ...press, page: p });
    if (at === undefined) return undefined;
    const e = at && endOf(l, at);
    return e && { ...e, at: at! };
  }

  /** Both ends in `l`; undefined, `GONE` and null as for `find`. */
  function both(l: DocxPageLayout, [from, to]: End[]) {
    const [a, b] = sides(from, to);
    const focus = find(l, from, a);
    const anchor = to === from ? focus : find(l, to, b);
    if (focus === GONE || anchor === GONE) return GONE;
    if (focus === null || anchor === null) return null;
    return focus && anchor && { focus, anchor };
  }

  function move(l: DocxPageLayout) {
    if (!moving) return;
    const told = lost && both(l, lost);
    const back = told === GONE ? null : told;
    const found = back ?? both(l, moving);
    if (back === undefined || found === undefined) return;
    const ends = moving;
    const now = found === GONE ? null : found;
    moving = null;
    if (sel.value || lost) ownPages(l, ends, now && { focus: now.focus.at, anchor: now.anchor.at }, found === GONE);
    else {
      // Someone else wrote into the selection: a key must not take out what the user has not read.
      const same = now && between(ends[0].l, ends) === between(l, [now.focus, now.anchor]);
      put(now && { focus: now.focus.at, anchor: same ? now.anchor.at : now.focus.at });
    }
    if (back) lost = null;
    remember();
  }

  /** After our own write the selection goes to `found`. Its paragraph taken out (`gone`), the caret stays
   * on its line; where that is another story by now (a footnote moved up), it goes to the end of what is
   * left before it. Not told where it is, there is no caret. */
  function ownPages(l: DocxPageLayout, ends: End[], found: Sel | null, gone: boolean) {
    const s = sel.value;
    if (found) {
      if (!s || onWay(s) || !sameCaret(found.focus, s.focus) || !sameCaret(found.anchor, s.anchor)) put(found);
      return;
    }
    lost ??= ends;
    if (!gone) return put(null);
    const now = s && endOf(l, s.focus);
    const story = storyKey(ends[0].l, ends[0].paragraph);
    let at = s?.focus ?? null;
    if (now && storyKey(l, now.paragraph) !== story) {
      const left = [...paragraphTexts(l).values()].filter((p) => p.paragraph <= ends[0].paragraph && storyKey(l, p.paragraph) === story);
      const last = left.sort((a, b) => b.paragraph - a.paragraph)[0];
      const c = last && caretOfOffset(l, last.paragraph, cpLength(last.text), o.textOf, o.fragmentsOf);
      at = c && c !== "missing" ? c : null;
    }
    if (!at || !s || !sameCaret(s.anchor, at) || !sameCaret(s.focus, at)) put(at && { anchor: at, focus: at });
  }

  /** The write whose pages are awaited, or shown, places the caret. */
  function placed(l: DocxPageLayout): boolean {
    const p = ed.pendingCaret.value;
    return !!p && (p.version === l.fileVersion || !ed.layoutCurrent());
  }

  /** New pages, or a write answered: whose they are is known once none is on its way. */
  function look() {
    const l = o.layout.value;
    if (!l) known = moving = lost = shown = null;
    if (!l || ed.saving.value) return;
    const newer = shown !== null && l.fileVersion !== shown;
    const theirs = newer && !ed.ours(l.fileVersion);
    shown = l.fileVersion;
    const held = placed(l) || o.holdsCaret();
    if (newer && (theirs || held)) lost = null;
    if (newer && (sel.value || lost) && (theirs || !held)) {
      [moving, known] = [known ?? moving ?? lost, null];
      if (theirs) put(null);
    }
    if (moving) move(l);
    else remember();
  }

  /** The layout answered: a caret that was pressed where the lines do not tell the place goes there. */
  function answered() {
    const [l, s] = [o.layout.value, sel.value];
    if (!l || !s || ![s.focus, s.anchor].some((c) => spotOf(c)?.asks)) return;
    if (!moving && known?.[0].l === l) [moving, known] = [known, null];
    if (!moving) return;
    move(l);
    if (!moving) o.onTold?.();
  }

  // At once: no key, and no other watcher, sees the new pages with the old caret.
  watch([o.lists, ed.saving], look, { flush: "sync" });
  watch([() => o.answers?.value, o.lists], answered, { flush: "sync" });
  const moved = (s: Sel | null, before: Sel | null) => {
    // New pages shown while a write is on its way: they are looked at once it is answered.
    const waits = !!moving || (!!known && known[0].l !== o.layout.value);
    if (placing || (waits && o.resolving())) return;
    const was = known ?? moving;
    known = moving = null;
    remember();
    if (o.resolving()) return;
    // The selection goes on from its start, which is still on its way: where it stood is known, not its line.
    if (waits && s && before && was && toRaw(s.anchor) === toRaw(before.anchor)) {
      const focus = o.layout.value && endOf(o.layout.value, s.focus);
      if (focus) [moving, known] = [[focus, was[1]], null];
    }
    lost = null;
    if (ed.aims.quiet()) ed.pendingCaret.value = null;
    else ed.aims.left(was);
  };
  watch(sel, moved, { flush: "sync" });

  /** The selection `job` makes of `s`; the caret stays where it is. */
  function aside(s: Sel, job: () => void): Sel | null {
    const was = sel.value;
    placing = true;
    try {
      sel.value = s;
      job();
      return sel.value;
    } finally {
      sel.value = was;
      placing = false;
    }
  }
  /** The user pressed where there is no place: what waits for the caret of before does not get it back. */
  const nowhere = () => moved(null, null);

  return { quietly: ed.aims.quietly, aside, nowhere };
}
