// Places under a point, the caret's bar and the boxes of a selection, on pages written by hand. The
// numbers are those of the caret model in Rust for the same pages.
import { describe, expect, it } from "vitest";
import { caretBar, hit, selectionRects, type TextPlace } from "./lines";
import { CHAR, document, LEFT, LINE, mid, rect, short, TOP, type LineSpec, type PieceSpec } from "./lines.testkit";

const plain = (...texts: string[]): PieceSpec[] => texts.map((text, n) => ({ paragraph: n, rect: rect(LEFT, TOP + LINE * n, 468, LINE), lines: [{ text }] }));
const COLUMNS = [72, 228, 384, 540];
const cell = (paragraph: number, c: number, [top, bottom]: [number, number], ...lines: string[]): PieceSpec => ({
  paragraph,
  rect: rect(COLUMNS[c] + 5, top + 1, 146, LINE * lines.length),
  cell: rect(COLUMNS[c] + 0.5, top + 0.5, 155, bottom - top - 1),
  lines: lines.map((text) => ({ text })),
});
const ROW: [number, number] = [120, 158];

describe("a click", () => {
  it("lands on the nearest border of the nearest line", () => {
    const pages = document(plain("Doanh thu", "tăng"));
    const at = (x: number, y: number) => short(hit(pages, 0, x, y));
    expect([at(LEFT + 2 * CHAR + 2, mid(0)), at(LEFT + 2 * CHAR + 4, mid(0))]).toEqual([[0, 0, 2], [0, 0, 3]]);
    expect([at(LEFT + 2 * CHAR + 3, mid(0)), at(LEFT + 2 * CHAR, mid(0))]).toEqual([[0, 0, 3], [0, 0, 2]]);
    expect([at(500, mid(1)), at(10, mid(0)), at(LEFT + 1, 700)]).toEqual([[0, 1, 4], [0, 0, 0], [0, 1, 0]]);
    const place = hit(pages, 0, LEFT + 3 * CHAR, mid(0)) as TextPlace;
    // As high as the text, not as the line.
    expect(caretBar(pages, place)).toEqual({ x: LEFT + 3 * CHAR, y: TOP + 3, w: 0, h: 13 });
  });

  it("past the end of a line that wraps stays on that line", () => {
    const pages = document([{ paragraph: 0, lines: [{ text: "một " }, { text: "hai" }] }]);
    expect(hit(pages, 0, 500, mid(0))).toEqual({ page: 0, piece: 0, line: 0, index: 4, paragraph: 0, offset: 4, start: 0, side: "before" });
    expect(hit(pages, 0, 0, mid(1))).toEqual({ page: 0, piece: 0, line: 1, index: 0, paragraph: 0, offset: 4, start: 4, side: "after" });
  });

  it("asks for the page, or for nothing where no text is", () => {
    const pages = document(null, []);
    expect([hit(pages, 0, 80, 80), hit(pages, 1, 80, 80), hit(pages, 2, 80, 80)]).toEqual([{ ask: "page", page: 0 }, null, { ask: "page", page: 2 }]);
  });

  it("lands in the cell it is in", () => {
    const pages = document([cell(4, 0, ROW, "Doanh thu bán hàng ", "và dịch vụ"), cell(5, 1, ROW, "1.250.000"), cell(6, 2, ROW, "")]);
    const at = (x: number, y: number) => short(hit(pages, 0, x, y));
    expect([at(77 + 3 * CHAR, 148), at(233 + 3 * CHAR, 130), at(300, 150), at(229, 157), at(500, 150)]).toEqual([[0, 4, 22], [0, 5, 3], [0, 5, 9], [0, 5, 0], [0, 6, 0]]);
  });

  it("goes into the text box it is in, never onto a line the box cuts off", () => {
    const box: PieceSpec = { paragraph: 90, kind: 3, id: 1, rect: rect(200, 80, 100, 54), clip: rect(195, 75, 110, 40), lines: [{ text: "trong " }, { text: "hộp " }, { text: "khuất" }] };
    const pages = document([{ paragraph: 0, lines: [{ text: "dòng một " }, { text: "dòng hai " }, { text: "dòng ba " }] }, box]);
    expect([short(hit(pages, 0, 201, 85)), short(hit(pages, 0, 201, 114)), short(hit(pages, 0, 150, 80))]).toEqual([[0, 90, 0], [0, 90, 6], [0, 0, 9]]);
    const [a, b] = [hit(pages, 0, 201, 85), { page: 0, piece: 1, line: 2, index: 5, paragraph: 90, offset: 15, side: "after" }] as TextPlace[];
    // Only what the box shows is covered.
    const boxes = selectionRects(pages, pages.held[0]!.pieces[1].story, a, b, 0);
    expect(boxes).toEqual([rect(200, 83, 36, 13), rect(200, 101, 24, 13)]);
  });

  it("means the headers and footers only while they are edited", () => {
    const pages = document([{ paragraph: 0, rect: rect(72, 90, 468, 18), lines: [{ text: "body" }] }, { paragraph: 100, kind: 1, lines: [{ text: "Hhead" }] }]);
    expect([short(hit(pages, 0, LEFT, mid(0))), short(hit(pages, 0, LEFT, mid(1), true))]).toEqual([[0, 0, 0], [0, 100, 0]]);
  });

  it("asks inside text whose places the layout does not know", () => {
    const pages = document([{ paragraph: 0, lines: [{ text: "a xxxx b", places: [[0, 72], [1, 78], [2, 84], [6, 108], [7, 114], [8, 120]], unknown: [2] }] }]);
    expect([85, 107].map((x) => hit(pages, 0, x, mid(0)))).toEqual([{ ask: "hit" }, { ask: "hit" }]);
    expect([80, 108, 500].map((x) => short(hit(pages, 0, x, mid(0))))).toEqual([[0, 0, 1], [0, 0, 6], [0, 0, 8]]);
  });
});

