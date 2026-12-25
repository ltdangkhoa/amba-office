// The review pane's items — revisions grouped as Word's reviewing pane shows them,
// and the items a selection or caret touches.
import { describe, expect, it } from "vitest";
import type { DocxRevision } from "./types";
import { itemsIn, reviewItems, revisionColor } from "./reviewItems";

const rev = (r: Partial<DocxRevision> & Pick<DocxRevision, "id" | "kind">): DocxRevision => ({
  author: "Lan",
  date: "2026-11-01T09:00:00Z",
  paragraph: 0,
  lastParagraph: r.paragraph ?? 0,
  start: 0,
  end: 0,
  text: "",
  color: 0,
  ...r,
});

describe("reviewItems", () => {
  it("joins touching changes of one author and kind, across a new paragraph mark", () => {
    const items = reviewItems([
      rev({ id: "3", kind: "insert", paragraph: 1, lastParagraph: 1, start: 0, end: 4, text: "tiếp" }),
      rev({ id: "1", kind: "insert", start: 5, end: 9, text: "Câu " }),
      rev({ id: "2", kind: "paragraphInsert", start: 9, end: 9 }),
      rev({ id: "4", kind: "delete", paragraph: 1, lastParagraph: 1, start: 4, end: 7, text: "cũ", author: "Minh", color: 1 }),
    ]);
    expect(items.map((i) => [i.ids, i.kind, i.paragraph, i.start, i.endParagraph, i.end, i.text])).toEqual([
      [["1", "2", "3"], "insert", 0, 5, 1, 4, "Câu tiếp"],
      [["4"], "delete", 1, 4, 1, 7, "cũ"],
    ]);
    expect(items[1].author).toBe("Minh");
    expect(revisionColor(items[1].color)).toBe("#1565c0");
  });

  it("keeps other authors, kinds and gaps apart; paragraph marks alone and rows have their own kind", () => {
    const items = reviewItems([
      rev({ id: "1", kind: "insert", start: 0, end: 3 }),
      rev({ id: "2", kind: "insert", start: 3, end: 6, author: "Minh" }),
      rev({ id: "3", kind: "insert", start: 8, end: 9 }),
      rev({ id: "4", kind: "paragraphDelete", paragraph: 2, lastParagraph: 2, start: 5, end: 5 }),
      rev({ id: "5", kind: "rowDelete", paragraph: 3, lastParagraph: 4, text: "a | b" }),
      rev({ id: "6", kind: "format", paragraph: 5, lastParagraph: 5, start: 0, end: 2 }),
    ]);
    expect(items.map((i) => [i.ids.join(), i.kind, i.whole])).toEqual([
      ["1", "insert", false],
      ["2", "insert", false],
      ["3", "insert", false],
      ["4", "paragraphDelete", false],
      ["5", "rowDelete", true],
      ["6", "format", false],
    ]);
    expect(reviewItems(undefined)).toEqual([]);
  });

  it("shortens long text", () => {
    const [it] = reviewItems([rev({ id: "1", kind: "delete", start: 0, end: 200, text: "x".repeat(200) })]);
    expect(Array.from(it.text)).toHaveLength(80);
    expect(it.text.endsWith("…")).toBe(true);
  });
});

describe("itemsIn", () => {
  const items = reviewItems([
    rev({ id: "1", kind: "insert", start: 4, end: 8 }),
    rev({ id: "2", kind: "rowInsert", paragraph: 2, lastParagraph: 3 }),
  ]);
  const len = () => 10;
  it("finds the item under a caret or a selection, edges included", () => {
    expect(itemsIn(items, [0, 5], [0, 5], len).map((i) => i.ids[0])).toEqual(["1"]);
    expect(itemsIn(items, [0, 8], [0, 8], len).map((i) => i.ids[0])).toEqual(["1"]);
    expect(itemsIn(items, [0, 9], [0, 9], len)).toEqual([]);
    expect(itemsIn(items, [0, 0], [3, 2], len).map((i) => i.ids[0])).toEqual(["1", "2"]);
    expect(itemsIn(items, [3, 9], [3, 9], len).map((i) => i.ids[0])).toEqual(["2"]);
  });
});
