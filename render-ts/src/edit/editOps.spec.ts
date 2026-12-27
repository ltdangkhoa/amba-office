// The edit operations' glue, headless: which key goes where (paste, structure, format, Esc),
// the shortcut labels, the cut rule and the right-click entries, over fake pieces.
import { describe, expect, it } from "vitest";
import { canCut, createEditOps, editOpsKeyAction, editOpsShortcut, formatKeyAction, type EditOpsKey, type EditOpsOptions } from "./editOps.js";

function key(k: string, over: Partial<EditOpsKey> = {}) {
  const e = { key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, prevented: false, ...over, preventDefault: () => (e.prevented = true) };
  return e;
}
const cmd = (k: string, over: Partial<EditOpsKey> = {}) => key(k, { metaKey: true, ...over });

function setup(over: { editable?: boolean; readOnly?: boolean; paste?: boolean; structure?: boolean; format?: boolean; current?: { bold?: boolean; italic?: boolean; underline?: boolean } | null } = {}) {
  const calls: string[] = [];
  const f = { editable: true, readOnly: false, paste: true, structure: true, format: true, current: { bold: true, italic: false } as { bold?: boolean; italic?: boolean; underline?: boolean } | null, ...over };
  const options: EditOpsOptions = {
    paste: {
      handleKey: (e) => (calls.push(`paste.key ${e.key}`), f.paste),
      cancelCut: () => (calls.push("cancelCut"), true),
      paste: (v) => calls.push(`paste ${v}`),
    },
    structure: { handleKey: (e) => (calls.push(`structure.key ${e.key}`), f.structure) },
    format: {
      handleKey: (e) => (calls.push(`format.key ${e.key}`), e.key === "Escape" ? false : f.format),
      run: (id, value) => calls.push(`format.run ${id}${value ? ` ${value}` : ""}`),
      apply: (a) => calls.push(`format.apply ${JSON.stringify(a)}`),
      current: () => f.current,
    },
    editable: () => f.editable,
    readOnly: () => f.readOnly,
  };
  return { ops: createEditOps(options), calls, f };
}

describe("formatKeyAction", () => {
  it("reads Excel's format shortcuts and leaves the grid's own keys alone", () => {
    expect(formatKeyAction(cmd("b"))).toEqual(["bold"]);
    expect(formatKeyAction(cmd("I"))).toEqual(["italic"]);
    expect(formatKeyAction(key("u", { ctrlKey: true }))).toEqual(["underline"]);
    expect(formatKeyAction(cmd("$", { shiftKey: true, code: "Digit4" }))).toEqual(["number", "accounting"]);
    expect(formatKeyAction(cmd("%", { shiftKey: true }))).toEqual(["number", "percent"]);
    expect(formatKeyAction(cmd("4", { shiftKey: true, code: "Digit4" }))).toEqual(["number", "accounting"]);
    expect(formatKeyAction(cmd("!", { shiftKey: true }))).toEqual(["number", "number"]);
    expect(formatKeyAction(cmd("#", { shiftKey: true }))).toEqual(["number", "date"]);
    // ⌘C, ⌘V, ⌘Z, ⌘F, ⌘⇧= and ⌘- stay with the grid.
    for (const k of ["c", "v", "z", "f", "-", "`"]) expect(formatKeyAction(cmd(k))).toBeNull();
    expect(formatKeyAction(cmd("=", { shiftKey: true, code: "Equal" }))).toBeNull();
    expect(formatKeyAction(cmd("v", { shiftKey: true, code: "KeyV" }))).toBeNull();
    expect(formatKeyAction(key("b"))).toBeNull();
    expect(formatKeyAction(cmd("b", { altKey: true }))).toBeNull();
  });
});

describe("editOpsKeyAction", () => {
  it("maps paste, structure, format and Esc; Ctrl and ⌘ alike", () => {
    expect(editOpsKeyAction(cmd("v"))).toEqual({ op: "paste", valuesOnly: false });
    expect(editOpsKeyAction(key("V", { ctrlKey: true, shiftKey: true }))).toEqual({ op: "paste", valuesOnly: true });
    expect(editOpsKeyAction(cmd("=", { shiftKey: true }))).toEqual({ op: "structure", action: "insert" });
    expect(editOpsKeyAction(cmd("+"))).toEqual({ op: "structure", action: "insert" });
    expect(editOpsKeyAction(key("-", { ctrlKey: true }))).toEqual({ op: "structure", action: "delete" });
    expect(editOpsKeyAction(cmd("b"))).toEqual({ op: "format", id: "bold" });
    expect(editOpsKeyAction(cmd("%", { shiftKey: true }))).toEqual({ op: "format", id: "number", preset: "percent" });
    expect(editOpsKeyAction(key("Escape"))).toEqual({ op: "escape" });
  });

  it("leaves other keys alone", () => {
    expect(editOpsKeyAction(key("v"))).toBeNull();
    expect(editOpsKeyAction(cmd("v", { altKey: true }))).toBeNull();
    expect(editOpsKeyAction(cmd("-", { shiftKey: true }))).toBeNull();
    expect(editOpsKeyAction(cmd("-", { altKey: true }))).toBeNull();
    for (const k of ["c", "x", "z", "f", "k", "a"]) expect(editOpsKeyAction(cmd(k))).toBeNull();
    expect(editOpsKeyAction(key("Delete"))).toBeNull();
  });

  it("names each shortcut for a Mac and elsewhere", () => {
    expect(editOpsShortcut({ op: "paste", valuesOnly: true }, true)).toBe("⌘⇧V");
    expect(editOpsShortcut({ op: "paste", valuesOnly: false }, false)).toBe("Ctrl+V");
    expect(editOpsShortcut({ op: "structure", action: "insert" }, false)).toBe("Ctrl+Shift+=");
    expect(editOpsShortcut({ op: "structure", action: "delete" }, true)).toBe("⌘-");
    expect(editOpsShortcut({ op: "format", id: "italic" }, true)).toBe("⌘I");
    expect(editOpsShortcut({ op: "format", id: "number", preset: "date" }, true)).toBe("⌘⇧3");
    expect(editOpsShortcut({ op: "escape" }, true)).toBeNull();
  });

  it("a cut needs an editable, writable grid without an open editor", () => {
    expect(canCut({ editable: true, readOnly: false, editing: false })).toBe(true);
    expect(canCut({ editable: false, readOnly: false, editing: false })).toBe(false);
    expect(canCut({ editable: true, readOnly: true, editing: false })).toBe(false);
    expect(canCut({ editable: true, readOnly: false, editing: true })).toBe(false);
  });
});

