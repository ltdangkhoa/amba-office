// A command takes its file, sheet and range when it is chosen. What happens before its write (a
// question that is open, a plan or a search on its way) never sends it anywhere else: another sheet
// shown meanwhile changes nothing, another file or an outside change of the file refuses it.
import { afterEach, describe, expect, it } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, h, ref, shallowRef } from "vue";
import type { CellRect } from "amba-office-render";
import { sheetTableItems, sheetText, useSheetEditor, useSheetFilter, useSheetFormat, useSheetReplace, useSheetSort, useSheetStructure, useSheetTableDesign, typedRange, type SheetEditTransport, type SheetQuestions } from ".";

const rect = (r: number, c: number, r2 = r, c2 = c): CellRect => ({ firstRow: r, firstCol: c, lastRow: r2, lastCol: c2 });
const TABLE = { name: "T", range: rect(0, 0, 3, 2), headerRows: 1, totalsRows: 0 };
const PLAN = { range: rect(0, 0, 9, 2), header: true, headers: ["Name", "Qty", "Note"] };

/** Holds an answer back until `go`. */
function held<T>() {
  let go!: (v: T) => void;
  const wait = new Promise<T>((r) => (go = r));
  return { wait, go: (v: T) => (go(v), flushPromises()) };
}

function setup(over: Record<string, unknown> = {}, ask: Partial<SheetQuestions> = {}) {
  const sheet = ref("Data");
  const file = ref("one.xlsx");
  const version = ref("v0");
  const active = ref({ row: 6, col: 1 });
  const sent: unknown[][] = [];
  const said: string[] = [];
  let n = 0;
  const write = (name: string) => async (...a: unknown[]) => {
    sent.push([name, file.value, ...a]);
    return { fileVersion: `own${++n}`, revisionId: `r${n}`, replaced: 1, skipped: 0, capped: false };
  };
  const edit = {
    ...Object.fromEntries(["addTableRow", "expandTable", "expandTableRange", "fillTableColumn", "insertTableRows", "deleteTableRows", "insertTableColumns", "deleteTableColumns", "setTableOptions", "createTable", "convertTableToRange", "resizeTable", "changeStructure", "shiftCells", "format", "sort", "filter", "replace", "revertOwnerEdit"].map((k) => [k, write(k)])),
    planSort: async () => PLAN,
    readCellFormat: async () => null,
    readFilters: async () => ({ sheet: { range: PLAN.range, columns: [] }, tables: [] }),
    readFilterValues: async () => ({ items: ["a", "b"], blank: false, truncated: false, kind: "text" }),
    replaceFind: async () => ({ cells: [], total: 0, truncated: false }),
    ...over,
  } as unknown as SheetEditTransport;
  const info = { has: () => true, key: () => file.value, name: () => file.value, editableFormat: () => true, sheetless: () => false, binaryExt: () => null };
  const notify = (k: string) => void said.push(k);
  const made = {} as ReturnType<typeof tools>;
  const search = { refresh: async () => {} };
  function tools() {
    const editor = useSheetEditor({
      edit,
      file: info,
      sheetName: () => sheet.value,
      fileVersion: () => version.value,
      active: () => active.value,
      cellAt: () => null,
      move: () => {},
      reload: () => {},
      focusGrid: () => {},
      notify,
      tables: () => [TABLE],
    });
    const base = { editor, edit, file: info, sheetName: () => sheet.value, locale: () => "en", fileVersion: () => version.value, selection: () => rect(active.value.row, active.value.col), active: () => active.value, text: sheetText, notify };
    const sort = useSheetSort(base);
    const questions = { confirm: async () => true, prompt: async () => null, promptCheck: async () => null, ...ask };
    return {
      editor,
      questions,
      sort,
      structure: useSheetStructure({ ...base, edit: edit as Required<SheetEditTransport>, geometry: shallowRef(null) }),
      format: useSheetFormat(base),
      filter: useSheetFilter({ ...base, sort, geometry: shallowRef(null), view: ref({}) as never }),
      design: useSheetTableDesign({ ...base, design: () => editor.tables.design, ask: questions }),
      replace: useSheetReplace({ ...base, find: () => ({ query: ref("old"), matches: ref([{ row: 6, col: 1 }]), refresh: () => search.refresh(), next: async () => {}, prev: async () => {}, open: () => {}, close: () => {} }) as never }),
    };
  }
  mount(defineComponent({ setup: () => (Object.assign(made, tools()), () => h("i")) }));
  /** The two sheets have their own active cells. */
  const other = async () => {
    sheet.value = "Other";
    active.value = { row: 0, col: 0 };
    await flushPromises();
  };
  const outside = async () => {
    version.value = "outside";
    await flushPromises();
  };
  const entry = (id: string) => made.design.menuItems().flatMap((i) => [i, ...(i.children ?? [])]).find((i) => i.id === id)!;
  const writes = () => sent.map((c) => c.slice(0, 4));
  return { ...made, sheet, file, version, active, sent, said, search, other, outside, entry, writes };
}

afterEach(() => void (document.body.innerHTML = ""));

