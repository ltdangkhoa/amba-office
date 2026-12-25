/**
 * What our own writes did to the paragraphs, version by version: where a place of older pages stands
 * in newer ones, exactly, even among paragraphs that are alike (`caretAim`). A write that does not
 * tell what it did breaks the trail. One that tells where, but not how many paragraphs came of it, is
 * told by the number the pages have (`saw`); pages with another number than the writes tell are not
 * followed. An undo makes the file what it was before the write, a redo what it was after it (`same`).
 */
import { cpLength, cpSlice } from "./typingModel";
import { changedSpan } from "./textChange";

export type OwnChange =
  | { kind: "text"; paragraph: number; text: string; was?: string }
  | { kind: "split"; paragraph: number; first: string; second: string }
  /** `paragraph + 1` joined into `paragraph`, which then says `text`. */
  | { kind: "merge"; paragraph: number; text: string; junction: number }
  /** Paragraphs `paragraph..last` became `count` ones, the outer two `first` and `end` (one: the same):
   * `head` characters before the change and `tail` after it are the ones that were there. */
  | { kind: "lines"; paragraph: number; last: number; count: number; first: string; end: string; head: number; tail: number; was?: { first: string; end: string } }
  /** The `count` paragraphs from `paragraph` on (none: before it) became `became` others; null: the
   * pages tell how many. They were taken out, or (`kept`) what is there now came of them; `undone`: they
   * are what they were before the write. `from` tells it one by one, the write began at the `began`th;
   * `texts`: the paragraphs became one, which says what they said one after the other. */
  | { kind: "block"; paragraph: number; count: number; became: number | null; kept?: boolean; undone?: boolean; from?: Came[]; began?: number; texts?: string[] }
  /** Headers, notes or text boxes came or went. */
  | { kind: "beside" };

/** The paragraph one came of, counted in its block; `reworded`: it says something else now; null: a new one. */
export type Came = { at: number; reworded?: boolean } | null;

/** What one write did, in order; none: every paragraph is what it was. */
export type OwnChanges = OwnChange | OwnChange[] | null;

/** A place in a paragraph, and the text of that paragraph where it is known. */
export interface Spot {
  paragraph: number;
  offset: number;
  text?: string;
  /** The paragraph is told, what it says now is not. "behind": other text was put before what it said. */
  loose?: boolean | "behind";
  /** Headers, notes or boxes came or went: it is the one with the same name (part, note) by now. */
  named?: boolean;
}

/** A place in a paragraph a write took out. */
export const GONE = "gone";

/** Versions remembered. */
const LIMIT = 200;

/** `offset` of `from` in `to`, the text it became: with the text before and after it, else the nearest place. */
export function movedOffset(from: string, to: string, offset: number): number {
  const d = changedSpan(from, to, -1);
  if (offset <= d.from) return offset;
  return offset >= d.oldTo ? offset + d.to - d.oldTo : Math.min(offset, d.to);
}

/** Which end of a selection a place is, its start with where the end is; a caret else. A selection never takes in
 * what was written right at one of its ends: it was made on pages without that. */
export type Side = "end" | { end: { paragraph: number; offset: number } } | null;

/** The same for a text the user typed: a caret where it was typed is behind it, and so is a selection's start.
 * `until`: the selection's end in the same text. */
function behindTyped(from: string, to: string, offset: number, side: Side, until: number): number {
  const d = changedSpan(from, to, -1);
  if (side === "end" && offset <= d.from) return offset;
  let first = d.oldTo;
  if (side && d.from === d.oldTo && until > d.from) {
    // A letter typed beside its like: it may as well stand before them, unless it is behind the whole selection.
    const [a, b] = [Array.from(from), Array.from(to)];
    while (first > 0 && a[first - 1] === b[first - 1 + d.to - d.from]) first--;
  }
  return offset >= first ? offset + d.to - d.oldTo : Math.min(offset, d.to);
}

/** `spot` after `c`, which is about it. Its paragraph is certain also where the text is not known (`loose`):
 * it is the only one that came of this one, or the one the write began at. */
