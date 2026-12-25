import { describe, expect, it } from "vitest";
import { fontOf, useFont } from "./inkPlace";

const style = { fontStyle: "italic", fontWeight: "700", fontSize: "14.67px", fontFamily: '"Liberation Serif", sans-serif' };

describe("the font letters are measured in", () => {
  it("is put together from the parts of a style", () => {
    expect(fontOf({ style })).toBe('italic 700 14.67px "Liberation Serif", sans-serif');
    expect(fontOf({ style: { ...style, fontStyle: "", fontWeight: "" } })).toBe('14.67px "Liberation Serif", sans-serif');
  });
  it("fails where a style has no size or no family", () => {
    expect(() => fontOf({ style: { ...style, fontSize: "" } })).toThrow("no size");
    expect(() => fontOf({ style: { ...style, fontFamily: "" } })).toThrow("no font family");
  });
  it("fails where a canvas keeps the font it had", () => {
    const ctx = { font: "10px sans-serif" };
    useFont(ctx, "12px serif");
    expect(ctx.font).toBe("12px serif");
    const deaf = Object.defineProperty({ font: "" }, "font", { get: () => "10px sans-serif", set: () => {} });
    expect(() => useFont(deaf, "12px serif")).toThrow("did not take");
    expect(() => useFont(ctx, "")).toThrow("no size");
  });
});
