// A cell's editor text: formula, number (editor text when the tile has one), bool, text, error.
import { describe, expect, it } from "vitest";
import type { CellRef } from "../grid/cellSource.js";
import { DEFAULT_STYLE } from "../grid/cellSource.js";
import { editedInput, inputOf } from "./cellInput.js";

const ref = (value: CellRef["cell"]["value"], formula: string | null = null, edit: string | null = null): CellRef => ({
  cell: { row: 0, col: 0, flags: 0, style: 0, value, text: null, formula, color: null, align: "left", fill: null, edit } as CellRef["cell"],
  style: DEFAULT_STYLE,
});

describe("inputOf", () => {
  it("gives the formula with its `=`", () => {
    expect(inputOf(ref({ kind: "number", value: 3 }, "SUM(A1:A2)"))).toBe("=SUM(A1:A2)");
  });

  it("gives a number's editor text when the tile has one, else the raw number", () => {
    expect(inputOf(ref({ kind: "number", value: 45000 }, null, "15/03/2023"))).toBe("15/03/2023");
    expect(inputOf(ref({ kind: "number", value: 0.125 }, null, "12.5%"))).toBe("12.5%");
    expect(inputOf(ref({ kind: "number", value: 1234.5 }))).toBe("1234.5");
  });

  it("gives bools, text and errors as typed; empty and no cell as nothing", () => {
    expect(inputOf(ref({ kind: "bool", value: true }))).toBe("TRUE");
    expect(inputOf(ref({ kind: "bool", value: false }))).toBe("FALSE");
    expect(inputOf(ref({ kind: "text", value: "0123" }))).toBe("0123");
    expect(inputOf(ref({ kind: "error", value: "#DIV/0!" }))).toBe("#DIV/0!");
    expect(inputOf(ref({ kind: "empty" }))).toBe("");
    expect(inputOf(null)).toBe("");
  });
});

describe("editedInput", () => {
  it("keeps the decimal point of a number that is edited, in Vietnamese", () => {
    for (const [opened, typed, written] of [
      ["12.34", "12.345", "12.3450"],
      ["12.3456", "12.345", "12.3450"],
      ["12.3450", "12.345", "12.3450"],
      ["-999.1250", "-999.126", "-999.1260"],
      ["12.3450%", "12.346%", "12.3460%"],
      // The decimal sign of the language put in, and a kept text with it edited again.
      ["12.3450", "12,346", "12,3460"],
      ["12,3460", "12,347", "12,3470"],
    ]) {
      expect(editedInput(typed, opened, "vi")).toBe(written);
      expect(editedInput(typed, opened, "en")).toBe(typed);
    }
  });

  it("leaves everything else as typed", () => {
    // Opened on a whole number, a text, nothing, or a typed text whose point means thousands.
    for (const opened of ["1234", "abc", "", "1.234", "15/03/2023"]) for (const typed of ["12.345", "12,345"]) expect(editedInput(typed, opened, "vi")).toBe(typed);
    for (const typed of ["12.3460", "0.125", "1234.567", "1.234.567", "=A1*1.234", "'1.234", "12"]) expect(editedInput(typed, "12.3450", "vi")).toBe(typed);
  });
});
