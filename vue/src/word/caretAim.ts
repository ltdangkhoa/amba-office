/**
 * The place a key belongs to: where the caret stood when it was pressed. Keys wait for one another and
 * for pages, and the user may click elsewhere meanwhile. So all that is pressed while the caret is
 * where the user put it last has one `Aim`, which goes with it through the queue. As long as the
 * aim is the present one (`now`), its place is the caret itself. Once the user puts the caret
 * elsewhere (`left`) a new aim begins and the old one keeps its own place: the keys and the writes that
 * belong to it read and move that place, never the caret, and later keys never go there.
 */
import type { ShallowRef } from "vue";
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import { caretParagraphOffset, type DocCaret } from "./caretNav";
import { byText } from "./readingOrder";
import { GONE, movedOffset, type Side } from "./ownTrail";
import type { PageText } from "./pageText";
import { storyAt } from "./storyTarget";
import type { TypedSpot } from "./typedSpot";
import { cpLength, cpSlice } from "./typingModel";
import { findPlace, placeIn } from "./typingPlace";
import type { PendingCaret, useWordEditor } from "./useWordEditor";
import type { Sel } from "./useWordSelection";
import { paragraphTexts } from "./wordDoc";

/** One end of a selection: its paragraph in the pages `l`, the offset there, and its page. */
export interface AimEnd {
  l: DocxPageLayout;
  paragraph: number;
  offset: number;
  page: number;
  /** It stood at the end of its line: where that wraps, not at the start of the next one. */
  upper?: boolean;
  /** Its place in text that was typed and is not in the pages `l`: that counts. */
  typed?: TypedSpot;
}

/** The focus and the anchor in pages that showed them, or the caret a write left. */
export type AimPlace = AimEnd[] | PendingCaret;

export interface Aim {
  /** Where the caret was when the user put it elsewhere, moved since by what belongs to this aim; null
   * when there was none, or it cannot be told. */
  place: AimPlace | null;
}

export type CaretAims = ReturnType<typeof caretAims>;

export function caretAims(pendingCaret: ShallowRef<PendingCaret | null>) {
  let now: Aim = { place: null };
  /** The aim of the job the input queue is at, and of a write beside the queue as it is sent. */
  let turn: Aim | null = null;
  let writer: Aim | null = null;
  let moves = 0;
  let quiet = false;
  let waits = () => false;

  const who = () => writer ?? turn ?? now;
  const current = (a: Aim = who()) => a === now;

  return {
    now: () => now,
    who,
    current,
    /** Times the user put the caret somewhere. */
    moves: () => moves,
    /** The user put the caret elsewhere; `was`: where it stood. */
    left(was: AimEnd[] | null) {
      now.place = pendingCaret.value ?? was;
      now = { place: null };
      pendingCaret.value = null;
      moves++;
    },
    /** `job` puts the caret where a write or a key of the queue leaves it: no move of the user's. */
    quietly<T>(job: () => T): T {
      quiet = true;
      try {
        return job();
      } finally {
        quiet = false;
      }
    },
    quiet: () => quiet,
    /** The caret or the selection is on its way to the new pages: where it stands is told once they are read. */
    waits: () => waits(),
    onWaits: (ask: () => boolean) => void (waits = ask),
    begin: (a: Aim | null) => void (turn = a),
    /** Sends the write `call` for `a`. */
    as<T>(a: Aim, call: () => T): T {
      writer = a;
      try {
        return call();
      } finally {
        writer = null;
      }
    },
    /** What belongs to `a` leaves the caret at `p` (null: where it is). */
    put(p: PendingCaret | null, a: Aim = who()) {
      if (current(a)) pendingCaret.value = p;
      else if (p) a.place = p;
    },
    reset: () => void (now = { place: null }),
  };
}

export interface Told {
  paragraph: number;
  offset: number;
  frags: DocxFragmentInfo[];
}

type Teller = Pick<ReturnType<typeof useWordEditor>, "follow" | "layoutCurrent">;

/** The paragraph of `l` in the header or note that `paragraph` of `was` is in; -1 when there is none. A box is
 * named by its paragraph of the body: only told where the body has as many. */
function sameStory(was: DocxPageLayout, paragraph: number, l: DocxPageLayout): number {
  const s = storyAt(was, paragraph);
  if (!s || l.storyBase === undefined || (s.kind === "textBox" && was.paragraphCount !== l.paragraphCount)) return -1;
  const i = l.stories?.findIndex((x) => x.kind === s.kind && x.part === s.part && x.note === s.note && x.index === s.index && x.host === s.host && x.ordinal === s.ordinal) ?? -1;
  return i < 0 ? -1 : l.storyBase + i;
}

/** Where `e` stands in `l`; undefined while `l` is not the whole new file and our own writes do not tell,
 * `GONE` when its paragraph was taken out, null when it cannot be told. */
