// The AutoFilter, headless, over a fake file and a real edit history: the reads, the toggle and
// its notice, the ▾ buttons, the popover (values, ticks, OK, rule, clear, sort), refusals, the
// key, the menu entry and the undo steps.
import type { OfficeLocale } from "./numberLocale.js";
import { describe, expect, it } from "vitest";
import { SheetGeometry, type Box, type CellRect, type ViewState } from "../grid/geometry.js";
import type { SheetLayoutJson } from "../grid/sheetLayout.js";
import { activeFilters, createAutoFilter, filterButtons, filterChecks, filterCount, filterDateGroups, filterKey, filterTarget, isFilterToggleKey, layoutTableFilters, type AutoFilterOptions, type FilterGeometry } from "./autoFilter.js";
import { createEditHistory } from "./editHistory.js";
import type { AutoFilterTransport, FilterAction, FilterColumn, FilterValues, SheetFiltersState } from "./editTransport.js";
import type { SortSpec } from "./sortRange.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });
const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }> = {}) => ({ key: k, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...mods });
const tick = async (n = 4) => {
  for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
};
const col = (c: number, over: Partial<FilterColumn> = {}): FilterColumn => ({ col: c, values: [], blank: false, other: false, ...over });

const block = rect(0, 0, 3, 1);
const tableOff = { name: "T", range: block, headerRows: 1, totalsRows: 0, filter: null };
const tableOn = { name: "T", range: block, headerRows: 1, totalsRows: 0, filter: { range: block, columns: [] } };

/** A fake file: every accepted write bumps the version and keeps a revision. */
function setup(over: Partial<AutoFilterOptions> = {}) {
  let version = 1;
  const calls = {
    reads: [] as string[],
    values: [] as Array<[string, number, OfficeLocale | undefined, string | undefined]>,
    writes: [] as Array<[string, FilterAction, string, OfficeLocale | undefined, string | undefined]>,
    reverts: [] as Array<[string, string]>,
    sorts: [] as SortSpec[],
  };
  const f = {
    filters: { sheet: null, tables: [] } as SheetFiltersState | Promise<SheetFiltersState>,
    readFails: false,
    values: { items: ["An", "Bình", "Chi"], blank: true, truncated: false } as FilterValues | Promise<FilterValues>,
    valuesFail: false,
    /** The filter state the file has after the next write (the notice reads it). */
    after: null as SheetFiltersState | null,
    refuse: null as unknown,
    revision: true,
  };
  const transport: AutoFilterTransport & { writeCells(): Promise<never> } = {
    async writeCells(): Promise<never> {
      throw new Error("not used");
    },
    async readFilters(sheet) {
      calls.reads.push(sheet);
      if (f.readFails) throw new Error("gone");
      return f.filters;
    },
    async readFilterValues(sheet, c, locale, table) {
      calls.values.push([sheet, c, locale, table]);
      if (f.valuesFail) throw new Error("gone");
      return f.values;
    },
    async filter(sheet, action, base, locale, table) {
      calls.writes.push([sheet, action, base, locale, table]);
      if (f.refuse) {
        const e = f.refuse;
        f.refuse = null;
        throw e;
      }
      if (f.after) f.filters = f.after;
      version++;
      return { fileVersion: `v${version}`, revisionId: f.revision ? `rev${version - 1}` : null, recalculated: 0 };
    },
    async revertOwnerEdit(id, base) {
      calls.reverts.push([id, base]);
      version++;
      return { fileVersion: `v${version}`, revisionId: `undo${version}` };
    },
  };
  const historyNotices: string[] = [];
  const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: (k) => historyNotices.push(k) });
  const g = {
    sel: rect(0, 5) as CellRect,
    active: { row: 0, col: 5 },
    editable: true,
    readOnly: false,
    editing: false,
    sheet: "S" as string | undefined,
    version: "v1" as string | undefined,
    hasFile: true,
  };
  const notices: Array<[string, Record<string, string | number> | undefined, boolean | undefined]> = [];
  const a = createAutoFilter({
    transport,
    writer: history,
    sort: { run: async (spec) => (calls.sorts.push(spec), true) },
    sheetName: () => g.sheet,
    locale: () => "en",
    fileVersion: () => g.version,
    selection: () => g.sel,
    active: () => g.active,
    hasFile: () => g.hasFile,
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    editing: () => g.editing,
    saving: () => history.state().saving,
    notify: (k, p, warn) => notices.push([k, p, warn]),
    ...over,
  });
  const states: unknown[] = [];
  a.onChange((s) => states.push(s));
  return { a, history, calls, f, g, notices, historyNotices, states };
}

