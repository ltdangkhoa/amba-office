import { describe, expect, it, vi } from "vitest";
import { logWordRefusal } from "./refusalLog";
import { ref, shallowRef } from "vue";
import type { DocxPageLayout } from "./types";
import type { DocCaret } from "./caretNav";
import type { PageText } from "./pageText";
import { wordProbe, type ProbeView } from "./wordProbe";

/** One page: "1. Hello" (a list item, its label drawn) above an empty paragraph. */
function view() {
  const chars = Array.from("Hello").map((ch, i) => ({ ch, x0: 130 + i * 10, x1: 140 + i * 10 }));
  const box = { x0: 100, x1: 300 };
  const frag = (paragraph: number, y: number, t: string) => ({ paragraph, page: 0, rect: { x: 100, y, w: 200, h: 14 }, start: 0, end: t.length, text: t });
  const layout = { fileVersion: "1", pageCount: 1, fragments: [frag(0, 49, "Hello"), frag(1, 69, "")], paragraphCount: 2 } as unknown as DocxPageLayout;
  const laid = (n: number, xs: number[]) => ({ frag: layout.fragments[n], piece: n, line: 0, offsets: xs.map((_, i) => i), xs });
  const text: PageText = {
    lines: [
      { baseline: 60, top: 50, bottom: 62, chars, text: "Hello", box, label: { text: "1.", x0: 100, x1: 120 }, laid: laid(0, [130, 140, 150, 160, 170, 180]) },
      { baseline: 80, top: 70, bottom: 82, chars: [], text: "", box, laid: laid(1, [100]) },
    ],
  };
  const el = document.createElement("div");
  el.innerHTML = '<div class="wpv-page" data-page="0"></div>';
  (el.firstElementChild as HTMLElement).getBoundingClientRect = () => ({ left: 1000, top: 500 }) as DOMRect;
  const range = ref<[DocCaret, DocCaret] | null>(null);
  const session = shallowRef<{ paragraph: number; caret: number; owned: boolean } | null>(null);
  const v: ProbeView = { el, layout: shallowRef(layout), textOf: (p) => (p === 0 ? text : null), fragmentsOf: () => layout.fragments, scale: ref(2), selection: { range }, caret: { position: () => ({ paragraph: 0, offset: 2 }) }, typing: { session } };
  return { probe: wordProbe(v), range, session };
}

describe("wordProbe", () => {
  it("gives paragraphs, the lines of a page with their list label, and the place of a character", () => {
    const { probe } = view();
    expect([...probe.paragraphs()]).toEqual([[0, "Hello"], [1, ""]]);
    const [first, second] = probe.lines(0)!;
    expect(first).toMatchObject({ paragraph: 0, x0: 130, x1: 180, top: 50, bottom: 62 });
    expect([first.label, first.labelBox, first.text]).toEqual(["1.", { x0: 100, x1: 120 }, "Hello"]);
    expect(first.chars[0]).toEqual({ ch: "H", x0: 130, x1: 140 });
    expect(second).toMatchObject({ paragraph: 1, label: "", labelBox: null, text: "", chars: [] });
    expect(probe.lines(3)).toBeNull();
    // "l" is the third character of the text, 150 pt and a little, at scale 2.
    expect(probe.point(0, 2)).toEqual({ page: 0, x: 1000 + 151 * 2, y: 500 + 56 * 2 });
    expect(probe.point(0, 5)).toEqual({ page: 0, x: 1000 + 181 * 2, y: 500 + 56 * 2 });
    expect(probe.point(9, 0)).toBeNull();
  });

  it("gives the caret (the typed one while typing), the selection and the refusals", () => {
    const { probe, range, session } = view();
    expect(probe.caret()).toEqual({ paragraph: 0, offset: 2 });
    session.value = { paragraph: 1, caret: 7, owned: true };
    expect(probe.caret()).toEqual({ paragraph: 1, offset: 7 });
    session.value = { paragraph: 1, caret: 7, owned: false };
    expect(probe.caret()).toEqual({ paragraph: 0, offset: 2 });
    expect(probe.selection()).toBeNull();
    range.value = [{ page: 0, line: 0, index: 0 }, { page: 0, line: 0, index: 3 }];
    expect(probe.selection()).toEqual({ from: { paragraph: 0, offset: 0, page: 0, line: 0 }, to: { paragraph: 0, offset: 3, page: 0, line: 0 } });
    expect(probe.refusals()).toEqual([]);
    const said = vi.spyOn(console, "warn").mockImplementation(() => {});
    logWordRefusal({ reason: "field" });
    said.mockRestore();
    expect(probe.refusals()).toEqual([{ at: expect.any(Number), reason: "field" }]);
  });
});
