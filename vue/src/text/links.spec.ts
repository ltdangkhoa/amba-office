// The bytes of a page's links: the format's own example, right-to-left text, and what is refused.
import { TextLinesError } from "amba-office-render";
import { describe, expect, it } from "vitest";
import { decodeLinkedPage } from "./links";
import { document, linksBlock, pageBytes, type LineSpec, type PieceSpec } from "./lines.testkit";

const hex = (s: string) => s.trim().split(/\s+/).map((b) => parseInt(b, 16));
const one = (line: LineSpec): PieceSpec[] => [{ paragraph: 0, lines: [line] }];
const HI: PieceSpec[] = [{ paragraph: 0, lines: [{ text: "Hi ", marks: [[0, 6], [2, 13]] }, { text: "it", marks: [[0, 6], [2, 5]] }] }];
const EXAMPLE = hex(`41 4D 42 4B 01 00 00 00 24 00 00 00 07 00 00 00 00 00 00 00 02 76 31
  01 00 02  44 02 02 06 2D  11 05 02 06 25`);
/** "שלום": four letters. */
export const WORD: LineSpec = { text: "שלום", gaps: true, places: [[0, 72], [4, 96]], runs: [[0, [1, 1, 1], [[6, 3, 3], [6, 2, 2], [6, 1, 1], [6, 0, 4]]]] };

