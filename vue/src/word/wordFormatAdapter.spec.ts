// The Word adapter of the shared office format bar (pure functions).
import { describe, expect, it } from "vitest";
import type { DocxRunFormat } from "./types";
import { officeKey } from "../format-bar";
import { formatKeyAction as excelKey } from "amba-office-render";
import { patched, wordAction, wordAround, wordControls } from "./wordFormatAdapter";

const t = (k: string) => k;
const F: DocxRunFormat = {
  font: "Times New Roman",
  size: 13,
  bold: null,
  italic: false,
  underline: true,
  strike: false,
  color: "C00000",
  highlight: "none",
  align: "justify",
  line: 1.5,
  spaceBefore: 0,
  spaceAfter: 6,
  indentLeft: 36,
  style: "Heading1",
  list: "none", listLevel: null,
  styles: [
    { id: "Normal", name: "Normal", builtin: "normal" },
    { id: "Heading1", name: "heading 1", builtin: "heading1" },
    { id: "Caption", name: "caption", builtin: "caption" },
    { id: "TMMuc", name: "TM Mục", builtin: null },
  ],
  canBullet: true,
  canNumber: false,
};

describe("Word format adapter", () => {
  it("draws the readout: shared ids, mixed values blank, built-in style names translated", () => {
    const c = wordControls(F, t as never, "⌘");
    const ids = c.map((x) => x.id);
    for (const id of ["font", "size", "bold", "italic", "underline", "strike", "fontColor", "fill", "align", "spacing", "bullets", "numbering", "indentLess", "indentMore", "style"]) expect(ids).toContain(id);
    for (const id of ["merge", "borders", "number", "cellStyle"]) expect(ids).not.toContain(id);
    const by = (id: string) => c.find((x) => x.id === id)!;
    expect(by("bold")).toMatchObject({ active: false, shortcut: "⌘B" });
    expect(by("underline")).toMatchObject({ active: true });
    expect(by("fontColor")).toMatchObject({ value: "C00000" });
    expect(by("fill")).toMatchObject({ value: null, label: "wfmt_highlight" });
    expect(by("align")).toMatchObject({ icon: "mdi:format-align-justify" });
    expect(by("numbering")).toMatchObject({ disabled: true });
    expect(by("indentLess")).toMatchObject({ disabled: false });
    const style = by("style");
    expect(style.kind === "menu" && style.text).toBe("fmt_style_heading1");
    expect(style.kind === "menu" && style.options.map((o) => [o.label, !!o.active, !!o.groupStart])).toEqual([
      ["fmt_style_normal", false, false],
      ["fmt_style_heading1", true, false],
      ["wfmt_style_caption", false, false],
      ["TM Mục", false, true],
    ]);
    const spacing = by("spacing");
    expect(spacing.kind === "menu" && spacing.options.find((o) => o.active)?.value).toBe("line:1.5");
    expect(spacing.kind === "menu" && spacing.options.map((o) => o.value)).toEqual(["line:1", "line:1.15", "line:1.5", "line:2", "line:2.5", "line:3", "before:12", "after:0", "indent:dialog"]);
    const mixed = wordControls({ ...F, font: null, size: null }, t as never, "⌘");
    expect(mixed.find((x) => x.id === "font")).toMatchObject({ value: "" });
    expect(mixed.find((x) => x.id === "size")).toMatchObject({ value: "" });
    // Not read yet: no font is said that the text may not have.
    const unread = wordControls(null, t as never, "Ctrl+");
    expect(["font", "size"].map((id) => unread.find((x) => x.id === id))).toMatchObject([{ value: "" }, { value: "" }]);
    // A readout from an older host has no style list: the bar still builds (WordMenu.spec flake).
    const noStyles = { ...F, styles: undefined } as unknown as DocxRunFormat;
    expect(() => wordControls(noStyles, t as never, "⌘")).not.toThrow();
  });

  it("turns a pick into one action", () => {
    expect(wordAction("bold", undefined, F)).toEqual({ bold: true });
    expect(wordAction("underline", undefined, F)).toEqual({ underline: false });
    expect(wordAction("size", "12,5", F)).toEqual({ size: 12.5 });
    expect(wordAction("size", "x", F)).toBeNull();
    expect(wordAction("font", "  Arial ", F)).toEqual({ font: "Arial" });
    expect(wordAction("font", `${"a".repeat(63)}😀`, F)).toEqual({ font: "a".repeat(63) });
    expect(wordAction("fontColor", "", F)).toEqual({ color: "auto" });
    expect(wordAction("fill", "FFFF00", F)).toEqual({ highlight: "FFFF00" });
    expect(wordAction("fill", "", F)).toEqual({ highlight: "none" });
    expect(wordAction("align", "center", F)).toEqual({ align: "center" });
    expect(wordAction("spacing", "line:1.15", F)).toEqual({ line: 1.15 });
    expect(wordAction("spacing", "after:0", F)).toEqual({ spaceAfter: 0 });
    expect(wordAction("bullets", undefined, F)).toEqual({ list: "bullet" });
    expect(wordAction("indentLess", undefined, F)).toEqual({ indent: -1 });
    expect(wordAction("style", "TMMuc", F)).toEqual({ style: "TMMuc" });
    expect(wordAction("merge", undefined, F)).toBeNull();
  });

  it("patches the readout at once", () => {
    expect(patched(F, { bold: true })?.bold).toBe(true);
    expect(patched(F, { list: "bullet" })?.list).toBe("bullet");
    expect(patched({ ...F, list: "bullet" }, { list: "bullet" })?.list).toBe("none");
    expect(patched(F, { spaceAfter: 0 })?.spaceAfter).toBe(0);
    expect(patched(null, { bold: true })).toBeNull();
  });

  it("finds the word around a caret, not at its edges", () => {
    expect(wordAround("Tiền và tương", 2)).toEqual([0, 4]);
    expect(wordAround("Tiền và tương", 4)).toBeNull();
    expect(wordAround("Tiền và tương", 0)).toBeNull();
    expect(wordAround("Số 12.345", 5)).toBeNull();
    expect(wordAround("Số 12345", 5)).toEqual([3, 8]);
  });

  it("the B/I/U keys are shared with the spreadsheet", () => {
    const k = (key: string, m: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { key, ...m });
    expect(officeKey(k("b", { metaKey: true }))).toBe("bold");
    expect(officeKey(k("I", { ctrlKey: true }))).toBe("italic");
    expect(officeKey(k("u", { metaKey: true, shiftKey: true }))).toBeNull();
    expect(officeKey(k("b"))).toBeNull();
    expect(excelKey(k("u", { metaKey: true }))).toEqual(["underline"]);
  });
});