const button = (c: number, table?: string) => ({ col: c, key: filterKey(table, c), table, box: { left: c * 10, top: 0, width: 10, height: 10 } });

describe("AutoFilter rules (pure)", () => {
  it("lists the filters that are on, the sheet's first; the toggle works on the active cell's table, else the sheet", () => {
    const sheet = { range: rect(5, 4, 9, 6), columns: [col(5)] };
    const s: SheetFiltersState = { sheet, tables: [tableOn, { ...tableOff, name: "U", range: rect(20, 0, 25, 2) }] };
    expect(activeFilters(s)).toEqual([sheet, { range: block, columns: [], table: "T" }]);
    expect(activeFilters(null)).toEqual([]);
    expect(filterCount(s)).toBe(2);
    expect(filterTarget(s, { row: 2, col: 1 })).toEqual({ table: "T", filter: { range: block, columns: [], table: "T" } });
    expect(filterTarget(s, { row: 21, col: 0 })).toEqual({ table: "U", filter: null });
    expect(filterTarget(s, { row: 7, col: 5 })).toEqual({ filter: sheet });
    expect(filterTarget(null, { row: 0, col: 0 })).toEqual({ filter: null });
    expect(filterKey(undefined, 3)).toBe(":3");
    expect(filterKey("T", 3)).toBe("T:3");
  });

  it("a ▾ button on every header cell wider than 4 px; a funnel on filtered columns", () => {
    const view: ViewState = { scrollLeft: 0, scrollTop: 0, width: 400, height: 300 };
    const geo: FilterGeometry = { boxes: (r: CellRect): Box[] => (r.firstCol === 2 ? [{ left: 20, top: 0, width: 3, height: 10 }] : [{ left: r.firstCol * 10, top: r.firstRow * 10, width: 10, height: 10 }]) };
    const filters = activeFilters({ sheet: { range: rect(0, 0, 5, 2), columns: [col(1)] }, tables: [{ ...tableOn, range: rect(10, 4, 12, 4), filter: { range: rect(10, 4, 12, 4), columns: [] } }] });
    expect(filterButtons(geo, view, filters)).toEqual([
      { col: 0, box: { left: 0, top: 0, width: 10, height: 10 }, filtered: false, table: undefined, key: ":0" },
      { col: 1, box: { left: 10, top: 0, width: 10, height: 10 }, filtered: true, table: undefined, key: ":1" },
      { col: 4, box: { left: 40, top: 100, width: 10, height: 10 }, filtered: false, table: "T", key: "T:4" },
    ]);
    expect(filterButtons(null, view, filters)).toEqual([]);
  });

  it("a filter range out to XEY over a layout that ends at column AM: buttons on the columns in view only", () => {
    // 900 rows, data in A..AM, styled blanks to XEY: the layout's extent ends at the data.
    const layout: SheetLayoutJson = { lastRow: 899, lastCol: 38, defaultRowHeight: 15, defaultColWidth: 9.140625, defaultColWidthPx: 64, rowsHiddenByDefault: false, rows: [{ first: 0, last: 0, size: 52.5, hidden: false }], cols: [], frozen: { rows: 1, cols: 1 }, showGridLines: true, merges: [] };
    const real = SheetGeometry.fromLayout(layout);
    let lookups = 0;
    const geo: FilterGeometry = {
      boxes: (r, v) => (lookups++, real.boxes(r, v)),
      regions: (v) => real.regions(v),
    };
    const view: ViewState = { scrollLeft: 0, scrollTop: 0, width: 800, height: 400 };
    const filters = activeFilters({ sheet: { range: rect(0, 0, 899, 16_378), columns: [col(6, { values: ["Kho A"] })] }, tables: [] });
    const buttons = filterButtons(geo, view, filters);
    // A (frozen) and B.. up to the right edge: 64 px columns in 800 px less the row header.
    const inView = real.regions(view).flatMap((r) => [r.c0, r.c1]);
    expect(buttons.length).toBeGreaterThan(8);
    expect(buttons.map((b) => b.col)).toEqual([...Array(buttons.length).keys()]);
    expect(buttons.at(-1)!.col).toBe(Math.max(...inView));
    expect(lookups).toBe(buttons.length);
    expect(buttons.filter((b) => b.filtered).map((b) => b.col)).toEqual([6]);
    expect(buttons[6].key).toBe(":6");
    // Scrolled to the right end of the grid: the last columns of the extent, never past it.
    const far = { ...view, scrollLeft: real.contentWidth };
    const end = filterButtons(geo, far, filters);
    expect(end.length).toBeGreaterThan(0);
    expect(end.every((b) => b.col === 0 || b.col < real.cols.count)).toBe(true);
    // Without regions, every column of the range is looked up (the old cost).
    lookups = 0;
    expect(filterButtons({ boxes: geo.boxes }, view, filters)).toEqual(buttons);
    expect(lookups).toBe(16_379);
  });

  it("ticks the values that pass (trimmed, any case), everything for no filter, another criterion or a rule", () => {
    const values = { items: ["An", "bình ", "Chi"], blank: true, truncated: false };
    expect(filterChecks(values, null)).toEqual({ checked: ["An", "bình ", "Chi"], checkedDays: [], blankChecked: true });
    expect(filterChecks(values, col(0, { values: [" Bình", "chi"] }))).toEqual({ checked: ["bình ", "Chi"], checkedDays: [], blankChecked: false });
    expect(filterChecks(values, col(0, { values: [], blank: true }))).toEqual({ checked: [], checkedDays: [], blankChecked: true });
    expect(filterChecks(values, col(0, { other: true }))).toEqual({ checked: ["An", "bình ", "Chi"], checkedDays: [], blankChecked: true });
    expect(filterChecks(values, col(0, { top10: { top: true, percent: false, val: 3 } }))).toEqual({ checked: ["An", "bình ", "Chi"], checkedDays: [], blankChecked: true });
  });

  it("ticks the days of a year, month or day group, and keeps whole years and months as one group", () => {
    const days = ["2025-03-01", "2026-10-03", "2026-10-05", "2026-11-02"].map((day) => ({ day, text: day.split("-").reverse().join("/") }));
    const values: FilterValues = { items: [], days, blank: false, truncated: false };
    const ticked = (over: Partial<FilterColumn>) => filterChecks(values, col(0, over)).checkedDays;
    expect(filterChecks(values, null).checkedDays).toEqual(days.map((d) => d.day));
    expect(ticked({ dates: [{ year: 2025 }, { year: 2026, month: 11 }] })).toEqual(["2025-03-01", "2026-11-02"]);
    expect(ticked({ dates: [{ year: 2026, month: 10, day: 5 }] })).toEqual(["2026-10-05"]);
    expect(ticked({ dates: [{ year: 2026, month: 10, day: 5, hour: 9 }] })).toEqual(["2026-10-05"]);
    // A file that keeps the shown text of the date.
    expect(ticked({ values: ["03/10/2026"] })).toEqual(["2026-10-03"]);

    expect(filterDateGroups(days, ["2025-03-01", "2026-10-05", "2026-11-02"])).toEqual([{ year: 2025 }, { year: 2026, month: 10, day: 5 }, { year: 2026, month: 11 }]);
    expect(filterDateGroups(days, days.slice(1).map((d) => d.day))).toEqual([{ year: 2026 }]);
    expect(filterDateGroups(days, [])).toEqual([]);
  });

  it("Ctrl+Shift+L / ⌘⇧L is the filter key", () => {
    expect(isFilterToggleKey(key("L", { ctrlKey: true, shiftKey: true }))).toBe(true);
    expect(isFilterToggleKey(key("l", { metaKey: true, shiftKey: true }))).toBe(true);
    expect(isFilterToggleKey(key("l", { metaKey: true }))).toBe(false);
    expect(isFilterToggleKey(key("l", { metaKey: true, shiftKey: true, altKey: true }))).toBe(false);
    expect(isFilterToggleKey(key("L", { shiftKey: true }))).toBe(false);
  });
});

