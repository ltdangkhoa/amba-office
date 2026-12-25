import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { decodeTextLines, splitPageWithLines, TextLinesError, type PageLines, type TextLine } from "./textLines.js";

/** Golden bytes and the crate's own reading of them (crate test `docx_layout::tests::lines_codec`).
 * Relative to this file, so that the spec also runs in the public repo. */
const fixture = (name: string) => resolve(import.meta.dirname, "../../tests/fixtures", name);
const BIN = new Uint8Array(readFileSync(fixture("text_lines_v1.bin")));
// The dump has the shortest digits that name an `f32`.
const JSON_DUMP = JSON.parse(readFileSync(fixture("text_lines_v1.json"), "utf8"), (key, v) => (key === "x" ? Math.fround(v) : v));

/** The decoded lines in the shape of the JSON dump. */
const plain = (page: PageLines) => ({
  ...page,
  pieces: page.pieces.map((p) => ({
    ...p,
    lines: p.lines.map(({ offsets, xs, ...l }: TextLine) => ({ ...l, places: Array.from(offsets, (offset, i) => ({ offset, x: xs[i] })) })),
  })),
});

const head = [0x41, 0x4d, 0x42, 0x4c, 1, 0, 0, 0];
const f32 = (v: number) => Array.from(new Uint8Array(new Float32Array([v]).buffer));
const zeros = (n: number) => Array.from({ length: n * 4 }, () => 0);

/** A page with one line: its flags, then `start` and `end - start`, then everything after the heights. */
const page = (flags: number, range: number[], rest: number[]) => new Uint8Array([...head, 0, 1, 7, 0, ...zeros(4), 1, flags, ...range, ...zeros(5), ...rest, 0]);

describe("decodeTextLines", () => {
  it("reads the golden bytes as the crate does", () => {
    const page = decodeTextLines(BIN);
    expect(plain(page)).toEqual(JSON_DUMP);
    // The buffer may start anywhere.
    const moved = new Uint8Array(BIN.length + 3);
    moved.set(BIN, 3);
    expect(plain(decodeTextLines(moved.subarray(3)))).toEqual(JSON_DUMP);
    expect(plain(decodeTextLines(BIN.slice().buffer))).toEqual(JSON_DUMP);
  });

  it("refuses the bytes cut anywhere, and bytes after the end", () => {
    for (let n = 0; n < BIN.length; n++) expect(() => decodeTextLines(BIN.subarray(0, n)), `${n} bytes`).toThrow(TextLinesError);
    expect(() => decodeTextLines(new Uint8Array([...BIN, 0]))).toThrow(/after the end/);
  });

  it("never throws another error or gives a place out of order, whatever byte is wrong", () => {
    for (let at = 0; at < BIN.length; at++) {
      for (const flip of [0x01, 0x80, 0xff]) {
        const bytes = BIN.slice();
        bytes[at] ^= flip;
        let read: PageLines;
        try {
          read = decodeTextLines(bytes);
        } catch (e) {
          expect(e).toBeInstanceOf(TextLinesError);
          continue;
        }
        for (const l of read.pieces.flatMap((p) => p.lines)) {
          expect(l.offsets.length).toBeGreaterThan(0);
          expect(l.offsets[0]).toBeGreaterThanOrEqual(l.start);
          expect(l.offsets[l.offsets.length - 1]).toBeLessThanOrEqual(l.end);
          for (let i = 1; i < l.offsets.length; i++) {
            expect(l.offsets[i]).toBeGreaterThan(l.offsets[i - 1]);
            expect(l.xs[i]).toBeGreaterThanOrEqual(l.xs[i - 1]);
          }
        }
      }
    }
  });

  it("refuses wrong content", () => {
    const refused = (bytes: Uint8Array, why: RegExp) => expect(() => decodeTextLines(bytes)).toThrow(why);
    expect(decodeTextLines(page(16, [0, 2], [2, 0, 0, 2, 0])).pieces[0].lines[0].gaps).toBe(true);
    // Two places, offsets 0 and 1, x 1 pt and 2 pt.
    expect(decodeTextLines(page(8, [0, 1], [2, 0, 0x80, 2, 0x80, 1])).pieces[0].lines[0].xs).toEqual(new Float32Array([1, 2]));
    refused(page(8, [0, 0], [2, 0, 0x80, 2, 0x80, 1]), /offset out of place/);
    refused(page(0, [0, 1], [2, 0, 0x80, 2, 0, 0x80, 1]), /offset out of place/);
    refused(page(8, [0, 1], [0, 0, 0]), /without a place/);
    refused(page(8, [0, 1], [1, 2, 0]), /offset out of place/);
    refused(page(32, [0, 1], [1, 0, 0]), /unknown flags/);
    refused(new Uint8Array([...head, 0, 0, 1]), /after the end/);
    refused(new Uint8Array([...head, 0x80, 0x80, 0x80, 0x80, 0x10]), /too large/);
    refused(new Uint8Array([0x41, 0x4d, 0x42, 0x44, 1, 0, 0, 0, 0, 0]), /another format/);
    refused(new Uint8Array([0x41, 0x4d, 0x42, 0x4c, 2, 0, 0, 0, 0, 0]), /another version/);
    refused(new Uint8Array([...head, 0, 1, 7, 0, ...f32(Number.NaN), ...zeros(3), 0]), /finite/);
  });
});

describe("splitPageWithLines", () => {
  const frame = (lines: number[], page: number[]) => new Uint8Array([0x41, 0x4d, 0x42, 0x50, lines.length, 0, 0, 0, page.length, 0, 0, 0, ...lines, ...page]);

  it("gives both parts", () => {
    const { lines, page } = splitPageWithLines(frame([1, 2], [3, 4, 5]).buffer);
    expect([Array.from(lines), Array.from(page)]).toEqual([[1, 2], [3, 4, 5]]);
  });

  it("refuses a page alone, a cut answer and one that is too long", () => {
    const whole = frame([1, 2], [3, 4, 5]);
    for (let n = 0; n < whole.length; n++) expect(() => splitPageWithLines(whole.subarray(0, n))).toThrow(TextLinesError);
    expect(() => splitPageWithLines(new Uint8Array([...whole, 0]))).toThrow(TextLinesError);
    expect(() => splitPageWithLines(new Uint8Array([0x41, 0x4d, 0x42, 0x44, ...zeros(4)]))).toThrow(/another format/);
  });
});
