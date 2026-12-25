// A paragraph drawn in capitals has the letters of the file (what is typed into it: `typedRows.spec.ts`). A field's shown number has no places inside it.
import { describe, expect, it } from "vitest";
import type { DocxPageLayout } from "./types";
import { stepChar } from "./caretNav";
import { linedText } from "./linedText";
import { caretToOffset } from "./paraOffset";
import { decodeLinkedPage } from "./textLines";
import { useWordSelection } from "./useWordSelection";
import { fragmentsOnPage } from "./wordDoc";
import { pageWithLines } from "./wordLines.testkit";
import { fakePlaced } from "./word.testkit";

function open(text: string, change: Parameters<typeof pageWithLines>[4]) {
  const { layout, lists } = fakePlaced([{ x: 72, y: 72, w: 400, lines: [text] }], [], "1");
  const { linked } = decodeLinkedPage(pageWithLines(layout as DocxPageLayout, (n) => lists[n], 0, [0], change));
  const frags = fragmentsOnPage(layout, 0);
  return { pt: linedText(linked, frags, false), frags };
}
const capitals: Parameters<typeof pageWithLines>[4] = (_, styles) => styles.forEach((s) => (s.caps = true));

describe("a paragraph drawn in capitals", () => {
  it("has the file's letters: its offsets, and what is copied", () => {
    const { pt, frags } = open("Straße đẹp", capitals);
    expect(pt.lines[0].chars.every((c) => c.caps)).toBe(true);
    const s = useWordSelection({ textOf: () => pt, fragmentsOf: () => frags, pageCount: () => 1 });
    s.setFocus({ page: 0, line: 0, index: 0 }, false);
    s.setFocus({ page: 0, line: 0, index: 10 }, true);
    expect(s.text.value).toBe("Straße đẹp");
    expect(caretToOffset(pt, { line: 0, index: 6 }, frags)).toMatchObject({ paragraph: 0, offset: 6 });
  });
});

describe("a paragraph with a field's number", () => {
  it("one key passes the number; the offset behind it counts the file's characters", () => {
    // "n", the number, "z": three characters in the file.
    const { pt, frags } = open("n123z", ([piece]) => {
      piece.lines[0].places!.splice(2, 2);
      piece.lines[0].marks = [];
    });
    const nav = { textOf: () => pt, pageCount: () => 1 };
    const on = stepChar({ page: 0, line: 0, index: 1 }, 1, nav);
    expect([caretToOffset(pt, { line: 0, index: 1 }, frags)?.offset, caretToOffset(pt, on, frags)?.offset]).toEqual([1, 4]);
    expect(stepChar(on, -1, nav)).toMatchObject({ index: 1 });
  });
});
