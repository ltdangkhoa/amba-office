// The signs of a person: how typed numbers are read (the table the engine's `numfmt` reads too), and
// that what an editor shows is read back as the same number.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { groupedNumberText, languageOf, NUMBERS_EN_US, NUMBERS_VI_VN, numbersOf, plainNumberText, readTyped, sameNumbers, shortDateOf, type NumberLocale } from "./numberLocale.js";

const table = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../../tests/fixtures/typed_numbers.json"), "utf8")) as {
  signs: Record<string, NumberLocale>;
  columns: string[];
  cases: Array<[string, ...Array<number | null>]>;
};
const places = table.columns.slice(1);

describe("readTyped", () => {
  it.each(places)("reads the shared table with the signs of %s", (place) => {
    const at = table.columns.indexOf(place);
    const read = table.cases.map(([text]) => [text, readTyped(text, table.signs[place])]);
    expect(read).toEqual(table.cases.map((c) => [c[0], c[at]]));
  });

  it.each(places)("every number to three decimals, shown for editing and typed back, with the signs of %s", (place) => {
    const signs = table.signs[place];
    const wrong: string[] = [];
    // All of them up to 20, then around each power of ten.
    for (const from of [0, 99, 999, 1234, 9999, 99999, 999999, 1234567]) {
      for (let k = from * 1000; k < from * 1000 + (from ? 2000 : 20000); k++) {
        for (const n of [k / 1000, -k / 1000]) {
          const text = plainNumberText(n, signs);
          if (readTyped(text, signs) !== (n === 0 ? 0 : n) && !(n === 0 && readTyped(text, signs) === 0)) wrong.push(text);
        }
      }
    }
    expect(wrong).toEqual([]);
  });

  it.each(places)("a grouped number is read back with the signs of %s", (place) => {
    const locale = { language: "en", numbers: table.signs[place] };
    for (const n of [0, 5, 999, 1234, -1234, 12.345, 1234.5, -9876543.125]) expect(readTyped(groupedNumberText(n, locale), table.signs[place])).toBe(n);
  });
});

describe("the signs of a locale", () => {
  it("a language alone has those of Vietnamese or of US English", () => {
    expect(["vi", "vi-VN", "VI_vn"].map(numbersOf)).toEqual([NUMBERS_VI_VN, NUMBERS_VI_VN, NUMBERS_VI_VN]);
    expect(["en", "de-CH", "", "vietnam"].map(numbersOf)).toEqual([NUMBERS_EN_US, NUMBERS_EN_US, NUMBERS_EN_US, NUMBERS_EN_US]);
    expect(numbersOf(undefined)).toEqual(NUMBERS_EN_US);
    expect(languageOf({ language: "en", numbers: NUMBERS_VI_VN })).toBe("en");
  });

  it("a tag alone gives statistics the signs that cells have", () => {
    const shown = ["de", "fr-FR", "en-IN", "en", "vi"].map((tag) => [groupedNumberText(1234567.5, tag), plainNumberText(1234567.5, numbersOf(tag))]);
    const us = ["1,234,567.5", "1234567.5"];
    expect(shown).toEqual([us, us, us, us, ["1.234.567,5", "1234567,5"]]);
  });

  it("signs that cannot be told apart are left out", () => {
    const of = (n: Partial<NumberLocale>) => numbersOf({ language: "en", numbers: { ...NUMBERS_EN_US, ...n } });
    expect(of({ group: "." }).group).toBe("");
    expect(of({ group: null }).group).toBe("");
    expect(of({ group: "x" }).group).toBe("");
    expect(of({ decimal: "٫" }).decimal).toBe(".");
    expect(of({ dateSep: "x" }).dateSep).toBe("/");
    expect(sameNumbers(of({ group: null }), of({ group: "" }))).toBe(true);
    expect(sameNumbers(NUMBERS_EN_US, NUMBERS_VI_VN)).toBe(false);
  });

  it("the short date has their order and separator", () => {
    expect(places.map((p) => shortDateOf(numbersOf({ language: "en", numbers: table.signs[p] })))).toEqual(["m/d/yyyy", "dd/mm/yyyy", "dd.mm.yyyy", "dd/mm/yyyy", "yyyy-mm-dd", "dd/mm/yyyy"]);
  });
});
