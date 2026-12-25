// Sheet tabs, headless: Excel's sheet-name rules, the parsed stand-in and the file's list (newest
// read only, a failed read falls back), the active sheet kept on a visible one, every sheet
// change as one owner write with one undo step (undo reverts and reads the list again, redo runs
// the change again), refusals and read-only, the delete preview, the binary greying, and the
// neighbour and position rules.
import { describe, expect, it, vi } from "vitest";
import type { EditStep } from "./editHistory.js";
import type { SheetOp, SheetTab, SpreadsheetSheetsResult } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import {
  createSheetTabs,
  newSheetName,
  parsedSheetTabs,
  SHEET_NAME_FORBIDDEN,
  SHEET_NAME_MAX,
  sheetNameProblem,
  sheetNeighbourPosition,
  sheetTabsKeyAction,
  type SheetTabsKey,
} from "./sheetTabs.js";

const tab = (name: string, extra: Partial<SheetTab> = {}): SheetTab => ({ name, state: "visible", tabColor: null, chart: false, ...extra });

/** A host that applies sheet ops to its list, with versions, revisions and conflicts. */
function fakeHost(initial: SheetTab[]) {
  let state = initial.map((t) => ({ ...t }));
  let version = 1;
  let snapshots: Record<string, SheetTab[]> = {};
  function applyOps(ops: SheetOp[]): string {
    let active = "";
    for (const op of ops) {
      const at = (n: string) => state.findIndex((t) => t.name === n);
      if (op.kind === "add") {
        active = op.name ?? `Sheet${state.length + 1}`;
        state.splice(op.after ? at(op.after) + 1 : state.length, 0, tab(active));
      } else if (op.kind === "rename") {
        state[at(op.sheet)].name = active = op.to;
      } else if (op.kind === "delete") {
        state.splice(at(op.sheet), 1);
        active = state[0].name;
      } else if (op.kind === "duplicate") {
        active = `${op.sheet} (2)`;
        state.splice(at(op.sheet) + 1, 0, tab(active));
      } else if (op.kind === "move") {
        const [x] = state.splice(at(op.sheet), 1);
        state.splice(op.to, 0, x);
        active = op.sheet;
      } else if (op.kind === "hide") {
        state[at(op.sheet)].state = "hidden";
        active = state.find((t) => t.state === "visible")!.name;
      } else if (op.kind === "unhide") {
        state[at(op.sheet)].state = "visible";
        active = op.sheet;
      } else {
        state[at(op.sheet)].tabColor = op.color;
        active = op.sheet;
      }
    }
    return active;
  }
  const transport = {
    sheetTabs: vi.fn(async () => ({ fileVersion: `v${version}`, sheets: state.map((t) => ({ ...t })), activeTab: 0 })),
    changeSheets: vi.fn(async (ops: SheetOp[], base: string): Promise<SpreadsheetSheetsResult> => {
      if (base !== `v${version}`) throw { kind: "conflict", message: "changed", currentVersion: `v${version}` };
      const before = state.map((t) => ({ ...t }));
      const active = applyOps(ops);
      version++;
      snapshots[`rev${version}`] = before;
      return { fileVersion: `v${version}`, revisionId: `rev${version}`, sheets: state.map((t) => ({ ...t })), active };
    }),
    previewSheetDelete: vi.fn(async (_sheet: string) => ({ refErrors: 2 })),
    revertOwnerEdit: vi.fn(async (rev: string, base: string) => {
      if (base !== `v${version}`) throw { kind: "conflict", message: "changed", currentVersion: `v${version}` };
      state = snapshots[rev];
      snapshots = {};
      version++;
      return { fileVersion: `v${version}`, revisionId: `rev${version}` };
    }),
  };
  return { transport, version: () => version, names: () => state.map((t) => t.name) };
}

