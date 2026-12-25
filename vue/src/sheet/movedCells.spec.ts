// What keeps pointing at cells while nothing is written (a cut, the sort dialog, a filter's
// popover, the armed format painter) lets go once this session moves those cells: a row, a column
// or cells inserted or deleted, a sort, and the undo or redo of such a step.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, h, ref, shallowRef } from "vue";
import { rememberCopy, type CellRect, type GridCopy } from "amba-office-render";
import { sheetTableItems, sheetText, useSheetEditor, useSheetFilter, useSheetFormat, useSheetPaste, useSheetSort, useSheetStructure, type SheetEditTransport } from ".";

const rect = (r: number, c: number, r2 = r, c2 = c): CellRect => ({ firstRow: r, firstCol: c, lastRow: r2, lastCol: c2 });
const PLAN = { range: rect(0, 0, 9, 2), header: true, headers: ["Name", "Qty", "Note"] };
const TABLE = { name: "T", range: rect(0, 0, 3, 2), headerRows: 1, totalsRows: 0 };

function setup() {
  const sheet = ref("Data");
  const file = ref("one.xlsx");
  const version = ref("v0");
  const sel = ref(rect(0, 0));
  const sent: unknown[][] = [];
  const said: string[] = [];
  let n = 0;
  const write = (name: string) => async (...a: unknown[]) => {
    sent.push([name, ...a]);
    return { fileVersion: `own${++n}`, revisionId: `r${n}`, cells: name === "writeCells" ? [] : 1 };
  };
  const edit = {
    ...Object.fromEntries(["writeCells", "paste", "insertTableRows", "deleteTableRows", "insertTableColumns", "deleteTableColumns", "setTableOptions", "changeStructure", "shiftCells", "format", "sort", "filter", "revertOwnerEdit"].map((k) => [k, write(k)])),
    planSort: async () => PLAN,
    readCellFormat: async () => null,
    readFilters: async () => ({ sheet: { range: PLAN.range, columns: [] }, tables: [] }),
    readFilterValues: async () => ({ items: ["a", "b"], blank: false, truncated: false, kind: "text" }),
  } as unknown as SheetEditTransport;
  const info = { has: () => true, key: () => file.value, name: () => file.value, editableFormat: () => true, sheetless: () => false, binaryExt: () => null };
  const notify = (k: string) => void said.push(k);
  const active = () => ({ row: sel.value.firstRow, col: sel.value.firstCol });
  function tools() {
    const editor = useSheetEditor({
      edit,
      file: info,
      sheetName: () => sheet.value,
      fileVersion: () => version.value,
      active,
      cellAt: () => null,
      move: () => {},
      reload: () => {},
      focusGrid: () => {},
      notify,
      tables: () => [TABLE],
    });
    const base = { editor, edit, file: info, sheetName: () => sheet.value, locale: () => "en", fileVersion: () => version.value, selection: () => sel.value, active, text: sheetText, notify };
    const sort = useSheetSort(base);
    const ownCopy = { isSameFile: () => true, remember: (c: Omit<GridCopy, "projectId" | "filePath"> | null) => rememberCopy(c && { ...c, projectId: "p", filePath: "one.xlsx" }) };
    return {
      editor,
      sort,
      paste: useSheetPaste({ ...base, ownCopy, selectRect: (r) => void (sel.value = { ...r }) }),
      structure: useSheetStructure({ ...base, edit: edit as Required<SheetEditTransport>, geometry: shallowRef(null) }),
      format: useSheetFormat(base),
      filter: useSheetFilter({ ...base, sort, geometry: shallowRef(null), view: ref({}) as never }),
    };
  }
  const t = {} as ReturnType<typeof tools>;
  mount(
    defineComponent({
      setup: () => (Object.assign(t, tools()), () => h("div", [h("div", { class: "canvas-scroller" }), h("button", { class: "outside" })])),
    }),
    { attachTo: document.body },
  );
  const press = (on: string) => {
    document.querySelector(on)!.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    window.dispatchEvent(new MouseEvent("pointerup"));
    return new Promise((done) => setTimeout(done, 0)).then(flushPromises);
  };
  return {
    ...t,
    sheet,
    file,
    version,
    sel,
    said,
    calls: (name: string) => sent.filter((c) => c[0] === name).map((c) => c.slice(1)),
    /** A row above row 1 of the sheet shown. */
    row: async () => {
      await t.structure.run({ axis: "rows", action: "insert", at: 0, count: 1 });
      await flushPromises();
    },
    cut() {
      const r = sel.value;
      t.paste.copied({ text: "1000", rows: [r.firstRow], firstCol: r.firstCol, refs: [[null]], valuesOnly: false });
      t.paste.markCut(r);
    },
    /** A paste of the grid's own copy at `r`. */
    pasteAt: async (r: CellRect) => {
      sel.value = r;
      await t.paste.paste(false, { html: null, text: "1000" });
      await flushPromises();
    },
    press,
  };
}
type T = ReturnType<typeof setup>;

afterEach(() => void (document.body.innerHTML = ""));

/** Steps of this session that move cells of the sheet shown. */
const MOVES: Record<string, (t: T) => Promise<unknown>> = {
  "a row inserted": (t) => t.row(),
  "a column deleted": (t) => t.structure.run({ axis: "cols", action: "delete", at: 0, count: 1 }),
  "cells shifted down": async (t) => {
    t.structure.menuItems().find((i) => i.id === "insert-cells")!.run();
    t.structure.dialog.value!.choice = "shift-down";
    await t.structure.confirm();
  },
  "a table row inserted": (t) => sheetTableItems({ tables: t.editor.tables, selection: rect(1, 1), ask: { confirm: async () => true }, text: sheetText }).find((i) => i.id === "table-rows-above")!.run() as unknown as Promise<void>,
  "a sort": (t) => t.sort.run({ range: PLAN.range, keyCol: 0, descending: true, header: true }),
};

