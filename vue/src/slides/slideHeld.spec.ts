// Text typed on a slide that was not saved: what is kept of the writes, which slide it belongs to
// after the deck changed, and what the file has at its place.
import { describe, expect, it } from "vitest";
import { followSlide, gather, placeOf, type HeldText, type UnsavedText } from "./slideHeld";
import { paragraphsOf } from "./slideText";
import { fakeDeck } from "./slides.testkit";

const at = (more: Partial<UnsavedText>): UnsavedText => ({ slide: 0, shape: 2, cell: null, para: 0, text: "", base: "old", box: { x: 0, y: 0, w: 1, h: 1 }, lineH: 1, ...more });

describe("gather", () => {
  const texts = (w: UnsavedText[]) => gather(w).map((h) => [h.shape, h.para, h.text, h.base]);

  it("puts later text of the same paragraphs into the text before it", () => {
    // "one" + Enter, "two" + Enter, then "three" in the open box.
    const out = gather([at({ text: "one\n" }), at({ para: 1, text: "two\n", base: "" }), at({ para: 2, text: "three", base: "", open: { from: 5, to: 5 } })]);
    expect(out).toHaveLength(1);
    expect(out[0]).toMatchObject({ para: 0, text: "one\ntwo\nthree", base: "old", alone: false, open: { from: 13, to: 13 } });
    expect(texts([at({ text: "a" }), at({ text: "ab", base: "a" })])).toEqual([[2, 0, "ab", "old"]]);
  });

  it("keeps texts of other places apart, cells and shapes not made yet too", () => {
    expect(texts([at({ text: "a" }), at({ shape: 3, text: "b" }), at({ cell: [0, 1], text: "c" }), at({ para: 1, text: "d" })])).toEqual([[2, 0, "a", "old"], [3, 0, "b", "old"], [2, 0, "c", "old"], [2, 1, "d", "old"]]);
    const spec = { kind: "textBox", x: 0, y: 0, cx: 1, cy: 1 } as const;
    expect(gather([at({ shape: 0, text: "a", pending: spec }), at({ shape: 0, text: "ab" }), at({ shape: 0, text: "c", pending: spec })]).map((h) => [h.text, !!h.pending])).toEqual([["ab", true], ["c", true]]);
  });

  it("after a join that did not happen the paragraph's own text is not known", () => {
    expect(texts([at({ text: "", join: true }), at({ text: "both" })])).toEqual([[2, 0, "both", null]]);
  });
});

describe("followSlide", () => {
  it("finds the slide by itself or by its neighbours", () => {
    const f = (was: string, now: string, i: number) => followSlide([...was], [...now], i);
    expect(f("abc", "abc", 1)).toBe(1);
    expect(f("abc", "xabc", 1)).toBe(2);
    expect(f("abc", "cab", 2)).toBe(0);
    // Changed in place, also with others.
    expect(f("abc", "aBc", 1)).toBe(1);
    expect(f("abc", "ABC", 1)).toBe(1);
    // Twins: the slides around them.
    expect(f("aab", "xaab", 1)).toBe(2);
    // Deleted, or changed while others came: not a guess.
    expect(f("abc", "ac", 1)).toBeNull();
    expect(f("abc", "axyc", 1)).toBeNull();
    expect(f("abc", "acB", 1)).toBeNull();
  });
});

describe("placeOf", () => {
  const { layout } = fakeDeck([{ title: "Title", body: ["Body"] }]);
  const place = (more: Partial<HeldText>, l = layout) => placeOf(at({ text: "mine", ...more }), l, paragraphsOf(l));

  it("says what the file has there", () => {
    expect(place({ base: "Title" })).toEqual({ state: "same", text: "Title" });
    expect(place({ base: "Other" })).toEqual({ state: "changed", text: "Title" });
    expect(place({ base: null })).toEqual({ state: "changed", text: "Title" });
    expect(place({ text: "Title" })).toEqual({ state: "done", text: "Title" });
    // The shape is there without text.
    expect(place({ para: 1 })).toEqual({ state: "changed", text: "" });
    for (const gone of [{ shape: 77 }, { slide: 4 }, { gone: true }]) expect(place(gone)).toEqual({ state: "gone" });
  });

  it("a placeholder someone filled is gone, a text box can always be made", () => {
    const l = { ...layout, slides: [{ ...layout.slides[0], placeholders: [{ shape: null, phType: "body", idx: 1, role: "body" as const, rect: { x: 0, y: 0, w: 1, h: 1 }, prompt: null, size: null }] }] };
    const ph = { shape: 0, pending: { kind: "placeholder", phType: "body", idx: 1 } as const };
    expect(place(ph, l)).toEqual({ state: "same", text: "" });
    expect(place(ph)).toEqual({ state: "gone" });
    expect(place({ shape: 0, pending: { kind: "textBox", x: 0, y: 0, cx: 1, cy: 1 } })).toEqual({ state: "same", text: "" });
  });
});
