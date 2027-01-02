// Drawings, charts, links, notes and pivot tables over a host in memory: what they write and record,
// and that a host without a tool's calls does not show it.
import { afterEach, describe, expect, it } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { drawingLinkForm, drawingLinkInput, parseSeriesInput, SheetDrawingLinkDialog, sheetText, type SheetMenuItem } from ".";
import { CHART, objectTools, PANEL, PICTURE, SHAPE } from "./sheetObjects.testkit";

const ids = (items: SheetMenuItem[] | null) => items?.map((i) => i.id) ?? null;
const run = (items: SheetMenuItem[] | null, id: string) => items!.flatMap((i) => [i, ...(i.children ?? [])]).find((i) => i.id === id)!.run();

afterEach(() => void (document.body.innerHTML = ""));

describe("useSheetDrawings", () => {
  it("moves a dragged object and deletes the selected one, each with its undo", async () => {
    const t = await objectTools();
    const p = t.at(PICTURE);
    expect(t.drawings.press(p.x, p.y)).toBe(true);
    t.drawings.onMove(new MouseEvent("pointermove") as PointerEvent, { x: p.x, y: p.y + 40 });
    expect(t.drawings.ghost.value?.anchor).toBe(0);
    t.drawings.onUp();
    await flushPromises();
    expect(t.sent[0].slice(0, 3)).toEqual(["moveDrawing", "Data", 0]);
    await t.editor.undo();
    expect(t.sent.at(-1)!.slice(0, 2)).toEqual(["revertOwnerEdit", "r1"]);
    t.pick(PICTURE);
    t.drawings.handleKey(new KeyboardEvent("keydown", { key: "Delete" }));
    await flushPromises();
    expect(t.sent.at(-1)!.slice(0, 3)).toEqual(["deleteDrawing", "Data", 0]);
    expect(t.said.at(-1)).toEqual(["canvas_deleted", { what: "Object 0" }]);
  });

  it("draws a new chart of the selected cells, selects it when it shows, and takes it back", async () => {
    const t = await objectTools();
    expect(t.drawings.chart.insertOptions().map((c) => c.value).slice(0, 2)).toEqual(["column", "column_stacked"]);
    t.drawings.chart.runBar("insertChart", "line");
    await flushPromises();
    const [call, sheet, chart] = t.sent[0] as [string, string, { ranges: unknown; type: string; place: { firstCol: number; lastCol: number } }];
    expect([call, sheet, chart.type]).toEqual(["addChart", "Data", "line"]);
    expect(chart.ranges).toEqual([{ firstRow: 0, firstCol: 0, lastRow: 6, lastCol: 2 }]);
    // Beside the filled cells around the one that is selected.
    expect(chart.place.firstCol).toBe(3);
    t.charts.value = [...t.charts.value!, { ...CHART, anchor: 3, id: 9, from: { ...CHART.from, row: 14 } }];
    await flushPromises();
    expect(t.drawings.selected.value?.anchor).toBe(3);
    await t.editor.undo();
    expect(t.sent.at(-1)!.slice(0, 2)).toEqual(["revertOwnerEdit", "r1"]);
    const viewer = await objectTools({ addChart: undefined });
    expect(viewer.drawings.chart.insertOptions()).toEqual([]);
  });

  it("changes a chart from the bar and from its menu, and keeps it selected after the reload", async () => {
    const t = await objectTools();
    t.pick(CHART);
    expect(t.drawings.chart.barControls().map((c) => c.id)).toEqual(["chart-title", "chart-axis", "chart-legend", "chart-type", "chart-data", "sep-chart"]);
    t.answers.push("New title", "B2:B9; A2:A9", "not a range");
    t.drawings.chart.runBar("chart-title", "edit");
    await flushPromises();
    expect(t.asked[0]).toMatchObject({ title: "Edit chart title", defaultValue: "Sales" });
    expect(t.sent.at(-1)!.slice(0, 4)).toEqual(["editChart", "Data", 1, { op: "set_chart_title", text: "New title" }]);
    t.charts.value = [...t.charts.value!];
    await flushPromises();
    expect(t.drawings.selected.value?.anchor).toBe(1);
    run(t.drawings.objectMenu(t.at(CHART)), "chart-data");
    await flushPromises();
    expect(t.asked[1]).toMatchObject({ defaultValue: "B2:B6; A2:A6", placeholder: "B2:B6; A2:A6" });
    expect(t.sent.at(-1)![3]).toEqual({ op: "set_chart_series_range", series: 0, values: "B2:B9", categories: "A2:A9" });
    t.drawings.chart.runBar("chart-data");
    await flushPromises();
    expect(t.said.at(-1)).toEqual(["canvas_chart_range_invalid", { range: "not a range" }]);
    run(t.drawings.objectMenu(null), "chart-legend-top");
    await flushPromises();
    expect(t.sent.at(-1)![3]).toEqual({ op: "set_chart_legend", position: "top" });
  });

  it("names the reason on a format whose charts cannot be written", async () => {
    const t = await objectTools({}, "old.xls");
    t.pick(CHART);
    const bar = t.drawings.chart.barControls();
    expect(bar[0]).toMatchObject({ disabled: true, label: "Chart title · A .xls file can't edit charts. Save it as .xlsx to use this." });
    expect(t.drawings.objectMenu(t.at(SHAPE))![0]).toMatchObject({ id: "drawing-link-edit", disabled: true, hint: sheetText("canvas_xls_refused") });
  });

  it("reads a typed series range", () => {
    expect(parseSeriesInput("2 = 'My sheet'!C2:C6")).toEqual({ series: 1, values: "'My sheet'!C2:C6" });
    expect(parseSeriesInput("SUM(B2:B6)")).toBeNull();
  });

  it("shows only what the host can write", async () => {
    const t = await objectTools({ editChart: undefined, setDrawingLink: undefined, deleteDrawing: undefined });
    const p = t.at(PICTURE);
    t.drawings.press(p.x, p.y);
    expect(t.drawings.dragging()).toBe(false);
    t.drawings.handleKey(new KeyboardEvent("keydown", { key: "Delete" }));
    expect([t.drawings.objectMenu(t.at(CHART)), t.drawings.objectMenu(t.at(SHAPE))]).toEqual([null, null]);
    t.pick(CHART);
    expect([t.drawings.chart.barControls(), t.drawings.chart.runBar("chart-title", "none"), t.drawings.objectMenu(null)]).toEqual([[], false, null]);
    await flushPromises();
    expect([t.sent, t.said]).toEqual([[], []]);
  });
});

