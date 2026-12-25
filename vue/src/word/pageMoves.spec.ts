// How the painted page around a paragraph makes room for what is typed in it.
import { describe, expect, it } from "vitest";
import { hideSteps, reflow, stackedBelow } from "./pageMoves";
import { textOnPage } from "./wordLines.testkit";
import { fakePlaced, type PlacedParagraph } from "./word.testkit";

const LINE = 18;
function open(...paras: PlacedParagraph[]) {
  const { layout, lists } = fakePlaced(paras);
  const frags = layout.fragments;
  const pt = textOnPage(layout, lists);
  /** The page when paragraph `p` gets `lines` more. */
  const grown = (p: number, lines: number) => {
    const { y, h } = frags[p].rect;
    return reflow(pt, frags, frags[p], [], y + h, y + h + LINE * lines, LINE * lines);
  };
  return { pt, frags, grown };
}
const moved = (y: number, dy: number, more: object = {}) => ({ kind: "move", y, end: Infinity, bottom: Infinity, dy, x0: null, x1: null, ...more });

describe("the page below a paragraph that gets or loses a line", () => {
  it("moves by it, in the text column of the paragraph only", () => {
    const { grown } = open({ x: 72, y: 72, w: 200, lines: ["abcd"] }, { x: 72, y: 90, w: 200, lines: ["below"] }, { x: 300, y: 72, w: 200, lines: ["right"] });
    expect(grown(0, 0)).toEqual({ steps: [], growth: 0 });
    expect(grown(0, 1).steps).toEqual([moved(90, 18, { x0: 66, x1: 278 })]);
    const one = open({ x: 72, y: 72, w: 468, lines: ["abc", "def"] }, { x: 72, y: 108, w: 468, lines: ["below"] });
    expect(one.grown(0, -1).steps).toEqual([moved(108, -18)]);
  });

  it("a cell with room for the line keeps its row, else the row grows and its borders with it", () => {
    const cell = (h: number) => ({ x: 70.5, y: 70.5, w: 79, h });
    const doc = (h: number) => open({ x: 76, y: 71, w: 68, lines: ["abc"], cell: cell(h) }, { x: 72, y: 170, w: 400, lines: ["after"] });
    expect(doc(60).grown(0, 1)).toEqual({ steps: [], growth: 0 });
    const { steps, growth } = doc(19).grown(0, 1);
    // The text now ends at 107, a point above the border.
    expect(growth).toBeCloseTo(18.5);
    expect(steps).toEqual([
      moved(89.5, growth),
      { kind: "stretch", from: { x: 69, y: 88.5, w: 82, h: 1 }, to: { x: 69, y: 89.5, w: 82, h: growth } },
    ]);
  });

  it("the rest of the cell moves inside it", () => {
    const cell = { x: 70.5, y: 70.5, w: 79, h: 90 };
    const { steps, growth } = open({ x: 76, y: 71, w: 68, lines: ["abc"], cell }, { x: 76, y: 89, w: 68, lines: ["def"], cell }).grown(0, 1);
    expect(growth).toBe(0);
    expect(steps).toEqual([moved(89, 18, { end: 160.5, bottom: 160.5, x0: 70.5, x1: 149.5 })]);
  });

  it("a row sized by the text of a cell that loses a line shrinks; a row of a set height does not", () => {
    // Two cells (72..228, 228..384) from y 100; the left one holds two lines down to the row's bottom.
    const doc = (bottom: number) => {
      const cell = (x0: number, x1: number) => ({ x: x0 + 0.5, y: 100.5, w: x1 - x0 - 1, h: bottom - 101 });
      return open({ x: 77, y: 101, w: 140, lines: ["abc", "def"], cell: cell(72, 228) }, { x: 233, y: 101, w: 140, lines: ["ghi"], cell: cell(228, 384) }, { x: 72, y: bottom + 12, w: 468, lines: ["after"] });
    };
    expect(doc(138).grown(0, -1)).toEqual({ steps: [moved(137.5, -18)], growth: -18 });
    expect(doc(170).grown(0, -1)).toEqual({ steps: [], growth: 0 });
  });
});

describe("paragraphs a join took in", () => {
  it("the band below them moves up over them, in their text column only", () => {
    const { pt, frags } = open({ x: 72, y: 72, w: 220, lines: ["Trái một", "Trái hai"] }, { x: 320, y: 72, w: 220, lines: ["Phải"] }, { x: 320, y: 90, w: 220, lines: ["Dưới"] });
    expect(hideSteps(pt, frags, [frags[1]])).toEqual([moved(90, -18, { x0: 314, x1: 546 })]);
  });

  it("on a page of one column the whole width moves", () => {
    const { pt, frags } = open({ x: 72, y: 72, w: 468, lines: ["Một"] }, { x: 72, y: 90, w: 468, lines: ["Hai"] });
    expect(hideSteps(pt, frags, [frags[1]])).toMatchObject([{ kind: "move", y: 108, dy: -18, x0: null, x1: null }]);
  });

  it("are drawn with the typed one as far as they stand right below it", () => {
    const cell = { x: 70, y: 107, w: 200, h: 20 };
    const { frags } = open({ x: 72, y: 72, w: 200, lines: ["a"] }, { x: 72, y: 90, w: 200, lines: ["b"] }, { x: 72, y: 108, w: 190, lines: ["c"], cell }, { x: 72, y: 130, w: 200, lines: ["d"] }, { x: 300, y: 148, w: 200, lines: ["e"] });
    const [own, b, c, d, e] = frags;
    expect(stackedBelow(own, [b, c, d])).toEqual([b]);
    expect(stackedBelow(own, [b, d])).toEqual([b, d]);
    expect(stackedBelow(own, [e])).toEqual([]);
  });
});
