/**
 * Text-quote matching: finds a quoted text in a document's text.
 *
 * A quote rarely matches the text of the pages byte for byte: PDF text items
 * split words or drop spaces, Word splits runs, Vietnamese may arrive composed (NFC) or
 * decomposed (NFD), with or without tone marks. Matching therefore runs in tiers, from
 * strict to loose, and returns offsets in the ORIGINAL string so callers can highlight
 * exactly the matched characters.
 */
import { classOf } from "./words";

/** 0: case + whitespace runs folded; 1: also diacritics (Vietnamese tone marks, đ→d); 2: also all whitespace ignored. */
export type FoldLevel = 0 | 1 | 2;

export interface NormalizedText {
  text: string;
  /** `map[i]` = UTF-16 offset in the source string of normalized character `i`. */
  map: number[];
}

export interface QuoteMatch {
  /** Inclusive start offset in the source string. */
  start: number;
  /** Exclusive end offset in the source string. */
  end: number;
  level: FoldLevel;
}

const COMBINING = /[̀-ͯ᪰-᫿᷀-᷿⃐-⃿︠-︯]/;
const INVISIBLE = /[­​-‍⁠﻿]/;
const WHITESPACE = /\s/;
const PUNCT_FOLD: Record<string, string> = {
  "‘": "'", "’": "'", "‚": "'", "‛": "'", "′": "'",
  "“": '"', "”": '"', "„": '"', "‟": '"', "″": '"',
  "‐": "-", "‑": "-", "‒": "-", "–": "-", "—": "-", "―": "-", "−": "-",
};

/** `keepCase`: letters keep their case (find with "match case"). */
export function normalizeText(src: string, level: FoldLevel, keepCase = false): NormalizedText {
  let text = "";
  const map: number[] = [];
  let i = 0;
  for (const ch of src) {
    const at = i;
    i += ch.length;
    if (WHITESPACE.test(ch)) {
      if (level < 2 && text.length > 0 && text[text.length - 1] !== " ") {
        text += " ";
        map.push(at);
      }
      continue;
    }
    if (INVISIBLE.test(ch)) continue;
    const decomposed = ch.normalize("NFKD");
    const folded = PUNCT_FOLD[ch] ?? (keepCase ? decomposed : decomposed.toLowerCase());
    for (const c of folded) {
      if (level >= 1 && COMBINING.test(c)) continue;
      const out = level >= 1 && c === "đ" ? "d" : c;
      if (WHITESPACE.test(out)) {
        if (level < 2 && text.length > 0 && text[text.length - 1] !== " ") {
          text += " ";
          map.push(at);
        }
        continue;
      }
      text += out;
      for (let k = 0; k < out.length; k++) map.push(at);
    }
  }
  if (text.endsWith(" ")) {
    text = text.slice(0, -1);
    map.pop();
  }
  return { text, map };
}

/** Finds the first occurrence of `quote` in `haystack`, trying stricter levels first. */
export function findQuote(haystack: string, quote: string, from = 0): QuoteMatch | null {
  for (const level of [0, 1, 2] as FoldLevel[]) {
    const needle = normalizeText(quote, level).text;
    if (!needle) return null;
    const hay = normalizeText(haystack, level);
    let startNorm = 0;
    if (from > 0) {
      startNorm = hay.map.findIndex((src) => src >= from);
      if (startNorm < 0) continue;
    }
    const idx = hay.text.indexOf(needle, startNorm);
    if (idx < 0) continue;
    const start = hay.map[idx];
    let end = hay.map[idx + needle.length - 1] + 1;
    // Keep a matched base letter together with its decomposed marks and surrogate half.
    while (end < haystack.length && (COMBINING.test(haystack[end]) || isLowSurrogate(haystack.charCodeAt(end)))) end++;
    return { start, end, level };
  }
  return null;
}

/** Normalized equality used for headings (diacritics- and case-insensitive). */
export function sameText(a: string, b: string): boolean {
  const na = normalizeText(a, 1).text;
  return na.length > 0 && na === normalizeText(b, 1).text;
}

/** `a` contains `b` (diacritics- and case-insensitive). */
export function containsText(a: string, b: string): boolean {
  const nb = normalizeText(b, 1).text;
  return nb.length > 0 && normalizeText(a, 1).text.includes(nb);
}

function isLowSurrogate(code: number): boolean {
  return code >= 0xdc00 && code <= 0xdfff;
}

/** Find options of the find bar: both off by default. */
export interface FindOptions {
  matchCase?: boolean;
  wholeWord?: boolean;
}

/**
 * Every occurrence of `query` in `src` (whitespace runs folded, case folded unless
 * `matchCase`) as `[start, end)` UTF-16 offsets of `src`. A match never starts or ends inside
 * a letter: "toa" does not match the start of "toạ" (its "ạ" is "a" plus a mark once folded).
 */
export function findAllText(src: string, query: string, o: FindOptions = {}): Array<[number, number]> {
  const needle = normalizeText(query, 0, o.matchCase).text;
  if (!needle) return [];
  const hay = normalizeText(src, 0, o.matchCase);
  const out: Array<[number, number]> = [];
  const at = (k: number) => src[k];
  let i = hay.text.indexOf(needle);
  while (i >= 0) {
    const last = i + needle.length - 1;
    const from = hay.map[i];
    const to = hay.map[last] + 1;
    const whole = hay.map[i - 1] !== from && hay.map[last + 1] !== hay.map[last];
    const word = !o.wholeWord || (classOf(at, from - 1) !== "word" && classOf(at, to) !== "word");
    const ok = whole && word;
    if (ok) out.push([from, to]);
    i = hay.text.indexOf(needle, ok ? i + needle.length : i + 1);
  }
  return out;
}
