// Creating a header or footer in a file that has none. A double click in the empty top or
// bottom margin of a page asks for it (`create`), a double click in the body or in a margin that
// already has one does not, and once the layout shows the new part the mode is entered with the
// caret waiting in its first paragraph.
import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import type { DocxPageLayout } from "./types";
import { useWordStories } from "./useWordStories";

const BASE = 1 << 30;

function layoutOf(version: string, extra: Partial<DocxPageLayout> = {}): DocxPageLayout {
  return {
    fileVersion: version,
    pageCount: 1,
    pages: [{ width: 595, height: 842, label: "1", section: 1 }],
    headings: [],
    fragments: [{ paragraph: 0, page: 0, rect: { x: 72, y: 72, w: 450, h: 14 }, start: 0, end: 5, text: "Hello" }],
    paragraphCount: 1,
    truncated: false,
    ...extra,
  } as DocxPageLayout;
}

function setup(layout: DocxPageLayout) {
  const current = ref<DocxPageLayout | null>(layout);
  const body = document.createElement("div");
  const page = document.createElement("div");
  page.className = "wpv-page";
  page.dataset.page = "0";
  page.getBoundingClientRect = () => ({ left: 0, top: 0, right: 595, bottom: 842, width: 595, height: 842, x: 0, y: 0, toJSON: () => ({}) });
  body.appendChild(page);
  const create = vi.fn();
  const setPendingCaret = vi.fn();
  const selection = { clear: vi.fn(), start: vi.fn(), end: vi.fn() };
  const s = useWordStories({
    layout: () => current.value,
    bodyRef: ref(body),
    scale: () => 1,
    editable: () => true,
    release: vi.fn(),
    focusViewer: vi.fn(),
    selection: () => selection as never,
    notify: vi.fn(),
    create,
    setPendingCaret,
  });
  const dbl = (y: number) => s.onDblClick({ clientX: 100, clientY: y } as MouseEvent, 0);
  return { s, current, create, setPendingCaret, dbl };
}

describe("header and footer creation", () => {
  it("asks for a header on a double click in the empty top margin, a footer in the bottom one", () => {
    const { create, dbl } = setup(layoutOf("v1"));
    dbl(20);
    expect(create).toHaveBeenLastCalledWith("header", 2, "default");
    dbl(820);
    expect(create).toHaveBeenLastCalledWith("footer", 2, "default");
    expect(create).toHaveBeenCalledTimes(2);
  });

  it("asks for the first-page header on a page that uses the first set, the even one on an even page (F-w-hdr2)", () => {
    const first = setup(layoutOf("v1", { pages: [{ width: 595, height: 842, label: "1", section: 0, hfSlot: 1, titlePage: true }] }));
    first.dbl(20);
    expect(first.create).toHaveBeenLastCalledWith("header", 1, "first");
    first.dbl(820);
    expect(first.create).toHaveBeenLastCalledWith("footer", 1, "first");
    const even = setup(layoutOf("v1", { pages: [{ width: 595, height: 842, label: "2", section: 0, hfSlot: 2 }] }));
    even.dbl(20);
    expect(even.create).toHaveBeenLastCalledWith("header", 1, "even");
  });

  it("does nothing in the body, and not where the page already draws a header", () => {
    const { create, dbl } = setup(
      layoutOf("v1", {
        stories: [{ kind: "header", part: "word/header1.xml", host: 0, ordinal: 0, index: 0 }],
        storyBase: BASE,
        fragments: [
          { paragraph: 0, page: 0, rect: { x: 72, y: 72, w: 450, h: 14 }, start: 0, end: 5, text: "Hello" },
          { paragraph: BASE, page: 0, rect: { x: 72, y: 30, w: 450, h: 14 }, start: 0, end: 4, text: "Head" },
        ],
      }),
    );
    dbl(400);
    dbl(20);
    expect(create).not.toHaveBeenCalled();
  });

  it("enters the mode and waits for the caret in the new header once its layout is shown", async () => {
    const { s, current, setPendingCaret } = setup(layoutOf("v1"));
    s.enterPart("word/header1.xml", "v2");
    expect(s.hfMode.value).toBe(false);
    current.value = layoutOf("v2", { stories: [{ kind: "header", part: "word/header1.xml", host: 0, ordinal: 0, index: 0 }], storyBase: BASE });
    await Promise.resolve();
    expect(s.hfMode.value).toBe(true);
    expect(setPendingCaret).toHaveBeenCalledWith({ paragraph: BASE, offset: 0, version: "v2" });
  });
});
