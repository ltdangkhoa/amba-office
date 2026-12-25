// The page measures text as the layout made it: without pair kerning, or with it where the letters of the pages
// stand so. The canvas is a model here: every sign is 10 wide, a pair of capitals stands 2 closer when kerned, and
// "ffi" is one sign of 23 either way.
import { mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";

/** What is told when a font has come. */
const loaded = vi.hoisted(() => new Set<() => void>());
vi.mock("./port", async (orig) => {
  const own = await orig<typeof import("./port")>();
  return { ...own, wordFonts: { ...own.wordFonts, onLoaded: (fn: () => void) => (loaded.add(fn), () => loaded.delete(fn)) } };
});

import { runStandsAs, type DisplayList } from "amba-office-render";
import { pageMeasure, runKerning, widthIn } from "./pageMeasure";
import { piecesOf, typedInto, type TypedRows } from "./typedRows";
import WordPageCanvas from "./WordPageCanvas.vue";
import { fakePlaced } from "./word.testkit";

const pairs = (text: string) => text.match(/\p{Lu}(?=\p{Lu})|[\p{Script=Hebrew}\p{Script=Arabic}](?=[\p{Script=Hebrew}\p{Script=Arabic}])/gu)?.length ?? 0;
const width = (text: string, _font: string, kern: boolean) => Array.from(text).length * 10 - (kern ? 2 * pairs(text) : 0) - 7 * (text.match(/ffi/g)?.length ?? 0) - 14 * (text.match(/\u200d/g)?.length ?? 0);

type Run = Extract<DisplayList["items"][number], { kind: "glyphs" }>;
/** A run as the layout makes it, "ffi" with one glyph. */
function run(text: string, kern: boolean, more: Partial<Run> = {}): Run {
  let before = "";
  const glyphs = text.split(/(ffi)/).flatMap((s) => (s === "ffi" ? [s] : Array.from(s))).map((s, i) => {
    const x = width(before + s, "", kern) - width(s, "", kern) + before.length * (more.letterSpacing ?? 0);
    before += s;
    return { id: i + 1, x, y: 0 };
  });
  return { kind: "glyphs", font: 0, size: 11, color: 0xff, x: 0, y: 0, letterSpacing: 0, text, glyphs, ...more };
}
/** The same in a font that has pairs with the space as well, 1 closer each: the layout kerns them, a browser does not. */
function spaced(text: string, kern: boolean): Run {
  const own = run(text, kern);
  const before = (i: number) => text.slice(0, i + 1).match(/\p{Lu}(?= )| (?=\p{Lu})/gu)?.length ?? 0;
  return { ...own, glyphs: own.glyphs.map((g, i) => ({ ...g, x: g.x - (kern ? before(i) : 0) })) };
}
/** Text from right to left, a pair of its letters 2 closer when kerned: the first letter stands farthest right.
 * `start`: how wide its first letter is with another behind it. */
function turned(text: string, kern: boolean, start = 10): Run {
  const all = width(text, "", kern);
  const step = (all - start) / (text.length - 1);
  return { ...run(text, false), glyphs: Array.from(text, (_, i) => ({ id: i + 1, x: all - start - i * step, y: 0 })) };
}
/** With each space `by` wider, as a justified line has them. */
const justified = (r: Run, by: number): Run => ({ ...r, glyphs: r.glyphs.map((g, i) => ({ ...g, x: g.x + by * (r.text.slice(0, i).match(/ /g)?.length ?? 0) })) });
function page(...items: Run[]): DisplayList {
  const list = fakePlaced([{ x: 70, y: 70, w: 450, lines: ["a"] }]).lists[0];
  return { ...list, fonts: [list.fonts[0], { ...list.fonts[0], weight: 700 }], items };
}
const FONT = (weight: number, size = 11) => `${weight} ${size}px "${page().fonts[0].family}"`;

describe("how a run was laid out", () => {
  const as = (r: Run) => [false, true].map((kern) => runStandsAs(r, (t) => width(t, "", kern)));

  it("is told from where its last letter stands", () => {
    expect(as(run("AVATAR", false))).toEqual([true, false]);
    expect(as(run("AVATAR", true))).toEqual([false, true]);
    expect(as(run("AVA tar", true, { letterSpacing: 1.5 }))).toEqual([false, true]);
  });
  it("also where letters are drawn as one, inside the run and at its end", () => {
    expect(as(run("AV office", false))).toEqual([true, false]);
    expect(as(run("AV office", true))).toEqual([false, true]);
    expect(as(run("AVA traffi", false))).toEqual([true, false]);
    expect(as(run("AVA traffi", true))).toEqual([false, true]);
  });
  it("is told from its words where the layout kerned pairs with the space", () => {
    expect(as(spaced("AVATAR TAV LTAV", true))).toEqual([false, true]);
    expect(as(spaced("AVATAR TAV LTAV", false))).toEqual([true, false]);
    // Several spaces, a justified line, Vietnamese letters.
    for (const text of ["AVATAR   TAV  AV", "TỪ ĐÓ ĐẾN NAY", "Tôi VÀ Vân ĐI ĐÀ NẴNG"]) {
      expect(as(spaced(text, true)), text).toEqual([false, true]);
      expect(as(justified(spaced(text, true), 2.3)), text).toEqual([false, true]);
      expect(as(justified(spaced(text, false), 2.3)), text).toEqual([true, false]);
    }
    // No pair but those.
    expect(as(spaced("Ab Cd", true))).toEqual([true, true]);
    // Another font than the layout's.
    const own = spaced("AVATAR TAV", true);
    expect(as({ ...own, glyphs: own.glyphs.map((g) => ({ ...g, x: g.x * 1.2 })) })).toEqual([false, false]);
  });
  it("is told from the first letter in text from right to left", () => {
    for (const text of ["של תל אביב", "שלום"]) {
      expect(as(turned(text, false)), text).toEqual([true, false]);
      expect(as(turned(text, true)), text).toEqual([false, true]);
    }
    // Joined letters: the first one is measured in the form it has before another.
    expect(as(turned("سلام", true, 6))).toEqual([false, true]);
  });
  it("tells nothing without a pair, of one letter, and of a font the layout does not have", () => {
    expect(as(run("plain", true))).toEqual([true, true]);
    expect(as(run("A", true))).toEqual([null, null]);
    const own = turned("سلام عليكم", false);
    expect(as({ ...own, glyphs: own.glyphs.map((g) => ({ ...g, x: g.x * 2 })) })).toEqual([false, false]);
  });
});

describe("the measure of a page", () => {
  it("does not kern where the layout did not, nor where nothing tells", () => {
    expect(pageMeasure(() => [], width)("AVATAR", FONT(400))).toBe(60);
    expect(pageMeasure(() => [page(run("AVATAR", false))], width)("LTAV", FONT(400))).toBe(40);
    expect(pageMeasure(() => [page(run("plain", true))], width)("LTAV", FONT(400))).toBe(40);
  });
  it("kerns where the layout did, a font the pages do not have as well", () => {
    const m = pageMeasure(() => [page(run("AVATAR", true))], width);
    expect(m("LTAV", FONT(400))).toBe(34);
    expect(m("LTAV", FONT(700, 24))).toBe(34);
  });
  it("kerns where the layout did in a font with pairs with the space", () => {
    expect(pageMeasure(() => [page(spaced("AVATAR TAV", true))], width)("LTAV", FONT(400))).toBe(34);
  });
  it("tells runs of one line apart, each by its font", () => {
    const m = pageMeasure(() => [page(spaced("VÀ ĐI TAV", true, ), spaced("TỪ ĐÓ", false))], width);
    expect(m.kerned!(FONT(400), "LTAV")).toBe(false);
    const two = pageMeasure(() => [page(spaced("VÀ ĐI TAV", true), { ...spaced("TỪ ĐÓ", false), font: 1 })], width);
    expect([FONT(400), FONT(700)].map((f) => two.kerned!(f, "LTAV"))).toEqual([true, false]);
  });
  it("tells a kerned heading from the text below it", () => {
    const m = pageMeasure(() => [page(run("AVATAR", true, { font: 1, size: 24 }), run("AVA", false), run("TAV", false))], width);
    expect([FONT(700, 24), FONT(400), `italic ${FONT(400)}`].map((f) => m.kerned!(f, "LTAV"))).toEqual([true, false, false]);
  });
  it("measures both ways in turn, where a text has one width for one list of fonts, as in WebKit", () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue("WebKit");
    const known = new Map<string, number>();
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(function (this: HTMLCanvasElement) {
      const kern = (this.style as unknown as { fontKerning: string }).fontKerning !== "none";
      const ctx = {
        font: "",
        measureText(text: string) {
          const key = `${ctx.font} ${text}`;
          if (!known.has(key)) known.set(key, width(text, "", kern));
          return { width: known.get(key)! };
        },
      };
      return ctx as never;
    });
    const seen = [false, true, false, true].map((kern) => widthIn("AVATAR", FONT(400), kern));
    vi.restoreAllMocks();
    expect(seen).toEqual([60, 50, 60, 50]);
  });
  it("judges a run once, on the next page as well, and again when a font has come", () => {
    const seen = vi.fn(width);
    const read = () => pageMeasure(() => [page(run("TATA LAVA", true, { size: 31 }))], seen).kerned!(FONT(400, 31), "LTAV");
    expect(read()).toBe(true);
    const n = seen.mock.calls.length;
    expect(n).toBeGreaterThan(0);
    expect(read()).toBe(true);
    expect(seen).toHaveBeenCalledTimes(n);
    for (const fn of loaded) fn();
    expect(read()).toBe(true);
    expect(seen.mock.calls.length).toBe(2 * n);
  });
  it("follows the pages that are there now", () => {
    let lists = [page(run("AVATAR", true))];
    const m = pageMeasure(() => lists, width);
    expect(m("AV", FONT(400))).toBe(18);
    lists = [page(run("AVATAR", false))];
    expect(m("AV", FONT(400))).toBe(20);
  });
});

