/**
 * The text model of typing in a Word paragraph: a paragraph's text with a
 * caret and an optional selection, offsets in code points (the layout's and Rust's unit).
 * Every step lands on a grapheme boundary, so a Vietnamese letter with its combining marks
 * (NFD) or an emoji is inserted, stepped over and deleted as one character.
 */
import { graphemes } from "amba-office-render";
import { classOf } from "./textLines";
import { writableText } from "../text/writable";

export { writableAt, writableText } from "../text/writable";

export interface TextState {
  text: string;
  /** Caret, code points. */
  caret: number;
}

/** Code-point offsets of the grapheme boundaries of `text` (0 … length). */
export function boundaries(text: string): number[] {
  const out = [0];
  let at = 0;
  for (const g of graphemes(text)) {
    at += Array.from(g).length;
    out.push(at);
  }
  return out;
}

export const cpLength = (s: string) => Array.from(s).length;

/** The code points `[a, b)` of `s`. */
export function cpSlice(s: string, a: number, b?: number): string {
  return Array.from(s).slice(a, b).join("");
}

/** The caret one grapheme left (−1) or right (1), within the text. */
export function stepGrapheme(text: string, caret: number, dir: 1 | -1): number {
  const b = boundaries(text);
  if (dir > 0) return b.find((x) => x > caret) ?? b[b.length - 1];
  for (let i = b.length - 1; i >= 0; i--) if (b[i] < caret) return b[i];
  return 0;
}

/** The caret a word left (−1) or right (1), as ⌥←/⌥→: past what is not a word, then the word. */
export function stepWordIn(text: string, caret: number, dir: 1 | -1): number {
  const gs = graphemes(text);
  const b = boundaries(text);
  let i = b.indexOf(caret);
  if (i < 0) i = b.findIndex((x) => x > caret) - (dir < 0 ? 1 : 0);
  const at = (k: number) => classOf((n) => gs[n], k) === "word";
  if (dir < 0) {
    while (i > 0 && !at(i - 1)) i--;
    while (i > 0 && at(i - 1)) i--;
  } else {
    while (i < gs.length && !at(i)) i++;
    while (i < gs.length && at(i)) i++;
  }
  return b[Math.max(0, Math.min(i, b.length - 1))];
}

/** Replaces `[a, b)` with `insert`; the caret lands after it. */
export function replaceRange(s: TextState, a: number, b: number, insert: string): TextState {
  const cps = Array.from(s.text);
  const [lo, hi] = a <= b ? [a, b] : [b, a];
  return { text: [...cps.slice(0, lo), insert, ...cps.slice(hi)].join(""), caret: lo + cpLength(insert) };
}

export type DeleteKind = "char" | "word";

/** Backspace (−1) or Delete (1) at the caret; null at the paragraph's edge (a join). */
export function deleteAt(s: TextState, dir: 1 | -1, kind: DeleteKind): TextState | null {
  const len = cpLength(s.text);
  if ((dir < 0 && s.caret <= 0) || (dir > 0 && s.caret >= len)) return null;
  const to = kind === "word" ? stepWordIn(s.text, s.caret, dir) : stepGrapheme(s.text, s.caret, dir);
  return replaceRange(s, s.caret, to, "");
}

/** What it takes, `[lo, hi)`; null at the paragraph's edge. */
export function deleteSpan(s: TextState, dir: 1 | -1, kind: DeleteKind): [number, number] | null {
  const next = deleteAt(s, dir, kind);
  return next && [next.caret, next.caret + cpLength(s.text) - cpLength(next.text)];
}

/** Code-point ranges of UTF-16 ranges of `text` (the check's hyperlinks). */
export function utf16ToCp(text: string, ranges: [number, number][]): [number, number][] {
  const cp = (x: number) => {
    let n = 0;
    let k = 0;
    for (const ch of text) {
      if (k >= x) break;
      k += ch.length;
      n++;
    }
    return n;
  };
  return ranges.map(([a, b]) => [cp(a), cp(b)]);
}

/** Whether replacing `[a, b)` crosses a link's start or end (Rust's `touches_link`): text typed
 * inside a link stays in it, at its edges it goes outside it. */
export function touchesLink(links: [number, number][], a: number, b: number): boolean {
  return a < b && links.some(([hs, he]) => (a < hs && b > hs) || (a < he && b > he));
}

/** Whether replacing `[a, b)` (an insertion when `a === b`) changes a field's result: text is
 * typed beside a field, never into it (Rust's `Atoms::touches_field`). */
export function touchesField(fields: [number, number][] | undefined, a: number, b: number): boolean {
  return (fields ?? []).some(([fs, fe]) => (a === b ? fs < a && a < fe : a < fe && b > fs));
}

/** Links (or fields) moved by an edit of `[a, b)` into `inserted` code points: after the edit
 * they move, around an edit inside one its end moves (text typed at an edge stays outside). */
export function shiftLinks(links: [number, number][], a: number, b: number, inserted: number): [number, number][] {
  const d = inserted - (b - a);
  return links.map(([hs, he]) => (hs >= b ? [hs + d, he + d] : he <= a ? [hs, he] : [hs, he + d]));
}

/** Whether replacing `[a, b)` would remove a page or column break strictly inside it (the
 * file refuses that: a break is removed on its own). */
export function breakInside(breaks: number[], a: number, b: number): boolean {
  return breaks.some((k) => k > a && k < b);
}

/** Breaks moved by an edit of `[a, b)` into `inserted` code points, as the file moves them:
 * text typed at a break goes before it, text deleted right after it leaves it in place. */
export function shiftBreaks(breaks: number[], a: number, b: number, inserted: number): number[] {
  const d = inserted - (b - a);
  return breaks.map((k) => (k < a ? k : k === a ? (a === b ? k + inserted : k) : k + d));
}

/** Pasted text for one paragraph: line breaks at its end dropped, other line breaks found. */
export function pasteText(raw: string, whole = false): { text: string; lines: boolean } {
  const all = writableText(raw.replace(/\r\n?/g, "\n"));
  const text = whole ? all : all.replace(/\n+$/, "");
  const lines = text.includes("\n") || text.includes(String.fromCharCode(0x2028)) || text.includes(String.fromCharCode(0x2029));
  return { text, lines };
}