describe("createEditOps: keys", () => {
  it("Esc drops the cut mark and the painter and still goes on to the grid", () => {
    const { ops, calls } = setup();
    const e = key("Escape");
    expect(ops.handleKey(e)).toBe(false);
    expect(calls).toEqual(["cancelCut", "format.key Escape"]);
    expect(e.prevented).toBe(false);
  });

  it("a paste key goes to the paste flow only and leaves the default for the paste event", () => {
    const { ops, calls } = setup();
    const e = cmd("v", { shiftKey: true });
    expect(ops.handleKey(e)).toBe(true);
    expect(calls).toEqual(["paste.key v"]);
    expect(e.prevented).toBe(false);
  });

  it("a structure key prevents the default only when it was handled", () => {
    const a = setup();
    const e = cmd("-");
    expect(a.ops.handleKey(e)).toBe(true);
    expect(e.prevented).toBe(true);
    expect(a.calls).toEqual(["structure.key -"]);
    const b = setup({ structure: false });
    const e2 = cmd("-");
    expect(b.ops.handleKey(e2)).toBe(false);
    expect(e2.prevented).toBe(false);
  });

  it("a format key goes to the format bar; refused there, nobody else gets it", () => {
    const a = setup();
    expect(a.ops.handleKey(cmd("b"))).toBe(true);
    expect(a.calls).toEqual(["format.key b"]);
    const b = setup({ format: false });
    expect(b.ops.handleKey(cmd("b"))).toBe(false);
    expect(b.calls).toEqual(["format.key b"]);
  });

  it("other keys reach none of the pieces", () => {
    const { ops, calls } = setup();
    expect(ops.handleKey(cmd("c"))).toBe(false);
    expect(ops.handleKey(key("a"))).toBe(false);
    expect(calls).toEqual([]);
  });
});

describe("createEditOps: menu", () => {
  it("paste, paste values, the host's structure entries, then the format entries", () => {
    const { ops } = setup();
    const items = ops.menu([{ id: "insert-rows-above" }]);
    expect(items.map((i) => i.id)).toEqual([
      "paste",
      "paste-values",
      "insert-rows-above",
      "fmt-general",
      "fmt-number",
      "fmt-accounting",
      "fmt-accounting2",
      "fmt-percent",
      "fmt-currency-vnd",
      "fmt-currency-usd",
      "fmt-date",
      "fmt-text",
      "fmt-bold",
      "fmt-italic",
      "fmt-underline",
      "fmt-merge",
      "fmt-unmerge",
      "fmt-clear",
    ]);
    const paste = ops.menu()[0];
    expect(paste).toMatchObject({ labelKey: "canvas_menu_paste", icon: "mdi:content-paste", disabled: false });
    expect(ops.menu()[1]).toMatchObject({ labelKey: "canvas_menu_paste_values", icon: "mdi:clipboard-arrow-down-outline" });
  });

  it("none when the file is not editable; disabled while read-only", () => {
    expect(setup({ editable: false }).ops.menu()).toEqual([]);
    const ro = setup({ readOnly: true }).ops.menu();
    expect(ro.length).toBeGreaterThan(0);
    expect(ro.every((i) => i.disabled)).toBe(true);
  });

  it("ticks underline from the active cell", () => {
    const underline = (current: { underline?: boolean } | null) => setup({ current }).ops.formatMenu(false).find((i) => i.id === "fmt-underline")?.checked;
    expect([underline({ underline: true }), underline({ underline: false }), underline(null)]).toEqual([true, false, false]);
  });

  it("ticks bold and italic from the active cell", () => {
    const a = setup().ops.formatMenu(false);
    expect(a.find((i) => i.id === "fmt-bold")?.checked).toBe(true);
    expect(a.find((i) => i.id === "fmt-italic")?.checked).toBe(false);
    const b = setup({ current: null }).ops.formatMenu(false);
    expect(b.find((i) => i.id === "fmt-bold")?.checked).toBe(false);
  });

  it("each entry runs its piece", () => {
    const { ops, calls } = setup();
    const byId = (id: string) => ops.menu().find((i) => i.id === id)!;
    for (const id of ["paste", "paste-values", "fmt-general", "fmt-accounting2", "fmt-currency-vnd", "fmt-currency-usd", "fmt-text", "fmt-bold", "fmt-underline", "fmt-merge", "fmt-unmerge", "fmt-clear"]) byId(id).run();
    expect(calls).toEqual([
      "paste false",
      "paste true",
      "format.run number general",
      "format.run number accounting2",
      'format.apply {"kind":"style","style":{"num_format":"#,##0\\\\ \\"₫\\""}}',
      'format.apply {"kind":"style","style":{"num_format":"$#,##0.00"}}',
      "format.run number text",
      "format.run bold",
      "format.run underline",
      'format.apply {"kind":"merge"}',
      'format.apply {"kind":"unmerge"}',
      "format.run clear",
    ]);
  });
});