describe("createAutoFilter", () => {
  it("reads the sheet's filters; nothing without a file, sheet, version or edits; a failed read leaves none; a late answer is dropped", async () => {
    const { a, calls, f, g } = setup();
    f.filters = { sheet: { range: block, columns: [] }, tables: [] };
    await a.refresh();
    expect(calls.reads).toEqual(["S"]);
    expect(a.filters()).toHaveLength(1);

    for (const k of ["hasFile", "sheet", "version", "editable"] as const) {
      const keep = g[k];
      (g as Record<string, unknown>)[k] = k === "hasFile" || k === "editable" ? false : undefined;
      await a.refresh();
      expect(a.state().sheetFilters).toBeNull();
      (g as Record<string, unknown>)[k] = keep;
    }
    expect(calls.reads).toHaveLength(1);

    f.readFails = true;
    await a.refresh();
    expect(a.state().sheetFilters).toBeNull();
    f.readFails = false;

    let late!: (s: SheetFiltersState) => void;
    f.filters = new Promise((r) => (late = r));
    const first = a.refresh();
    f.filters = { sheet: null, tables: [tableOn] };
    await a.refresh();
    late({ sheet: { range: block, columns: [] }, tables: [] });
    await first;
    expect(a.filters()).toEqual([{ range: block, columns: [], table: "T" }]);

    f.filters = new Promise((r) => (late = r));
    const gone = a.refresh();
    a.dispose();
    late({ sheet: null, tables: [] });
    await gone;
    expect(a.filters()).toHaveLength(1);
  });

  it("says on when the filter ends up on", async () => {
    const { a, f, notices, calls } = setup();
    await a.refresh();
    f.after = { sheet: { range: block, columns: [] }, tables: [] };
    expect(await a.toggle()).toBe(true);
    expect(calls.writes[0]).toEqual(["S", { kind: "on", selection: rect(0, 5), row: 0, col: 5 }, "v1", "en", undefined]);
    expect(notices).toEqual([["canvas_filter_turned_on", undefined, undefined]]);
  });

  it("says off when a cell next to a table turns the table's buttons off", async () => {
    const { a, f, notices, calls } = setup();
    f.filters = { sheet: null, tables: [tableOn] };
    await a.refresh();
    // The active cell (col 5) is outside the table, so the toggle sends "on"; the host turns the table's filter off.
    f.after = { sheet: null, tables: [tableOff] };
    await a.toggle();
    expect(calls.writes[0][1]).toMatchObject({ kind: "on" });
    expect(notices).toEqual([["canvas_filter_turned_off", undefined, undefined]]);
  });

  it("turns the active cell's table filter off; the notice falls back to on when the state cannot be read again", async () => {
    const { a, f, g, notices, calls } = setup();
    f.filters = { sheet: null, tables: [tableOn] };
    await a.refresh();
    g.active = { row: 1, col: 1 };
    await a.toggle();
    expect(calls.writes[0]).toEqual(["S", { kind: "off" }, "v1", "en", "T"]);
    expect(notices).toEqual([["canvas_filter_turned_off", undefined, undefined]]);

    g.active = { row: 0, col: 5 };
    f.filters = { sheet: null, tables: [] };
    await a.refresh();
    f.readFails = true;
    await a.toggle();
    expect(notices[1]).toEqual(["canvas_filter_turned_on", undefined, undefined]);
  });

  it("each change is one undo step: undo reverts its revision, redo writes it again; none without a revision", async () => {
    const { a, history, calls, f } = setup();
    await a.toggle();
    expect(history.state().undoStack).toHaveLength(1);
    await history.undo();
    expect(calls.reverts).toEqual([["rev1", "v2"]]);
    await history.redo();
    expect(calls.writes).toHaveLength(2);
    expect(calls.writes[1][1]).toEqual(calls.writes[0][1]);
    f.revision = false;
    await a.toggle();
    expect(history.state().undoStack).toHaveLength(1);
  });

  it("opens a column's popover, loads its values and ticks; a second click closes it", async () => {
    const { a, calls, f, states } = setup();
    f.filters = { sheet: { range: block, columns: [col(1, { values: ["chi"], blank: false })] }, tables: [] };
    await a.refresh();
    const n = states.length;
    let loaded!: (v: FilterValues) => void;
    f.values = new Promise((r) => (loaded = r));
    const open = a.openFor(button(1));
    expect(a.state().popover).toMatchObject({ col: 1, key: ":1", range: block, values: null, checked: [], blankChecked: true, filtered: true, other: false, column: col(1, { values: ["chi"] }) });
    loaded({ items: ["An", "Chi"], blank: true, truncated: false });
    await open;
    expect(calls.values).toEqual([["S", 1, "en", undefined]]);
    expect(a.state().popover).toMatchObject({ values: { items: ["An", "Chi"] }, checked: ["Chi"], blankChecked: false });
    expect(states.length).toBe(n + 2);
    await a.openFor(button(1));
    expect(a.state().popover).toBeNull();
    expect(calls.values).toHaveLength(1);
  });

  it("a failed values read closes the popover with a warning; an answer for another column is dropped", async () => {
    const { a, f, notices } = setup();
    f.filters = { sheet: { range: block, columns: [] }, tables: [tableOn] };
    await a.refresh();
    f.valuesFail = true;
    await a.openFor(button(0));
    expect(a.state().popover).toBeNull();
    expect(notices).toEqual([["canvas_edit_failed", { error: "filter values" }, true]]);

    f.valuesFail = false;
    let first!: (v: FilterValues) => void;
    f.values = new Promise((r) => (first = r));
    const p0 = a.openFor(button(0));
    f.values = { items: ["x"], blank: false, truncated: false };
    await a.openFor(button(1, "T"));
    first({ items: ["late"], blank: false, truncated: false });
    await p0;
    expect(a.state().popover).toMatchObject({ key: "T:1", table: "T", values: { items: ["x"] } });

    // No filter for the button, or no file: nothing opens.
    a.close();
    await a.openFor(button(1, "nope"));
    expect(a.state().popover).toBeNull();
  });

  it("OK writes the ticked values; all ticked clears a filtered column and leaves an unfiltered one; rule, clear and sort", async () => {
    const { a, calls, f, notices } = setup();
    f.filters = { sheet: { range: block, columns: [col(1, { values: ["An"] })] }, tables: [] };
    await a.refresh();
    await a.openFor(button(0));
    expect(await a.apply(["An"], false, false)).toBe(true);
    expect(calls.writes[0][1]).toEqual({ kind: "set", col: 0, values: ["An"], blank: false });
    expect(a.state().popover).toBeNull();

    await a.openFor(button(0));
    expect(await a.apply(["An", "Bình", "Chi"], true, true)).toBe(true);
    expect(calls.writes).toHaveLength(1);

    await a.openFor(button(1));
    await a.apply([], true, true);
    expect(calls.writes[1][1]).toEqual({ kind: "clear", col: 1 });

    await a.openFor(button(1));
    await a.applyRule({ top10: { top: true, percent: false, val: 5 } });
    expect(calls.writes[2][1]).toEqual({ kind: "rule", col: 1, top10: { top: true, percent: false, val: 5 } });

    await a.openFor(button(1));
    await a.clear();
    expect(calls.writes[3][1]).toEqual({ kind: "clear", col: 1 });

    await a.openFor(button(1));
    expect(await a.sortBy(true)).toBe(true);
    expect(calls.sorts).toEqual([{ range: block, keyCol: 1, descending: true, header: true }]);
    expect(a.state().popover).toBeNull();

    expect(notices.map((x) => x[0])).toEqual(["canvas_filter_applied", "canvas_filter_cleared", "canvas_filter_applied", "canvas_filter_cleared"]);
    // Without a popover nothing is written.
    expect(await a.apply([], false, false)).toBe(false);
    expect(await a.applyRule({ dynamic: { type: "Q1" } })).toBe(false);
    expect(await a.clear()).toBe(false);
    expect(await a.sortBy(false)).toBe(false);
    expect(calls.writes).toHaveLength(4);
  });

  it("a refused filter shows its reason as a warning; the popover of a column that is gone closes on the next read", async () => {
    const { a, f, notices, historyNotices, history } = setup();
    f.refuse = { kind: "invalid", message: "filter refused [table]: T" };
    expect(await a.toggle()).toBe(false);
    expect(notices).toEqual([["canvas_filter_refused_table", undefined, true]]);
    expect(historyNotices).toEqual([]);
    expect(history.state().undoStack).toHaveLength(0);

    f.filters = { sheet: { range: block, columns: [] }, tables: [] };
    await a.refresh();
    await a.openFor(button(1));
    f.filters = { sheet: { range: rect(0, 0, 3, 0), columns: [] }, tables: [] };
    await a.refresh();
    expect(a.state().popover).toBeNull();
  });

  it("Ctrl+Shift+L toggles; read-only says busy; an open editor or a file that cannot be edited leave the key alone", async () => {
    const { a, g, calls, notices } = setup();
    expect(a.handleKey(key("L", { ctrlKey: true, shiftKey: true }))).toBe(true);
    await tick();
    expect(calls.writes).toHaveLength(1);
    g.readOnly = true;
    expect(a.handleKey(key("l", { metaKey: true, shiftKey: true }))).toBe(true);
    expect(notices.at(-1)).toEqual(["canvas_edit_busy_notice", undefined, undefined]);
    expect(await a.toggle()).toBe(false);
    expect(notices.at(-1)).toEqual(["canvas_edit_busy_notice", undefined, undefined]);
    g.readOnly = false;
    g.editing = true;
    expect(a.handleKey(key("l", { metaKey: true, shiftKey: true }))).toBe(false);
    g.editing = false;
    g.editable = false;
    expect(a.handleKey(key("l", { metaKey: true, shiftKey: true }))).toBe(false);
    expect(a.handleKey(key("x"))).toBe(false);
    expect(calls.writes).toHaveLength(1);
  });

  it("the menu entry follows the target filter, greyed out while read-only; none when not editable", async () => {
    const { a, f, g, calls } = setup();
    expect(a.menu()).toMatchObject([{ id: "filter-toggle", labelKey: "canvas_filter_on", icon: "mdi:filter-outline", disabled: false }, { id: "filter-by-cell", disabled: false }]);
    f.filters = { sheet: { range: block, columns: [] }, tables: [] };
    await a.refresh();
    expect(a.menu()).toMatchObject([{ labelKey: "canvas_filter_off", icon: "mdi:filter-remove-outline" }, { id: "filter-by-cell", disabled: true }]);
    g.readOnly = true;
    expect(a.menu()[0].disabled).toBe(true);
    g.readOnly = false;
    a.menu()[0].run();
    await tick();
    expect(calls.writes[0][1]).toEqual({ kind: "off" });
    g.editable = false;
    expect(a.menu()).toEqual([]);
  });
});

