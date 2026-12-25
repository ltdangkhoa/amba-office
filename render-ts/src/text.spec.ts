import { describe, expect, it } from "vitest";
import type { DisplayList, GlyphRunItem, Item } from "./ambd.js";
import { buildPageText, caretAt, cellAt, cellText, lineRange, nearestCell, TextCache, wordRange } from "./text.js";
import { graphemePlaces } from "./glyphRun.js";

/** A run of `text` at (x, y), size 20, one glyph per character every `adv` points. */
function run(text: string, x: number, y: number, adv = 10, size = 20): GlyphRunItem {
  return { kind: "glyphs", font: 0, size, color: 0x000000ff, x, y, letterSpacing: 0, text, glyphs: Array.from(text, (_, i) => ({ id: 1, x: i * adv, y: 0 })) };
}

function list(items: Item[]): DisplayList {
  return { version: 1, width: 600, height: 800, fonts: [], images: [], items, regions: [] };
}

describe("buildPageText", () => {
  it("keeps paint order, adds a space for a wide gap and a line break for a new baseline", () => {
    const t = buildPageText(list([run("Hello", 10, 100), run("world", 70, 100), run("!", 120, 100), run("Next", 10, 130)]));
    expect(cellText(t)).toBe("Hello world!\nNext");
    expect(t.lines.map((l) => cellText(t, l.start, l.end))).toEqual(["Hello world!", "Next"]);
    // Pens from the glyphs' x; ascent 0.8 em, descent 0.2 em; the last grapheme's advance is the run's mean.
    expect(t.cells[1].box).toEqual({ x0: 20, y0: 84, x1: 30, y1: 104 });
    expect(t.cells[4].box).toEqual({ x0: 50, y0: 84, x1: 60, y1: 104 });
    expect(t.cells[5]).toEqual({ text: " ", box: null, line: 0 });
    expect(t.cells[12]).toEqual({ text: "\n", box: null, line: 0 });
    expect(t.cells[13].line).toBe(1);
  });

  it("adds no space when either side already has one, or for a small gap or baseline shift", () => {
    const t = buildPageText(list([run("a ", 0, 100), run("b", 40, 100), run("c", 52, 104), run(" d", 100, 100)]));
    expect(cellText(t)).toBe("a bc d");
  });

  it("keeps the cells of a printed row apart: a number before a date, and before a clipped ####", () => {
    // 14 pt, digits 0.5 em: a right-aligned ID ends 1.5 pt before its cell's edge at 60, the
    // next cell's text starts 1.5 pt after it (a 3 pt gap, 0.21 em).
    const id = run("100000", 60 - 1.5 - 42, 100, 7, 14);
    const date = run("15/03/2024", 61.5, 100, 7, 14);
    expect(cellText(buildPageText(list([id, date])))).toBe("100000 15/03/2024");
    const hashes = run("####", 61.5, 100, 7, 14);
    const clipped = list([id, { kind: "pushClipRect", rect: { x: 60, y: 0, w: 30, h: 800 } }, hashes, { kind: "pop" }]);
    expect(cellText(buildPageText(clipped))).toBe("100000 ####");
    // A clip boundary separates runs that touch.
    const touching = list([run("12", 0, 100, 7, 14), { kind: "pushClipRect", rect: { x: 14, y: 0, w: 30, h: 800 } }, run("##", 14, 100, 7, 14), { kind: "pop" }]);
    expect(cellText(buildPageText(touching))).toBe("12 ##");
  });

  it("adds no space inside a word split into runs by a font change", () => {
    // "Bol" + bold "dly": the last grapheme's advance is estimated from the mean, here short
    // of the real one by 0.15 em. "H" + subscript "2" + "O": a one-glyph run's advance is
    // estimated at 0.5 em, short of H's 0.72 em.
    const t = buildPageText(
      list([
        run("Bol", 0, 100, 9, 20),
        run("dly", 30, 100, 11, 20),
        run("H", 0, 200, 14.4, 20),
        run("2", 14.4, 204, 6, 13),
        run("O", 21, 200, 15, 20),
      ]),
    );
    expect(cellText(t)).toBe("Boldly\nH2O");
  });

  it("maps boxes and baselines through transforms and drops graphemes outside the clip", () => {
    const t = buildPageText(
      list([
        { kind: "pushTransform", transform: { a: 2, b: 0, c: 0, d: 2, e: 100, f: 0 } },
        run("ab", 0, 50),
        { kind: "pop" },
        { kind: "pushClipRect", rect: { x: 0, y: 0, w: 22, h: 800 } },
        run("cde", 0, 300),
        { kind: "pop" },
        run("f", 0, 400),
      ]),
    );
    expect(cellText(t)).toBe("ab\ncd\nf");
    expect(t.cells[0].box).toEqual({ x0: 100, y0: 68, x1: 120, y1: 108 });
    expect(t.cells[1].box).toEqual({ x0: 120, y0: 68, x1: 140, y1: 108 });
    // The transform's scale doubles the size used for line breaks: 2 × 20 / 2.
    const near = buildPageText(list([{ kind: "pushTransform", transform: { a: 2, b: 0, c: 0, d: 2, e: 0, f: 0 } }, run("x", 0, 50), run("y", 10, 59), { kind: "pop" }]));
    expect(cellText(near)).toBe("xy");
  });

  it("spreads graphemes evenly when they do not map one to one onto glyphs", () => {
    const lig: GlyphRunItem = { ...run("ffi", 0, 100), glyphs: [{ id: 9, x: 0, y: 0 }] };
    expect(graphemePlaces(lig, ["a", "b", "c"]).map((v) => Math.round(v * 100) / 100)).toEqual([0, 3.33, 6.67, 10]);
    expect(graphemePlaces({ glyphs: [], size: 20, letterSpacing: 0 }, ["a", "b"])).toEqual([0, 10, 20]);
    const t = buildPageText(list([lig, { ...run("", 0, 200) }]));
    expect(cellText(t)).toBe("ffi");
    // Combining marks stay in their grapheme.
    expect(buildPageText(list([run("ét", 0, 100)])).cells.map((c) => c.text)).toEqual(["é", "t"]);
  });
});

