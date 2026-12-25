/**
 * What the user saw beside the caret when a key was pressed, for `useWordTyping`. Backspace and Delete name what
 * they take: a letter, a word, a paragraph's end. Their turn may come on pages someone else wrote into since; what
 * is there now and was not seen stays.
 */
import type { DocxPageLayout } from "./types";
import type { Aim } from "./caretAim";
import type { KeyPlace } from "./typingAim";
import { cpLength, cpSlice, type DeleteKind } from "./typingModel";
import type { Session, TypingCore } from "./typingSession";
import { paragraphBreaks, paragraphTexts } from "./wordDoc";

/** How much of a session's text the user has not seen. */
export interface Seen {
  /** The pages its first key was pressed on (none: not known), and the paragraphs there it took in. */
  l: DocxPageLayout | null;
  first: number;
  last: number;
  /** What an Enter left in the paragraph above. */
  above?: string;
  /** Letters not seen at the beginning and at the end; whether the paragraph began and ended there. */
  left: number;
  right: number;
  start: boolean;
  end: boolean;
}

/** The text before and after the caret, or the selection, as seen by the keys of one aim. */
interface Beside extends Seen {
  head: string;
  tail: string;
  range: boolean;
}

/** Letters `a` and `b` share, from the caret on: `dir` -1 before it, 1 behind it. */
function shared(a: string, b: string, dir: 1 | -1): number {
  const [x, y] = [a, b].map((t) => (dir < 0 ? Array.from(t).reverse() : Array.from(t)));
  let n = 0;
  while (n < x.length && n < y.length && x[n] === y[n]) n++;
  return n;
}

