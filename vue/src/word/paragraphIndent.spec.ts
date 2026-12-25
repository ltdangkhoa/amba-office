// Paragraph indents and the numbering picker of the Word format bar.
import { describe, expect, it } from "vitest";
import type { DocxRunFormat } from "./types";
import { cmToTwips, indentChange, indentForm, indentValid } from "./paragraphIndent";
import { INDENT_DIALOG, NUMBER_KINDS, patched, wordAction, wordControls } from "./wordFormatAdapter";

const t = (k: string) => k;
const F: DocxRunFormat = {
  font: "Times New Roman",
  size: 13,
  bold: false,
  italic: false,
  underline: false,
  strike: false,
  color: "auto",
  highlight: "none",
  align: "justify",
  line: 1,
  spaceBefore: 0,
  spaceAfter: 0,
  indentLeft: 0,
  indentRight: 0,
  indentFirst: 0,
  style: "Normal",
  list: "none",
  listLevel: null,
  numberKind: null,
  styles: [],
  canBullet: true,
  canNumber: true,
};

describe("paragraph indents (WIL1)", () => {
  it("turns 1.27 cm into Word's 720 twips and back", () => {
    expect(cmToTwips(1.27)).toBe(720);
    expect(indentForm({ ...F, indentLeft: 36, indentFirst: -18 })).toEqual({ left: 1.27, right: 0, special: "hanging", by: 0.64 });
  });

  it("sends only the values the owner changed", () => {
    const start = indentForm(F);
    expect(indentChange(start, { ...start })).toBeNull();
    expect(indentChange(start, { ...start, special: "firstLine", by: 1.27 })).toEqual({ firstLine: 720 });
    expect(indentChange(start, { ...start, special: "hanging", by: 1.27 })).toEqual({ firstLine: -720 });
    expect(indentChange(indentForm({ ...F, indentFirst: 36 }), { ...start, left: 2.54 })).toEqual({ leftIndent: 1440, firstLine: 0 });
  });

  it("refuses values Word does not take", () => {
    expect(indentValid({ left: 0, right: 0, special: "firstLine", by: 1.27 })).toBe(true);
    expect(indentValid({ left: 60, right: 0, special: "none", by: 0 })).toBe(false);
    expect(indentValid({ left: Number.NaN, right: 0, special: "none", by: 0 })).toBe(false);
  });

  it("opens the dialog from the spacing menu and patches the readout at once", () => {
    const spacing = wordControls(F, t as never, "⌘").find((c) => c.id === "spacing");
    expect(spacing && "options" in spacing && spacing.options.some((o) => o.value === INDENT_DIALOG)).toBe(true);
    expect(wordAction("spacing", INDENT_DIALOG, F)).toBeNull();
    expect(patched(F, { firstLine: 720, leftIndent: 1440 })).toMatchObject({ indentFirst: 36, indentLeft: 72 });
  });
});

describe("numbering picker (WIL1)", () => {
  it("offers the five kinds and marks the current one", () => {
    const menu = wordControls({ ...F, list: "number", numberKind: "legal" }, t as never, "⌘").find((c) => c.id === "numberKind");
    expect(menu && "options" in menu ? menu.options.map((o) => [o.value, !!o.active]) : []).toEqual(NUMBER_KINDS.map(([k]) => [k, k === "legal"]));
  });

  it("sets a kind (not a toggle) and ignores unknown values", () => {
    expect(wordAction("numberKind", "letterParen", F)).toEqual({ list: "number", numberKind: "letterParen" });
    expect(wordAction("numberKind", "bogus", F)).toBeNull();
    const on = { ...F, list: "number" as const, numberKind: "decimal" as const };
    expect(patched(on, { list: "number", numberKind: "romanParen" })).toMatchObject({ list: "number", numberKind: "romanParen" });
  });
});
