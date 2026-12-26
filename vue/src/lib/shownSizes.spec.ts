// Font sizes and the width of a dragged column have the person's decimal sign.
import { cellFormatAction, type SpreadsheetCellFormat } from "amba-office-render";
import { describe, expect, it } from "vitest";
import { sheetFormatControls } from "../sheet/sheetFormatControls";
import { slideAction, slideControls } from "../slides/slideFormatAdapter";
import type { SlideFormatReadout } from "../slides/types";
import { wordAction, wordControls } from "../word/wordFormatAdapter";
import { shownSize, withShownSizes } from "./shownSizes";

const t = (key: string) => key;

describe("sizes with the person's signs", () => {
  it.each([
    [",", "10,5"],
    [".", "10.5"],
  ])("%s", (decimal, shown) => {
    const bars = [sheetFormatControls({ fontSize: 10.5 } as SpreadsheetCellFormat, t, "⌘"), slideControls({ size: 10.5 } as SlideFormatReadout, t, "⌘")];
    for (const bar of bars) {
      const signed = withShownSizes(bar, decimal);
      expect(signed.find((c) => c.id === "size")).toMatchObject({ value: shown });
      // Nothing else changes, a font's name among it.
      expect(signed.filter((c) => c.id !== "size")).toEqual(bar.filter((c) => c.id !== "size"));
    }
    expect(shownSize("8.43", decimal)).toBe(shown.replace("10", "8").replace("5", "43"));
    // What the box shows, typed or picked again, is that size.
    expect(cellFormatAction("size", shown, null)).toEqual({ kind: "style", style: { size: 10.5 } });
    expect(slideAction("size", shown, null)).toEqual({ size: 1050 });
  });

  it.each([
    [",", ["1,0", "1,15", "1,5", "2,0", "2,5", "3,0"]],
    [".", ["1.0", "1.15", "1.5", "2.0", "2.5", "3.0"]],
  ])("the line spacings of a document with %s", (decimal, shown) => {
    const plain = wordControls(null, t, "⌘");
    const menu = (bar: typeof plain) => {
      const c = bar.find((x) => x.id === "spacing");
      return c?.kind === "menu" ? c.options : [];
    };
    const options = menu(withShownSizes(plain, decimal));
    expect(options.slice(0, 6).map((o) => o.label)).toEqual(shown);
    // The other entries keep their words, and every entry does what it did.
    expect(options.slice(6)).toEqual(menu(plain).slice(6));
    expect(options.map((o) => o.value)).toEqual(menu(plain).map((o) => o.value));
    expect(wordAction("spacing", options[1]!.value, null)).toEqual({ line: 1.15 });
  });
});
