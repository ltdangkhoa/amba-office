// The "Create pivot" dialog over a fake host port: the range title, the header lists, the
// starting choices and focus, OK / Enter with the choices, "This sheet at cell" with a bad and
// a good cell, Esc / Cancel, keys kept inside, the class hooks, vi, and `pivotRangeA1`.
import { describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, ref } from "vue";
import { mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import PivotCreateDialog from "./PivotCreateDialog.vue";
import { pivotRangeA1, type PivotCreateDialogState, type PivotCreatePort } from "./pivot";

const DIALOG: PivotCreateDialogState = { sheet: "Data", range: { firstRow: 1, lastRow: 39, firstCol: 1, lastCol: 4 }, headers: ["Date", "Region", "", "Product", "Amount"] };

function port(dialog: PivotCreateDialogState = DIALOG) {
  const p: PivotCreatePort = { dialog: ref(dialog), confirm: vi.fn(async () => {}), cancel: vi.fn() };
  return p;
}
const opts = (w: ReturnType<typeof mount>, id: string) => w.findAll(`[data-testid="${id}"] option`).map((o) => o.text());
const picked = (w: ReturnType<typeof mount>, id: string) => (w.get(`[data-testid="${id}"]`).element as HTMLSelectElement).selectedOptions;

describe("PivotCreateDialog", () => {
  it("names the range, lists the headers and starts on the first row field and the last value", async () => {
    const w = mount(PivotCreateDialog, { props: { create: port() }, attachTo: document.body });
    await nextTick();
    await nextTick();
    const dlg = w.get('[data-testid="canvas-pivot-dialog"]');
    expect(dlg.classes()).toContain("canvas-pivot-dialog");
    expect(dlg.attributes("aria-label")).toBe("Create pivot from B2:E40");
    expect(dlg.text()).toContain("Create pivot from B2:E40");
    expect(w.find('[data-testid="canvas-pivot-help"]').exists()).toBe(true);
    expect(w.find('[data-testid="canvas-pivot-group-help"]').exists()).toBe(true);
    expect(w.findAll(".lbl").map((x) => x.text())).toEqual(["Rows", "Group dates", "Columns", "Values", "Filters", "Place in"]);
    for (const id of ["canvas-pivot-rows", "canvas-pivot-cols", "canvas-pivot-value", "canvas-pivot-filters"]) {
      expect(opts(w, id)).toEqual(["Date", "Region", "Product", "Amount"]);
      expect(w.get(`[data-testid="${id}"]`).attributes("size")).toBe("4");
    }
    expect(opts(w, "canvas-pivot-group")).toEqual(["No grouping", "Years", "Quarters", "Months"]);
    expect(opts(w, "canvas-pivot-agg")).toEqual(["Sum", "Count", "Average", "Min", "Max"]);
    expect([...picked(w, "canvas-pivot-rows")].map((o) => o.value)).toEqual(["Date"]);
    expect([...picked(w, "canvas-pivot-value")].map((o) => o.value)).toEqual(["Amount"]);
    expect(document.activeElement).toBe(w.get('[data-testid="canvas-pivot-rows"]').element);
    expect(w.get('[data-testid="canvas-pivot-new-sheet"]').element).toHaveProperty("checked", true);
    expect(w.get('[data-testid="canvas-pivot-at"]').attributes("disabled")).toBeDefined();
    const ok = w.get('[data-testid="canvas-pivot-ok"]');
    expect(ok.classes()).toEqual(expect.arrayContaining(["pivot-btn", "primary"]));
    expect(ok.text()).toBe("Create pivot");
    for (const c of ["row", "pivot-select", "pivot-cell"]) expect(w.find(`.${c}`).exists(), c).toBe(true);
    w.unmount();
  });

  it("OK and Enter create with the choices, with done", async () => {
    const p = port();
    const w = mount(PivotCreateDialog, { props: { create: p }, attachTo: document.body });
    await w.get('[data-testid="canvas-pivot-rows"]').setValue(["Date", "Region"]);
    await w.get('[data-testid="canvas-pivot-group"]').setValue("months");
    await w.get('[data-testid="canvas-pivot-cols"]').setValue(["Product"]);
    await w.get('[data-testid="canvas-pivot-agg"]').setValue("average");
    await w.get('[data-testid="canvas-pivot-filters"]').setValue(["Region"]);
    await w.get('[data-testid="canvas-pivot-ok"]').trigger("click");
    expect(p.confirm).toHaveBeenCalledWith({ rows: ["Date", "Region"], group: "months", cols: ["Product"], value: ["Amount"], agg: "average", filters: ["Region"], at: null });
    expect(w.emitted("done")).toHaveLength(1);
    w.unmount();

    const q = port();
    const e = mount(PivotCreateDialog, { props: { create: q }, attachTo: document.body });
    await e.get('[data-testid="canvas-pivot-dialog"]').trigger("keydown", { key: "Enter" });
    expect(q.confirm).toHaveBeenCalledWith({ rows: ["Date"], group: "", cols: [], value: ["Amount"], agg: "sum", filters: [], at: null });
    e.unmount();
  });

  it("needs a cell for this sheet, and nothing to pivot keeps OK off", async () => {
    const p = port();
    const w = mount(PivotCreateDialog, { props: { create: p }, attachTo: document.body });
    await w.get('[data-testid="canvas-pivot-here"]').setValue(true);
    expect(w.get('[data-testid="canvas-pivot-at"]').attributes("disabled")).toBeUndefined();
    await w.get('[data-testid="canvas-pivot-at"]').setValue("H2:");
    expect(w.get('[data-testid="canvas-pivot-ok"]').attributes("disabled")).toBeDefined();
    await w.get('[data-testid="canvas-pivot-dialog"]').trigger("keydown", { key: "Enter" });
    await w.get('[data-testid="canvas-pivot-ok"]').trigger("click");
    expect(p.confirm).not.toHaveBeenCalled();
    expect(w.emitted("done")).toBeUndefined();
    await w.get('[data-testid="canvas-pivot-at"]').setValue(" h12 ");
    expect(w.get('[data-testid="canvas-pivot-ok"]').attributes("disabled")).toBeUndefined();
    await w.get('[data-testid="canvas-pivot-ok"]').trigger("click");
    expect(p.confirm).toHaveBeenCalledWith(expect.objectContaining({ at: " h12 " }));
    await w.get('[data-testid="canvas-pivot-new-sheet"]').setValue(true);
    expect(w.get('[data-testid="canvas-pivot-at"]').attributes("disabled")).toBeDefined();
    await w.get('[data-testid="canvas-pivot-here"]').setValue(true);
    await w.get('[data-testid="canvas-pivot-new-sheet"]').setValue(true);
    await w.get('[data-testid="canvas-pivot-at"]').trigger("focus");
    expect(w.get('[data-testid="canvas-pivot-new-sheet"]').element).toHaveProperty("checked", true);
    await w.get('[data-testid="canvas-pivot-value"]').setValue([]);
    expect(w.get('[data-testid="canvas-pivot-ok"]').attributes("disabled")).toBeDefined();
    w.unmount();
  });

  it("Esc and Cancel cancel, with done; keys stay in the dialog", async () => {
    const p = port();
    const w = mount(PivotCreateDialog, { props: { create: p }, attachTo: document.body });
    const outside = vi.fn();
    document.body.addEventListener("keydown", outside);
    await w.get('[data-testid="canvas-pivot-dialog"]').trigger("keydown", { key: "Escape" });
    await w.get('[data-testid="canvas-pivot-dialog"]').trigger("keydown", { key: "x" });
    expect(outside).not.toHaveBeenCalled();
    document.body.removeEventListener("keydown", outside);
    const cancel = w.findAll("button.pivot-btn").find((b) => b.text() === "Cancel")!;
    await cancel.trigger("click");
    expect(p.cancel).toHaveBeenCalledTimes(2);
    expect(w.emitted("done")).toHaveLength(2);
    expect(p.confirm).not.toHaveBeenCalled();
    w.unmount();
  });

  it("speaks Vietnamese", () => {
    const create = port({ range: { firstRow: 0, lastRow: 0, firstCol: 27, lastCol: 27 }, headers: ["A", "B"] });
    const Host = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(PivotCreateDialog, { create });
      },
    });
    const w = mount(Host, { attachTo: document.body });
    expect(w.get('[data-testid="canvas-pivot-dialog"]').attributes("aria-label")).toBe("Tạo pivot từ AB1:AB1");
    expect(w.findAll(".lbl").map((x) => x.text())).toEqual(["Hàng", "Nhóm ngày", "Cột", "Giá trị", "Bộ lọc", "Đặt tại"]);
    expect(w.get('[data-testid="canvas-pivot-rows"]').attributes("size")).toBe("2");
    expect(w.findAll("button.pivot-btn").map((b) => b.text())).toEqual(["Huỷ", "Tạo pivot"]);
    w.unmount();
  });
});

describe("pivotRangeA1", () => {
  it("writes both corners of a 0-based block", () => {
    expect(pivotRangeA1({ firstRow: 1, lastRow: 39, firstCol: 1, lastCol: 4 })).toBe("B2:E40");
    expect(pivotRangeA1({ firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 0 })).toBe("A1:A1");
    expect(pivotRangeA1({ firstRow: 9, lastRow: 1048575, firstCol: 25, lastCol: 16383 })).toBe("Z10:XFD1048576");
  });
});
