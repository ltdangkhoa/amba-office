// The "Sort…" dialog over a fake host port: the range in the title, the columns named by their
// header cells while "My data has headers" is on, the select focused, Enter / OK confirming the
// choices, Esc / Cancel cancelling, and vi strings.
import { describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, ref } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import SortDialog from "./SortDialog.vue";
import type { SortDialogPort, SortDialogState } from "./sortFilter";

function port(over: Partial<SortDialogState> = {}) {
  const p: SortDialogPort = {
    dialog: ref<SortDialogState | null>({ range: { firstRow: 1, lastRow: 9, firstCol: 1, lastCol: 3 }, keyCol: 2, descending: false, header: true, headers: ["Name", " City ", ""], ...over }),
    confirm: vi.fn(async () => {}),
    cancel: vi.fn(),
  };
  return p;
}

const options = (w: ReturnType<typeof mount>, id: string) => w.findAll(`[data-testid="${id}"] option`).map((o) => o.text());

describe("SortDialog", () => {
  it("names the range and the columns by their headers; the header box renames them", async () => {
    const p = port();
    const w = mount(SortDialog, { props: { sort: p }, attachTo: document.body });
    await nextTick();
    await nextTick();
    const dlg = w.get('[data-testid="canvas-sort-dialog"]');
    expect(dlg.attributes("aria-label")).toBe("Sort B2:D10");
    expect(dlg.classes()).toContain("canvas-sort-dialog");
    expect(document.activeElement).toBe(w.get('[data-testid="canvas-sort-col"]').element);
    expect(options(w, "canvas-sort-col")).toEqual(["Column B: Name", "Column C: City", "Column D"]);
    expect((w.get('[data-testid="canvas-sort-col"]').element as HTMLSelectElement).value).toBe("2");
    expect(options(w, "canvas-sort-order")).toEqual(["Sort A → Z", "Sort Z → A"]);
    expect((w.get('[data-testid="canvas-sort-header"]').element as HTMLInputElement).checked).toBe(true);
    expect(w.find('[data-testid="canvas-sort-help"]').exists()).toBe(true);
    await w.get('[data-testid="canvas-sort-header"]').setValue(false);
    expect(options(w, "canvas-sort-col")).toEqual(["Column B", "Column C", "Column D"]);
    w.unmount();
  });

  it("OK and Enter confirm the choices; done is emitted", async () => {
    const p = port();
    const w = mount(SortDialog, { props: { sort: p }, attachTo: document.body });
    await w.get('[data-testid="canvas-sort-col"]').setValue("1");
    await w.get('[data-testid="canvas-sort-order"]').setValue("true");
    await w.get('[data-testid="canvas-sort-ok"]').trigger("click");
    expect(p.confirm).toHaveBeenLastCalledWith({ keyCol: 1, descending: true, header: true });
    await w.get('[data-testid="canvas-sort-header"]').setValue(false);
    await w.get('[data-testid="canvas-sort-col"]').trigger("keydown", { key: "Enter" });
    expect(p.confirm).toHaveBeenLastCalledWith({ keyCol: 1, descending: true, header: false });
    expect(w.get('[data-testid="canvas-sort-ok"]').classes()).toEqual(expect.arrayContaining(["canvas-sort-btn", "primary"]));
    expect(w.emitted("done")).toHaveLength(2);
    expect(p.cancel).not.toHaveBeenCalled();
    w.unmount();
  });

  it("adds and removes levels; a column is taken once", async () => {
    const p = port({ maxKeys: 3 });
    const w = mount(SortDialog, { props: { sort: p }, attachTo: document.body });
    const add = () => w.get('[data-testid="canvas-sort-add"]');
    await add().trigger("click");
    await add().trigger("click");
    await nextTick();
    const then = () => w.findAll('[data-testid="canvas-sort-then-col"]');
    expect(then().map((s) => (s.element as HTMLSelectElement).value)).toEqual(["1", "3"]);
    expect(document.activeElement).toBe(then()[1].element);
    expect(add().attributes("disabled")).toBeDefined();
    const free = then()[0].findAll("option").map((o) => o.attributes("disabled") === undefined);
    expect(free).toEqual([true, false, false]);
    await w.findAll('[data-testid="canvas-sort-then-order"]')[0].setValue("true");
    await w.findAll('[data-testid="canvas-sort-remove"]')[1].trigger("click");
    await add().trigger("keydown", { key: "Enter" });
    expect(p.confirm).not.toHaveBeenCalled();
    await w.get('[data-testid="canvas-sort-ok"]').trigger("click");
    expect(p.confirm).toHaveBeenLastCalledWith({ keyCol: 2, descending: false, then: [{ col: 1, descending: true }], header: true });
    w.unmount();
    const one = mount(SortDialog, { props: { sort: port() } });
    expect(one.find('[data-testid="canvas-sort-add"]').exists()).toBe(false);
    one.unmount();
  });

  it("offers a column's colours, which may be chosen more than once, before its values", async () => {
    const p = port({ maxKeys: 64 });
    const gold = { fills: ["FFC000", "none", "00B050"], inks: [] as string[] };
    p.colors = vi.fn(async (col: number) => (col === 2 ? gold : { fills: [], inks: [] }));
    const w = mount(SortDialog, { props: { sort: p }, attachTo: document.body });
    await flushPromises();
    expect(options(w, "canvas-sort-order")).toEqual(["Sort A → Z", "Sort Z → A", "Fill colour: top", "Fill colour: bottom"]);
    const swatches = (level: number) => w.findAll(`[data-testid="canvas-sort-color"][data-level="${level}"]`);
    expect(swatches(0)).toHaveLength(0);
    await w.get('[data-testid="canvas-sort-order"]').setValue("fill false");
    expect(swatches(0).map((b) => [b.attributes("data-color"), b.attributes("aria-pressed")])).toEqual([["FFC000", "true"], ["none", "false"], ["00B050", "false"]]);

    await w.get('[data-testid="canvas-sort-add"]').trigger("click");
    await w.get('[data-testid="canvas-sort-then-col"]').setValue("2");
    await flushPromises();
    await w.get('[data-testid="canvas-sort-then-order"]').setValue("fill true");
    expect(swatches(1)[2].attributes("aria-pressed")).toBe("true");
    await swatches(1)[1].trigger("click");
    await w.get('[data-testid="canvas-sort-ok"]').trigger("click");
    expect(p.confirm).toHaveBeenLastCalledWith({
      keyCol: 2,
      descending: false,
      color: { cell: true, color: "FFC000" },
      then: [{ col: 2, descending: true, color: { cell: true, color: "none" } }],
      header: true,
    });
    expect(p.colors).toHaveBeenCalledTimes(2);

    // Another column has none of them: the level goes by its values again.
    await w.get('[data-testid="canvas-sort-col"]').setValue("3");
    await flushPromises();
    expect(swatches(0)).toHaveLength(0);
    expect((w.get('[data-testid="canvas-sort-order"]').element as HTMLSelectElement).value).toBe("false");
    w.unmount();
  });

  it("Esc and Cancel cancel; keys stay in the dialog", async () => {
    const p = port({ header: false });
    const outer = vi.fn();
    document.body.addEventListener("keydown", outer);
    const w = mount(SortDialog, { props: { sort: p }, attachTo: document.body });
    expect(options(w, "canvas-sort-col")).toEqual(["Column B", "Column C", "Column D"]);
    await w.get('[data-testid="canvas-sort-dialog"]').trigger("keydown", { key: "Escape" });
    expect(p.cancel).toHaveBeenCalledTimes(1);
    await w.findAll(".canvas-sort-btn")[0].trigger("click");
    expect(p.cancel).toHaveBeenCalledTimes(2);
    expect(p.confirm).not.toHaveBeenCalled();
    expect(outer).not.toHaveBeenCalled();
    expect(w.emitted("done")).toHaveLength(2);
    document.body.removeEventListener("keydown", outer);
    w.unmount();
  });

  it("speaks vi", () => {
    const p = port();
    const Host = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(SortDialog, { sort: p });
      },
    });
    const w = mount(Host, { attachTo: document.body });
    expect(w.get('[data-testid="canvas-sort-dialog"]').attributes("aria-label")).toBe("Sắp xếp B2:D10");
    expect(options(w, "canvas-sort-col")[0]).toBe("Cột B: Name");
    expect(options(w, "canvas-sort-order")).toEqual(["Sắp xếp A → Z", "Sắp xếp Z → A"]);
    expect(w.text()).toContain("Dữ liệu có dòng tiêu đề");
    expect(w.findAll(".canvas-sort-btn").map((b) => b.text())).toEqual(["Huỷ", "Sắp xếp"]);
    w.unmount();
  });
});
