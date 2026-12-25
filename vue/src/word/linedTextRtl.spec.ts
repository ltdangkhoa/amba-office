// Right-to-left text in the lines Rust sent: the offsets between its letters stand from right to left, both ends
// where the line has them. No face has the Arabic letters here, so each is an empty box of one width; the places
// are as exact as those of Hebrew letters, which have widths of their own.
import { describe, expect, it } from "vitest";
import { ref, shallowRef } from "vue";
import { graphemes } from "amba-office-render";
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import { linksBlock, pageBytes, type LineSpec } from "../text/lines.testkit";
import { stepChar, type CaretNav, type DocCaret } from "./caretNav";
import { linedText } from "./linedText";
import { caretAt, pointOn, rangeRects } from "./pageText";
import { caretToOffset } from "./paraOffset";
import { decodeLinkedPage } from "./textLines";
import { wordProbe, type ProbeView } from "./wordProbe";

const X = 72;
/** Text from right to left with the width of each of its letters. */
interface Turned {
  rtl: string;
  widths: (letter: number) => number;
}
const cps = (t: string) => Array.from(t).length;
/** A line of these parts as Rust sends it; letters from left to right are 6 points wide. */
function line(...parts: (string | Turned)[]): LineSpec {
  let [at, x, index] = [0, X, 0];
  const places: [number, number][] = [[0, X]];
  const runs: NonNullable<LineSpec["runs"]> = [];
  for (const part of parts) {
    if (typeof part === "string") {
      for (const ch of graphemes(part)) places.push([(at += cps(ch)), (x += 6)]);
      index += graphemes(part).length;
      continue;
    }
    const letters = graphemes(part.rtl);
    const n = letters.length;
    const order = letters.map((_, i) => n - 1 - i);
    runs.push([index, letters.slice(0, -1).map(cps), order.map((k) => [part.widths(k), k, k || n])]);
    places.push([(at += cps(part.rtl)), (x += order.reduce((w, k) => w + part.widths(k), 0))]);
    index += n;
  }
  return { text: parts.map((p) => (typeof p === "string" ? p : p.rtl)).join(""), gaps: true, places, runs };
}
const own = (rtl: string): Turned => ({ rtl, widths: (k) => 3 + (k % 4) });
const boxes = (rtl: string): Turned => ({ rtl, widths: () => 7.75 });
const TEXTS: [string, LineSpec][] = [
  ["Hebrew", line(own("שלום"))],
  ["Hebrew among other text", line("Tên ", own("שלום עולם"), " sau")],
  ["Hebrew in two formats", line("a ", own("שלום "), own("עולם"), " b")],
  ["Hebrew with points", line(own("שָׁלוֹם"))],
  ["Arabic in empty boxes", line(boxes("السلام عليكم"))],
  ["Arabic with vowel signs", line(own("مَلِك"))],
  // Two letters drawn as one glyph share its width.
  ["Arabic with joined glyphs", line({ rtl: "لا سلا", widths: (k) => (k < 2 ? 3.25 : k === 2 ? 3 : k === 3 ? 6.5 : 3.5) })],
];

function open(spec: LineSpec) {
  const pieces = [{ paragraph: 0, lines: [spec] }];
  const { linked } = decodeLinkedPage(pageBytes({}, pieces, linksBlock({}, pieces)));
  const n = cps(spec.text);
  /** Where its letters start, and the end: an accent has no place of its own. */
  const starts = [0];
  for (const ch of graphemes(spec.text)) starts.push(starts[starts.length - 1] + cps(ch));
  const frags = [{ paragraph: 0, page: 0, rect: linked.pieces[0].rect, start: 0, end: n, text: spec.text }] as DocxFragmentInfo[];
  return { pt: linedText(linked, frags, false), frags, n, starts, text: spec.text };
}

describe.each(TEXTS)("%s", (_, spec) => {
  it("the point the probe gives for an offset puts the caret there", () => {
    const { pt, frags, starts } = open(spec);
    const el = document.createElement("div");
    el.innerHTML = '<div class="wpv-page" data-page="0"></div>';
    (el.firstElementChild as HTMLElement).getBoundingClientRect = () => ({ left: 0, top: 0 }) as DOMRect;
    const layout = { fileVersion: "1", pageCount: 1, fragments: frags, paragraphCount: 1 } as unknown as DocxPageLayout;
    const v: ProbeView = { el, layout: shallowRef(layout), textOf: () => pt, fragmentsOf: () => frags, scale: ref(1), selection: { range: ref(null) }, caret: { position: () => null }, typing: { session: shallowRef(null) } };
    const probe = wordProbe(v);
    const places = starts.map((at) => {
      const p = probe.point(0, at)!;
      return caretToOffset(pt, caretAt(pt, p.x, p.y)!, frags)?.offset;
    });
    expect(places).toEqual(starts);
  });

  it("the arrow keys stop at every offset", () => {
    const { pt, frags, starts } = open(spec);
    const n = starts.length - 1;
    const nav: CaretNav = { textOf: () => pt, pageCount: () => 1 };
    let c: DocCaret = { page: 0, line: 0, index: 0 };
    const seen: (number | undefined)[] = [];
    for (let k = 0; k < 2 * n; k++) seen.push(caretToOffset(pt, (c = stepChar(c, k < n ? 1 : -1, nav)), frags)?.offset);
    expect(seen).toEqual([...starts.slice(1), ...starts.slice(0, -1).reverse()]);
  });

  it("every letter has a room of its own, and is hit in it", () => {
    const { pt, text } = open(spec);
    const [{ chars, top, bottom, laid }] = pt.lines;
    expect(chars.map((c) => c.ch)).toEqual(graphemes(text));
    let x = X;
    for (const c of [...chars].sort((a, b) => a.x0 - b.x0)) {
      expect(c.x0).toBeCloseTo(x, 3);
      expect(c.x1 - c.x0).toBeGreaterThan(2);
      x = c.x1;
    }
    expect(x).toBeCloseTo(laid!.xs[laid!.xs.length - 1], 3);
    expect(chars.map((c) => pointOn(pt, (c.x0 + c.x1) / 2, (top + bottom) / 2)?.letter.index)).toEqual(chars.map((_, k) => k));
  });

  it("two letters selected have the room of these letters", () => {
    const { pt } = open(spec);
    const { chars } = pt.lines[0];
    for (let k = 0; k + 2 <= chars.length; k++) {
      const rects = rangeRects(pt, { line: 0, index: k }, { line: 0, index: k + 2 });
      const two = chars.slice(k, k + 2);
      expect(rects.reduce((w, r) => w + r.w, 0)).toBeCloseTo(two.reduce((w, c) => w + c.x1 - c.x0, 0), 3);
      expect(Math.min(...rects.map((r) => r.x))).toBeCloseTo(Math.min(...two.map((c) => c.x0)), 3);
      expect(Math.max(...rects.map((r) => r.x + r.w))).toBeCloseTo(Math.max(...two.map((c) => c.x1)), 3);
    }
  });
});
