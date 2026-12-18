/**
 * Caret-only formatting, as Word, Google Docs and PowerPoint do it, shared by the Word and the
 * slide editors:
 *
 * - A caret inside a word formats that word (`caretWord`).
 * - A caret at a word's edge, in white space or on punctuation keeps a pending format: the
 *   next typed text gets it (`PendingFormat`). The pending format is dropped when the caret
 *   moves (`pendingAfterMove`) or when something other than typing at the caret happens
 *   (`pendingAfterEdit`).
 *
 * A word is a run of letters, digits and combining marks (Vietnamese diacritics included, in
 * both composed and decomposed form); punctuation and spaces break words. Offsets are code
 * points. Pure functions; the editors own the wiring.
 */

const WORD = /^[\p{L}\p{N}\p{M}]$/u;

/** Whether the character `c` belongs to a word. */
export function isWordChar(c: string | undefined): boolean {
  return !!c && WORD.test(c);
}

/** The word `[start, end)` a caret at code point `at` of `text` is strictly inside (a word
 * character on both sides); null at a word's edge, in white space or on punctuation. */
export function caretWord(text: string, at: number): [number, number] | null {
  const cps = Array.from(text);
  if (!isWordChar(cps[at - 1]) || !isWordChar(cps[at])) return null;
  let a = at;
  let b = at;
  while (a > 0 && isWordChar(cps[a - 1])) a--;
  while (b < cps.length && isWordChar(cps[b])) b++;
  return [a, b];
}

/** A format waiting for the next typed text. `key` names the paragraph; `at` is where the text
 * goes in (code points of the paragraph); `len` how much was typed so far. */
export interface PendingFormat<C> {
  key: string;
  at: number;
  len: number;
  change: C;
}

/** The pending format after one more control was used at the caret: the changes accumulate. */
export function pendingWith<C extends object>(prev: PendingFormat<C> | null, key: string, at: number, change: C): PendingFormat<C> {
  if (prev && prev.key === key && prev.at === at && prev.len === 0) return { ...prev, change: { ...prev.change, ...change } };
  return { key, at, len: 0, change: { ...change } };
}

/** The pending format after the caret was put at `at` of paragraph `key`: dropped when it left
 * the place the format waits at. Once text was typed the caret is at the end of it, which is
 * not a move. */
export function pendingAfterMove<C>(p: PendingFormat<C> | null, key: string, at: number): PendingFormat<C> | null {
  if (!p) return null;
  return p.key === key && at === p.at + p.len ? p : null;
}

/** The pending format after text changed in paragraph `key`: `inserted` code points were typed
 * at `at` (`removed` taken out there first). Typing right where the format waits extends it;
 * anything else drops it. */
export function pendingAfterEdit<C>(p: PendingFormat<C> | null, key: string, ev: { at: number; inserted: number; removed: number }): PendingFormat<C> | null {
  if (!p || p.key !== key || ev.removed !== 0 || ev.inserted <= 0 || ev.at !== p.at + p.len) return null;
  return { ...p, len: p.len + ev.inserted };
}

/** The readout `f` as it shows with the pending change `p` on (the bar stays lit). */
export function withPending<R, C>(f: R, p: PendingFormat<C> | null, patch: (f: R, c: C) => R): R {
  return p ? patch(f, p.change) : f;
}
