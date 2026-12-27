/**
 * The undo steps of typed text that is not in the file (`typingHeld`). ⌘Z and ⇧⌘Z wait for their turn behind an action
 * (`typingUndo`). When the text before them is kept instead of written, they take back what they would have in the
 * file: the last burst, or the action that was not carried out, and never a step the file has.
 */
import type { DocxPageLayout } from "./types";
import { sameSpot, type KeySpot, type TypedKey } from "./typedKeys";
import { BURST_PAUSE_MS } from "./typingBurst";
import type { Session } from "./typingSession";

/** Where the caret stood on the page. */
export interface TakenAt {
  l: DocxPageLayout;
  paragraph: number;
  offset: number;
}

/** The kept text and the keys of other places, and where the step on the way to it was made: in the kept text, at
 * another place (`spot`), or neither: an action. */
interface Step {
  text: string;
  caret: number;
  behind: TypedKey[];
  kept: boolean;
  spot?: KeySpot;
  at?: TakenAt | null;
  /** When its last key was pressed. */
  time: number;
}

/** What an undo or a redo leaves: the caret goes into the kept text, to `at`, or stays (undefined). */
export interface Taken {
  behind: TypedKey[];
  caret: "kept" | TakenAt | null | undefined;
}

/** The end of what is selected in `s`, or its caret: where an undo leaves the caret. */
export const caretEnd = (s: Session) => (s.range ? Math.max(...s.range) : s.caret);

export function typingTaken() {
  /** The bursts of the text on its way to the file: the paragraph's session, what the file had and what it said before each. */
  let typed: { root: Session; saved: string; text: string; caret: number }[] = [];
  let past: Step[] = [];
  let future: Step[] = [];
  /** Keys pressed right behind an undo at another place go on with what is left there. */
  let onto: { from: KeySpot; to: KeySpot } | null = null;

  const now = (s: Session, behind: TypedKey[]) => ({ text: s.text, caret: caretEnd(s), behind: [...behind] });
  function add(step: Step) {
    past.push(step);
    future = [];
  }

  /** The place whose keys were pressed right before an action at `spot`; none: that was in the kept text, or the caret moved since. */
  function before(spot: KeySpot): KeySpot | undefined {
    let i = past.length - 1;
    while (i >= 0 && !past[i].spot && !past[i].kept) i--;
    const last = past[i]?.spot;
    const here = last && onto && sameSpot(onto.to, last) ? onto.from : last;
    return here && here.aim === spot.aim && here.moved === spot.moved - 1 ? last : undefined;
  }
  /** The action pressed at `spot` left the caret where it was: the keys behind it go on where those before it went. */
  function stays(spot: KeySpot) {
    const to = before(spot);
    if (to) onto = { from: spot, to };
  }

  /** Goes one step back or on; null: there is none. `spot`: that of the key. */
  function go(s: Session, behind: TypedKey[], back: boolean, spot: KeySpot): Taken | null {
    // What is typed next is a step of its own.
    if (past.length) past[past.length - 1].time = -Infinity;
    const step = (back ? past : future).pop();
    if (!step) return (stays(spot), null);
    (back ? future : past).push({ ...step, ...now(s, behind), time: -Infinity });
    if (past.length) past[past.length - 1].time = -Infinity;
    Object.assign(s, { text: step.text, caret: step.caret, range: null, before: undefined, burst: undefined });
    if (!step.kept && !step.spot && step.at === undefined) stays(spot);
    else onto = step.spot && step.behind.some((k) => sameSpot(k.at, step.spot)) ? { from: spot, to: step.spot } : null;
    return { behind: step.behind, caret: step.kept ? "kept" : step.at };
  }

  return {
    /** A burst begins in a text on its way to the file, which is `own` with what waits. `clean`: the file has all of it. */
    began(own: { root: Session; text: string; caret: number }, clean: boolean) {
      if (clean) typed = [];
      typed.push({ root: own.root, saved: own.root.saved, text: own.text, caret: own.caret });
    },
    /** The text of `root` is kept, `caret`: where it was typed in what the file has. The file may have the first bursts. */
    keep(root: Session, caret: number) {
      const own = typed.filter((t) => t.root === root && t.saved === root.saved);
      if (own[0]?.text !== root.saved) own.unshift({ root, saved: root.saved, text: root.saved, caret });
      past = own.map(({ text, caret }) => ({ text, caret, behind: [], kept: true, time: -Infinity }));
      [typed, future, onto] = [[], [], null];
    },
    /** A burst begins in the kept text. */
    more: (s: Session, behind: TypedKey[]) => add({ ...now(s, behind), kept: true, time: -Infinity }),
    /** An action was not carried out; `kept`: the caret was in the kept text; `at`: it was there, and is gone. */
    missed: (s: Session, behind: TypedKey[], kept: boolean, at?: TakenAt | null) => add({ ...now(s, behind), kept, at, time: -Infinity }),
    /** `key` goes to another place, `at` on the page; returns it with the place it belongs to. */
    also(s: Session, behind: TypedKey[], key: TypedKey, at: TakenAt | null): TypedKey {
      const mine = onto && sameSpot(key.at, onto.from) ? { ...key, at: onto.to } : key;
      const [last, time] = [past[past.length - 1], key.time ?? Date.now()];
      if (last && sameSpot(last.spot, mine.at) && time - last.time <= BURST_PAUSE_MS) last.time = time;
      else add({ ...now(s, behind), kept: false, spot: mine.at, at, time });
      return mine;
    },
    go,
    stays,
    before,
    clear: () => void ([typed, past, future, onto] = [[], [], [], null]),
  };
}