describe("the link of a drawing", () => {
  const dialog = (t: Awaited<ReturnType<typeof objectTools>>) => mount(SheetDrawingLinkDialog, { props: { link: t.drawings.link, text: sheetText } });
  const by = (id: string) => `[data-testid="drawing-link-${id}"]`;

  it("is changed in the dialog as one write with its undo", async () => {
    const t = await objectTools();
    run(t.drawings.objectMenu(t.at(SHAPE)), "drawing-link-edit");
    const w = dialog(t);
    expect((w.get(by("url")).element as HTMLInputElement).value).toBe("https://example.com/a");
    await w.get(by("tab-place")).trigger("click");
    await w.get(by("sheet")).setValue("Other");
    await w.get(by("cell")).setValue("b2");
    await w.get(by("dialog")).trigger("keydown", { key: "Enter" });
    await flushPromises();
    expect(t.sent.at(-1)!.slice(0, 4)).toEqual(["setDrawingLink", "Data", 2, { location: "'Other'!B2", tooltip: "Go" }]);
    expect(w.emitted("done")).toHaveLength(1);
    expect(t.drawings.link.dialog.value).toBeNull();
    await t.editor.undo();
    expect(t.sent.at(-1)![0]).toBe("revertOwnerEdit");
  });

  it("shows what is wrong inside the dialog", async () => {
    const t = await objectTools({
      setDrawingLink: async () => {
        throw { kind: "invalid", message: "bad drawing link: no such scheme" };
      },
    });
    t.drawings.link.open(PICTURE);
    const w = dialog(t);
    await w.get(by("save")).trigger("click");
    expect(w.get(by("error")).text()).toBe("Type a web address");
    await w.get(by("url")).setValue("x:y");
    await w.get(by("save")).trigger("click");
    await flushPromises();
    expect(w.get(by("error")).text()).toBe("This link can't be saved: no such scheme");
    expect(t.said).toEqual([]);
  });

  it("reads and writes places and defined names", () => {
    const form = drawingLinkForm({ location: "'It''s'!$B$2" } as never, "Data");
    expect(form).toMatchObject({ mode: "place", sheet: "It's", cell: "B2" });
    expect(drawingLinkInput(form)).toEqual({ link: { location: "'It''s'!B2" } });
    expect(drawingLinkInput({ ...form, sheet: "", name: "" })).toEqual({ error: "canvas_dlink_name_empty" });
  });
});

