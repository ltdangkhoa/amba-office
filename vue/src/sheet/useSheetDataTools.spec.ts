// Sort, filter, replace, table design and the number check over a host in memory: what they write
// and record, what they ask, and that a host without a tool's calls does not show it.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, h, nextTick, ref, shallowRef } from "vue";
import type { CellRect } from "amba-office-render";
import { SheetNumberCheckBar, sheetTableItems, sheetText, useSheetFilter, useSheetNumberCheck, useSheetReplace, useSheetSort, useSheetSortFilter, useSheetTableDesign, type SheetEditTransport, type SheetQuestions } from ".";

const rect = (r: number, c: number, r2 = r, c2 = c): CellRect => ({ firstRow: r, firstCol: c, lastRow: r2, lastCol: c2 });
const PLAN = { range: rect(0, 0, 9, 2), header: true, headers: ["Name", "Qty", "Note"] };
const DIFF = { sheet: "Data", row: 2, col: 1, stored: "1", fresh: "2" };

function host(over: Partial<SheetEditTransport> = {}) {
  const calls: unknown[][] = [];
  let n = 0;
  const write = (name: string) => async (...a: unknown[]) => (calls.push([name, ...a]), { fileVersion: `v${++n}`, revisionId: `r${n}`, replaced: 2, skipped: 0, capped: false });
  const read = (name: string, res: unknown) => async (...a: unknown[]) => (calls.push([name, ...a]), res);
  const edit = {
    planSort: read("planSort", PLAN),
    sort: write("sort"),
    readFilters: read("readFilters", { sheet: { range: PLAN.range, columns: [] }, tables: [] }),
    readFilterValues: read("readFilterValues", { items: ["a", "b"], blank: false, truncated: false, kind: "text" }),
    filter: write("filter"),
    replaceFind: read("replaceFind", { cells: [2, 1], total: 1, truncated: false }),
    replace: write("replace"),
    numberCheck: read("numberCheck", { fileVersion: "v0", checked: 3, diffs: [DIFF], diffTotal: 1, unchecked: 2, uncheckedCells: [], skipped: false }),
    acceptRecalculated: write("acceptRecalculated"),
    revertOwnerEdit: write("revert"),
    ...over,
  } as unknown as SheetEditTransport;
  const steps: Array<{ replay?: (side: "before" | "after") => Promise<boolean> }> = [];
  const said: string[] = [];
  const editor = { editable: ref(true), readOnly: ref(false), editing: ref(null), saving: ref(false), send: (call: (base: string) => Promise<never>) => call("v0"), record: (s: never) => void steps.push(s) } as never;
  const base = {
    editor,
    edit,
    file: { has: () => true, key: () => "f", name: () => "book.xlsx", sheetless: () => false },
    sheetName: () => "Data",
    locale: () => "en",
    fileVersion: () => "v0",
    selection: () => rect(1, 1),
    active: () => ({ row: 1, col: 1 }),
    geometry: shallowRef(null),
    view: ref({ scrollLeft: 0, scrollTop: 0, width: 800, height: 600, zoom: 1 }) as never,
    text: sheetText,
    notify: (k: string) => void said.push(k),
  };
  return { base, calls, steps, said };
}
/** Runs `make` inside a component, as a host does. */
function within<T>(make: () => T): T {
  let made!: T;
  mount(defineComponent({ setup: () => ((made = make()), () => h("i")) }));
  return made;
}
afterEach(() => void vi.restoreAllMocks());
const sortFilter = (o: ReturnType<typeof host>["base"]) =>
  within(() => {
    const sort = useSheetSort(o);
    return useSheetSortFilter({ sort, filter: useSheetFilter({ ...o, sort }), text: o.text });
  });

afterEach(() => void (document.body.innerHTML = ""));

describe("the filter's key", () => {
  it.each([["MacIntel", "⇧⌘L", { metaKey: true }], ["Win32", "Ctrl+Shift+L", { ctrlKey: true }]])("on %s the bar shows %s, and that key switches the filter", async (platform, shown, mod) => {
    vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
    const { base, calls } = host();
    const sf = sortFilter(base);
    await flushPromises();
    expect(sf.barControls().find((c) => c.id === "filter")).toMatchObject({ shortcut: shown });
    expect(sf.handleKey(new KeyboardEvent("keydown", { key: "l", shiftKey: true, ...mod }))).toBe(true);
    await flushPromises();
    expect(calls.map((c) => c[0])).toContain("filter");
  });
});