function inBlock(spot: Spot, c: Extract<OwnChange, { kind: "block" }>): Spot | typeof GONE | null {
  const { paragraph: p, count, became, texts, from, undone } = c;
  const { offset } = spot;
  const i = spot.paragraph - p;
  if (!c.kept) return GONE;
  if (texts && !spot.loose) {
    const start = (k: number) => cpLength(texts.slice(0, k).join(""));
    if (!undone) return { paragraph: p, offset: start(i) + offset, text: texts.join("") };
    const k = texts.findIndex((t, n) => offset <= start(n) + cpLength(t));
    return k < 0 ? null : { paragraph: p + k, offset: offset - start(k), text: texts[k] };
  }
  if (from) {
    const k = from.findIndex((x) => x?.at === i);
    if (k >= 0) return { ...spot, paragraph: p + k, ...(from[k]!.reworded ? { loose: true } : {}) };
    // The write had made it: the caret is where that began.
    return undone ? { paragraph: p + (c.began ?? 0), offset: 0, loose: true } : GONE;
  }
  if (became === 1) return { paragraph: p, offset, loose: i ? "behind" : true };
  return undone && count === 1 ? { paragraph: p, offset, loose: true } : null;
}

/** `spot` after `c`; null when its paragraph was changed and its text is not known. Paragraph numbers
 * move on one side of `storyBase` only: the body, or what stands beside it. A selection's start goes with an
 * Enter pressed right there; `until`: where its end is in the same paragraph. */
function through(spot: Spot, c: OwnChange, storyBase: number, side: Side, until = Infinity): Spot | typeof GONE | null {
  const { paragraph, offset, text } = spot;
  if (c.kind === "beside") {
    if (paragraph < storyBase) return spot;
    // A new note may have the number of one that went.
    return spot.named || spot.loose ? null : { ...spot, named: true };
  }
  const p = c.paragraph;
  if (spot.named && p >= storyBase) return null;
  if (paragraph < p || (paragraph >= storyBase) !== (p >= storyBase)) return spot;
  if (c.kind === "block") {
    if (paragraph < p + c.count) return inBlock(spot, c);
    return c.became === null ? null : { ...spot, paragraph: paragraph + c.became - c.count };
  }
  const reach = c.kind === "lines" ? c.last : c.kind === "merge" ? p + 1 : p;
  if (spot.loose && paragraph <= reach) return null;
  if (c.kind === "merge") {
    if (paragraph === p) return { ...spot, text: c.text };
    if (paragraph === p + 1) return { paragraph: p, offset: c.junction + offset, text: c.text };
    return { ...spot, paragraph: paragraph - 1 };
  }
  if (c.kind === "lines") {
    const { last, count, first, end, head, tail } = c;
    if (paragraph > last) return { ...spot, paragraph: paragraph + count - 1 - (last - p) };
    if (paragraph === p && (offset < head || (side === "end" && offset === head))) return { paragraph: p, offset, text: first };
    if (paragraph !== p && paragraph !== last) return GONE;
    if (paragraph === last && text === undefined) return null;
    const behind = paragraph === last ? Math.min(tail, cpLength(text!) - offset) : tail;
    return { paragraph: p + count - 1, offset: cpLength(end) - behind, text: end };
  }
  if (paragraph > p) return c.kind === "split" ? { ...spot, paragraph: paragraph + 1 } : spot;
  if (text === undefined) return null;
  if (c.kind === "text") return { paragraph, offset: behindTyped(text, c.text, offset, side, until), text: c.text };
  const at = behindTyped(text, c.first + c.second, offset, side, until);
  const n = cpLength(c.first);
  const stays = at < n || (at === n && (side === "end" || (n > 0 && !side)));
  return stays ? { paragraph: p, offset: at, text: c.first } : { paragraph: p + 1, offset: at - n, text: c.second };
}

/** What paragraph `p` says after `changes`, where they tell it. */
export function textAfter(changes: OwnChanges, p: number): string | undefined {
  const all = [changes ?? []].flat();
  let c = all.pop();
  // Paragraphs put in or taken out since: what says it is before that.
  while (c?.kind === "block" || c?.kind === "beside") {
    if (c.kind === "block" && p >= c.paragraph) {
      if (c.became === null || p < c.paragraph + c.became) return undefined;
      p += c.count - c.became;
    }
    c = all.pop();
  }
  if (c?.kind === "split") return p === c.paragraph ? c.first : p === c.paragraph + 1 ? c.second : undefined;
  if (c?.kind === "lines") return p === c.paragraph + c.count - 1 ? c.end : p === c.paragraph ? c.first : undefined;
  return c && p === c.paragraph ? c.text : undefined;
}