export function tell(ed: Teller, l: DocxPageLayout, e: AimEnd, side: Side): Told | typeof GONE | null | undefined {
  const { typed } = e;
  if (typed && !typed.version) return typed.version === null ? null : undefined;
  const text = typed?.text ?? paragraphTexts(e.l).get(e.paragraph)?.text ?? "";
  const spot = { paragraph: (typed ?? e).paragraph, offset: (typed ?? e).offset, text };
  const own = ed.follow(spot, typed?.version ?? e.l.fileVersion, l.fileVersion, l.storyBase, side);
  if (own === GONE) return GONE;
  const there = own && paragraphTexts(l).get(own.named ? sameStory(e.l, own.paragraph, l) : own.paragraph);
  // What it says now is not told, so there is nothing to compare: the pages have the paragraphs the write
  // tells, and it is the only one that came of this one, or the one the write began at (`inBlock`).
  if (own && there && own.loose) {
    const behind = own.loose === "behind" && there.text.endsWith(text);
    return { paragraph: there.paragraph, offset: behind ? cpLength(there.text) - cpLength(text) + own.offset : movedOffset(text, there.text, own.offset), frags: there.frags };
  }
  if (own && there && there.text === own.text) return { paragraph: there.paragraph, offset: own.offset, frags: there.frags };
  if (l.partial || !ed.layoutCurrent()) return undefined;
  if (typed) {
    const [only, ...more] = [...paragraphTexts(l).values()].filter((p) => p.text === text);
    return only && !more.length ? { paragraph: only.paragraph, offset: typed.offset, frags: only.frags } : null;
  }
  const was = placeIn(e.l, e.paragraph, text);
  const now = was && findPlace(l, was, text);
  // No paragraph reads like it any more: it was taken out. One of several alike cannot be told.
  if (!now) return [...paragraphTexts(l).values()].some((p) => p.text === text) ? null : GONE;
  return { paragraph: now.paragraph, offset: movedOffset(text, now.text, e.offset), frags: now.frags };
}

/** Paragraph `p` of the pages `was`, picked there, in the pages `l` shown now; null when it is not told. */
export function tellParagraph(ed: Teller, was: DocxPageLayout | null, p: number, l: DocxPageLayout | null): number | null {
  if (!l || !was || l === was) return l && p;
  const now = tell(ed, l, { l: was, paragraph: p, offset: 0, page: 0 }, null);
  return now && now !== GONE ? now.paragraph : null;
}

type At = { paragraph: number; offset: number; typed?: At };

/** Which end of the selection between `a` and `b` each of them is. */
export function sides(a: At, b: At): [Side, Side] {
  const [p, q] = a.typed && b.typed ? [a.typed, b.typed] : [a, b];
  const d = p.paragraph - q.paragraph || p.offset - q.offset;
  return d ? (d < 0 ? [{ end: q }, "end"] : ["end", { end: p }]) : [null, null];
}

/** The same for the focus and the anchor of a place. */
export function tellPlace(ed: Teller, l: DocxPageLayout, place: AimPlace): [Told, Told] | null | undefined {
  const side = Array.isArray(place) ? sides(place[0], place[1]) : sides(place, place.anchor ?? place);
  const one = (i: 0 | 1): ReturnType<typeof tell> => {
    if (Array.isArray(place)) return tell(ed, l, place[i], side[i]);
    const at = i && place.anchor ? place.anchor : place;
    const text = at === place ? place.text : undefined;
    const own = ed.follow({ paragraph: at.paragraph, offset: at.offset, text }, place.version, l.fileVersion, l.storyBase, side[i]);
    if (!own || own === GONE) return own;
    if (own.named) return l.partial ? undefined : null;
    const now = paragraphTexts(l).get(own.paragraph);
    return now ? { paragraph: own.paragraph, offset: Math.min(own.offset, cpLength(now.text)), frags: now.frags } : l.partial ? undefined : null;
  };
  const focus = one(0);
  const caret = Array.isArray(place) ? place[0] === place[1] : !place.anchor;
  const anchor = caret ? focus : one(1);
  if (focus === undefined || anchor === undefined) return undefined;
  return focus && anchor && focus !== GONE && anchor !== GONE ? [focus, anchor] : null;
}

/** The text between two ends, a line per paragraph. */
export function between(l: DocxPageLayout, ends: At[]): string {
  const [a, b] = [...ends].sort((x, y) => x.paragraph - y.paragraph || x.offset - y.offset);
  const paras = [...paragraphTexts(l).values()].filter((p) => p.paragraph >= a.paragraph && p.paragraph <= b.paragraph);
  const cut = (p: { paragraph: number; text: string }) => cpSlice(p.text, p.paragraph === a.paragraph ? a.offset : 0, p.paragraph === b.paragraph ? b.offset : cpLength(p.text));
  return paras.sort((x, y) => x.paragraph - y.paragraph).map(cut).join("\n");
}

export interface KeyCaretOptions {
  /** The place of the action the queue is at, when the caret is elsewhere by now; null: it has none. */
  away: () => Sel | null | undefined;
  range: () => [DocCaret, DocCaret] | null;
  position: () => { paragraph: number | null; offset: number | null } | null;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
}

/** The caret and the selection an action works on: those it was asked for at. */
export function keyCaret(o: KeyCaretOptions) {
  return {
    range(): [DocCaret, DocCaret] | null {
      const s = o.away();
      if (s === undefined) return o.range();
      const d = s ? byText(o.textOf, s.anchor, s.focus) : 0;
      return s && d ? (d < 0 ? [s.anchor, s.focus] : [s.focus, s.anchor]) : null;
    },
    caretPosition() {
      const s = o.away();
      if (s === undefined) return o.position();
      return s && (caretParagraphOffset(o.textOf(s.focus.page), s.focus, o.fragmentsOf(s.focus.page)) ?? { paragraph: null, offset: null });
    },
  };
}