describe("right-to-left text", () => {
  // Its glyphs stand where they are drawn: the first letter at the right. Widths 8, 6, 3 and 7.
  const he = (x: number): GlyphRunItem => ({ ...run("שלום", x, 100), glyphs: [16, 10, 7, 0].map((at) => ({ id: 1, x: at, y: 0 })) });

  it("has its places in the order of the text, from left to right", () => {
    // The advance of the rightmost letter is the run's mean, 16 / 3.
    const pens = graphemePlaces(he(0), [..."שלום"]).map((v) => Math.round(v * 100) / 100);
    expect(pens).toEqual([0, 5.33, 11.33, 14.33, 21.33]);
  });

  it("has a place for every letter, whatever width the canvas has", () => {
    const xs = he(0);
    const letters = [..."שלום"];
    for (const width of [null, 5, 16, 16.5, 24]) {
      const pens = graphemePlaces(xs, letters, width);
      expect(Math.min(...pens.slice(1).map((x, i) => x - pens[i])), `width ${width}`).toBeGreaterThan(2);
    }
    // Three glyphs for three letters, but one of them is a sign and two letters share one.
    const joined = { ...xs, glyphs: [6, 0, 0].map((x) => ({ id: 1, x, y: 0 })) };
    expect(graphemePlaces(joined, ["س", "لَ", "ا"], 12)).toEqual([0, 4, 8, 12]);
  });

  it("is hit where it stands, and adds no space to its neighbours", () => {
    const t = buildPageText(list([run("a ", 0, 100), he(20), run(" b", 44, 100)]));
    expect(cellText(t)).toBe("a שלום b");
    const at = Array.from({ length: 4 }, (_, i) => t.cells[2 + i].box!);
    expect(at.map((b) => caretAt(t, b.x0 + 1, 95))).toEqual([2, 3, 4, 5]);
    expect(at.map((b) => caretAt(t, b.x1 - 1, 95))).toEqual([3, 4, 5, 6]);
  });
});

describe("hit testing", () => {
  const t = buildPageText(list([run("one two", 10, 100), run("three", 10, 130)]));

  it("finds carets before or after the nearest cell, and the page ends outside the text", () => {
    expect(caretAt(t, 22, 95)).toBe(1); // left half of "n": before it
    expect(caretAt(t, 28, 95)).toBe(2);
    expect(caretAt(t, 500, 95)).toBe(7); // right of line 1: its end, before "\n"
    expect(caretAt(t, 0, 10)).toBe(0);
    expect(caretAt(t, 0, 700)).toBe(t.cells.length);
    expect(caretAt(t, 12, 125)).toBe(8);
    expect(caretAt(buildPageText(list([])), 10, 10)).toBe(0);
  });

  it("finds the cell under a point, or the nearest one", () => {
    expect(cellAt(t, 15, 95)).toBe(0);
    expect(cellAt(t, 15, 300)).toBe(-1);
    expect(nearestCell(t, 500, 95)).toBe(6);
    expect(nearestCell(t, 15, 300)).toBe(8);
  });

  it("selects words and lines", () => {
    expect(wordRange(t, 5)).toEqual([4, 7]);
    expect(cellText(t, ...wordRange(t, 1))).toBe("one");
    expect(wordRange(t, 3)).toEqual([3, 4]);
    expect(cellText(t, ...lineRange(t, 10))).toBe("three");
  });

  it("selects words without Intl.Segmenter", async () => {
    const Seg = (Intl as { Segmenter?: unknown }).Segmenter;
    (Intl as { Segmenter?: unknown }).Segmenter = undefined;
    try {
      const { vi } = await import("vitest");
      vi.resetModules();
      const fresh = await import("./text.js");
      const u = fresh.buildPageText(list([run("ab_c d", 0, 100)]));
      expect(fresh.wordRange(u, 1)).toEqual([0, 4]);
      expect(fresh.wordRange(u, 4)).toEqual([4, 5]);
    } finally {
      (Intl as { Segmenter?: unknown }).Segmenter = Seg;
    }
  });
});

describe("TextCache", () => {
  it("keeps the most recently used pages up to its size", () => {
    const c = new TextCache(2);
    const t = buildPageText(list([]));
    c.set(1, t);
    c.set(2, t);
    c.get(1);
    c.set(3, t);
    expect([c.get(1), c.get(2), c.get(3)].map(Boolean)).toEqual([true, false, true]);
    expect(c.size).toBe(2);
    c.clear();
    expect(c.size).toBe(0);
  });
});