/** The three questions of Table Design: how each is asked, answered and written. */
const QUESTIONS = [
  { name: "create", id: "table-create", at: { row: 6, col: 1 }, kind: "promptCheck", answer: { value: "A7:B9", checked: true }, wrote: ["createTable", "one.xlsx", "Data", rect(6, 0, 8, 1)] },
  { name: "resize", id: "table-resize", at: { row: 1, col: 1 }, kind: "prompt", answer: "A1:C6", wrote: ["resizeTable", "one.xlsx", "Data", "T"] },
  { name: "convert", id: "table-convert", at: { row: 1, col: 1 }, kind: "confirm", answer: true, wrote: ["convertTableToRange", "one.xlsx", "Data", "T"] },
] as const;

describe.each(QUESTIONS)("Table Design, $name: while its question is open", (q) => {
  async function asked() {
    const reply = held<never>();
    const t = setup({}, { [q.kind]: () => reply.wait });
    t.active.value = q.at;
    t.entry(q.id).run();
    await flushPromises();
    return { ...t, answer: () => reply.go(q.answer as never) };
  }

  it("another sheet is shown: the write goes to the sheet it was chosen on", async () => {
    const t = await asked();
    await t.other();
    await t.answer();
    expect(t.writes()).toEqual([q.wrote]);
  });

  it("the file changes from outside: refused with the notice, nothing written", async () => {
    const t = await asked();
    await t.outside();
    await t.answer();
    expect([t.writes(), t.said]).toEqual([[], ["canvas_edit_conflict"]]);
  });

  it("another file is shown: refused with the notice, nothing written", async () => {
    const t = await asked();
    t.file.value = "two.xlsx";
    await flushPromises();
    await t.answer();
    expect([t.writes(), t.said]).toEqual([[], ["canvas_edit_conflict"]]);
  });
});

describe("a table column that formulas name", () => {
  it("is deleted on its own sheet, whatever is shown when the question is answered", async () => {
    const reply = held<boolean>();
    const calls: unknown[][] = [];
    const deleteTableColumns = async (...a: unknown[]) => {
      calls.push(a);
      if (!a[3]) throw { kind: "invalid", message: "would write #REF!" };
      return { fileVersion: "own1", revisionId: "r1" };
    };
    const t = setup({ deleteTableColumns });
    const items = sheetTableItems({ tables: t.editor.tables, selection: rect(1, 1), ask: { confirm: () => reply.wait }, text: sheetText });
    items.find((i) => i.id === "table-cols-delete")!.run();
    await flushPromises();
    await t.other();
    await reply.go(true);
    expect(calls.map((c) => [c[0], c[3]])).toEqual([["Data", false], ["Data", true]]);
  });
});

describe("sort", () => {
  it("A to Z sorts the sheet and column it was chosen on, not the one shown when the plan is ready", async () => {
    const plan = held<typeof PLAN>();
    const t = setup({ planSort: () => plan.wait });
    const done = t.sort.quick(false);
    await t.other();
    await plan.go(PLAN);
    await done;
    expect(t.sent.map((c) => c.slice(0, 5))).toEqual([["sort", "one.xlsx", "Data", PLAN.range, 1]]);
  });

  it("the dialog's OK sorts the sheet it was opened on", async () => {
    const t = setup();
    await t.sort.custom();
    await t.other();
    await t.sort.confirm({ keyCol: 2, descending: true, header: true });
    expect(t.writes()).toEqual([["sort", "one.xlsx", "Data", PLAN.range]]);
  });

  it("the dialog's OK is refused after an outside change, and in another file", async () => {
    for (const change of ["outside", "file"] as const) {
      const t = setup();
      await t.sort.custom();
      if (change === "outside") await t.outside();
      else t.file.value = "two.xlsx";
      await t.sort.confirm({ keyCol: 2, descending: true, header: true });
      expect([change, t.writes(), t.said]).toEqual([change, [], ["canvas_edit_conflict"]]);
    }
  });
});

describe("the filter's popover", () => {
  const COL = { col: 1, key: ":1", box: { left: 0, top: 0, width: 9, height: 9 } } as never;
  const RUNS = {
    apply: (t: ReturnType<typeof setup>) => t.filter.apply(["a"], false, false),
    rule: (t: ReturnType<typeof setup>) => t.filter.applyRule({ top10: { top: true, percent: false, val: 3 } } as never),
    clear: (t: ReturnType<typeof setup>) => t.filter.clear(),
    sort: (t: ReturnType<typeof setup>) => t.filter.sortBy(true),
  };

  it.each(Object.keys(RUNS) as Array<keyof typeof RUNS>)("%s: writes to the sheet it was opened on, and not after an outside change", async (k) => {
    const t = setup();
    await flushPromises();
    await t.filter.openFor(COL);
    await t.other();
    await RUNS[k](t);
    expect(t.writes().map((c) => c.slice(0, 3))).toEqual([[k === "sort" ? "sort" : "filter", "one.xlsx", "Data"]]);
    const late = setup();
    await flushPromises();
    await late.filter.openFor(COL);
    await late.outside();
    await RUNS[k](late);
    expect([late.writes(), late.said]).toEqual([[], ["canvas_edit_conflict"]]);
  });
});

