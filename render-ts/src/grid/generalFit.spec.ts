// Copy of the AMBA app spec `src/components/spreadsheet/canvas/generalFit.spec.ts` at commit 71782aa38, adapted to
// the package copies (`.js` imports; no formula view, tile client, charts or AMBA marks).
import { describe, expect, it } from "vitest";
import { decimalOf, general, generalFit } from "./generalFit.js";

const chars = (n: number) => (t: string) => t.length <= n;

describe("general", () => {
  it("matches the crate's 11-character rule", () => {
    expect(general(0)).toBe("0");
    expect(general(1234.5)).toBe("1234.5");
    expect(general(-1234.5)).toBe("-1234.5");
    expect(general(123456789012)).toBe("1.23457E+11");
    expect(general(12345678901)).toBe("12345678901");
    expect(general(1 / 3)).toBe("0.333333333");
    expect(general(123.456789012345)).toBe("123.456789");
    expect(general(0.00001)).toBe("0.00001");
    expect(general(0.0000123456789)).toBe("1.23457E-05");
    expect(general(1e-10)).toBe("1E-10");
    expect(general(0.1 + 0.2)).toBe("0.3");
    expect(general(1234.5, ",")).toBe("1234,5");
  });
});

describe("generalFit", () => {
  it("rounds decimals, then goes scientific, then gives up", () => {
    expect(generalFit(28.2119213, ".", chars(8))).toBe("28.21192");
    expect(generalFit(156646.7277, ".", chars(6))).toBe("156647");
    expect(generalFit(0.000123456789, ".", chars(8))).toBe("0.000123");
    expect(generalFit(123456789012, ".", chars(8))).toBe("1.23E+11");
    expect(generalFit(-28.2119213, ".", chars(6))).toBe("-28.21");
    expect(generalFit(9.996, ".", chars(3))).toBe("10");
    expect(generalFit(28.2119213, ".", chars(20))).toBe("28.2119213");
    expect(generalFit(1234567, ".", chars(6))).toBe("1E+06");
    expect(generalFit(1234567, ".", chars(4))).toBeNull();
    expect(generalFit(0.000123456789, ".", chars(5))).toBe("1E-04");
    expect(generalFit(28.2119213, ",", chars(5))).toBe("28,21");
  });

  it("reads the separator from the display text", () => {
    expect(decimalOf("1234,5")).toBe(",");
    expect(decimalOf("1234.5")).toBe(".");
    expect(decimalOf("12345")).toBe(".");
  });
});
