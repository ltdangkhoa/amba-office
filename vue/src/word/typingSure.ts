/**
 * Whether the paragraph number of a typing session still names its paragraph. Our own writes keep it
 * right; a version someone else wrote may not, and the file only compares texts: an empty paragraph,
 * or one that reads the same, would take what was typed in another. So a session remembers the last
 * pages that showed its paragraph for certain, and before a write to a version of someone else the
 * paragraph is looked for from there (`typingPlace`).
 */
import type { DocxPageLayout } from "./types";
import { addressOf, type ParaAddress } from "./storyTarget";
import { findPlace, placeIn, standsOnce, type Place } from "./typingPlace";
import type { Session, TypingCore } from "./typingSession";
import type { FileLine } from "./useWordEditor";
import { paragraphTexts } from "./wordDoc";

/** The versions a session's paragraph number holds for, and pages that show it (null: none yet). */
export interface Sure {
  line: FileLine;
  layout: DocxPageLayout | null;
  /** Pages since then did not tell where the paragraph is (`Place.unsure`). */
  unsure?: boolean;
}

/** The story of paragraph `id` in `l`, for a session about to start or found there (`Session.story`). */
export function storyFrom(l: DocxPageLayout | null, id: number): Session["story"] {
  const address = addressOf(l, id);
  return address.target && { id, address };
}

/** The address of the paragraph of `s`, or of `paragraph` beside it in its story; undefined where
 * the pages shown tell it. */
export function sessionAddress({ story, paragraph: own }: Session, paragraph = own): ParaAddress | undefined {
  return story && { ...story.address, paragraph: story.address.paragraph + paragraph - story.id };
}

/** The session the key that made `s` was pressed in. */
export const cameFrom = (s: Session) => s.joined?.from ?? s.made?.from;

export function typingSure(c: Pick<TypingCore, "o" | "ed" | "blocked" | "pending" | "composition" | "touch">) {
  const { o, ed } = c;

  const now = (): Sure => ({ line: ed.line(), layout: o.layout.value });

  /** For a session an Enter or a join made: of the one its key was pressed in. */
  function lineOf(s: Session): FileLine | undefined {
    if (s.sure) return s.sure.line;
    const from = cameFrom(s);
    return from && lineOf(from);
  }

  /** The pages shown have the paragraph of `s`: they are what it is told by from now on, and the
   * sessions before it let go of theirs. */
  function settle(s: Session) {
    s.sure = now();
    s.story = storyFrom(s.sure.layout, s.paragraph);
    for (let f = cameFrom(s); f && (!f.sure || f.sure.layout); f = cameFrom(f)) f.sure = { line: s.sure.line, layout: null };
  }

  /** Where the paragraph of `s` stood last, its text as the file has it; null when that is not known. */
  function placeOf(s: Session): Place | null {
    if (s.sure) {
      const at = s.sure.layout && placeIn(s.sure.layout, s.paragraph, s.saved);
      return at && { ...at, unsure: s.sure.unsure };
    }
    // The second part of a paragraph an Enter split, not laid out since.
    const was = s.made?.done && !s.joined ? placeOf(s.made.from) : null;
    return was && { ...was, texts: [...was.texts.slice(0, was.at), s.made!.part, s.saved, ...was.texts.slice(was.at + 1)], at: was.at + 1 };
  }

  /** Undefined when the paragraph of `s` is where its number says; else where it stood before
   * someone else changed the file, null when that is not known either. */
  function lost(s: Session): Place | null | undefined {
    const line = lineOf(s);
    if (!line || line === ed.line()) return undefined;
    const was = placeOf(s);
    const l = o.layout.value;
    if (was && l && !l.partial && ed.layoutCurrent() && !c.blocked.has(l.fileVersion)) {
      const found = findPlace(l, was, s.saved);
      if (found?.paragraph === s.paragraph && found.text === s.saved) {
        settle(s);
        return undefined;
      }
      if (!found && s.sure) s.sure = { ...s.sure, unsure: true };
    }
    return was;
  }

  /** The last answer of `shownAt`: a render asks more than once. */
  let told: { key: unknown[]; at: number | null } | null = null;
  /** The paragraph of `s` in the pages shown: its own number, the one it has since someone else's change, or
   * null where that is not certain (gone, changed, or its text stands there twice). */
  function shownAt(s: Session): number | null {
    const l = o.layout.value;
    const line = lineOf(s);
    if (!l || s.held?.place || !line || line === ed.line()) return s.paragraph;
    const key = [l, ed.saving.value, s, s.sure, s.paragraph, s.saved, s.made?.done];
    if (told?.key.every((k, i) => k === key[i])) return told.at;
    const was = l.partial ? null : placeOf(s);
    const found = was && findPlace(l, was, s.saved);
    const certain = !!found && found.text === s.saved && (found.paragraph === s.paragraph || standsOnce(l, was!, found));
    // While a write is out, pages that are not known yet may be its own: they keep the number.
    const own = ed.saving.value && (!found || found.paragraph === s.paragraph);
    told = { key, at: own ? s.paragraph : certain ? found.paragraph : null };
    return told.at;
  }

  /** New pages are shown while `s` is typed in: they are remembered when they show its paragraph. Someone
   * else's change moved it: with nothing left to write, `s` goes on where it is now. */
  function follow(s: Session) {
    const l = o.layout.value;
    if (!l || l.partial || l === s.sure?.layout || ed.saving.value || !ed.layoutCurrent() || c.blocked.has(l.fileVersion)) return;
    if (c.pending.split?.waiting || c.pending.joining?.waiting) return;
    if (lineOf(s) !== ed.line()) {
      const at = s.text === s.saved && !c.composition.value ? shownAt(s) : null;
      if (at === null || at === s.paragraph) return void lost(s);
      s.paragraph = at;
      settle(s);
      c.touch();
    } else if (paragraphTexts(l).get(s.paragraph)?.text === s.saved) settle(s);
  }

  return { now, lost, follow, settle, shownAt };
}
