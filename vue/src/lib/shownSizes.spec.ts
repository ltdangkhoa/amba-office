// Font sizes and the width of a dragged column have the person's decimal sign.
import { cellFormatAction, type SpreadsheetCellFormat } from "amba-office-render";
import { describe, expect, it } from "vitest";
import { sheetFormatControls } from "../sheet/sheetFormatControls";
import { slideAction, slideControls } from "../slides/slideFormatAdapter";
import type { SlideFormatReadout } from "../slides/types";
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
});
