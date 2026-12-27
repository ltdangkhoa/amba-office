// @vitest-environment jsdom
import { pivotFieldModel } from "amba-office-render";
import { describe, expect, it } from "vitest";
import { A1, error, file, open, rust, sheetT, t, wait } from "./shellPort.testkit";

const LISTED = { sheet: "Jan", name: "PivotTable1", location: "A1:B4", refreshable: true, notice: null };
const PANEL = {
  sheet: "Jan",
  name: "PivotTable1",
  location: "A1:B4",
  fields: [{ name: "Region", kind: "text" }, { name: "Amount", kind: "number" }],
  rows: [{ field: "Region", group: null }],
  cols: [],
  values: [{ field: "Amount", agg: "sum", format: null }],
  filters: [],
  layout: "compact",
  totals: true,
  notice: null,
};

/** A sheet with a pivot in A1:B4. `write` answers its changes. */
async function sheet(write: () => Promise<unknown> = async () => {}, listed: object = LISTED, over = {}) {
  const sent: [string, object][] = [];
  const state = rust((cmd, args) => {
    if (cmd === "plugin:amba-office-tauri|pivots") return Promise.resolve({ fileVersion: `v${state.version}`, pivots: [listed] });
    if (cmd === "plugin:amba-office-tauri|pivot_fields") return Promise.resolve({ fileVersion: `v${state.version}`, panel: PANEL });
    if (cmd === "plugin:amba-office-tauri|sort_plan") return Promise.resolve({ range: { ...A1, lastRow: 3, lastCol: 1 }, header: true, headers: ["Region", "Amount"] });
    if (!/^plugin:amba-office-tauri\|(create|edit|refresh)_pivot$/.test(cmd)) return undefined;
    sent.push([cmd, args]);
    return write().then(() => ({ fileVersion: `v${++state.version}`, revisionId: `r${sent.length}`, recalculated: 0, sheet: "Feb", name: "PivotTable2" }));
  });
  const e = await open(file(over));
  const item = (id: string) => e.tools.menuItems!().find((i) => i.id === id);
  return { ...e, sent, state, item };
}
const refusal = (write: string, code: string, params: object) => ({ ...error(code, "invalid"), message: `pivot_${write}_refused[${code}]: words of the engine`, params });

describe("pivot tables", () => {
  it("are refreshed from the cell menu, each as one step to undo", async () => {
    const e = await sheet();
    e.item("pivot-refresh")!.run!();
    await wait();
    expect(e.sent).toEqual([["plugin:amba-office-tauri|refresh_pivot", { id: "f1", sheet: "Jan", name: "PivotTable1", base: "v1" }]]);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    e.pivots.pivot.fileAction()!.run();
    await wait();
    expect(e.sent[1][1]).toMatchObject({ name: null, base: "v2" });
    e.shell.sel.select(8, 8);
    expect(e.item("pivot-refresh")).toBeUndefined();
  });

  it("the button for all of them comes with the list, and stays while the file is written and read again", async () => {
    let listed = () => {};
    const state = rust((cmd) => {
      if (cmd === "plugin:amba-office-tauri|pivots") return new Promise((done) => (listed = () => done({ fileVersion: `v${state.version}`, pivots: [LISTED] })));
      if (cmd === "plugin:amba-office-tauri|refresh_pivot") return Promise.resolve({ fileVersion: `v${++state.version}`, revisionId: "r1", recalculated: 0 });
      return undefined;
    });
    const e = await open(file());
    expect(e.pivots.refreshAll.value).toBeNull();
    listed();
    await wait();
    expect(e.pivots.refreshAll.value).toMatchObject({ disabled: false, title: sheetT("canvas_pivot_refresh_all_tip") });
    e.pivots.refreshAll.value!.run();
    await wait();
    listed();
    await wait();
    expect(e.pivots.refreshAll.value).toMatchObject({ disabled: false });
    e.shell.tabs.select("Feb");
    await wait();
    expect(e.pivots.refreshAll.value).toBeNull();
  });

  it("say in the person's language why one is not refreshed", async () => {
    const e = await sheet(() => Promise.reject(refusal("refresh", "calc_field", {})));
    const why = sheetT("canvas_pivot_refusal_refresh", { feature: sheetT("canvas_pivot_refusal_feature_calc_field") });
    e.item("pivot-refresh")!.run!();
    await wait();
    expect(e.shell.notice.value).toContain(why);
    expect(e.shell.editor.undoStack.value).toHaveLength(0);
  });

  it("one that cannot be refreshed is greyed out with the reason", async () => {
    const e = await sheet(undefined, { ...LISTED, refreshable: false, notice: "words of the engine", code: "calc_field", params: {} });
    expect(e.item("pivot-refresh")).toMatchObject({ disabled: true });
    expect(e.item("pivot-refresh")!.label).toContain(sheetT("canvas_pivot_refusal_feature_calc_field"));
    expect(e.pivots.pivot.fileAction()!.disabled).toBe(true);
  });

  it("a new one is made from the cells around, and its sheet and its fields are shown", async () => {
    const e = await sheet();
    e.item("pivot-create")!.run!();
    await wait();
    const { dialog, confirm } = e.pivots.create;
    expect(dialog.value).toMatchObject({ sheet: "Jan", headers: ["Region", "Amount"] });
    await confirm({ rows: ["Region"], cols: [], filters: [], values: [{ field: "Amount", agg: "sum" }], group: null, at: null } as never);
    expect(e.sent[0]).toMatchObject(["plugin:amba-office-tauri|create_pivot", { id: "f1", pivot: { source: "Jan!A1:B4", rows: ["Region"], at: null }, base: "v1" }]);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    await wait();
    expect(e.pivots.fields.state.value).not.toBeNull();
  });

  it("closing waits for a change of the fields that still pauses, and one that failed keeps the file open", async () => {
    let fails = false;
    const e = await sheet(async () => {
      await wait(20);
      if (fails) throw error("write");
    });
    await e.pivots.fields.open("Jan", "PivotTable1");
    const totals = () => e.pivots.fields.change((s) => ({ ...s, totals: !s.totals }));
    totals();
    expect(e.sent).toEqual([]);
    expect(e.pivots.waits()).toBe(true);
    expect(await e.typing.finish()).toBe(true);
    expect(e.sent).toMatchObject([["plugin:amba-office-tauri|edit_pivot", { pivot: { sheet: "Jan", name: "PivotTable1", rows: ["Region"], totals: false }, base: "v1" }]]);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    fails = true;
    totals();
    expect(await e.typing.finish()).toBe(false);
    expect(e.shell.notice.value).toContain(t("error_write"));
    // The panel is back on the saved pivot, so nothing holds the file open any more.
    expect(pivotFieldModel.sameState(e.pivots.fields.state.value!, pivotFieldModel.stateOf(PANEL as never))).toBe(true);
    expect(await e.typing.finish()).toBe(true);
  });

  it("are not offered in the older formats", async () => {
    for (const over of [{ format: "xls", name: "a.xls" }, { format: "xlsb", name: "a.xlsb" }, { format: "csv", name: "a.csv", readOnly: "format" }]) {
      const e = await sheet(undefined, LISTED, over);
      expect(e.tools.menuItems!().filter((i) => i.id.startsWith("pivot"))).toEqual([]);
      expect(e.pivots.pivot.fileAction()).toBeNull();
    }
  });
});
