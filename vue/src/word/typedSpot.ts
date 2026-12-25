/**
 * The place of a caret put into text that is typed but not on the pages yet. The page's lines are the old
 * ones, so its line and index there are only the nearest; what counts is the place in the typed text, kept
 * beside the caret (`spotOf`). It is known in the file once that text is written (`version`), and goes on from
 * there with the trail of our writes (`caretAim`). Where the place cannot be told, the caret waits for the new
 * pages and is where the user pressed (`press`).
 */
import { toRaw } from "vue";
import type { DocCaret } from "./caretNav";
import { movedOffset } from "./ownTrail";
import type { Caret } from "./pageText";
import { caretToOffset, offsetToCaret } from "./paraOffset";
import { typedCaret, type DrawnPage } from "./typedPage";
import { cpLength } from "./typingModel";
import type { Session, Shown, TypingCore } from "./typingSession";

interface Written {
  version: string | null;
  paragraph: number;
  text: string;
}

/** Where the user pressed, a point of a page; `end`: of the word or paragraph there that was picked. */
export interface Press {
  page: number;
  x: number;
  y: number;
  /** The text the selection stays in. */
  story?: string | null;
  end?: { of: "word" | "paragraph"; at: "from" | "to" };
}

export interface TypedSpot {
  /** Its paragraph and place in the file's `version`, and what the paragraph says there. */
  paragraph: number;
  offset: number;
  text: string;
  /** The version of the file that has the text; undefined: it is on its way, null: it cannot be told. */
  version?: string | null;
  /** At the end of a line that wraps. */
  upper?: boolean;
  /** Where the user pressed, a point of the page, and whether all that was typed before is written. */
  press?: Press;
  /** The layout is asked for it: it can be told on the pages shown. */
  asks?: boolean;
  written: () => boolean;
  /** The text it was put into as it was drawn, and the place there. */
  drawn?: { text: string; at: number };
}

const spots = new WeakMap<object, TypedSpot>();

/** The place in the typed text of a caret of the selection; none for one of the page's own lines. */
export const spotOf = (c: DocCaret): TypedSpot | undefined => spots.get(toRaw(c));

export type TypedPointer = ReturnType<typeof typedSpots>;