describe("a cut", () => {
  it.each(Object.keys(MOVES))("ends at once with its notice: %s", async (name) => {
    const t = setup();
    t.cut();
    expect(t.paste.cutMark.value).not.toBeNull();
    await MOVES[name](t);
    await flushPromises();
    expect([t.paste.cutMark.value, t.said.at(-1)]).toEqual([null, "canvas_cut_dropped"]);
    // What is pasted then is a copy: no source cell is named, so none is emptied.
    await t.pasteAt(rect(5, 5));
    expect(t.calls("paste").map((c) => c[5])).toEqual([undefined]);
  });

  it("ends while its paste waits for the clipboard: the paste writes nothing", async () => {
    const t = setup();
    t.cut();
    let text!: (v: string) => void;
    vi.stubGlobal("navigator", { clipboard: { readText: () => new Promise<string>((r) => (text = r)) } });
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    window.dispatchEvent(new Event("blur"));
    t.sel.value = rect(5, 5);
    void t.paste.paste(false);
    await flushPromises();
    await t.row();
    text("1000");
    await flushPromises();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    expect([t.calls("paste"), t.paste.cutMark.value, t.said.at(-1)]).toEqual([[], null, "canvas_cut_dropped"]);
  });

  it("ends at the undo and at the redo of such a step", async () => {
    const t = setup();
    await t.row();
    for (const step of ["undo", "redo"] as const) {
      t.cut();
      await t.editor[step]();
      await flushPromises();
      expect([step, t.paste.cutMark.value, t.said.at(-1)]).toEqual([step, null, "canvas_cut_dropped"]);
    }
  });

  it("goes on through steps that move nothing of its sheet", async () => {
    const t = setup();
    t.cut();
    t.sel.value = rect(3, 3);
    await t.format.apply({ kind: "style", style: { bold: true } });
    t.editor.open("7");
    await t.editor.commit("down");
    t.sheet.value = "Other";
    await t.row();
    await flushPromises();
    expect(t.paste.cutMark.value).toMatchObject({ sheet: "Data" });
    expect(t.said).not.toContain("canvas_cut_dropped");
    await t.pasteAt(rect(5, 5));
    expect(t.calls("paste").map((c) => c[5])).toEqual([{ sheet: "Data", ...rect(0, 0) }]);
    // Its own paste moves the cells: the cut is done, not dropped.
    expect([t.paste.cutMark.value, t.said.at(-1)]).toEqual([null, "canvas_cut_pasted"]);
  });
});

describe("the sort dialog", () => {
  it.each(Object.keys(MOVES))("closes with its notice and writes nothing: %s", async (name) => {
    const t = setup();
    await t.sort.custom();
    await MOVES[name](t);
    await flushPromises();
    const sorts = t.calls("sort").length;
    expect([t.sort.dialog.value, t.said.at(-1)]).toEqual([null, "canvas_cells_moved"]);
    await t.sort.confirm({ keyCol: 0, descending: false, header: true });
    expect(t.calls("sort")).toHaveLength(sorts);
  });

  it("closes with the notice of a changed file at an outside change", async () => {
    const t = setup();
    await t.sort.custom();
    t.version.value = "outside";
    await flushPromises();
    expect([t.sort.dialog.value, t.said]).toEqual([null, ["canvas_edit_conflict"]]);
  });

  it("closes when its sheet is renamed, and when the rename is undone", async () => {
    const t = setup();
    const step = { sheet: "Data", cells: [], moves: ["Data", "New"], renamed: { from: "Data", to: "New" }, replay: async () => true };
    await t.sort.custom();
    t.editor.record(step);
    await flushPromises();
    expect(t.sort.dialog.value).toBeNull();
    await t.sort.custom();
    await t.editor.undo();
    await flushPromises();
    expect(t.sort.dialog.value).toBeNull();
  });
});

describe("a filter's popover", () => {
  it.each(Object.keys(MOVES))("closes with its notice: %s", async (name) => {
    const t = setup();
    await flushPromises();
    await t.filter.openFor({ col: 1, key: "k", box: {} } as never);
    expect(t.filter.popover.value).not.toBeNull();
    await MOVES[name](t);
    await flushPromises();
    expect([t.filter.popover.value, t.said.at(-1)]).toEqual([null, "canvas_cells_moved"]);
  });
});

describe("the armed format painter", () => {
  const paint = async (t: T, value?: string) => {
    await t.format.run("painter", value);
    expect(t.format.painter.value).not.toBeNull();
  };

  it.each([
    ["", undefined],
    [", with a notice when it was to stay on", "lock"],
  ])("lets go at a row inserted%s", async (_, value) => {
    const t = setup();
    await paint(t, value);
    await t.row();
    expect(t.format.painter.value).toBeNull();
    expect(t.said.includes("canvas_cells_moved")).toBe(value === "lock");
    await t.press(".canvas-scroller");
    expect(t.calls("format")).toEqual([]);
  });

  it.each(["sheet", "file"] as const)("lets go when another %s comes into view", async (what) => {
    const t = setup();
    await paint(t, "lock");
    t[what].value = "Other";
    await flushPromises();
    expect(t.format.painter.value).toBeNull();
    await t.press(".canvas-scroller");
    expect(t.calls("format")).toEqual([]);
  });

  it("a press beside the grid writes nothing and leaves it armed", async () => {
    const t = setup();
    await paint(t);
    await t.press(".outside");
    expect(t.calls("format")).toEqual([]);
    expect(t.format.painter.value).not.toBeNull();
    await t.press(".canvas-scroller");
    expect(t.calls("format")).toHaveLength(1);
  });
});