describe("replace", () => {
  it("one cell: the cell and sheet it was chosen on, though the search ends on another", async () => {
    const t = setup();
    t.replace.show();
    const search = held<void>();
    t.search.refresh = () => search.wait;
    const done = t.replace.replaceOne();
    await t.other();
    await search.go();
    await done;
    expect(t.sent.map((c) => [c[0], c[2], c[6]])).toEqual([["replace", "Data", { row: 6, col: 1 }]]);
  });

  it("one cell: refused after an outside change, with its status", async () => {
    const t = setup();
    t.replace.show();
    const search = held<void>();
    t.search.refresh = () => search.wait;
    const done = t.replace.replaceOne();
    await t.outside();
    await search.go();
    await done;
    expect([t.writes(), t.replace.status.value]).toEqual([[], sheetText("canvas_edit_conflict")]);
  });
});

describe("what is not a change from outside", () => {
  it("the session's own write that lands while a question is open refuses nothing", async () => {
    const reply = held<{ value: string; checked: boolean }>();
    const t = setup({}, { promptCheck: () => reply.wait });
    await t.editor.send(async () => ({ fileVersion: "own0" }));
    t.entry("table-create").run();
    await flushPromises();
    t.version.value = "own0";
    await flushPromises();
    await reply.go({ value: "A7:B9", checked: true });
    expect([t.writes().map((c) => c[0]), t.said]).toEqual([["createTable"], []]);
  });

  it("undo and redo go to the sheet of their step", async () => {
    const t = setup();
    await t.sort.run({ range: PLAN.range, keyCol: 1, descending: false, header: true });
    await t.other();
    await t.editor.undo();
    await t.editor.redo();
    expect(t.sent.map((c) => c.slice(0, 3))).toEqual([["sort", "one.xlsx", "Data"], ["revertOwnerEdit", "one.xlsx", "r1"], ["sort", "one.xlsx", "Data"]]);
  });
});

describe("a table menu that stays open", () => {
  const COMMANDS = {
    "insert rows": (t: ReturnType<typeof setup>) => sheetTableItems({ tables: t.editor.tables, selection: rect(1, 1), ask: { confirm: async () => true }, text: sheetText }).find((i) => i.id === "table-rows-above")!,
    "delete columns": (t: ReturnType<typeof setup>) => sheetTableItems({ tables: t.editor.tables, selection: rect(1, 1), ask: { confirm: async () => true }, text: sheetText }).find((i) => i.id === "table-cols-delete")!,
    "a style option": (t: ReturnType<typeof setup>) => t.design.menuItems().flatMap((i) => [i, ...(i.children ?? [])]).find((i) => /total|banded|header/.test(i.id))!,
    "convert to range": (t: ReturnType<typeof setup>) => t.entry("table-convert"),
  };

  it.each(Object.keys(COMMANDS) as Array<keyof typeof COMMANDS>)("%s: writes to the sheet of its table, and not after an outside change", async (k) => {
    for (const change of ["other", "outside"] as const) {
      const t = setup();
      t.active.value = { row: 1, col: 1 };
      const item = COMMANDS[k](t);
      await t[change]();
      item.run();
      await flushPromises();
      expect([t.sent.map((c) => c[2]), t.said]).toEqual(change === "other" ? [["Data"], []] : [[], ["canvas_edit_conflict"]]);
    }
  });
});

describe("a typed range that names a sheet", () => {
  it("is taken for its own sheet only, quoted or not, in any case", () => {
    expect(typedRange("data!A1:B2", "Data")).toEqual(rect(0, 0, 1, 1));
    expect(typedRange("='An''s sheet'!$A$1:$B$2", "An's sheet")).toEqual(rect(0, 0, 1, 1));
    expect(typedRange("Other!A1:B2", "Data")).toBeNull();
    expect(typedRange("A1:B2", "Data")).toEqual(rect(0, 0, 1, 1));
  });

  it("creates no table when it names another one, and says the range is not valid", async () => {
    const t = setup({}, { promptCheck: async () => ({ value: "Other!A1:B2", checked: true }) });
    t.entry("table-create").run();
    await flushPromises();
    expect([t.writes(), t.said]).toEqual([[], ["canvas_table_range_invalid"]]);
  });
});

describe("the boxes for insert and delete cells and for a number format", () => {
  it("close when another sheet or another file is shown, and nothing is written", async () => {
    for (const change of ["other", "file"] as const) {
      const t = setup();
      t.structure.menuItems().find((i) => i.id === "insert-cells")!.run();
      await t.format.run("number", "custom");
      expect([t.structure.dialog.value?.action, t.format.customCode.value]).toEqual(["insert", "General"]);
      if (change === "other") await t.other();
      else t.file.value = "two.xlsx";
      await flushPromises();
      expect([t.structure.dialog.value, t.format.customCode.value, t.writes()]).toEqual([null, null, []]);
    }
  });
});
