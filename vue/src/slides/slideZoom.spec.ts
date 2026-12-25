import { describe, expect, it } from "vitest";
import { nextZoom } from "./slideZoom";

describe("slide zoom steps (P-C5)", () => {
  it("steps up through the fixed sizes and stops at 200 %", () => {
    expect(nextZoom(42, 1, 42)).toBe(50);
    expect(nextZoom(100, 1, 42)).toBe(110);
    expect(nextZoom(200, 1, 42)).toBe(200);
  });

  it("steps down to fit when fit is below the 50 % floor", () => {
    expect(nextZoom(100, -1, 42)).toBe(90);
    expect(nextZoom(67, -1, 42)).toBe(50);
    expect(nextZoom(50, -1, 42)).toBe("fit");
    // At fit already, one more step down stays there (never back up to 50 %).
    expect(nextZoom(42, -1, 42)).toBe("fit");
  });

  it("stops at fit when it sits between two fixed sizes, then goes on down", () => {
    expect(nextZoom(100, -1, 82)).toBe(90);
    expect(nextZoom(90, -1, 82)).toBe("fit");
    expect(nextZoom(82, -1, 82)).toBe(75);
  });

  it("stays at 50 % when fit is not smaller", () => {
    expect(nextZoom(50, -1, 120)).toBe(50);
    expect(nextZoom(75, -1, 75)).toBe(67);
  });
});