/** "a שלום b" */
const TURNED: LineSpec = { text: "a שלום b", gaps: true, places: [[0, 72], [1, 78], [2, 84], [6, 108], [7, 114], [8, 120]], runs: [[2, [1, 1, 1], [[6, 3, 3], [6, 2, 2], [6, 1, 1], [6, 0, 4]]]] };

describe("text from right to left", () => {
  const pages = document([{ paragraph: 0, lines: [TURNED] }]);
  const story = pages.held[0]!.pieces[0].story;
  const at = (index: number): TextPlace => ({ page: 0, piece: 0, line: 0, index, paragraph: 0, offset: index, start: 0, side: "after" });

  it("has its offsets fall from left to right", () => {
    const offsets = [72, 84, 86, 88, 90, 96, 102, 104, 106, 108, 120].map((x) => (hit(pages, 0, x, mid(0)) as TextPlace).offset);
    expect(offsets).toEqual([0, 2, 2, 5, 5, 4, 3, 3, 6, 6, 8]);
    for (const [i, x] of [[2, 84], [3, 102], [4, 96], [5, 90], [6, 108]]) expect(caretBar(pages, at(i))).toMatchObject({ x });
  });

  it("is selected letter by letter", () => {
    const xs = (a: number, b: number) => (selectionRects(pages, story, at(a), at(b), 0) as { x: number; w: number }[]).map((r) => [r.x, r.w]);
    // The first letters stand at the right.
    expect([xs(2, 4), xs(4, 2), xs(3, 5), xs(2, 6), xs(4, 4)]).toEqual([[[96, 12]], [[96, 12]], [[90, 12]], [[84, 24]], []]);
    // With the text before it, two parts.
    expect([xs(0, 3), xs(5, 8), xs(0, 8)]).toEqual([[[72, 12], [102, 6]], [[84, 6], [108, 12]], [[72, 48]]]);
  });
});