describe("decodeLinkedPage", () => {
  it("reads the example of the format", () => {
    expect(linksBlock({}, HI)).toEqual(EXAMPLE);
    const { linked, page } = decodeLinkedPage(pageBytes({}, HI, EXAMPLE));
    expect([linked.generation, linked.fileVersion, linked.page, [...page]]).toEqual([7, "v1", 0, [1, 2, 3]]);
    const [first, second] = linked.pieces[0].links;
    const line = (n: number) => ({ page: 0, piece: 0, line: n, from: -Infinity });
    expect(first).toEqual({ up: [], down: [line(1)], previous: null, next: line(1), joinsPrevious: false, joinsNext: true, breaks: false, marks: Uint8Array.of(6, 0, 13, 0), leftToRight: null });
    expect(second).toEqual({ up: [line(0)], down: [], previous: line(0), next: null, joinsPrevious: true, joinsNext: false, breaks: true, marks: Uint8Array.of(6, 0, 5), leftToRight: null });
  });

  it("reads targets on other pages and in a row of cells, and a view in a larger buffer", () => {
    const pieces: PieceSpec[] = Array.from({ length: 7 }, (_, n) => ({ paragraph: n, lines: [{ text: "a" }] }));
    pieces[0].lines[0] = { text: "a", down: [[0, 5, 0], [300, [0, 6, 0]]], previous: [1, 40, 3], next: [4, 0, 0] };
    const block = linksBlock({ page: 2 }, pieces.map((p, n) => (n ? p : { ...p, lines: [{ ...p.lines[0], down: [[2, 5, 0], [300, [2, 6, 0]]] }] })));
    expect(block.join(" ")).toContain(hex("02 00 05 00 00 00 96 43 00 06 00").join(" "));
    const bytes = pageBytes({ page: 2 }, pieces, block);
    const wide = new Uint8Array(bytes.length + 9).fill(255);
    wide.set(bytes, 5);
    const { links } = decodeLinkedPage(wide.subarray(5, 5 + bytes.length)).linked.pieces[0];
    expect(links[0]).toMatchObject({ previous: { page: 1, piece: 40, line: 3 }, next: { page: 4, piece: 0, line: 0 } });
    expect(links[0].down.map((t) => [t.piece, t.from])).toEqual([[5, -Infinity], [6, 300]]);
  });

  it("puts the places inside right-to-left text into the line", () => {
    const block = linksBlock({}, one(WORD));
    expect(block.join(" ")).toContain(hex("01 00 04 01 01 01 80 06 03 03 80 06 02 02 80 06 01 01 80 06 00 04").join(" "));
    const p = document(one(WORD)).held[0]!.pieces[0];
    expect([[...p.lines[0].offsets], [...p.lines[0].xs]]).toEqual([[0, 1, 2, 3, 4], [72, 90, 84, 78, 96]]);
    expect(p.links[0].leftToRight).toEqual({ edges: Uint32Array.of(0, 3, 2, 1, 4), letters: Uint32Array.of(3, 2, 1, 0) });
    // Between other text, a second one right behind the first, and a mark counted over all of them.
    const run = (left: number): [number, number[], [number, number, number][]] => [left, [1], [[6, 1, 1], [6, 0, 2]]];
    const two: LineSpec = { text: "aאבגדb", gaps: true, places: [[0, 72], [1, 78], [3, 90], [5, 102], [6, 108]], runs: [run(1), run(3)], marks: [[5, 4]] };
    const q = document(one(two)).held[0]!.pieces[0];
    expect([[...q.lines[0].offsets], [...q.lines[0].xs]]).toEqual([[0, 1, 2, 3, 4, 5, 6], [72, 78, 84, 90, 96, 102, 108]]);
    expect(q.links[0].leftToRight).toEqual({ edges: Uint32Array.of(0, 1, 2, 3, 4, 5, 6), letters: Uint32Array.of(0, 2, 1, 4, 3, 5) });
    expect([...q.links[0].marks]).toEqual([0, 0, 0, 0, 0, 4, 0]);
  });

  it("keeps the texts of a page apart", () => {
    const lines = [{ text: "a" }];
    const kinds = [{}, { kind: 1 }, { kind: 1, id: 1 }, { kind: 2 }, { kind: 3 }, { kind: 4 }, { kind: 5 }, { repeated: true }];
    const pages = document(kinds.map((k, paragraph) => ({ ...k, paragraph, lines })), [{ kind: 1, paragraph: 1, lines }, { kind: 4, id: 3, paragraph: 5, lines }]);
    const [first, second] = pages.held.map((p) => p!.pieces);
    expect(new Set(first.map((p) => p.story)).size).toBe(7);
    expect([first[7].story === first[0].story, first[7].repeated, first.map((p) => p.band)]).toEqual([true, true, [false, true, true, true, false, false, false, false]]);
    // A header is a text of its own on each page; all footnotes are one text.
    expect([second[0].story === first[1].story, second[1].story === first[5].story]).toEqual([false, true]);
  });

  it("refuses every cut, and what the layout does not write", () => {
    const bytes = pageBytes({}, [...HI, ...one(WORD)]);
    for (let n = 0; n < bytes.length; n++) expect(() => decodeLinkedPage(bytes.subarray(0, n)), `${n} bytes`).toThrow(TextLinesError);
    const size = EXAMPLE.length;
    const wrong = (at: number, value: number) => () => decodeLinkedPage(pageBytes({}, HI, EXAMPLE.map((b, i) => (i === at ? value : b))));
    // Format, version, flags, length, number of pieces, story, number of lines, line flags, a mark behind the end.
    for (const [at, value] of [[0, 0], [4, 2], [6, 1], [8, size - 1], [8, size + 1], [23, 2], [24, 6], [24, 16], [25, 3], [26, 0xc4], [27, 0x22], [26, 0x45], [29, 0x46]]) expect(wrong(at, value), `${at}: ${value}`).toThrow(TextLinesError);
    const bad: LineSpec[] = [
      { text: "a", next: [0, 3, 0] },
      { text: "a", next: [-1, 0, 0] },
      { text: "a", joinsNext: true },
      { text: "a", down: [[0, 0, 0], [30, [0, 0, 0]], [20, [0, 0, 0]]] },
      { text: "a", unknown: [2] },
      { ...WORD, runs: [[0, [1, 1, 2], WORD.runs![0][2]]] },
      { ...WORD, runs: [[0, [1, 1, 1], [[6, 3, 3], [6, 3, 2], [6, 1, 1], [6, 0, 4]]]] },
      { ...WORD, runs: [[0, [1, 1, 1], [[6, 3, 3], [6, 2, 3], [6, 1, 1], [6, 0, 4]]]] },
      { ...WORD, runs: [[1, [1, 1, 1], WORD.runs![0][2]]] },
    ];
    for (const line of bad) expect(() => document(one(line)), JSON.stringify(line)).toThrow(TextLinesError);
  });
});