describe("the painter and typed letters", () => {
  const AR = "سلام عليكم";
  /** As the layout has letters its font lacks: each as wide as the other. */
  const lacking = (text: string): Run => ({ ...run(text, false), glyphs: Array.from(text, (_, i) => ({ id: 0, x: (text.length - 1 - i) * 7.5, y: 0 })) });
  it.each([
    ["Hebrew, not kerned", [turned("של תל אביב", false)], "שלום", false],
    ["Hebrew, kerned", [turned("של תל אביב", true)], "שלום", true],
    ["Arabic the layout has no letters for", [lacking(AR)], "نور", true],
    ["the same below text that is not kerned", [run("AVATAR", false), lacking(AR)], "نور", true],
    ["Arabic, not kerned", [turned(AR, false)], "نور", false],
    ["Latin beside Arabic", [run("AVATAR", false), lacking(AR)], "LTAV", false],
    ["both in one run", [run("AVATAR", false), lacking(`AVA ${AR} TAV`)], `LT ${AR}`, true],
    ["Latin in a font that is not there", [{ ...run("AVATAR", false), glyphs: run("AVATAR", false).glyphs.map((g) => ({ ...g, x: g.x * 1.2 })) }], "LTAV", false],
  ] as [string, Run[], string, boolean][])("go the same way: %s", (_, runs, text, kern) => {
    const list = page(...runs);
    expect(runKerning(list, width)(runs[text === "LTAV" ? 0 : runs.length - 1])).toBe(kern);
    expect(pageMeasure(() => [list], width).kerned!(FONT(400), text)).toBe(kern);
  });
  it("each run of a line as it was laid out", () => {
    const runs = [run("AVATAR", true), run("AVATAR", false), turned("של תל אביב", true), lacking(AR)];
    expect(runs.map(runKerning(page(...runs), width))).toEqual([true, false, true, true]);
  });
});