function setup(o: { tabs?: SheetTab[]; parsed?: string[]; file?: string; hasFile?: boolean } = {}) {
  const host = fakeHost(o.tabs ?? [tab("Sheet1"), tab("Sheet2"), tab("Sheet3")]);
  const steps: EditStep[] = [];
  const writer: EditWriter & { send: ReturnType<typeof vi.fn> } = {
    // The host's writer: the current version as the base; a refusal resolves null.
    send: vi.fn(async (call: (b: string) => Promise<{ fileVersion: string }>) => {
      try {
        return await call(`v${host.version()}`);
      } catch {
        return null;
      }
    }) as never,
    record: (s) => void steps.push(s),
  };
  const flags = { editable: true, readOnly: false, editing: false, saving: false, hasFile: o.hasFile ?? true };
  let active = 0;
  const notify = vi.fn();
  const parsed = (o.parsed ?? ["Sheet1", "Sheet2", "Sheet3"]).map((name) => ({ name }));
  const tabs = createSheetTabs({
    transport: host.transport,
    writer,
    hasFile: () => flags.hasFile,
    editable: () => flags.editable,
    fileName: () => o.file ?? "desk/Book.xlsx",
    parsed: () => parsed,
    activeSheet: () => active,
    setActiveSheet: (i) => (active = i),
    readOnly: () => flags.readOnly,
    editing: () => flags.editing,
    saving: () => flags.saving,
    notify,
  });
  return { tabs, host, writer, steps, flags, notify, active: () => active, setActive: (i: number) => (active = i) };
}

const undo = (steps: EditStep[]) => steps[steps.length - 1].replay!("before");
const redo = (steps: EditStep[]) => steps[steps.length - 1].replay!("after");

describe("sheetNameProblem (Excel's rules)", () => {
  const others = ["Sheet2", "Báo cáo"];

  it("takes a plain name, and a name with an apostrophe inside", () => {
    expect(sheetNameProblem("Doanh thu", others)).toBeNull();
    expect(sheetNameProblem("a'b", others)).toBeNull();
  });

  it("refuses a blank name", () => {
    expect(sheetNameProblem("", others)).toBe("sheet_name_empty");
    expect(sheetNameProblem("   ", others)).toBe("sheet_name_empty");
  });

  it("takes 31 characters, refuses 32, and counts code points", () => {
    expect(SHEET_NAME_MAX).toBe(31);
    expect(sheetNameProblem("x".repeat(31), others)).toBeNull();
    expect(sheetNameProblem("x".repeat(32), others)).toBe("sheet_name_too_long");
    // An astral character is one character, two UTF-16 units.
    expect(sheetNameProblem("😀".repeat(31), others)).toBeNull();
    expect(sheetNameProblem("😀".repeat(32), others)).toBe("sheet_name_too_long");
  });

  it("counts emoji and combining marks per code point (the xlsx engine's count, not Excel's UTF-16 count)", () => {
    // 31 emoji: 31 code points, 62 UTF-16 units. Excel (UTF-16) would refuse it; this rule takes it.
    const emoji = "📊".repeat(31);
    expect([...emoji].length).toBe(31);
    expect(emoji.length).toBe(62);
    expect(sheetNameProblem(emoji, others)).toBeNull();
    // A family emoji joined by ZWJ is one glyph but 5 code points (8 UTF-16 units).
    const family = "👨‍👩‍👧";
    expect([...family].length).toBe(5);
    expect(sheetNameProblem("x".repeat(26) + family, others)).toBeNull();
    expect(sheetNameProblem("x".repeat(27) + family, others)).toBe("sheet_name_too_long");
    // Decomposed Vietnamese: "ế" as e + U+0302 + U+0301 is one letter, three code points (and three UTF-16 units).
    const decomposed = "e\u0302\u0301";
    expect(sheetNameProblem("x".repeat(28) + decomposed, others)).toBeNull();
    expect(sheetNameProblem("x".repeat(29) + decomposed, others)).toBe("sheet_name_too_long");
    // Precomposed "ế" (U+1EBF) is one code point.
    expect(sheetNameProblem("x".repeat(30) + "\u1ebf", others)).toBeNull();
    // Combining marks count alike in both counts; only astral characters (most emoji) differ.
    expect(("x".repeat(29) + decomposed).length).toBe(32);
  });

  it("refuses each of : \\ / ? * [ ]", () => {
    for (const c of [":", "\\", "/", "?", "*", "[", "]"]) {
      expect(sheetNameProblem(`a${c}b`, others), c).toBe("sheet_name_chars");
      expect(SHEET_NAME_FORBIDDEN.test(c), c).toBe(true);
    }
    for (const c of ["-", "(", ")", "&", "#", "!", ".", "'"]) expect(SHEET_NAME_FORBIDDEN.test(c), c).toBe(false);
  });

  it("refuses a leading or trailing apostrophe", () => {
    expect(sheetNameProblem("'a", others)).toBe("sheet_name_apostrophe");
    expect(sheetNameProblem("a'", others)).toBe("sheet_name_apostrophe");
    expect(sheetNameProblem("'", others)).toBe("sheet_name_apostrophe");
  });

  it("reserves History in any case", () => {
    expect(sheetNameProblem("History", others)).toBe("sheet_name_reserved");
    expect(sheetNameProblem("HISTORY", others)).toBe("sheet_name_reserved");
    expect(sheetNameProblem("History 2", others)).toBeNull();
  });

  it("needs a name unique ignoring case, accented letters included", () => {
    expect(sheetNameProblem("SHEET2", others)).toBe("sheet_name_taken");
    expect(sheetNameProblem("báo cáo", others)).toBe("sheet_name_taken");
    expect(sheetNameProblem("Sheet2", [])).toBeNull();
  });

  it("checks in order: blank, length, characters, apostrophe, reserved, taken", () => {
    expect(sheetNameProblem(`${"x".repeat(32)}:`, others)).toBe("sheet_name_too_long");
    expect(sheetNameProblem("'a:b", others)).toBe("sheet_name_chars");
    expect(sheetNameProblem("history", ["History"])).toBe("sheet_name_reserved");
  });
});

