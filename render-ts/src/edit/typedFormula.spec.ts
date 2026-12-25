// The form a typed formula is stored in, by the cases the engine reads too.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { NUMBERS_EN_US, NUMBERS_VI_VN } from "./numberLocale.js";
import { storedFormula } from "./typedFormula.js";

const { cases } = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../../tests/fixtures/typed_formulas.json"), "utf8")) as { cases: [string, string, string][] };

describe("storedFormula", () => {
  it.each(cases)("%s", (typed, comma, point) => {
    expect([storedFormula(typed, NUMBERS_VI_VN), storedFormula(typed, NUMBERS_EN_US)]).toEqual([comma, point]);
    // As the editor shows it: committed again, it is the same formula.
    expect(storedFormula(point, NUMBERS_EN_US)).toBe(point);
    if (!comma.includes(";")) expect(storedFormula(comma, NUMBERS_VI_VN)).toBe(comma);
  });

  it("leaves a text alone", () => {
    expect(storedFormula("a;1,5", NUMBERS_VI_VN)).toBe("a;1,5");
  });
});