export function typingSeen({ o, ed, session, halt }: Pick<TypingCore, "o" | "ed" | "session" | "halt">, here: () => KeyPlace | string) {
  const beside = new WeakMap<Aim, Beside>();
  let told: DocxPageLayout | null = null;
  const textOf = (l: DocxPageLayout | null, p: number) => (l && paragraphTexts(l).get(p)?.text) ?? null;
  const theirs = (s: Session) => !ed.onlyOwn(s.saw ?? null, o.layout.value);
  const ends = (s: Session): [number, number] => (s.range ? [Math.min(...s.range), Math.max(...s.range)] : [s.caret, s.caret]);

  /** A key of `aim` is pressed. `idle`: no key is waiting and nothing typed is drawn, so the pages tell. */
  function look(aim: Aim, idle: boolean) {
    if (aim !== ed.aims.now() || ed.aims.waits() || ed.pendingCaret.value) return;
    if (!idle && (beside.has(aim) || session.value?.aim === aim)) return;
    const l = o.layout.value;
    const at = here();
    beside.delete(aim);
    if (!l || typeof at === "string") return;
    const [a, b] = at.range ?? [at.caret, at.caret];
    const [x, z] = [textOf(l, a.paragraph), textOf(l, b.paragraph)];
    if (x === null || z === null) return;
    beside.set(aim, { l, first: a.paragraph, last: b.paragraph, left: 0, right: 0, start: true, end: true, head: cpSlice(x, 0, a.offset), tail: cpSlice(z, b.offset), range: !!at.range });
  }

  /** `s` starts on the pages shown, in paragraph `first` (to `last`: a selection). */
  function start(s: Session, first: number, last: number, range: boolean): Session {
    const was = beside.get(ed.aims.who());
    const l = o.layout.value;
    const [a, b] = ends(s);
    const [head, tail] = [cpSlice(s.text, 0, a), cpSlice(s.text, b)];
    if (was && ed.onlyOwn(was.l, l)) s.seen = { l, first, last, left: 0, right: 0, start: true, end: true };
    else if (!was || was.range !== range) s.seen = { l: null, first, last, left: a, right: cpLength(tail), start: false, end: false };
    else {
      const [x, z] = [shared(was.head, head, -1), shared(was.tail, tail, 1)];
      const [left, right] = [a - x, cpLength(tail) - z];
      s.seen = { l: was.l, first: was.first, last: was.last, above: was.above, left, right, start: was.start && !left && x === cpLength(was.head), end: was.end && !right && z === cpLength(was.tail) };
    }
    return s;
  }

  /** `s` ends: the keys of its aim still to come go on where its caret is. */
  function keep(s: Session) {
    if (!s.aim) return;
    if (!s.seen) return void beside.delete(s.aim);
    const [a, b] = ends(s);
    const n = cpLength(s.text);
    const [left, right] = [Math.min(s.seen.left, a), Math.min(s.seen.right, n - b)];
    beside.set(s.aim, { ...s.seen, left: 0, right: 0, start: s.seen.start && !left, end: s.seen.end && !right, head: cpSlice(s.text, left, a), tail: cpSlice(s.text, b, n - right), range: b > a });
  }

  /** Something else stands there now: nothing is taken, which is said once for these pages. */
  function refuse(): false {
    if (told !== o.layout.value) ed.notify("canvas_edit_conflict", true);
    told = o.layout.value;
    halt();
    return false;
  }

  /** Whether the user saw what the key `dir` takes from `s`: `span`, or at its edge (null) the paragraph's end. */
  function may(s: Session, dir: 1 | -1, span: [number, number] | null, kind: DeleteKind): boolean {
    if (!theirs(s)) return true;
    const z = s.seen;
    if (!z) return refuse();
    const n = cpLength(s.text);
    const [lo, hi] = span ?? [s.caret, s.caret];
    if (s.breaks.includes(s.caret)) {
      const of = z.l && paragraphBreaks(z.l);
      const known = of ? [...of].reduce((k, [p, at]) => k + (p >= z.first && p <= z.last ? at.length : 0), 0) : 0;
      if (s.breaks.length > known) return refuse();
    }
    // A blank paragraph that says something now.
    if (!span && !s.made && n > 0 && n === z.left + z.right) return refuse();
    if (lo < z.left || hi > n - z.right) return refuse();
    // A word, or a paragraph, ends where it was seen to end.
    if (span && kind === "char") return true;
    const whole = dir < 0 ? lo > z.left || (z.start && !z.left) : hi < n - z.right || (z.end && !z.right);
    return whole || refuse();
  }

  const neighbour = (z: Seen, dir: 1 | -1) => (dir < 0 ? (z.above ?? textOf(z.l, z.first - 1)) : textOf(z.l, z.last + 1));
  /** Whether the paragraph beside that of `s`, which says `text`, is the one the user saw there. */
  const beyond = (s: Session, dir: 1 | -1, text: string) => !theirs(s) || (!!s.seen && neighbour(s.seen, dir) === text);
  const mayJoin = (s: Session, dir: 1 | -1, text: string) => beyond(s, dir, text) || refuse();

  /** The same for `s` with the paragraph beside it, `text`, joined to it. */
  function joined(s: Session, dir: 1 | -1, text: string): Seen | undefined {
    const z = s.seen;
    if (!z) return undefined;
    const known = beyond(s, dir, text);
    const unseen = known ? 0 : cpLength(text);
    if (dir > 0) return { ...z, last: z.last + 1, right: unseen, end: known };
    return { ...z, first: z.above === undefined ? z.first - 1 : z.first, above: undefined, left: unseen, start: known };
  }

  return { look, start, keep, may, mayJoin, joined };
}

export type TypingSeen = ReturnType<typeof typingSeen>;

/** What an Enter leaves in the paragraph it makes; `above`: the text before it. */
export const afterEnter = (z: Seen | undefined, above: string): Seen | undefined => z && { ...z, above, left: 0, start: true };
/** The Enter that made the paragraph of `s` taken back. */
export const enterBack = (s: Session): Seen | undefined => {
  const z = s.made?.from.seen;
  return s.seen && z && { ...s.seen, above: z.above, left: z.left, start: z.start };
};