describe("rules", () => {
  it("makes visible, uncoloured grid tabs of parsed sheets", () => {
    expect(parsedSheetTabs([{ name: "A" }, { name: "B" }])).toEqual([tab("A"), tab("B")]);
  });

  it("finds the visible neighbour, skipping hidden sheets", () => {
    const tabs = [tab("A"), tab("B", { state: "hidden" }), tab("C"), tab("D", { state: "veryHidden" })];
    expect(sheetNeighbourPosition(tabs, "A", 1)).toBe(2);
    expect(sheetNeighbourPosition(tabs, "C", -1)).toBe(0);
    expect(sheetNeighbourPosition(tabs, "C", 1)).toBeNull();
    expect(sheetNeighbourPosition(tabs, "A", -1)).toBeNull();
    expect(sheetNeighbourPosition(tabs, "B", 1)).toBeNull();
  });
});

describe("createSheetTabs: the list", () => {
  it("shows the parsed sheets until the file's list has loaded, then the file's", async () => {
    const { tabs, host } = setup({ tabs: [tab("Sheet1"), tab("Sheet2", { tabColor: "00B050" }), tab("Sheet3"), tab("Ẩn", { state: "veryHidden" })] });
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
    expect(tabs.state().fromFile).toBeNull();
    const seen = vi.fn();
    tabs.onChange(seen);
    await tabs.load();
    expect(host.transport.sheetTabs).toHaveBeenCalledTimes(1);
    expect(seen).toHaveBeenCalledTimes(1);
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3", "Ẩn"]);
    expect(tabs.visible().map((t) => t.name)).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
    // A very hidden sheet is neither listed nor offered for unhide (Excel's Unhide dialog).
    expect(tabs.hidden()).toEqual([]);
    expect(tabs.listed().map((t) => t.name)).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
    expect(tabs.usesVeryHidden()).toBe(true);
    expect(tabs.tabs()[1].tabColor).toBe("00B050");
  });

  it("does not read the list without a file or when the file may not be edited (CSV/TSV)", async () => {
    const a = setup({ hasFile: false });
    await a.tabs.load();
    const b = setup();
    b.flags.editable = false;
    await b.tabs.load();
    expect(a.host.transport.sheetTabs).not.toHaveBeenCalled();
    expect(b.host.transport.sheetTabs).not.toHaveBeenCalled();
    expect(b.tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
  });

  it("falls back to the parsed sheets when the read fails", async () => {
    const { tabs, host } = setup({ tabs: [tab("X")] });
    await tabs.load();
    expect(tabs.names()).toEqual(["X"]);
    host.transport.sheetTabs.mockRejectedValueOnce(new Error("unreadable"));
    await tabs.load();
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
  });

  it("keeps only the newest read", async () => {
    const { tabs, host } = setup();
    let first: (v: unknown) => void = () => {};
    host.transport.sheetTabs.mockImplementationOnce(() => new Promise((r) => (first = r as never)));
    const a = tabs.load();
    await tabs.load();
    first({ fileVersion: "v0", sheets: [tab("Stale")], activeTab: 0 });
    await a;
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
  });

  it("keeps the shown sheet by name across a read, and moves off a hidden one to the first visible", async () => {
    const s = setup({ parsed: ["Sheet2", "Sheet3"], tabs: [tab("Sheet1"), tab("Sheet2"), tab("Sheet3")] });
    s.setActive(1); // Sheet3 in the parsed list
    await s.tabs.load();
    expect(s.tabs.activeName()).toBe("Sheet3");
    expect(s.active()).toBe(2);

    const h = setup({ tabs: [tab("Sheet1", { state: "hidden" }), tab("Sheet2"), tab("Sheet3")] });
    await h.tabs.load();
    expect(h.tabs.activeName()).toBe("Sheet2");
  });

  it("names the first sheet when the index is out of range, and selects only known sheets", () => {
    const { tabs, setActive, active } = setup();
    setActive(9);
    expect(tabs.activeName()).toBe("Sheet1");
    setActive(1);
    tabs.select("Nope");
    expect(active()).toBe(1);
    tabs.select("Sheet3");
    expect(active()).toBe(2);
    expect(tabs.position("Sheet3")).toBe(2);
    expect(tabs.position("Nope")).toBe(-1);
  });
});

describe("createSheetTabs: changes", () => {
  it("adds after the active sheet, selects it, notifies, and undo removes it", async () => {
    const { tabs, host, steps, notify, setActive } = setup();
    await tabs.load();
    setActive(1);
    expect(await tabs.add()).toBe(true);
    expect(host.transport.changeSheets).toHaveBeenCalledWith([{ kind: "add", after: "Sheet2" }], "v1");
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet4", "Sheet3"]);
    expect(tabs.activeName()).toBe("Sheet4");
    expect(notify).toHaveBeenCalledWith("sheet_added", undefined);
    expect(steps).toHaveLength(1);
    expect(steps[0]).toMatchObject({ sheet: "Sheet4", cells: [], wide: true });

    expect(await undo(steps)).toBe(true);
    expect(host.transport.revertOwnerEdit).toHaveBeenCalledWith("rev2", "v2");
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
    expect(tabs.activeName()).toBe("Sheet2");
  });

  it("redo runs the change again and the next undo reverts the new revision", async () => {
    const { tabs, host, steps } = setup();
    await tabs.load();
    await tabs.duplicate("Sheet1");
    await undo(steps);
    expect(await redo(steps)).toBe(true);
    expect(host.transport.changeSheets).toHaveBeenCalledTimes(2);
    expect(tabs.names()).toEqual(["Sheet1", "Sheet1 (2)", "Sheet2", "Sheet3"]);
    expect(tabs.activeName()).toBe("Sheet1 (2)");
    await undo(steps);
    expect(host.transport.revertOwnerEdit).toHaveBeenLastCalledWith("rev4", "v4");
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
  });

  it("sends each change with its notice", async () => {
    const { tabs, host, notify } = setup({ tabs: [tab("Sheet1"), tab("Sheet2"), tab("Sheet3"), tab("Gone", { state: "hidden" })] });
    await tabs.load();
    await tabs.rename("Sheet1", "Doanh thu");
    expect(host.transport.changeSheets).toHaveBeenLastCalledWith([{ kind: "rename", sheet: "Sheet1", to: "Doanh thu" }], "v1");
    expect(notify).toHaveBeenLastCalledWith("sheet_renamed", { name: "Doanh thu" });
    expect(tabs.activeName()).toBe("Doanh thu");
    await tabs.move("Doanh thu", 2);
    expect(host.transport.changeSheets).toHaveBeenLastCalledWith([{ kind: "move", sheet: "Doanh thu", to: 2 }], "v2");
    expect(tabs.names()).toEqual(["Sheet2", "Sheet3", "Doanh thu", "Gone"]);
    await tabs.setColor("Sheet2", "FF0000");
    expect(host.transport.changeSheets).toHaveBeenLastCalledWith([{ kind: "tabColor", sheet: "Sheet2", color: "FF0000" }], "v3");
    expect(tabs.tabs()[0].tabColor).toBe("FF0000");
    await tabs.setColor("Sheet2", null);
    expect(tabs.tabs()[0].tabColor).toBeNull();
    await tabs.unhide("Gone");
    expect(notify).toHaveBeenLastCalledWith("sheet_unhidden", { name: "Gone" });
    expect(tabs.activeName()).toBe("Gone");
    await tabs.hide("Gone");
    expect(notify).toHaveBeenLastCalledWith("sheet_hidden", { name: "Gone" });
    expect(tabs.activeName()).toBe("Sheet2");
    await tabs.remove("Sheet3");
    expect(notify).toHaveBeenLastCalledWith("sheet_deleted", { name: "Sheet3" });
    expect(tabs.names()).toEqual(["Sheet2", "Doanh thu", "Gone"]);
    // Move and tab colour have no notice.
    expect(notify.mock.calls.map((c) => c[0])).toEqual(["sheet_renamed", "sheet_unhidden", "sheet_hidden", "sheet_deleted"]);
  });

  it("does nothing for a rename to the same name or a move to the same place", async () => {
    const { tabs, host, steps } = setup();
    await tabs.load();
    expect(await tabs.rename("Sheet1", "Sheet1")).toBe(false);
    expect(await tabs.move("Sheet2", 1)).toBe(false);
    expect(host.transport.changeSheets).not.toHaveBeenCalled();
    expect(steps).toHaveLength(0);
  });

  it("unhide offers and shows hidden sheets only: a very hidden or visible one is refused without a write", async () => {
    const { tabs, host, steps } = setup({ tabs: [tab("Sheet1"), tab("Ẩn", { state: "hidden" }), tab("Macro", { state: "veryHidden" })] });
    await tabs.load();
    expect(tabs.hidden().map((t) => t.name)).toEqual(["Ẩn"]);
    expect(tabs.listed().map((t) => [t.name, t.state])).toEqual([
      ["Sheet1", "visible"],
      ["Ẩn", "hidden"],
    ]);
    expect(await tabs.unhide("Macro")).toBe(false);
    expect(await tabs.unhide("Sheet1")).toBe(false);
    expect(await tabs.unhide("Nope")).toBe(false);
    expect(host.transport.changeSheets).not.toHaveBeenCalled();
    expect(await tabs.unhide("Ẩn")).toBe(true);
    expect(host.transport.changeSheets).toHaveBeenCalledWith([{ kind: "unhide", sheet: "Ẩn" }], "v1");
    expect(steps).toHaveLength(1);
    expect(tabs.usesVeryHidden()).toBe(true);
  });

  it("Shift+F11 inserts a sheet before the active one (Excel), one write and one undo step", async () => {
    const { tabs, host, steps, notify, setActive } = setup();
    await tabs.load();
    setActive(1);
    const k = (over: Partial<SheetTabsKey> = {}): SheetTabsKey => ({ key: "F11", shiftKey: true, altKey: false, ctrlKey: false, metaKey: false, ...over });
    expect(tabs.handleKey(k({ shiftKey: false }))).toBe(false);
    expect(tabs.handleKey(k({ metaKey: true }))).toBe(false);
    expect(tabs.handleKey(k())).toBe(true);
    await vi.waitFor(() => expect(steps).toHaveLength(1));
    expect(host.transport.changeSheets).toHaveBeenCalledWith(
      [
        { kind: "add", after: "Sheet2", name: "Sheet4" },
        { kind: "move", sheet: "Sheet4", to: 1 },
      ],
      "v1",
    );
    expect(tabs.names()).toEqual(["Sheet1", "Sheet4", "Sheet2", "Sheet3"]);
    expect(tabs.activeName()).toBe("Sheet4");
    expect(notify).toHaveBeenCalledWith("sheet_added", undefined);
    expect(await undo(steps)).toBe(true);
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
    expect(tabs.activeName()).toBe("Sheet2");
    // Before the first sheet too.
    expect(await tabs.insertBefore("Sheet1")).toBe(true);
    expect(tabs.names()).toEqual(["Sheet4", "Sheet1", "Sheet2", "Sheet3"]);
    expect(await tabs.insertBefore("Nope")).toBe(false);
  });

  it("Shift+F11 is not taken when the file may not be edited; read-only refuses with the busy notice", async () => {
    const { tabs, host, flags, notify } = setup();
    await tabs.load();
    const k: SheetTabsKey = { key: "F11", shiftKey: true, altKey: false, ctrlKey: false, metaKey: false };
    flags.editable = false;
    expect(tabs.handleKey(k)).toBe(false);
    flags.editable = true;
    flags.readOnly = true;
    expect(tabs.handleKey(k)).toBe(true);
    await vi.waitFor(() => expect(notify).toHaveBeenCalledWith("canvas_edit_busy_notice"));
    expect(host.transport.changeSheets).not.toHaveBeenCalled();
  });

  it("names a new sheet as Excel does and maps only Shift+F11", () => {
    expect(newSheetName(["Sheet1", "Sheet2", "Sheet3"])).toBe("Sheet4");
    expect(newSheetName(["Sheet1", "sheet4", "Data"])).toBe("Sheet5");
    expect(newSheetName([])).toBe("Sheet1");
    const k = (over: Partial<SheetTabsKey>): SheetTabsKey => ({ key: "F11", shiftKey: true, altKey: false, ctrlKey: false, metaKey: false, ...over });
    expect(sheetTabsKeyAction(k({}))).toBe("insertBefore");
    expect(sheetTabsKeyAction(k({ shiftKey: false }))).toBeNull();
    expect(sheetTabsKeyAction(k({ altKey: true }))).toBeNull();
    expect(sheetTabsKeyAction(k({ ctrlKey: true }))).toBeNull();
    expect(sheetTabsKeyAction(k({ key: "F10" }))).toBeNull();
  });

  it("never writes very hidden: hide asks for hidden", async () => {
    const { tabs, host } = setup();
    await tabs.load();
    await tabs.hide("Sheet2");
    expect(JSON.stringify(host.transport.changeSheets.mock.calls)).not.toContain("veryHidden");
    expect(tabs.hidden()[0]).toMatchObject({ name: "Sheet2", state: "hidden" });
  });

  it("refuses while read-only or saving with the busy notice, and silently while typing or not editable", async () => {
    const { tabs, host, flags, notify } = setup();
    await tabs.load();
    flags.readOnly = true;
    expect(tabs.canEdit()).toBe(false);
    expect(await tabs.add()).toBe(false);
    expect(notify).toHaveBeenCalledWith("canvas_edit_busy_notice");
    flags.readOnly = false;
    for (const k of ["editing", "saving", "editable"] as const) {
      const was = flags[k];
      flags[k] = !was;
      expect(tabs.canEdit(), k).toBe(false);
      expect(await tabs.hide("Sheet1"), k).toBe(false);
      flags[k] = was;
    }
    expect(notify.mock.calls).toEqual([["canvas_edit_busy_notice"], ["canvas_edit_busy_notice"]]);
    expect(host.transport.changeSheets).not.toHaveBeenCalled();
    expect(tabs.canEdit()).toBe(true);
  });

  it("reads the list again after a refused change, and records no step", async () => {
    const { tabs, host, steps } = setup();
    await tabs.load();
    host.transport.changeSheets.mockRejectedValueOnce({ kind: "invalid", message: "xls_structure_unsupported: chart" });
    expect(await tabs.duplicate("Sheet1")).toBe(false);
    await Promise.resolve();
    expect(host.transport.sheetTabs).toHaveBeenCalledTimes(2);
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
    expect(steps).toHaveLength(0);
  });

  it("the steps of a rename and a delete name the sheets whose cells are lost, others name none", async () => {
    const { tabs, steps } = setup();
    await tabs.load();
    await tabs.rename("Sheet1", "Sales");
    await tabs.move("Sales", 2);
    await tabs.remove("Sheet2");
    expect(steps.map((s) => s.moves)).toEqual([["Sheet1", "Sales"], undefined, ["Sheet2"]]);
  });

  it("records no step for a change without a revision", async () => {
    const { tabs, host, steps } = setup();
    await tabs.load();
    host.transport.changeSheets.mockResolvedValueOnce({ fileVersion: "v1", revisionId: null, sheets: [tab("Sheet1"), tab("Sheet2"), tab("Sheet3")], active: "Sheet1" });
    expect(await tabs.setColor("Sheet1", null)).toBe(true);
    expect(steps).toHaveLength(0);
  });

  it("an undo whose revert is refused stays unwritten; a redo whose change is refused too", async () => {
    const { tabs, host, steps } = setup();
    await tabs.load();
    await tabs.add();
    host.transport.revertOwnerEdit.mockRejectedValueOnce({ kind: "busy", message: "busy" });
    expect(await undo(steps)).toBe(false);
    expect(tabs.names()).toEqual(["Sheet1", "Sheet4", "Sheet2", "Sheet3"]);
    await undo(steps);
    host.transport.changeSheets.mockRejectedValueOnce({ kind: "busy", message: "busy" });
    expect(await redo(steps)).toBe(false);
    expect(tabs.names()).toEqual(["Sheet1", "Sheet2", "Sheet3"]);
  });

  it("an undo puts back the sheet shown before the change, or the first visible one", async () => {
    const { tabs, steps, setActive } = setup();
    await tabs.load();
    setActive(2);
    await tabs.remove("Sheet3");
    expect(tabs.activeName()).toBe("Sheet1");
    await undo(steps);
    expect(tabs.activeName()).toBe("Sheet3");
  });
});

describe("createSheetTabs: delete preview and binary files", () => {
  it("counts the #REF! a delete leaves, or returns the host's refusal message", async () => {
    const { tabs, host } = setup();
    expect(await tabs.refErrorsIfDeleted("Sheet1")).toEqual({ count: 2 });
    expect(host.transport.previewSheetDelete).toHaveBeenCalledWith("Sheet1");
    host.transport.previewSheetDelete.mockRejectedValueOnce({ kind: "invalid", message: "xls_structure_unsupported: x" });
    expect(await tabs.refErrorsIfDeleted("Sheet1")).toEqual({ refused: "xls_structure_unsupported: x" });
    host.transport.previewSheetDelete.mockRejectedValueOnce("plain");
    expect(await tabs.refErrorsIfDeleted("Sheet1")).toEqual({ refused: "plain" });
  });

  it("counts nothing without a file", async () => {
    const { tabs, host } = setup({ hasFile: false });
    expect(await tabs.refErrorsIfDeleted("Sheet1")).toEqual({ count: 0 });
    expect(host.transport.previewSheetDelete).not.toHaveBeenCalled();
  });

  it("greys out hide/show and tab colour on .xls and .xlsb, nothing on .xlsx", () => {
    expect(setup({ file: "a/Book.xls" }).tabs.off("hide")).toEqual({ key: "binary_off_hide", params: { ext: ".xls" } });
    expect(setup({ file: "a/Book.XLSB" }).tabs.off("color")).toEqual({ key: "binary_off_color", params: { ext: ".xlsb" } });
    expect(setup({ file: "a/Book.xlsx" }).tabs.off("hide")).toBeNull();
  });

  it("neighbourPosition follows the list", async () => {
    const { tabs } = setup({ tabs: [tab("A"), tab("B", { state: "hidden" }), tab("C")] });
    await tabs.load();
    expect(tabs.neighbourPosition("A", 1)).toBe(2);
    expect(tabs.neighbourPosition("C", -1)).toBe(0);
  });
});
