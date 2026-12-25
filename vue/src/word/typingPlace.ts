/**
 * The place of a paragraph in the file, told by what stands around it (`typingHeld`): recorded when
 * a write is sent, looked for in a later layout. Paragraph numbers, a text box's host and the
 * numbers of notes and parts may all name something else by then, so a place that is not certain
 * is none: text is never put back by a guess.
 */
import type { DocxPageLayout } from "./types";
import { isNote, storyAt, storyKey } from "./storyTarget";
import { paragraphTexts, type ParagraphText } from "./wordDoc";

/** Paragraph `at` among the texts of its story. */
export interface Spot {
  texts: string[];
  at: number;
}

export interface Place extends Spot {
  /** The header, box or note ("": the body). */
  story: string;
  /** A text box: the body paragraph that holds it, and its number among that paragraph's boxes. */
  box?: { host: Spot; ordinal: number };
  /** The other notes, the other headers and footers, or the other boxes of the same paragraph. */
  others: string[][];
  /** In a version since then it could not be told: it is found again only where all is as it was. */
  unsure?: boolean;
}

const ordered = (l: DocxPageLayout) => [...paragraphTexts(l).values()].sort((a, b) => a.paragraph - b.paragraph);
const storyOf = (l: DocxPageLayout, story: string): ParagraphText[] => ordered(l).filter((p) => storyKey(l, p.paragraph) === story);

/** The texts of the stories beside `story` that could be taken for it. */
function othersOf(l: DocxPageLayout, story: string): string[][] {
  const group = (key: string) => (key.startsWith("box:") ? key.slice(0, key.lastIndexOf(":")) : key.slice(0, key.indexOf(":")));
  const out = new Map<string, string[]>();
  if (!story) return [];
  for (const p of ordered(l)) {
    const key = storyKey(l, p.paragraph);
    if (!key || key === story || group(key) !== group(story)) continue;
    out.set(key, [...(out.get(key) ?? []), p.text]);
  }
  return [...out.values()];
}

/** Where `paragraph` of `l` stands, its text `saved` in the file; null when `l` does not tell. */
export function placeIn(l: DocxPageLayout, paragraph: number, saved: string): Place | null {
  if (l.partial) return null;
  const story = storyKey(l, paragraph);
  const paras = storyOf(l, story);
  const at = paras.findIndex((p) => p.paragraph === paragraph);
  if (at < 0) return null;
  const place: Place = { story, texts: paras.map((p, i) => (i === at ? saved : p.text)), at, others: othersOf(l, story) };
  const s = storyAt(l, paragraph);
  if (s && !isNote(s) && s.kind === "textBox") {
    const body = storyOf(l, "");
    const host = body.findIndex((p) => p.paragraph === s.host);
    if (host < 0) return null;
    place.box = { host: { texts: body.map((p) => p.text), at: host }, ordinal: s.ordinal };
  }
  return place;
}

/** The key in `l` of the story of `place`; null when its text box is gone or cannot be told. */
function storyNow(l: DocxPageLayout, place: Place): string | null {
  if (!place.box) return place.story;
  const { host, ordinal } = place.box;
  const body = storyOf(l, "");
  const i = followParagraph(host, host.texts[host.at], body.map((p) => p.text));
  return i === null || body[i].text !== host.texts[host.at] ? null : `box:${body[i].paragraph}:${ordinal}`;
}

/** Whether the story of `place` has `lines` in `l`, where one paragraph was: "written" when they stand
 * in its place and nothing else changed, "found" when they are there now and were not before. */
export function findLines(l: DocxPageLayout, place: Place, lines: string[]): "written" | "found" | null {
  const story = storyNow(l, place);
  if (story === null) return null;
  const now = storyOf(l, story).map((p) => p.text);
  const { texts, at } = place;
  if (JSON.stringify(now) === JSON.stringify([...texts.slice(0, at), ...lines, ...texts.slice(at + 1)])) return "written";
  const count = (all: string[]) => all.filter((_, i) => lines.every((t, k) => all[i + k] === t)).length;
  return count(now) > count(texts) ? "found" : null;
}

/** The paragraph at `place` in `l`, a later layout, its text then `saved`: with the text it has now,
 * or null when it is gone or cannot be told. */
export function findPlace(l: DocxPageLayout, place: Place, saved: string): ParagraphText | null {
  const story = storyNow(l, place);
  if (story === null) return null;
  const others = othersOf(l, story);
  if (place.box && others.length !== place.others.length) return null;
  // One like it stands beside it and something there changed: the numbers may have been given anew.
  const alike = [...others, ...place.others].some((texts) => texts.includes(saved));
  if (alike && JSON.stringify(others) !== JSON.stringify(place.others)) return null;
  const now = storyOf(l, story);
  if (place.unsure && JSON.stringify(now.map((p) => p.text)) !== JSON.stringify(place.texts)) return null;
  const i = followParagraph(place, saved, now.map((p) => p.text));
  return i === null ? null : now[i];
}