export function typedSpots(core: Pick<TypingCore, "o" | "ed" | "session" | "composition" | "pending" | "dead" | "save" | "shown" | "caughtUp" | "layoutText">, pageFor: (page: number) => DrawnPage | null) {
  const { o, ed, session, composition, pending } = core;

  const written = () => !ed.saving.value && !composition.value && (!session.value || !!session.value.held || session.value.text === session.value.saved);

  /** `c`, a caret on the page's old lines, is at `offset` of the text `s` is drawn as (`v`). */
  function mark(c: DocCaret, s: Session, v: Shown, offset: number, more: Pick<TypedSpot, "upper" | "press"> = {}): DocCaret {
    // The parts before the session's, each ended by an Enter, are the paragraphs before its own.
    const parts = v.texts;
    let [i, at] = [0, offset];
    while (i < parts.length - 1 && at > cpLength(parts[i])) at -= cpLength(parts[i++]) + 1;
    const back = parts.length - 1 - i;
    const spot: TypedSpot = { paragraph: s.paragraph - back, offset: at, text: parts[i], written, drawn: { text: v.text, at: offset }, ...more };
    spots.set(c, spot);
    const tell = (w: Written) => {
      spot.version = w.version;
      spot.paragraph = w.paragraph - back;
      if (back || w.text === spot.text) return;
      spot.offset = movedOffset(spot.text, w.text, at);
      spot.text = w.text;
    };
    const w = write(s);
    if (w.done) tell(w.done);
    else void w.soon.then(tell);
    return c;
  }

  /** The text typed so far, once the file has it: asked for once, however many carets a drag puts into it. */
  let asked: { s: Session; key: unknown[]; done?: Written; soon: Promise<Written> } | null = null;
  function write(s: Session) {
    const key = [s.text, pending.split, pending.joining];
    if (asked?.s === s && asked.key.every((k, i) => k === key[i])) return asked;
    const soon = core.save().then((): Written => {
      // Another paragraph is typed in by now, or the file did not take the text: not told.
      const same = (session.value ?? s) === s && !s.held && !core.dead(s) && s.text === s.saved && !pending.split?.waiting && !pending.joining?.waiting;
      return (mine.done = { version: (same && ed.baseVersion()) || null, paragraph: s.paragraph, text: s.text });
    });
    const mine: NonNullable<typeof asked> = { s, key, soon };
    return (asked = mine);
  }

  /** `c` waits for the new pages: it is where the user pressed. */
  function wait(c: DocCaret, press: Press): DocCaret {
    spots.set(c, { paragraph: 0, offset: 0, text: "", version: null, press, written });
    return c;
  }

  /** `c` waits for what the layout answers about the point. */
  function ask(c: DocCaret, press: Press): DocCaret {
    wait(c, press);
    spots.get(c)!.asks = true;
    return c;
  }

  /** The nearest place on the page's old lines to `offset` of the text drawn as `v`. */
  function near(v: Shown, offset: number): DocCaret | null {
    const old = movedOffset(v.text, core.layoutText(v.paragraph) ?? "", offset);
    const frags = o.layout.value?.fragments.filter((f) => f.paragraph === v.paragraph) ?? [];
    const { page } = frags.find((f) => old >= f.start && old <= f.end) ?? frags[frags.length - 1] ?? {};
    const c = page === undefined ? null : offsetToCaret(o.textOf(page), o.fragmentsOf(page), v.paragraph, old);
    return c && { page: page!, ...c };
  }

  /** The caret of the text being typed, for a selection that goes on from it; null when the page's own is right. */
  function caret(): DocCaret | null {
    const s = session.value;
    if (!s || s.held || s.range || !(s.owned || s.left === ed.aims.moves())) return null;
    const v = core.shown(s);
    const c = v && near(v, v.caret);
    if (!c) return null;
    if (core.caughtUp(s)) return caretToOffset(o.textOf(c.page), c, o.fragmentsOf(c.page))?.offset === s.caret ? c : null;
    return mark(c, s, v!, v!.caret);
  }

  /** The session whose composed text a click ended, and its text then: what was composed is still to come. */
  let ended: { s: Session; text: string } | null = null;
  const release = () => void (ended = composition.value && session.value ? { s: session.value, text: session.value.text } : null);

  /** `page` as the user sees it, where that is not what is painted. */
  function page(p: number): DrawnPage | null {
    return session.value?.held ? null : pageFor(p);
  }

  /** The caret at `c` of the page `d` the user sees, pressed at `x`, `y`. */
  function place(p: number, d: DrawnPage, c: Caret, x: number, y: number): DocCaret {
    const [s, l, press] = [session.value!, d.from[c.line], { page: p, x, y }];
    const typed = "at" in l;
    const v = core.shown(s);
    const at = typed ? l.at[Math.min(c.index, l.at.length - 1)] : 0;
    const old = typed ? ((v && near(v, at)) ?? { page: p, line: 0, index: 0 }) : { page: p, line: l.line, index: c.index };
    if (composition.value || (ended?.s === s && ended.text === s.text)) return wait(old, press);
    if (!typed) return old;
    return v ? mark(old, s, v, at, { press, upper: l.wraps && c.index === l.chars.length }) : wait(old, press);
  }

  /** Where `c`, a caret of the selection, is on the page `d` the user sees; null: not there. */
  function on(d: DrawnPage, c: DocCaret): Caret | null {
    const spot = spotOf(c);
    const v = spot?.drawn && session.value && core.shown(session.value);
    if (v) return v.text === spot.drawn!.text ? typedCaret(d, spot.drawn!.at, spot.upper) : null;
    const line = d.from.findIndex((l) => "line" in l && l.line === c.line);
    return line < 0 ? null : { line, index: c.index };
  }

  return { caret, page, place, on, ask, release };
}