describe("sort and filter", () => {
  it("sorts the active cell's column as one undo step", async () => {
    const t = host();
    const { menuItems, sort } = sortFilter(t.base);
    await flushPromises();
    expect(menuItems().map((i) => i.label)).toEqual(["Sort A → Z", "Sort Z → A", "Sort…", "Remove filter", "Filter by this cell's value"]);
    await sort.quick(true);
    expect(t.calls.find((c) => c[0] === "sort")).toEqual(["sort", "Data", PLAN.range, 1, true, true, "v0"]);
    expect(t.said).toEqual(["canvas_sorted"]);
    await t.steps[0].replay!("before");
    expect(t.calls.at(-1)).toEqual(["revert", "r1", "v0"]);
  });

  it("toggles the filter from the bar and the keys, and filters a column by its values", async () => {
    const t = host();
    const sf = sortFilter(t.base);
    await flushPromises();
    expect(sf.barControls().map((c) => c.id)).toEqual(["sep-sort", "sort", "filter"]);
    expect(sf.filter.filters.value).toHaveLength(1);
    await sf.filter.openFor({ col: 1, key: "1", box: { left: 0, top: 0, width: 1, height: 1 } } as never);
    expect(sf.filter.popover.value?.values?.items).toEqual(["a", "b"]);
    await sf.filter.apply(["a"], false, false);
    expect(t.calls.at(-1)).toEqual(["filter", "Data", { kind: "set", col: 1, values: ["a"], blank: false }, "v0", "en", undefined]);
    const key = new KeyboardEvent("keydown", { key: "L", ctrlKey: true, shiftKey: true, cancelable: true });
    expect(sf.handleKey(key)).toBe(true);
    expect(key.defaultPrevented).toBe(true);
    await flushPromises();
    expect(t.calls.filter((c) => c[0] === "filter").at(-1)![2]).toEqual({ kind: "off" });
  });

  it("shows only what the host can do, and nothing without the calls", async () => {
    const t = host({ sort: undefined });
    const one = sortFilter(t.base);
    expect(one.barControls().map((c) => c.id)).toEqual(["sep-sort", "filter"]);
    const none = sortFilter(host({ sort: undefined, filter: undefined }).base);
    await flushPromises();
    expect([none.menuItems(), none.barControls(), none.filter.filters.value]).toEqual([[], [], []]);
    expect(none.handleKey(new KeyboardEvent("keydown", { key: "l", ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(await none.sort.quick(false)).toBeFalsy();
  });
});

describe("useSheetReplace", () => {
  const find = () => ({ query: ref("old"), matches: ref([{ row: 2, col: 1 }]), refresh: async () => {}, next: () => {}, prev: () => {}, open: vi.fn(), close: () => {} }) as never;

  it("replaces every match as one write and says how many", async () => {
    const t = host();
    const f = find();
    const replace = within(() => useSheetReplace({ ...t.base, find: () => f }));
    replace.show();
    replace.replacement.value = "new";
    replace.matchCase.value = true;
    await replace.replaceAll();
    const sent = t.calls.find((c) => c[0] === "replace")!;
    expect(sent.slice(0, 4)).toEqual(["replace", "Data", "old", "new"]);
    expect(sent[4]).toMatchObject({ matchCase: true, lookIn: "formulas" });
    expect(replace.status.value).toBe("Replaced 2 cells");
    expect(t.steps).toHaveLength(1);
  });

  it("does not open on a host without the calls", () => {
    const f = find();
    const replace = within(() => useSheetReplace({ ...host({ replace: undefined }).base, find: () => f }));
    replace.show();
    expect(replace.open.value).toBe(false);
    expect(replace.canEdit()).toBe(false);
  });
});

describe("useSheetTableDesign", () => {
  const table = { name: "T", range: rect(0, 0, 3, 2), headerRows: 1, totalsRows: 0, styleOptions: { bandedRows: true } };
  function make(active: { row: number; col: number }, answers: Partial<SheetQuestions>, more: object = {}) {
    const t = host();
    const done: unknown[][] = [];
    const w = (n: string) => async (...a: unknown[]) => (done.push([n, ...a]), true);
    const design = { tables: () => [table], binary: () => null, canWrite: () => true, setOptions: w("setOptions"), create: w("create"), convertToRange: w("convertToRange"), resize: w("resize") } as never;
    const tool = within(() => useSheetTableDesign({ ...t.base, design: () => design, ask: answers as SheetQuestions, active: () => active, selection: () => rect(active.row, active.col), ...more }));
    return { ...t, done, tool };
  }

  it("creates a table from the answer", async () => {
    const asked: unknown[] = [];
    const { tool, done, said } = make({ row: 6, col: 0 }, { promptCheck: async (q) => (asked.push([q.title, q.defaultValue, q.checked]), { value: "=$A$1:$B$4", checked: false }) });
    expect(tool.menuItems().map((i) => i.label)).toEqual(["Table…"]);
    await tool.openCreate();
    expect(asked).toEqual([["Create table", "A1:C10", true]]);
    expect(done).toEqual([["create", rect(0, 0, 3, 1), false]]);
    expect(said).toEqual([]);
  });

  it("a first row of numbers with the person's signs is no header", async () => {
    const checked = async (headers: string[], locale: string) => {
      const asked: unknown[] = [];
      const edit = { planSort: async () => ({ ...PLAN, headers }) };
      const { tool } = make({ row: 6, col: 0 }, { promptCheck: async (q) => (asked.push(q.checked), null) }, { edit, locale: () => locale });
      await tool.openCreate();
      return asked[0];
    };
    expect([await checked(["1.234.567", "2.345.678,5"], "vi"), await checked(["Q1", "Q2"], "vi"), await checked(["1,234,567", "2.5"], "en")]).toEqual([false, true, false]);
  });

  it("toggles an option, asks before converting and refuses a text that is no range", async () => {
    const { tool, done, said } = make({ row: 1, col: 1 }, { confirm: async () => false, prompt: async () => "nowhere" });
    const items = tool.menuItems()[0].children!;
    expect(items.filter((i) => i.checked).map((i) => i.id)).toEqual(["table-opt-header", "table-opt-banded-rows"]);
    for (const id of ["table-opt-totals", "table-convert", "table-resize"]) items.find((i) => i.id === id)!.run();
    await flushPromises();
    expect(done).toEqual([["setOptions", "T", { totalsRow: true }]]);
    expect(said).toEqual(["canvas_table_range_invalid"]);
  });

  it("asks with the package's dialog when the host has none", async () => {
    const { tool, done } = make({ row: 6, col: 0 }, {}, { ask: undefined });
    void tool.openCreate();
    await flushPromises();
    document.querySelector<HTMLElement>('[data-testid="confirm-dialog-confirm"]')!.click();
    await flushPromises();
    expect(done).toEqual([["create", rect(0, 0, 9, 2), true]]);
  });

  it("has no entries on a host without table writes", () => {
    const { tool } = make({ row: 6, col: 0 }, {}, { design: () => undefined });
    expect(tool.menuItems()).toEqual([]);
    expect(tool.handleKey(new KeyboardEvent("keydown", { key: "t", ctrlKey: true }))).toBe(false);
  });

  it("asks before a table column that formulas name is deleted", async () => {
    const asked: unknown[] = [];
    let go: boolean | undefined;
    const menu = (_r: CellRect, confirmRef: () => Promise<boolean>) => [{ id: "x", labelKey: "btn_delete", icon: "mdi:close", disabled: false, binary: ".xls", run: async () => void (go = await confirmRef()) }];
    const items = sheetTableItems({ tables: { menu } as never, selection: rect(0, 0), ask: { confirm: async (q) => (asked.push([q.title, q.destructive]), true) }, text: sheetText });
    expect(items[0].hint).toBe("A .xls file can't change table rows or columns. Save it as .xlsx to use this.");
    items[0].run();
    await flushPromises();
    expect([asked, go]).toEqual([[["Delete table columns?", true]], true]);
    expect(sheetTableItems({ tables: undefined, selection: rect(0, 0), ask: { confirm: async () => true }, text: sheetText })).toEqual([]);
  });
});

describe("the number check", () => {
  function make(over: Partial<SheetEditTransport> = {}) {
    const t = host(over);
    const picked: number[][] = [];
    const selection = ref(rect(0, 0));
    const version = ref("v0");
    const check = within(() =>
      useSheetNumberCheck({ ...t.base, fileVersion: () => version.value, sheetNames: () => ["Data"], activeSheetIndex: ref(0), selection: () => selection.value, ready: async () => {}, reveal: () => {}, select: (r, c) => (picked.push([r, c]), (selection.value = rect(r, c))) }),
    );
    return { ...t, check, picked, version };
  }

  it("counts, walks and accepts in its bar, and checks again after a write", async () => {
    const { check, calls, picked, steps, version } = make();
    await check.run();
    const bar = mount(SheetNumberCheckBar, { props: { check, editable: true, text: sheetText } });
    const at = (id: string) => bar.get(`[data-testid="canvas-numcheck${id}"]`);
    expect(at("-text").text()).toBe("1 cells differ from a recalculation");
    expect(at("-unchecked").text()).toBe("2");
    await at("-next").trigger("click");
    await flushPromises();
    expect(picked.at(-1)).toEqual([2, 1]);
    expect(at("-index").text()).toBe("1/1");
    await at("-accept").trigger("click");
    await flushPromises();
    expect(calls.find((c) => c[0] === "acceptRecalculated")).toEqual(["acceptRecalculated", ["Data!B3"], "v0"]);
    expect(steps).toHaveLength(1);
    version.value = "v1";
    await nextTick();
    await flushPromises();
    expect(calls.filter((c) => c[0] === "numberCheck")).toHaveLength(2);
    await at("-close").trigger("click");
    expect([check.open.value, bar.emitted("done")?.length]).toEqual([false, 1]);
  });

  it("offers no file on a host without the calls", async () => {
    expect(make().check.checkable()).toBe(true);
    const { check, calls } = make({ acceptRecalculated: undefined });
    expect(check.checkable()).toBe(false);
    await check.run();
    expect([check.open.value, calls]).toEqual([false, []]);
  });
});
