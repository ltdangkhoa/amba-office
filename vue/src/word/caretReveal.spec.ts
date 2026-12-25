// Typing after scrolling away brings the caret back into view, once more when
// its page's text arrives.
import { describe, expect, it } from "vitest";
import { ref } from "vue";
import type { PageText } from "./pageText";
import { useWordCaret } from "./useWordCaret";
import type { useWordSelection } from "./useWordSelection";

const PAGE = 1000;
const line = { baseline: 412, top: 400, bottom: 416, chars: [{ ch: "a", x0: 72, x1: 78 }], text: "a" };

function setup() {
  const texts = new Map<number, PageText>();
  let top = 5 * PAGE;
  const selection = { sel: ref({ anchor: { page: 0, line: 0, index: 0 }, focus: { page: 0, line: 0, index: 0 } }), range: ref(null) } as unknown as ReturnType<typeof useWordSelection>;
  const caret = useWordCaret({
    selection,
    textOf: (p) => texts.get(p) ?? null,
    fragmentsOf: () => [],
    pageCount: () => 8,
    enabled: true,
    view: { pageTop: (p) => p * PAGE, pageLeft: () => 0, scale: () => 1, viewH: () => 600, viewW: () => 800, scrollTop: () => top, scrollLeft: () => 0, scrollTo: (t) => (top = t) },
  });
  return { caret, texts, top: () => top };
}

describe("caret reveal (WH-11)", () => {
  it("scrolls the least needed to show the caret, again once its page has text", () => {
    const s = setup();
    s.caret.reveal();
    // Page 0 has no text yet: its top first.
    expect(s.top()).toBeLessThan(PAGE);
    s.texts.set(0, { lines: [line] });
    s.caret.pagesChanged();
    expect(s.top()).toBeLessThanOrEqual(400 - 24);
    expect(s.top() + 600).toBeGreaterThanOrEqual(416 + 24);
    // Shown: nothing moves.
    const shown = s.top();
    s.caret.reveal();
    s.caret.pagesChanged();
    expect(s.top()).toBe(shown);
  });
});