describe("useSheetLinks", () => {
  it("hands a web address to the host and jumps to a place, with a notice when it cannot", async () => {
    const t = await objectTools();
    const p = t.at(SHAPE);
    expect(t.links.press(p.x, p.y, false)).toBe(true);
    await flushPromises();
    expect(t.opened).toEqual(["https://example.com/a"]);
    expect(t.links.press(p.x, p.y, true)).toBe(true);
    expect(t.drawings.selected.value?.anchor).toBe(2);
    await t.links.jumpTo("other", 4, 2);
    expect([t.activeSheetIndex.value, t.active.value]).toEqual([1, { row: 4, col: 2 }]);
    await t.links.jumpTo("Notes", 0, 0);
    await t.links.jumpTo("Gone", 0, 0);
    expect(t.keys()).toEqual(["Sheet 'Notes' is hidden", "There is no sheet 'Gone' in this file"]);
  });

  it("shows the hand and the tooltip over a linked drawing only", async () => {
    const t = await objectTools();
    const el = t.scroller.value!;
    const p = t.at(SHAPE);
    el.dispatchEvent(new MouseEvent("mousemove", { clientX: p.x, clientY: p.y }));
    expect([el.style.cursor, el.title]).toEqual(["pointer", "Go"]);
    el.dispatchEvent(new MouseEvent("mousemove", { clientX: 1, clientY: 1 }));
    expect([el.style.cursor, el.title]).toEqual(["", ""]);
  });
});

describe("useSheetCellActions", () => {
  it("clears, comments and links the active cell, one write each", async () => {
    const t = await objectTools();
    expect(t.cells.menuItems().map((i) => i.label)).toEqual(["Clear contents", "Edit comment", "Link"]);
    t.cells.openComment();
    expect(t.cells.dialog.value).toMatchObject({ kind: "comment", text: "Check", exists: true });
    await t.cells.saveComment("Checked");
    expect(t.sent.at(-1)!.slice(0, 4)).toEqual(["editNote", "Data", 1, 1]);
    expect(t.cells.handleKey(new KeyboardEvent("keydown", { key: "k", ctrlKey: true, cancelable: true }))).toBe(true);
    await t.cells.saveLink("https://example.com/c");
    expect(t.keys()).toEqual(["canvas_note_saved", "canvas_link_saved"]);
    t.several.value = { firstRow: 0, lastRow: 2, firstCol: 0, lastCol: 1 };
    expect(t.cells.handleKey(new KeyboardEvent("keydown", { key: "Delete", cancelable: true }))).toBe(true);
    await flushPromises();
    expect(t.sent.at(-1)!.slice(0, 3)).toEqual(["clearContents", "Data", [{ firstRow: 0, lastRow: 2, firstCol: 0, lastCol: 1 }]]);
  });

  it("hands a cell's web address to the host", async () => {
    const t = await objectTools();
    expect(t.cells.onClick(new MouseEvent("click", { ctrlKey: true, cancelable: true }), { row: 2, col: 1 })).toBe(true);
    await flushPromises();
    expect(t.opened).toEqual(["https://example.com/b"]);
  });

  it("shows only what the host can write", async () => {
    const link = () => new KeyboardEvent("keydown", { key: "k", ctrlKey: true, cancelable: true });
    const read = await objectTools({ editNote: undefined });
    expect([ids(read.cells.menuItems()), read.cells.notes.value?.comments.length, read.cells.handleKey(link())]).toEqual([["clear-contents"], 1, false]);
    read.cells.openComment();
    expect(read.cells.dialog.value).toBeNull();
    const none = await objectTools({ editNote: undefined, readNotes: undefined, clearContents: undefined });
    none.several.value = { firstRow: 0, lastRow: 2, firstCol: 0, lastCol: 1 };
    expect([none.cells.menuItems(), none.cells.notes.value, none.cells.handleKey(new KeyboardEvent("keydown", { key: "Delete" }))]).toEqual([[], null, false]);
    expect(await none.cells.clearContents()).toBe(false);
  });
});