describe("the whole filter", () => {
  it("is cleared, applied again, and made by the active cell's value from the menu", async () => {
    const { a, calls, f, g, notices } = setup();
    f.filters = { sheet: null, tables: [{ ...tableOn, filter: { range: block, columns: [col(1, { values: ["An"] })] } }] };
    await a.refresh();
    g.active = { row: 2, col: 1 };
    expect(a.menu().map((m) => [m.id, m.disabled])).toEqual([["filter-toggle", false], ["filter-by-cell", false], ["filter-reapply", false], ["filter-clear-all", false]]);
    for (const m of a.menu().slice(1)) {
      m.run();
      await tick();
    }
    expect(calls.writes.map((w) => [w[1], w[4]])).toEqual([[{ kind: "cellValue", row: 2, col: 1 }, "T"], [{ kind: "reapply" }, "T"], [{ kind: "clearAll" }, "T"]]);
    expect(notices.map((n) => n[0])).toEqual(["canvas_filter_applied", "canvas_filter_reapplied", "canvas_filter_all_cleared"]);
    // The header row is not filtered; a criterion that is not evaluated is not applied again.
    g.active = { row: 0, col: 1 };
    f.filters = { sheet: null, tables: [{ ...tableOn, filter: { range: block, columns: [col(1, { other: true })] } }] };
    await a.refresh();
    expect(a.menu().map((m) => m.disabled)).toEqual([false, true, true, false]);
  });
});

