// The insert-table size picker of the format bar: hover sizes the grid, a click or Enter picks it,
// the number fields take larger sizes from the keyboard, and the bar reports run("insertTable", "RxC").
import { describe, expect, it, vi } from "vitest";
import { mount } from "@vue/test-utils";
import FormatBarGrid from "./FormatBarGrid.vue";
import OfficeFormatBar from "./OfficeFormatBar.vue";
import { GRID_COLS, GRID_ROWS, type FormatControl } from "./formatBar";

const props = { rowsLabel: "Rows", colsLabel: "Columns", insertLabel: "Insert", maxRows: 100, maxCols: 20 };

describe("FormatBarGrid", () => {
  it("draws 10 x 8 cells and shows the hovered size", async () => {
    const w = mount(FormatBarGrid, { props });
    expect(w.findAll(".fb-tbl-cell")).toHaveLength(GRID_ROWS * GRID_COLS);
    await w.find('[data-testid="fb-grid-3x4"]').trigger("mouseenter");
    expect(w.find('[data-testid="fb-grid-size"]').text()).toBe("3 × 4");
    expect(w.findAll(".fb-tbl-cell.on")).toHaveLength(12);
  });

  it("picks the clicked size", async () => {
    const w = mount(FormatBarGrid, { props });
    await w.find('[data-testid="fb-grid-2x5"]').trigger("click");
    expect(w.emitted("pick")).toEqual([[2, 5]]);
  });

  it("sizes with the arrow keys and picks with Enter", async () => {
    const w = mount(FormatBarGrid, { props });
    const grid = w.find('[data-testid="fb-grid"]');
    await grid.trigger("keydown", { key: "ArrowDown" });
    await grid.trigger("keydown", { key: "ArrowDown" });
    await grid.trigger("keydown", { key: "ArrowRight" });
    expect(w.find('[data-testid="fb-grid-size"]').text()).toBe("3 × 2");
    await grid.trigger("keydown", { key: "Enter" });
    expect(w.emitted("pick")).toEqual([[3, 2]]);
  });

  it("takes sizes beyond the grid from the number fields and clamps them", async () => {
    const w = mount(FormatBarGrid, { props });
    await w.find('[data-testid="fb-grid-rows"]').setValue(25);
    await w.find('[data-testid="fb-grid-cols"]').setValue(99);
    await w.find("form").trigger("submit");
    expect(w.emitted("pick")).toEqual([[25, 20]]);
  });
});

describe("the grid control in the format bar", () => {
  it("opens the picker and reports run(id, 'RxC')", async () => {
    vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {}, clear: () => {} });
    vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
    const controls: FormatControl[] = [{ kind: "grid", id: "insertTable", icon: "mdi:table-plus", label: "Insert table", ...props }];
    const w = mount(OfficeFormatBar, { props: { controls, label: "Format", moreLabel: "More" }, attachTo: document.body, global: { stubs: { Icon: { template: "<span />" } } } });
    await w.find('[data-testid="fb-insertTable"]').trigger("click");
    await w.find('[data-testid="fb-grid-3x4"]').trigger("click");
    expect(w.emitted("run")?.[0]).toEqual(["insertTable", "3x4"]);
    expect(w.find('[data-testid="fb-pop-insertTable"]').exists()).toBe(false);
    w.unmount();
    vi.unstubAllGlobals();
  });
});
