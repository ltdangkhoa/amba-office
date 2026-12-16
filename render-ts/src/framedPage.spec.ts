import { describe, expect, it } from "vitest";
import { FramedPageError, splitFramedPage } from "./framedPage.js";

function frame(json: string, ambd: number[], pad = 0): Uint8Array {
  const j = new TextEncoder().encode(json);
  const out = new Uint8Array(pad + 4 + j.length + ambd.length);
  new DataView(out.buffer).setUint32(pad, j.length, true);
  out.set(j, pad + 4);
  out.set(ambd, pad + 4 + j.length);
  return out.subarray(pad);
}

describe("splitFramedPage", () => {
  it("reads the JSON and returns the AMBD bytes as their own buffer", () => {
    const fonts = [{ family: "Calibri", weight: 700, italic: false, synthetic_bold: true, synthetic_italic: false }];
    const buf = frame(JSON.stringify(fonts), [65, 77, 66, 68, 1, 0]);
    const { meta, ambd } = splitFramedPage<typeof fonts>(buf.slice().buffer);
    expect(meta).toEqual(fonts);
    expect([...new Uint8Array(ambd)]).toEqual([65, 77, 66, 68, 1, 0]);
  });

  it("takes a Uint8Array view at an offset", () => {
    const { meta, ambd } = splitFramedPage(frame(`{"n":1}`, [9], 3));
    expect(meta).toEqual({ n: 1 });
    expect(ambd.byteLength).toBe(1);
  });

  it("refuses a short frame or bad JSON", () => {
    expect(() => splitFramedPage(new Uint8Array([1, 0]))).toThrow(FramedPageError);
    expect(() => splitFramedPage(new Uint8Array([9, 0, 0, 0, 123]))).toThrow(/past the end/);
    expect(() => splitFramedPage(frame("{bad", [1]))).toThrow(/JSON/);
    expect(() => splitFramedPage(new Uint8Array([2, 0, 0, 0, 0xff, 0xfe]))).toThrow(FramedPageError);
  });
});
