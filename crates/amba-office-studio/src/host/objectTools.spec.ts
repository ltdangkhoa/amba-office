// @vitest-environment jsdom
import type { GridChart } from "amba-office-render";
import { describe, expect, it } from "vitest";
import { error, file, open, rust, sheetT, t, wait } from "./shellPort.testkit";

const object = (anchor: number, kind: string, row: number, more: object = {}) =>
  ({ id: anchor + 2, anchor, name: `Object ${anchor}`, kind, from: { row, col: 1, dx: 0, dy: 0 }, width: 100, height: 40, native: true, list: { items: [] }, ...more }) as unknown as GridChart;
const PICTURE = object(0, "picture", 1);
const CHART = object(1, "chart", 5, { chart: { type: "column", title: "Sales", legend: "right", axisTitles: { category: null, value: null }, series: [{ values: "B2:B6" }] } });
const SHAPE = object(2, "shape", 9, { link: { url: "https://example.com/a", tooltip: "Go" } });
const LOCAL = object(3, "shape", 13, { link: { location: "Feb!B2", place: { sheet: "Feb", cell: "B2" } } });

/** A sheet with these objects. `write` answers their changes, `opened` says what becomes of a link. */
async function sheet(write: () => Promise<unknown> = async () => {}, opened: () => Promise<unknown> = async () => {}, over = {}) {
  const sent: [string, object][] = [];
  const links: string[] = [];
  const state = rust((cmd, args) => {
    if (cmd === "plugin:amba-office|open_link") return links.push((args as { address: string }).address), opened();
    if (cmd === "plugin:amba-office|undo") return Promise.resolve({ fileVersion: `v${++state.version}`, revisionId: "u1" });
    if (cmd !== "plugin:amba-office|change_object" && cmd !== "plugin:amba-office|edit_chart") return undefined;
    sent.push([cmd, args]);
    return write().then(() => ({ fileVersion: `v${++state.version}`, revisionId: `r${sent.length}`, recalculated: 0 }));
  });
  const e = await open(file(over));
  const show = async () => {
    e.shell.grid.view.value = { ...e.shell.grid.view.value, width: 900, height: 900 };
    e.shell.grid.charts.value = [PICTURE, CHART, SHAPE, LOCAL];
    await wait(5);
  };
  await show();
  /** The middle of an object, on the view. */
  const at = (c: GridChart) => {
    const box = e.shell.grid.geometry.value!.boxes({ firstRow: c.from.row, lastRow: c.from.row, firstCol: 1, lastCol: 1 }, e.shell.grid.view.value)[0];
    return [box.left + 50, box.top + 10] as const;
  };
  return { ...e, sent, links, state, show, at };
}

describe("pictures, shapes and charts", () => {
  it("a selected one goes with Delete, as one step to undo", async () => {
    const e = await sheet();
    expect(e.tools.pointer!.pickDrawing!(...e.at(PICTURE))).toBe(true);
    e.tools.pointer!.dragDrawing!.drop();
    expect(e.tools.drawing!()?.anchor).toBe(0);
    e.press("Delete");
    await wait();
    expect(e.sent).toEqual([["plugin:amba-office|change_object", { id: "f1", sheet: "Jan", anchor: 0, change: { kind: "delete" }, base: "v1" }]]);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    await e.shell.editor.undo();
    expect(e.shell.editor.undoStack.value).toHaveLength(0);
  });

  it("a chart has its tools in its own menu and at the front of the bar", async () => {
    const e = await sheet();
    const ids = () => e.bar.controls.value.map((c) => c.id);
    expect(ids().filter((id) => id.startsWith("chart-"))).toEqual([]);
    const [x, y] = e.at(CHART);
    expect(e.tools.objectMenu!({ x, y })!.map((i) => i.id)).toContain("chart-title-menu");
    expect(ids()[ids().indexOf("sep-zoom") + 1]).toBe("chart-title");
    e.bar.run("chart-type", "line");
    await wait();
    expect(e.sent).toEqual([["plugin:amba-office|edit_chart", { id: "f1", sheet: "Jan", anchor: 1, edit: { op: "set_chart_type", type: "line" }, base: "v1" }]]);
  });

  it("a change that fails while the file closes keeps it open, and says why", async () => {
    const e = await sheet(() => wait(20).then(() => Promise.reject(error("write"))));
    e.tools.pointer!.pickDrawing!(...e.at(PICTURE));
    e.tools.pointer!.dragDrawing!.drop();
    e.press("Delete");
    expect(await e.typing.finish()).toBe(false);
    expect(e.shell.notice.value).toContain(t("error_write"));
    expect(e.shell.editor.undoStack.value).toHaveLength(0);
    expect(await e.typing.finish()).toBe(true);
  });

  it("nothing is changed while a typed text is being written: it says so", async () => {
    const e = await sheet();
    e.tools.pointer!.pickDrawing!(...e.at(CHART));
    e.tools.pointer!.dragDrawing!.drop();
    e.state.write = () => wait(40) as Promise<void>;
    void e.type("7");
    await wait(5);
    e.shell.notice.value = null;
    e.bar.run("chart-type", "line");
    expect(e.shell.notice.value).toContain(sheetT("canvas_edit_busy_notice"));
    expect(await e.typing.finish()).toBe(true);
    expect(e.sent).toEqual([]);
  });

  it("a picture without a link gets one from the link box", async () => {
    const e = await sheet();
    const [x, y] = e.at(PICTURE);
    const add = e.tools.objectMenu!({ x, y })!;
    expect(add.map((i) => i.id)).toEqual(["drawing-link-add"]);
    add[0].run!();
    expect(e.drawings.link.dialog.value).toMatchObject({ anchor: 0, hasLink: false });
    await e.drawings.link.save({ mode: "url", url: "https://example.com", sheet: "", cell: "", name: "", tooltip: "" });
    expect(e.sent).toEqual([["plugin:amba-office|change_object", { id: "f1", sheet: "Jan", anchor: 0, change: { kind: "link", link: { url: "https://example.com" } }, base: "v1" }]]);
  });

  it("links of an old format are greyed out", async () => {
    const e = await sheet(undefined, undefined, { format: "xls", name: "a.xls" });
    const [x, y] = e.at(PICTURE);
    expect(e.tools.objectMenu!({ x, y })).toMatchObject([{ id: "drawing-link-add", disabled: true }]);
  });
});

describe("links of objects", () => {
  it("an address goes to the Rust side, also from a protected file; a refused one is said", async () => {
    const e = await sheet(undefined, () => Promise.reject(error("link_address", "invalid")), { readOnly: "disk" });
    expect(e.tools.pointer!.drawingLink!(...e.at(SHAPE), false)).toBe(true);
    await wait(5);
    expect(e.links).toEqual(["https://example.com/a"]);
    expect(e.shell.notice.value).toBe(t("error_link_address"));
    expect(e.sent).toEqual([]);
  });

  it("a place in the file is shown", async () => {
    const e = await sheet();
    expect(e.tools.pointer!.drawingLink!(...e.at(LOCAL), false)).toBe(true);
    await wait(60);
    expect(e.links).toEqual([]);
    expect(e.shell.currentSheet.value?.name).toBe("Feb");
    expect(e.shell.sel.active.value).toMatchObject({ row: 1, col: 1 });
  });
});