describe("filter buttons of the layout's tables", () => {
  // Sales B2:D6 with a totals row 6, its filter on, column C filtered; Plain F2:G4 without buttons.
  const sales = { name: "Sales", range: rect(1, 1, 5, 3), headerRows: 1, totalsRows: 1, autoFilter: true, filteredCols: [2, 40] };
  const plain = { name: "Plain", range: rect(1, 5, 3, 6), headerRows: 1, totalsRows: 0 };
  const bare = { name: "Bare", range: rect(8, 0, 9, 1), headerRows: 0, totalsRows: 0, autoFilter: true };

  it("lists the tables with autoFilter: header and data rows, filtered columns as funnels", () => {
    expect(layoutTableFilters([sales, plain, bare])).toEqual([{ range: rect(1, 1, 4, 3), columns: [{ col: 2, values: [], blank: false, other: true }], table: "Sales" }]);
    expect(layoutTableFilters(null)).toEqual([]);
  });

  it("shows them until the filters are read, then the read ones; the popover reads first", async () => {
    const t = setup({ tables: () => [sales, plain] });
    // Before any read: the layout's buttons.
    expect(t.a.filters()).toEqual(layoutTableFilters([sales]));
    const geo: FilterGeometry = { boxes: (r) => [{ left: r.firstCol * 10, top: r.firstRow * 10, width: 10, height: 10 }] };
    const view = {} as ViewState;
    const buttons = filterButtons(geo, view, t.a.filters());
    expect(buttons.map((b) => [b.col, b.filtered, b.table])).toEqual([
      [1, false, "Sales"],
      [2, true, "Sales"],
      [3, false, "Sales"],
    ]);
    // The file's filters: the popover opens on them (a read first), with the table's range.
    const own = { name: "Sales", range: rect(1, 1, 5, 3), headerRows: 1, totalsRows: 1, filter: { range: rect(1, 1, 4, 3), columns: [col(2, { values: ["An"] })] } };
    t.f.filters = { sheet: null, tables: [own] };
    await t.a.openFor(buttons[1]);
    await tick();
    expect(t.calls.reads).toEqual(["S"]);
    expect(t.calls.values).toEqual([["S", 2, "en", "Sales"]]);
    const p = t.a.state().popover!;
    expect(p.range).toEqual(rect(1, 1, 4, 3));
    expect(p.table).toBe("Sales");
    expect(p.checked).toEqual(["An"]);
    // Read: the file's filters replace the layout's.
    expect(t.a.filters()).toEqual([{ ...own.filter, table: "Sales" }]);
  });

  it("no layout buttons in a file that cannot be edited", async () => {
    const t = setup({ tables: () => [sales] });
    t.g.editable = false;
    expect(t.a.filters()).toEqual([]);
    await t.a.openFor(button(2, "Sales"));
    expect(t.calls.reads).toEqual([]);
    expect(t.a.state().popover).toBeNull();
  });
});
