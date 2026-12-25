// The lines of a typed text, in the bytes the layout writes: the same numbers as `the_bytes_of_an_answer` in
// `docx_layout/typed_bytes.rs`, and answers written by hand.
import { describe, expect, it } from "vitest";
import type { LaidTextLine } from "amba-office-render";
import { linesBlock, type PieceSpec } from "./lines.testkit";
import { decodeTypedLines, withTurned } from "./typed";

const ascii = (s: string) => [...s].map((c) => c.charCodeAt(0));
const u32 = (...vs: number[]) => vs.flatMap((v) => [...new Uint8Array(new Uint32Array([v]).buffer)]);
const f32 = (...vs: number[]) => vs.flatMap((v) => [...new Uint8Array(new Float32Array([v]).buffer)]);
/** A page of 1 by 1 point with nothing on it. */
const EMPTY = [...ascii("AMBD"), 1, 0, 0, 0, ...f32(1, 1), ...u32(0, 0, 0, 0)];

interface Head {
  flags?: number;
  caret?: [text: number, piece: number, line: number];
  heads?: number[][];
  composing?: number[][];
  pictures?: number[][];
  turned?: number[][];
}
function answer(pieces: PieceSpec[], o: Head = {}): Uint8Array {
  const [heads, composing, pictures, turned] = [o.heads ?? pieces.map((_, i) => [...u32(i, 0), ...f32(18 * i, 18, 468)]), o.composing ?? [], o.pictures ?? [], o.turned ?? []];
  const body = [...f32(40, 20), ...u32(...(o.caret ?? [0, 0, 0])), ...f32(12, 0, 18, 13), ...u32(heads.length, composing.length, pictures.length, turned.length), ...[heads, composing, pictures, turned].flat(2)];
  const lines = linesBlock(pieces);
  return Uint8Array.from([...ascii("AMBT"), 1, 0, o.flags ?? 3, 0, ...u32(12 + body.length), ...body, ...ascii("AMBP"), ...u32(lines.length, EMPTY.length), ...lines, ...EMPTY]);
}
const ONE: PieceSpec[] = [{ paragraph: 0, lines: [{ text: "một" }] }];
const FOUR: PieceSpec[] = [...ONE, ...ONE, { paragraph: 0, lines: [{ text: "a" }, { text: "b" }, { text: "c" }, { text: "abcdefgh", start: 0 }] }];