/** What taking `changes` back does; null when they do not tell what was there. */
function inverse(changes: OwnChange[] | null): OwnChange[] | null {
  const out: OwnChange[] = [];
  for (const c of [...(changes ?? [])].reverse()) {
    if (c.kind === "beside") out.push(c);
    else if (c.kind === "block") {
      if (c.became === null) return null;
      const { from } = c;
      const back = from && Array.from({ length: c.count }, (_, i): Came => {
        const at = from.findIndex((x) => x?.at === i);
        return at < 0 ? null : { ...from[at], at };
      });
      out.push({ ...c, count: c.became, became: c.count, ...(c.kept ? { undone: true } : {}), ...(back ? { from: back } : {}) });
    } else if (c.kind === "split") out.push({ kind: "merge", paragraph: c.paragraph, text: c.first + c.second, junction: cpLength(c.first) });
    else if (c.kind === "merge") out.push({ kind: "split", paragraph: c.paragraph, first: cpSlice(c.text, 0, c.junction), second: cpSlice(c.text, c.junction) });
    else if (c.was === undefined) return null;
    else if (c.kind === "text") out.push({ ...c, text: c.was, was: c.text });
    else out.push({ ...c, last: c.paragraph + c.count - 1, count: c.last - c.paragraph + 1, ...c.was, was: { first: c.first, end: c.end } });
  }
  return changes && out;
}

/** How many paragraphs `c` adds; null when it does not tell. */
function grows(c: OwnChange): number | null {
  if (c.kind === "beside" || (c.kind === "block" && c.became === null)) return null;
  if (c.kind === "block") return c.became! - c.count;
  if (c.kind === "lines") return c.count - 1 - (c.last - c.paragraph);
  return c.kind === "split" ? 1 : c.kind === "merge" ? -1 : 0;
}

/** The paragraphs of pages: the body's, and those beside it. */
interface Seen {
  body: number;
  beside: number;
  markup: boolean;
}

interface Made {
  base: string;
  changes: OwnChange[] | null;
  /** The version whose text this one has again: the one before a write taken back, or a write made again. */
  same?: string;
}

/** How a write came about: its undo token, and the token of the write it takes back or makes again. */
export interface MadeBy {
  revision?: string | null;
  undoes?: string;
  redoes?: string;
}