describe("typed letters", () => {
  it.each([[false, 60], [true, 50]])("get the width they are laid out with, kerned: %s", (kern, wide) => {
    const m = pageMeasure(() => [page(run("LTAV", kern))], width);
    const look = { font: FONT(400), size: 11, color: 0xff, shift: 0, caps: false, spacing: 0 };
    let rows: TypedRows = { text: "", rows: [{ home: 0, from: 0, letters: [], seen: [], left: 0, look, top: 0, bottom: 0, baseline: 0, ascent: 0, descent: 0, wraps: false, label: [], runs: null }] };
    for (const n of [1, 2, 3, 4, 5, 6]) rows = typedInto(rows, "AVATAR".slice(0, n), n, m);
    const { letters } = rows.rows[0];
    expect(letters[5].x + letters[5].w).toBeCloseTo(wide, 5);
    expect(piecesOf(rows.rows[0], null, m).map((p) => p.text)).toEqual(["AVATAR"]);
  });

  it("are drawn as they are measured", () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    const piece = { text: "AV", x: 0, y: 0, font: FONT(400), color: "#000", spacing: 0, comp: false };
    const patch = { texts: [[piece, { ...piece, kern: true }]], bars: [], covers: [], clip: null, reflow: [], rows: () => [] };
    const w = mount(WordPageCanvas, { props: { page: 0, list: null, widthPt: 595, heightPt: 842, scale: 1, dpr: 1, marks: [], patch } });
    expect(w.findAll("tspan").map((t) => (t.element as unknown as { style: { fontKerning?: string } }).style.fontKerning)).toEqual(["none", "normal"]);
    w.unmount();
  });
});