/** Whether the text of `found`, the paragraph of `place` in `l`, stands once in its story, then and now:
 * else it may be another one like it. */
export function standsOnce(l: DocxPageLayout, place: Place, found: ParagraphText): boolean {
  const story = storyKey(l, found.paragraph);
  return [place.texts, storyOf(l, story).map((p) => p.text)].every((texts) => texts.filter((t) => t === found.text).length === 1);
}

/** The first and the last of the equal texts that stand together around `i`. */
function run(texts: string[], i: number): [number, number] {
  let [a, b] = [i, i];
  while (a > 0 && texts[a - 1] === texts[i]) a--;
  while (b < texts.length - 1 && texts[b + 1] === texts[i]) b++;
  return [a, b];
}

/** How many texts are the same from the start, and from the end; `n`: the most there can be. */
function ends(texts: string[], now: string[]): { n: number; head: number; tail: number } {
  const n = Math.min(texts.length, now.length);
  let head = 0;
  while (head < n && texts[head] === now[head]) head++;
  let tail = 0;
  while (tail < n && texts[texts.length - 1 - tail] === now[now.length - 1 - tail]) tail++;
  return { n, head, tail };
}

/** Whether `from` became `to` by one change: paragraphs added or taken out, one with a new text,
 * one split, two joined, or one moved. */
function oneChange(from: string[], to: string[]): boolean {
  const [a, b] = [from.length, to.length];
  if (!a || !b || (a === 1 && b === 1)) return true;
  if ((a === 1 && b === 2) || (a === 2 && b === 1)) return from.join("") === to.join("");
  const same = (x: string[], y: string[]) => x.every((t, i) => t === y[i]);
  return a === b && (same([...from.slice(1), from[0]], to) || same([from[a - 1], ...from.slice(0, -1)], to));
}

/** Whether a paragraph beside `texts[at]` stands beside `now[i]` as well. One that is empty says
 * nothing (the next one after it does), nor does one of several alike. */
function neighbourStands(texts: string[], at: number, now: string[], i: number): boolean {
  const once = (all: string[], t: string) => all.indexOf(t) === all.lastIndexOf(t);
  return [-1, 1].some((d) => {
    let k = d;
    while (texts[at + k] === "" && now[i + k] === "") k += d;
    const t = texts[at + k];
    return !!t && t === now[i + k] && once(texts, t) && once(now, t);
  });
}

/** Where paragraph `was.at` (its text `base`) is in `now`; null when it is gone or cannot be told.
 * After more than one change a paragraph beside it has to stand as well. */
export function followParagraph(was: Spot | null, base: string, now: string[]): number | null {
  if (!was) return null;
  const { texts, at } = was;
  const { n, head, tail } = ends(texts, now);
  const rest = Math.min(tail, n - head);
  const one = oneChange(texts.slice(head, texts.length - rest), now.slice(head, now.length - rest));
  const i = placeOfText(was, base, now);
  return i !== null && (one || neighbourStands(texts, at, now, i)) ? i : null;
}

/** The one place in `now` that can be paragraph `was.at`, whatever happened to those around it. */
function placeOfText({ texts, at }: Spot, base: string, now: string[]): number | null {
  const { n, head, tail } = ends(texts, now);
  const grown = now.length - texts.length;
  const before = at < head;
  const after = at >= texts.length - tail;
  // The same change can be read as made at several places: before the paragraph, after it, or
  // (paragraphs taken out) to the paragraph itself.
  if (grown && head + tail >= n) {
    const first = n - tail;
    if (at >= first && at < head + Math.max(0, -grown)) return null;
  }
  const hits = now.flatMap((t, i) => (t === base ? [i] : []));
  const had = texts.filter((t) => t === base).length;
  // The paragraphs from the start to it, or from it to the end, are as they were.
  if (before || after) {
    const i = before ? at : at + grown;
    const [a, b] = run(texts, at);
    const [x, y] = run(now, i);
    // One like it came or went, beside it or in the change next to it: it may have been this one.
    const beside = (before && b + 1 >= head) || (after && a <= texts.length - tail);
    return y - x === b - a && (hits.length === had || !beside) ? i : null;
  }
  // Something changed above and below: the only one with its text.
  if (base && hits.length === 1 && had === 1) return hits[0];
  // The paragraphs around it stand, so what is there now is its new text.
  return !grown && !texts.includes(now[at]) ? at : null;
}