export function ownTrail() {
  const made = new Map<string, Made>();
  /** The version each undo token was made with, and the one before the first write that has it. */
  const tokens = new Map<string, { version: string; before: string }>();
  const seen = new Map<string, Seen>();
  /** The first paragraph beside the body. */
  let besides = Infinity;
  const trim = (m: Map<string, unknown>) => m.size > LIMIT && m.delete(m.keys().next().value as string);

  /** Our write made `version` out of `base`; `changes`: null when it does not tell what it did. Answers
   * what is known of it then. */
  function add(version: string, base: string, changes: OwnChanges, by: MadeBy = {}): OwnChange[] | null {
    const [undone, redone] = [by.undoes, by.redoes].map((t) => (t ? tokens.get(t) : undefined));
    let own = changes && [changes].flat();
    // Several writes with one token (typing): the last one does not tell what the undo does.
    if (undone && made.get(undone.version)?.base === undone.before) own ??= inverse(sized(undone.version));
    if (redone && path(redone.version, base)) own ??= sized(redone.version);
    // Made again it gives the same text only on the text it was made on: someone else may have written since.
    const again = redone && path(redone.before, base)?.length === 0 ? redone.version : undefined;
    made.delete(version);
    made.set(version, { base, changes: own, same: undone?.before ?? again });
    trim(made);
    if (!by.revision) return own;
    const before = tokens.get(by.revision)?.before ?? base;
    tokens.set(by.revision, { version, before });
    trim(tokens);
    return own;
  }

  /** The pages of `version` are shown: how many paragraphs it has. */
  function saw(version: string, body: number, beside: number, markup: boolean, storyBase = besides) {
    besides = storyBase;
    seen.set(version, { body, beside, markup });
    trim(seen);
  }

  /** The versions our writes made after `from` up to `to`, a write and its undo left out where it can be. */
  function path(from: string, to: string): string[] | null {
    const dead = new Set<string>();
    const back = (v: string, n: number): string[] | null => {
      if (v === from) return [];
      const m = made.get(v);
      if (!m || dead.has(v) || n > LIMIT) return null;
      const skipped = m.same === undefined ? null : back(m.same, n + 1);
      const way = skipped ?? back(m.base, n + 1)?.concat(v) ?? null;
      if (!way) dead.add(v);
      return way;
    };
    return back(to, 0);
  }

  /** What the write that made `version` did, with the numbers the pages told. */
  function sized(version: string): OwnChange[] | null {
    const m = made.get(version);
    if (!m?.changes) return null;
    count([version]);
    return m.changes;
  }

  /** Fills in how many paragraphs came of the writes `way`, where the pages before and after tell it.
   * The sides ("body", "beside") whose pages tell another number than the writes, and those where the last
   * pages tell the same. */
  function count(way: string[]): { wrong: Set<string>; sure: Set<string> } {
    const wrong = new Set<string>();
    const sure = new Set<string>();
    for (const side of ["body", "beside"] as const) {
      const ours = (c: OwnChange) => (c.kind === "beside" || c.paragraph >= besides) === (side === "beside");
      let from: Seen | undefined;
      let sum = 0;
      let open: OwnChange[] = [];
      let last = "";
      for (const v of way) {
        const m = made.get(v)!;
        const start = seen.get(m.base);
        if (start) [from, sum, open] = [start, 0, []];
        else if (m.base !== last) from = undefined;
        last = v;
        for (const c of m.changes!.filter(ours)) {
          const n = grows(c);
          if (n === null) open.push(c);
          else sum += n;
        }
        const here = seen.get(v);
        if (!here || !from || here.markup !== from.markup) continue;
        const rest = here[side] - from[side] - sum;
        const [c] = open;
        if (!open.length && rest) wrong.add(side);
        if (v === way[way.length - 1]) sure.add(side);
        if (open.length === 1 && c.kind === "block" && c.count + rest >= 0) c.became = c.count + rest;
      }
    }
    return { wrong, sure };
  }

  /** Where `spot` of version `from` stands in version `to`; null when what lies between does not tell. */
  function follow(spot: Spot, from: string, to: string, storyBase = Infinity, side: Side = null): Spot | typeof GONE | null {
    const way = path(from, to);
    if (!way || way.some((v) => !made.get(v)!.changes)) return null;
    const { wrong, sure } = count(way);
    const part = spot.paragraph >= storyBase ? "beside" : "body";
    const [a, b] = [seen.get(from), seen.get(to)];
    // No header, note or box came or went after all.
    const still = !!a && !!b && a.beside === b.beside && a.markup === b.markup;
    const all = way.flatMap((v) => made.get(v)!.changes!).filter((c) => c.kind !== "beside" || !still);
    // Paragraphs of the body that go take their boxes and notes along: the others are counted anew.
    if (all.some((c) => c.kind === "block") && wrong.has(part)) return null;
    // What came of paragraphs is told by rules: only once the pages bear them out.
    if (all.some((c) => c.kind === "block" && c.kept) && !sure.has(part)) return null;
    let now: Spot | typeof GONE | null = spot;
    const last = side && side !== "end" && side.end.paragraph === spot.paragraph ? side.end.offset : null;
    let end: Spot | null = last === null ? null : { ...spot, offset: last };
    for (const c of all) {
      if (!now || now === GONE) return now;
      const until: number | undefined = end?.paragraph === now.paragraph ? end.offset : undefined;
      now = through(now, c, storyBase, side, until);
      const then: Spot | typeof GONE | null = end && through(end, c, storyBase, "end");
      end = then === GONE ? null : then;
    }
    return now;
  }

  /** Only our writes lie between the two versions. */
  const only = (from: string, to: string) => !!path(from, to);

  /** Our writes between the two versions changed neither paragraphs nor letters. */
  const unchanged = (from: string, to: string) => !!path(from, to)?.every((v) => made.get(v)!.changes?.length === 0);

  function clear() {
    made.clear();
    tokens.clear();
    seen.clear();
  }

  return { add, follow, saw, only, unchanged, clear };
}
