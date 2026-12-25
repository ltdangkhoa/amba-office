// A selection kept by a format is placed again on the new layout by paragraph offsets,
// so it covers the same characters once bold rewraps the paragraph onto one more line.
import { describe, expect, it, vi } from "vitest";
import { nextTick, ref, shallowRef } from "vue";
import type { DocxPageLayout } from "./types";
import { textOnPage } from "./wordLines.testkit";
import type { DocCaret } from "./caretNav";
import { useWordEditView } from "./useWordEditView";
import { rangePlace, type PendingCaret } from "./useWordEditor";
import { fakePlaced } from "./word.testkit";

describe("selection kept across a format (WB-fix)", () => {
  it("gives a range's place: the focus at its end, the anchor at its start", () => {
    const r = { from: 2, fromText: "ab", fromOffset: 1, to: 3, toText: "cd", toOffset: 2 };
    expect(rangePlace(r)).toEqual({ paragraph: 3, offset: 2, anchor: { paragraph: 2, offset: 1 } });
    expect(rangePlace({ ...r, to: 2, toOffset: 1 })).toEqual({ paragraph: 2, offset: 1 });
  });

  it("selects the whole rewrapped paragraph, both lines", async () => {
    // Before: "aaaa bbbb cccc" on one line; after bold it wraps onto two.
    const before = fakePlaced([{ x: 72, y: 72, w: 400, lines: ["aaaa bbbb cccc"] }], [], "1:100");
    const after = fakePlaced([{ x: 72, y: 72, w: 60, lines: ["aaaa bbbb", "cccc"] }], [], "2:200");
    const layout = shallowRef<DocxPageLayout | null>(before.layout);
    let lists = before.lists;
    const pendingCaret = shallowRef<PendingCaret | null>(null);
    const setCaret = vi.fn<(c: DocCaret, anchor?: DocCaret) => void>();
    useWordEditView({
      pendingCaret,
      layout,
      lists: ref(0),
      textOf: (p) => (lists[p] ? textOnPage(layout.value!, lists, p) : null),
      fragmentsOf: (p) => layout.value?.fragments.filter((f) => f.page === p) ?? [],
      setCaret,
      ensure: () => {},
    });
    pendingCaret.value = { ...rangePlace({ from: 0, fromText: "", fromOffset: 0, to: 0, toText: "", toOffset: 14 }), version: "2:200" };
    await nextTick();
    // Not placed on the old layout.
    expect(setCaret).not.toHaveBeenCalled();
    lists = after.lists;
    layout.value = after.layout;
    await nextTick();
    expect(setCaret).toHaveBeenCalledWith({ page: 0, line: 1, index: 4 }, { page: 0, line: 0, index: 0 });
    expect(pendingCaret.value).toBeNull();
  });
});