describe("the boxes of a selection", () => {
  it("cover each line with characters, in either order, without the pages between", () => {
    const three = (n: number): PieceSpec[] => [
      { paragraph: n, lines: [{ text: "một " }, { text: "hai" }] },
      { paragraph: n + 1, rect: rect(LEFT, TOP + 2 * LINE, 468, LINE), lines: [{ text: "" }] },
      { paragraph: n + 2, rect: rect(LEFT, TOP + 3 * LINE, 468, LINE), lines: [{ text: "ba" }] },
    ];
    const pages = document(three(0), null, three(6));
    const { story } = pages.held[0]!.pieces[0];
    const from = hit(pages, 0, LEFT + 2 * CHAR, mid(0)) as TextPlace;
    const to = hit(pages, 2, LEFT + CHAR, mid(3)) as TextPlace;
    const boxes = (page: number, pair = [from, to]) => selectionRects(pages, story, pair[0], pair[1], page);
    const line = (n: number, a: number, b: number) => rect(LEFT + a * CHAR, TOP + n * LINE + 3, (b - a) * CHAR, 13);
    expect(boxes(0)).toEqual([line(0, 2, 4), line(1, 0, 3), line(3, 0, 2)]);
    expect(boxes(2)).toEqual([line(0, 0, 4), line(1, 0, 3), line(3, 0, 1)]);
    expect([boxes(0, [to, from]), boxes(2, [to, from]), boxes(1)]).toEqual([boxes(0), boxes(2), { ask: "page", page: 1 }]);
    // The pages with its ends are gone: what is between them is still known.
    const middle = Object.assign((page: number) => (page === 1 ? document(null, three(3)).held[1] : null));
    expect(selectionRects(middle, story, from, to, 1)).toHaveLength(3);
    // Nothing of a line that ends where the selection starts, on the line above or below.
    const end = hit(pages, 0, 500, mid(0)) as TextPlace;
    const start = hit(pages, 0, 0, mid(1)) as TextPlace;
    expect([boxes(0, [end, start]), boxes(0, [start, end])]).toEqual([[], []]);
  });

  it("follow the reading order of cells that the end of a page cuts", () => {
    const part = (paragraph: number, c: number, y: number, text: string, start = 0): PieceSpec => ({
      paragraph,
      rect: rect(COLUMNS[c] + 5, y, 140, LINE),
      cell: rect(COLUMNS[c] + 0.5, y - 1, 155, 20),
      lines: [{ text, start, ending: start || text.length < 3 ? "end" : "wrap" }],
    });
    const again: PieceSpec = { ...part(1, 0, 72, "h"), repeated: true };
    // The first cell is read to its end on the second page, then the second one from the first page on.
    const first = [part(1, 0, 700, "h"), part(2, 0, 720, "ab "), part(3, 1, 720, "cd ")];
    const second = [again, part(2, 0, 92, "xy", 3), part(3, 1, 92, "zt", 3), { paragraph: 4, rect: rect(LEFT, 120, 468, LINE), lines: [{ text: "sau" }] }];
    const both = document(first, second);
    const place = (page: number, piece: number, index: number): TextPlace => {
      const p = both.held[page]!.pieces[piece];
      return { page, piece, line: 0, index, paragraph: p.paragraph, offset: p.lines[0].offsets[index], start: p.lines[0].start, side: "after" };
    };
    const covered = (pages: ReturnType<typeof document>, a: TextPlace, b: TextPlace, page: number) => {
      const boxes = selectionRects(pages, "0 0", a, b, page);
      return "ask" in boxes ? boxes : boxes.map((r) => [r.x, r.y - 3, r.w / CHAR]);
    };
    const [A, B] = [COLUMNS[0] + 5, COLUMNS[1] + 5];
    const cases: [TextPlace, TextPlace, number[][], number[][]][] = [
      // From the first cell to its rest: nothing of the second one.
      [place(0, 1, 1), place(1, 1, 1), [[A + CHAR, 720, 2]], [[A, 92, 1]]],
      // From the rest of the first cell to the second cell on the page before.
      [place(1, 1, 1), place(0, 2, 2), [[B, 720, 2]], [[A + CHAR, 92, 1]]],
      // Out of the table, past the header row that is drawn again.
      [place(0, 0, 0), place(1, 3, 3), [[A, 700, 1], [A, 720, 3], [B, 720, 3]], [[A, 92, 2], [B, 92, 2], [LEFT, 120, 3]]],
    ];
    const onlyFirst = document(first, null);
    const onlySecond = document(null, second);
    for (const [a, b, up, down] of cases) {
      for (const [x, y] of [[a, b], [b, a]]) {
        expect([covered(both, x, y, 0), covered(both, x, y, 1)]).toEqual([up, down]);
        // The same with the page of the other end not loaded.
        expect([covered(onlyFirst, x, y, 0), covered(onlySecond, x, y, 1)]).toEqual([up, down]);
        expect([covered(onlyFirst, x, y, 1), covered(onlySecond, x, y, 0)]).toEqual([{ ask: "page", page: 1 }, { ask: "page", page: 0 }]);
      }
    }
  });

  it("stay in the text box they start in, and leave it out of the text around it", () => {
    const body: PieceSpec = { paragraph: 0, lines: [{ text: "một " }, { text: "hai " }, { text: "ba" }] };
    const box: PieceSpec = { paragraph: 1, kind: 3, id: 1, rect: rect(200, 80, 100, 36), clip: rect(195, 75, 110, 60), lines: [{ text: "trong " }, { text: "hộp" }] };
    // The same number in a box of the next page: another text.
    const pages = document([body, box], [{ ...box }]);
    const [text, inBox] = pages.held[0]!.pieces.map((p) => p.story);
    const place = (piece: number, line: number, index: number, offset: number): TextPlace => ({ page: 0, piece, line, index, paragraph: piece, offset, start: offset - index, side: "after" });
    const [a, b] = [place(1, 0, 2, 2), place(1, 1, 3, 9)];
    const boxes = [rect(212, 83, 24, 13), rect(200, 101, 18, 13)];
    expect([selectionRects(pages, inBox, a, b, 0), selectionRects(pages, inBox, b, a, 0)]).toEqual([boxes, boxes]);
    expect(selectionRects(pages, inBox, a, b, 1)).toEqual([]);
    expect(selectionRects(document(null, [{ ...box }]), inBox, a, b, 0)).toEqual({ ask: "page", page: 0 });
    // The document's text around the box, to a paragraph after it.
    expect(selectionRects(pages, text, place(0, 0, 0, 0), { ...place(0, 2, 2, 10), side: "after" }, 0)).toHaveLength(3);
  });

  it("leave out other texts and a header row that is drawn again", () => {
    const again: PieceSpec = { paragraph: 1, repeated: true, lines: [{ text: "đầu" }] };
    const pages = document([{ paragraph: 0, lines: [{ text: "a" }] }, again, { paragraph: 1, kind: 4, lines: [{ text: "note" }] }, { paragraph: 2, rect: rect(LEFT, 90, 468, 18), lines: [{ text: "b" }] }]);
    const place = (piece: number, index: number): TextPlace => ({ page: 0, piece, line: 0, index, paragraph: [0, 1, 1, 2][piece], offset: index, start: 0, side: "after" });
    expect(selectionRects(pages, "0 0", place(0, 0), place(3, 1), 0)).toHaveLength(2);
    expect(selectionRects(pages, "0 0", place(1, 0), place(1, 2), 0)).toHaveLength(1);
  });
});
