import { describe, expect, it } from "vitest";
import { sheetMessages, sheetText } from ".";

describe("the sheet editor's English texts", () => {
  it("has a text for every key, free of any host's name", () => {
    for (const [key, text] of Object.entries(sheetMessages)) {
      expect(text.trim(), key).not.toBe("");
      expect(text, key).not.toMatch(/amba|agent/i);
    }
  });

  it("fills placeholders, keeps unknown ones, and takes a host's text first", () => {
    expect(sheetText("canvas_copied", { count: 3 })).toBe("Copied 3 cells");
    expect(sheetText("canvas_edit_failed", { error: "$& {count}" })).toBe("Not saved: $& {count}");
    expect(sheetText("canvas_copied")).toBe("Copied {count} cells");
    expect(sheetText("canvas_copied", { count: 3 }, { canvas_copied: "{count} kopiert" })).toBe("3 kopiert");
    expect(sheetText("canvas_loading", {}, { canvas_copied: "{count} kopiert" })).toBe(sheetMessages.canvas_loading);
  });
});
