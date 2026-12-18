// Caret keys in the cell editor's edit mode never leave the cell and never fall
// through to scrolling the grid (cancelled where the browser could not move the caret).
import { describe, expect, it } from "vitest";
import { caretAction, type CaretInput } from "./editorCaret.js";

const at = (value: string, start: number, end = start, extra: Partial<CaretInput> = {}): Omit<CaretInput, "key"> => ({
  value,
  start,
  end,
  shift: false,
  direction: "none",
  multiline: value.includes("\n"),
  ...extra,
});
const act = (key: string, c: Omit<CaretInput, "key">) => caretAction({ key, ...c });

describe("caretAction", () => {
  it("Left/Right: the browser moves the caret; at the text's edge the key is cancelled", () => {
    expect(act("ArrowLeft", at("abc", 2))).toEqual({ kind: "native" });
    expect(act("ArrowRight", at("abc", 2))).toEqual({ kind: "native" });
    expect(act("ArrowLeft", at("abc", 0))).toEqual({ kind: "handled" });
    expect(act("ArrowRight", at("abc", 3))).toEqual({ kind: "handled" });
    // A selection collapses natively, even one touching the edge.
    expect(act("ArrowRight", at("abc", 1, 3))).toEqual({ kind: "native" });
    // Shift extends until the moving end reaches the edge.
    expect(act("ArrowRight", at("abc", 1, 3, { shift: true, direction: "forward" }))).toEqual({ kind: "handled" });
    expect(act("ArrowLeft", at("abc", 1, 3, { shift: true, direction: "forward" }))).toEqual({ kind: "native" });
    expect(act("ArrowLeft", at("abc", 0, 2, { shift: true, direction: "backward" }))).toEqual({ kind: "handled" });
  });

  it("Up/Down on one line go to the start or end and stay in the cell", () => {
    expect(act("ArrowUp", at("Doanh thu", 5))).toEqual({ kind: "handled", select: { start: 0, end: 0, direction: "forward" } });
    expect(act("ArrowDown", at("Doanh thu", 5))).toEqual({ kind: "handled", select: { start: 9, end: 9, direction: "forward" } });
    expect(act("ArrowDown", at("Doanh thu", 5, 5, { shift: true }))).toEqual({ kind: "handled", select: { start: 5, end: 9, direction: "forward" } });
    expect(act("ArrowUp", at("Doanh thu", 5, 5, { shift: true }))).toEqual({ kind: "handled", select: { start: 0, end: 5, direction: "backward" } });
  });

  it("Up/Down on several lines move between them natively, cancelled at the first/last edge", () => {
    expect(act("ArrowUp", at("ab\ncd", 4))).toEqual({ kind: "native" });
    expect(act("ArrowDown", at("ab\ncd", 1))).toEqual({ kind: "native" });
    expect(act("ArrowUp", at("ab\ncd", 0))).toEqual({ kind: "handled" });
    expect(act("ArrowDown", at("ab\ncd", 5))).toEqual({ kind: "handled" });
    // Wrapped text without breaks is multi-line too.
    expect(act("ArrowUp", at("a long wrapped text", 15, 15, { multiline: true }))).toEqual({ kind: "native" });
  });

  it("Home/End go to the ends of the current line, Shift extends", () => {
    expect(act("Home", at("ab\ncd", 4))).toEqual({ kind: "handled", select: { start: 3, end: 3, direction: "forward" } });
    expect(act("End", at("ab\ncd", 3))).toEqual({ kind: "handled", select: { start: 5, end: 5, direction: "forward" } });
    expect(act("End", at("ab\ncd", 0))).toEqual({ kind: "handled", select: { start: 2, end: 2, direction: "forward" } });
    expect(act("Home", at("ab\ncd", 0))).toEqual({ kind: "handled", select: { start: 0, end: 0, direction: "forward" } });
    expect(act("Home", at("\nab", 0))).toEqual({ kind: "handled", select: { start: 0, end: 0, direction: "forward" } });
    expect(act("Home", at("abc", 2, 2, { shift: true }))).toEqual({ kind: "handled", select: { start: 0, end: 2, direction: "backward" } });
    expect(act("End", at("abc", 1, 1, { shift: true }))).toEqual({ kind: "handled", select: { start: 1, end: 3, direction: "forward" } });
  });

  it("PageUp/PageDown never scroll the grid", () => {
    expect(act("PageUp", at("abc", 1))).toEqual({ kind: "handled" });
    expect(act("PageDown", at("abc", 1))).toEqual({ kind: "handled" });
  });
});
