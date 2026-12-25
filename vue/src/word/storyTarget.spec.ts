import { describe, expect, it } from "vitest";
import type { DocxPageLayout } from "./types";
import { caretAt, type PageText } from "./pageText";
import { addressOf, rangeAddress, storyKey, targetArgs, textKey, visibleFragments } from "./storyTarget";

const BASE = 1 << 30;
const layout = {
  fileVersion: "1",
  pageCount: 1,
  pages: [],
  headings: [],
  fragments: [],
  paragraphCount: 5,
  truncated: false,
  storyBase: BASE,
  stories: [
    { kind: "header", part: "word/header1.xml", host: 0, ordinal: 0, index: 0 },
    { kind: "header", part: "word/header1.xml", host: 0, ordinal: 0, index: 1 },
    { kind: "textBox", host: 3, ordinal: 1, index: 0 },
  ],
} as unknown as DocxPageLayout;

describe("story addresses", () => {
  it("body paragraphs keep their index and send no target", () => {
    expect(addressOf(layout, 2)).toEqual({ paragraph: 2 });
    expect(targetArgs(addressOf(layout, 2))).toEqual([]);
  });

  it("a header or box paragraph is addressed by its part or box and its index inside it", () => {
    expect(addressOf(layout, BASE + 1)).toEqual({ paragraph: 1, target: { kind: "part", part: "word/header1.xml" } });
    expect(addressOf(layout, BASE + 2)).toEqual({ paragraph: 0, target: { kind: "textBox", host: 3, ordinal: 1 } });
  });

  it("joins stay inside one story and ranges map to it", () => {
    expect(storyKey(layout, BASE)).toBe(storyKey(layout, BASE + 1));
    expect(storyKey(layout, BASE + 1)).not.toBe(storyKey(layout, BASE + 2));
    expect(storyKey(layout, 1)).not.toBe(storyKey(layout, BASE));
    const r = { from: BASE, fromText: "a", fromOffset: 0, to: BASE + 1, toText: "b", toOffset: 1 };
    expect(rangeAddress(layout, r)).toEqual({ range: { ...r, from: 0, to: 1 }, target: { kind: "part", part: "word/header1.xml" } });
    expect(rangeAddress(layout, { ...r, to: 1 })).toBeNull();
  });

  it("header mode shows only headers, body mode the boxes before the body", () => {
    const f = (paragraph: number) => ({ paragraph, page: 0, rect: { x: 0, y: 0, w: 1, h: 1 }, start: 0, end: 1, text: "x" });
    const all = [f(1), f(BASE), f(BASE + 2)];
    expect(visibleFragments(layout, 0, all, true).map((x) => x.paragraph)).toEqual([BASE]);
    expect(visibleFragments(layout, 0, all, false).map((x) => x.paragraph)).toEqual([BASE + 2, 1]);
  });
});

describe("caretAt", () => {
  it("a text box line wins over the paragraph line whose box holds it", () => {
    const ch = (x0: number) => ({ ch: "a", x0, x1: x0 + 5 });
    const pt = {
      lines: [
        { top: 10, bottom: 22, chars: [ch(10)], box: { x0: 10, x1: 500 } },
        { top: 12, bottom: 24, chars: [ch(300)], box: { x0: 290, x1: 400 } },
      ],
    } as unknown as PageText;
    expect(caretAt(pt, 320, 18)?.line).toBe(1);
    expect(caretAt(pt, 50, 18)?.line).toBe(0);
  });
});

describe("note paragraphs (F-w-edit WE2)", () => {
  const notes = {
    ...layout,
    stories: [
      ...(layout.stories ?? []),
      { kind: "footnote", part: "word/footnotes.xml", note: "1", host: 0, ordinal: 0, index: 0 },
      { kind: "footnote", part: "word/footnotes.xml", note: "1", host: 0, ordinal: 0, index: 1 },
      { kind: "footnote", part: "word/footnotes.xml", note: "2", host: 0, ordinal: 0, index: 0 },
      { kind: "endnote", part: "word/endnotes.xml", note: "1", host: 0, ordinal: 0, index: 0 },
    ],
  } as unknown as DocxPageLayout;

  it("a note paragraph is addressed by its part, its note id and its index in the note", () => {
    expect(addressOf(notes, BASE + 4)).toEqual({ paragraph: 1, target: { kind: "note", part: "word/footnotes.xml", note: "1" } });
    expect(addressOf(notes, BASE + 6)).toEqual({ paragraph: 0, target: { kind: "note", part: "word/endnotes.xml", note: "1" } });
  });

  it("joins stay inside one note", () => {
    expect(storyKey(notes, BASE + 3)).toBe(storyKey(notes, BASE + 4));
    expect(storyKey(notes, BASE + 4)).not.toBe(storyKey(notes, BASE + 5));
    // For a selection all footnotes are one text, not for an edit.
    expect([textKey(notes, BASE + 4) === textKey(notes, BASE + 5), textKey(notes, 1)]).toEqual([true, ""]);
    expect(storyKey(notes, BASE + 3)).not.toBe(storyKey(notes, BASE + 6));
    expect(storyKey(notes, BASE + 3)).not.toBe(storyKey(notes, 1));
  });

  it("notes take the caret in body mode, not in header/footer mode", () => {
    const f = (paragraph: number) => ({ paragraph, page: 0, rect: { x: 0, y: 0, w: 1, h: 1 }, start: 0, end: 1, text: "x" });
    const all = [f(1), f(BASE), f(BASE + 3), f(BASE + 6)];
    expect(visibleFragments(notes, 0, all, false).map((x) => x.paragraph)).toEqual([1, BASE + 3, BASE + 6]);
    expect(visibleFragments(notes, 0, all, true).map((x) => x.paragraph)).toEqual([BASE]);
  });
});