describe("the lines of a typed text", () => {
  it("are read as the layout writes them", () => {
    const a = decodeTypedLines(
      answer(FOUR, {
        flags: 1,
        caret: [1, 2, 3],
        heads: [0, 1, 2].map((i) => (i === 2 ? [...u32(1, 1), ...f32(1, 2, 4)] : [...u32(0, 0), ...f32(0, 18, 468)])),
        composing: [f32(1, 2, 4, 0.5)],
        pictures: [[...u32(1, 7), ...f32(0.5, 1, 2, 4)]],
        turned: [[...u32(2, 3, 4, 6, 2), ...u32(5), ...f32(6), ...u32(1, 4), ...f32(6), ...u32(0)]],
      }),
    );
    expect(a).toMatchObject({ height: 40, heightBefore: 20, exact: true, caret: { text: 1, piece: 2, line: 3, x: 12, top: 0, bottom: 18, baseline: 13, exact: false } });
    expect(a.parts[2]).toMatchObject({ text: 1, afterBreak: true, top: 1, height: 2, width: 4 });
    expect(a.composing).toEqual([{ x: 1, y: 2, w: 4, h: 0.5 }]);
    expect(a.pictures).toEqual([{ text: 1, offset: 7, rect: { x: 0.5, y: 1, w: 2, h: 4 } }]);
    expect(a.parts[0].lines[0].offsets).toEqual(Uint32Array.of(0, 1, 2, 3));
    expect(a.parts.map((p) => p.leftToRight.map((l) => !!l))).toEqual([[false], [false], [false, false, false, true]]);
    expect(a.drawing).toMatchObject({ width: 1, height: 1, items: [] });
  });

  it("have a head of the words Rust writes in its test", () => {
    // All of it is read; the lines behind it are a stand-in there, with none of the pieces it names.
    const [half, one, two, four] = [0x3f000000, 0x3f800000, 0x40000000, 0x40800000];
    const bytes = [...ascii("AMBT"), 1, 0, 1, 0, ...u32(168, four, two, 1, 2, 3, one, two, four, half, 1, 1, 1, 1, 1, 1, one, two, four, one, two, four, half, 1, 7, half, one, two, four, 2, 3, 4, 6, 2, 5, one, 1, 4, two, 0)];
    expect(bytes).toHaveLength(168);
    const rest = [...ascii("AMBP"), ...u32(10, 3), ...ascii("AMBL"), 1, 0, 0, 0, 0, 0, 1, 2, 3];
    expect(() => decodeTypedLines(Uint8Array.from([...bytes, ...rest]))).toThrow("no such line at byte 168");
  });

  it("throws on anything else", () => {
    const good = answer(ONE);
    const but = (at: number, ...v: number[]) => {
      const b = good.slice();
      b.set(v, at);
      return () => decodeTypedLines(b);
    };
    expect(() => decodeTypedLines(good)).not.toThrow();
    expect(but(0, 0)).toThrow("another format");
    expect(but(4, 2)).toThrow("another version");
    expect(but(6, 4)).toThrow("cut");
    expect(but(8, 255, 255)).toThrow("cut");
    expect(but(12, ...f32(NaN))).toThrow("not a finite number");
    // Counts that the bytes do not hold, or that leave some over.
    expect(but(48, ...u32(1e9))).toThrow("cut");
    expect(but(48, ...u32(0))).toThrow("bytes after the end");
    expect(but(24, ...u32(1))).toThrow("no such line");
    for (const n of [0, 11, 30, good.length - EMPTY.length - 4]) expect(() => decodeTypedLines(good.slice(0, n)), `${n} bytes`).toThrow();
  });

  it("are read from a part of a larger buffer", () => {
    const good = answer(ONE);
    const larger = new Uint8Array(good.length + 5);
    larger.set(good, 5);
    expect(decodeTypedLines(larger.subarray(5)).parts).toHaveLength(1);
  });
});

describe("text from right to left in a typed line", () => {
  const line = (offsets: number[], xs: number[]) => ({ offsets: Uint32Array.from(offsets), xs: Float32Array.from(xs), gaps: true }) as LaidTextLine;
  const rtl = (offset: number, width: number, rightToLeft = true) => ({ offset, width, rightToLeft });

  it("has the places between its letters from right to left, its ends where the line has them", () => {
    // Three letters after "a", from left to right the last one first.
    const got = withTurned(line([0, 1, 4, 5], [72, 78, 96, 102]), [{ start: 1, end: 4, letters: [rtl(3, 5), rtl(2, 6), rtl(1, 7)] }]);
    expect([...got.line.offsets]).toEqual([0, 1, 2, 3, 4, 5]);
    expect([...got.line.xs]).toEqual([72, 78, 89, 83, 96, 102]);
    expect([...got.leftToRight!.edges].map((i) => got.line.xs[i])).toEqual([72, 78, 83, 89, 96, 102]);
    expect([...got.leftToRight!.letters]).toEqual([0, 3, 2, 1, 4]);
  });

  it("a number in it is read from left to right", () => {
    const got = withTurned(line([0, 4], [72, 96]), [{ start: 0, end: 4, letters: [rtl(2, 6, false), rtl(3, 6, false), rtl(1, 6), rtl(0, 6)] }]);
    expect([...got.line.xs]).toEqual([72, 90, 72, 78, 96]);
    expect([...got.leftToRight!.letters]).toEqual([2, 3, 1, 0]);
  });

  it("a line without it stays as it is", () => {
    const l = line([0, 1], [72, 78]);
    expect(withTurned(l, [])).toEqual({ line: l, leftToRight: null });
  });

  it("throws where the letters and the places do not go together", () => {
    const l = line([0, 3], [72, 90]);
    expect(() => withTurned(l, [{ start: 1, end: 3, letters: [rtl(1, 6), rtl(2, 6)] }])).toThrow("no such place");
    expect(() => withTurned(l, [{ start: 0, end: 3, letters: [rtl(0, 6), rtl(3, 6)] }])).toThrow("out of place");
    expect(() => withTurned(l, [{ start: 0, end: 3, letters: [rtl(0, 6), rtl(1, 6), rtl(1, 6)] }])).toThrow("without a place");
  });
});