describe("pivot tables", () => {
  it("refreshes, creates and rearranges a pivot table, one write each", async () => {
    const t = await objectTools();
    expect([t.pivot, t.fields, t.create].flatMap((x) => ids(x.menuItems()))).toEqual(["pivot-refresh", "pivot-fields", "pivot-create"]);
    t.pivot.fileAction()!.run();
    await flushPromises();
    expect(t.sent.at(-1)!.slice(0, 3)).toEqual(["refreshPivot", "Data", null]);
    await t.create.open();
    expect(t.create.dialog.value?.headers).toEqual(["Name", "Qty"]);
    await t.create.confirm({ rows: ["Name"], group: "", cols: [], value: ["Qty"], agg: "sum", filters: [], at: null });
    expect(t.sent.at(-1)![1]).toMatchObject({ source: "Data!A1:B10", rows: ["Name"], at: null });
    await t.fields.open("Data", "PT");
    t.fields.change((s) => ({ ...s, totals: false }));
    await t.fields.apply();
    expect(t.sent.at(-1)![1]).toMatchObject({ sheet: "Data", name: "PT", totals: false });
    expect(t.keys()).toEqual(["canvas_pivot_refreshed", "canvas_pivot_created"]);
  });

  it("are not offered without the host's calls", async () => {
    const t = await objectTools({ refreshPivot: undefined, createPivot: undefined, editPivot: undefined });
    expect([t.pivot.menuItems(), t.pivot.fileAction(), t.create.menuItems(), t.fields.menuItems()]).toEqual([[], null, [], []]);
    await t.fields.open("Data", "PT");
    await t.create.open();
    expect([t.fields.state.value, t.create.dialog.value, await t.pivot.refresh(null)]).toEqual([null, null, false]);
    const none = await objectTools({ listPivots: undefined, planSort: undefined, pivotPanel: undefined });
    expect([none.pivot.pivots.value, none.pivot.menuItems(), none.create.menuItems(), none.fields.menuItems()]).toEqual([[], [], [], []]);
  });

  it("words a refusal by its code, and shows the host's own text for one it does not know", async () => {
    const refuse = (write: string, more: object) => async () => {
      throw { kind: "invalid", message: `pivot_${write}_refused[any]: host text`, ...more };
    };
    const t = await objectTools({
      listPivots: async () => ({ fileVersion: "v", pivots: [{ sheet: "Data", name: "PT", location: "A1:C5", refreshable: false, notice: "host text", code: "value_sort" }] }),
      refreshPivot: refuse("refresh", { code: "growth_blocked", params: { cell: "E9" } }),
      createPivot: refuse("create", { code: "duplicate_header", params: { field: "Qty" } }),
      editPivot: refuse("edit", { code: "brand_new" }),
      pivotPanel: async () => ({ fileVersion: "v", panel: { ...PANEL, notice: "host text", code: "layout_edit" } }),
    });
    const why = "This pivot can't be refreshed yet: sorting by value";
    expect([t.pivot.menuItems()[0].label, t.pivot.fileAction()!.title]).toEqual([`Refresh pivot — ${why}`, `PT: ${why}`]);
    await t.pivot.refresh("PT");
    await t.create.open();
    await t.create.confirm({ rows: ["Name"], group: "", cols: [], value: ["Qty"], agg: "sum", filters: [], at: null });
    await t.fields.open("Data", "PT");
    expect(t.fields.saved.value?.notice).toBe("The layout of this pivot can't be changed yet.");
    t.fields.change((s) => ({ ...s, totals: false }));
    await t.fields.apply();
    expect(t.said).toEqual([
      ["canvas_pivot_refused", { reason: "The larger pivot would overwrite cell E9, which holds data. Make room, then refresh." }],
      ["canvas_pivot_refused", { reason: 'The header "Qty" is used twice. Every source column needs its own name.' }],
      ["canvas_pivot_refused", { reason: "host text" }],
    ]);
  });
});
