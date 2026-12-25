import { describe, expect, it } from "vitest";
import type { DocxFragmentInfo, DocxLayoutUpdate, DocxPageLayout } from "./types";
import { applyLayoutUpdate, withPlaceholders } from "./layoutDelta";

const BASE = 1 << 30;
const rect = { x: 0, y: 0, w: 10, h: 10 };
const frag = (paragraph: number, page: number, text = "t"): DocxFragmentInfo => ({ paragraph, page, rect, start: 0, end: text.length, text });
const page = (label: string) => ({ width: 595, height: 842, label });

function layout(v: string, pages: string[], fragments: DocxFragmentInfo[], extra: Partial<DocxPageLayout> = {}): DocxPageLayout {
  return {
    fileVersion: v,
    pageCount: pages.length,
    pages: pages.map(page),
    headings: [{ paragraph: 0, level: 1, label: null, text: "H", page: 0, y: 72 }],
    fragments,
    paragraphCount: 9,
    storyBase: BASE,
    tables: [],
    truncated: false,
    ...extra,
  };
}

describe("applyLayoutUpdate", () => {
  it("rebuilds the full layout from the changed pages, body then story fragments by page", () => {
    const old = layout("1", ["1", "2", "3"], [frag(0, 0), frag(1, 1), frag(2, 2), frag(BASE, 0), frag(BASE, 1), frag(BASE, 2)]);
    const full = layout("2", ["1", "2", "3", "4"], [frag(0, 0), frag(1, 1, "typed"), frag(2, 2), frag(3, 3), frag(BASE, 0), frag(BASE, 1), frag(BASE, 2), frag(BASE, 3)]);
    const u: DocxLayoutUpdate = {
      kind: "delta",
      baseVersion: "1",
      same: ["headings", "tables"],
      changed: [1, 3],
      pages: [page("2"), page("4")],
      fragments: [frag(1, 1, "typed"), frag(3, 3), frag(BASE, 1), frag(BASE, 3)],
      layout: { ...full, pages: [], fragments: [], headings: [], tables: [] },
    };
    expect(applyLayoutUpdate(old, u)).toEqual(full);
  });

  it("drops pages past the new count and takes a full update as it is", () => {
    const old = layout("1", ["1", "2"], [frag(0, 0), frag(1, 1)]);
    const full = layout("2", ["1"], [frag(0, 0)]);
    const u: DocxLayoutUpdate = { kind: "delta", baseVersion: "1", same: ["headings"], changed: [], pages: [], fragments: [], layout: { ...full, pages: [], fragments: [], headings: [] } };
    expect(applyLayoutUpdate(old, u)).toEqual(full);
    expect(applyLayoutUpdate(old, { kind: "full", layout: full })).toBe(full);
  });
});

describe("withPlaceholders", () => {
  it("pads first pages to the estimate with pages of the last page's size", () => {
    const first = layout("1", ["1", "2", "3"], [frag(0, 0)], { partial: { estimate: 150 } });
    const shown = withPlaceholders(first);
    expect(shown.pageCount).toBe(150);
    expect(shown.pages).toHaveLength(150);
    expect(shown.pages[149]).toEqual({ ...page("3"), label: "" });
    expect(withPlaceholders(layout("1", ["1"], []))).toEqual(layout("1", ["1"], []));
  });
});
