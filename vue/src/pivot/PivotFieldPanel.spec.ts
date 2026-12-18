// The PivotTable Fields panel over a fake host port and model: a field dragged onto an area, a
// chip dragged back to the list, chips moved by keyboard (arrow keys, Delete, the ⋯ menu's
// "Move to"), a value's aggregate and number format, date and number grouping, the checkbox,
// search, layout, totals, defer and Update, the locked notice, Esc, the class hooks and vi.
import { describe, expect, it, vi } from "vitest";
import { defineComponent, h, ref } from "vue";
import { mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import PivotFieldPanel from "./PivotFieldPanel.vue";
import type { PivotChipAt, PivotFieldKind, PivotFieldModel, PivotFieldState, PivotFieldsPort, PivotFieldsSaved, PivotZone } from "./pivot";

// A small stand-in for the host's model, with the same rules as amba-office-render's
// `pivotFieldModel`: a field sits on one of filters, columns and rows at most; a value may
// repeat; a number goes to the values.

const copy = (s: PivotFieldState): PivotFieldState => ({ ...s, filters: [...s.filters], cols: [...s.cols], rows: [...s.rows], values: [...s.values] });
const insert = <T>(list: T[], index: number, item: T): T[] => {
  const out = [...list];
  out.splice(Math.max(0, Math.min(index, out.length)), 0, item);
  return out;
};
const withoutAxis = (s: PivotFieldState, field: string) => {
  const n = copy(s);
  n.filters = n.filters.filter((f) => f !== field);
  n.rows = n.rows.filter((a) => a.field !== field);
  n.cols = n.cols.filter((a) => a.field !== field);
  return n;
};

const fakePivotModel: PivotFieldModel = {
  ZONES: ["filters", "cols", "rows", "values"] satisfies PivotZone[],
  AGGS: ["sum", "count", "average", "min", "max"],
  chipField: (s, at) => (at.zone === "filters" ? s.filters[at.index] : s[at.zone][at.index]?.field),
  isUsed: (s, field) => s.filters.includes(field) || [...s.rows, ...s.cols, ...s.values].some((a) => a.field === field),
  toggleField(s, field, kind, on) {
    if (!on) {
      const n = withoutAxis(s, field);
      n.values = n.values.filter((v) => v.field !== field);
      return n;
    }
    if (this.isUsed(s, field)) return s;
    return kind === "number" ? this.addTo(s, field, { zone: "values", index: s.values.length }) : this.addTo(s, field, { zone: "rows", index: s.rows.length });
  },
  addTo(s, field, to, kind?: PivotFieldKind) {
    if (to.zone === "values") {
      const n = copy(s);
      n.values = insert(n.values, to.index, { field, agg: kind && kind !== "number" ? "count" : "sum", format: null });
      return n;
    }
    const n = withoutAxis(s, field);
    if (to.zone === "filters") n.filters = insert(n.filters, to.index, field);
    else n[to.zone] = insert(n[to.zone], to.index, { field, group: null });
    return n;
  },
  removeAt(s, at) {
    const n = copy(s);
    (n[at.zone] as unknown[]).splice(at.index, 1);
    return n;
  },
  moveChip(s, from, to, kind) {
    const field = this.chipField(s, from);
    if (field === undefined) return s;
    if (from.zone === to.zone) {
      const n = copy(s);
      const list = n[from.zone] as unknown[];
      const [item] = list.splice(from.index, 1);
      list.splice(to.index > from.index ? to.index - 1 : to.index, 0, item);
      return n;
    }
    return this.addTo(from.zone === "values" || to.zone === "values" ? this.removeAt(s, from) : s, field, to, kind);
  },
  nudge(s, at: PivotChipAt, delta) {
    const to = at.index + delta;
    if (to < 0 || to >= s[at.zone].length) return s;
    return this.moveChip(s, at, { zone: at.zone, index: delta > 0 ? to + 1 : to });
  },
  setAgg(s, index, agg) {
    const n = copy(s);
    n.values[index] = { ...n.values[index], agg };
    return n;
  },
  setFormat(s, index, format) {
    const n = copy(s);
    n.values[index] = { ...n.values[index], format };
    return n;
  },
  setGroup(s, at, group) {
    if (at.zone !== "rows" && at.zone !== "cols") return s;
    const n = copy(s);
    n[at.zone][at.index] = { ...n[at.zone][at.index], group };
    return n;
  },
};

const SAVED: PivotFieldsSaved = {
  name: "PivotTable1",
  fields: [
    { name: "Region", kind: "text" },
    { name: "Product", kind: "text" },
    { name: "Amount", kind: "number" },
    { name: "Date", kind: "date" },
  ],
  notice: null,
};
const STATE: PivotFieldState = {
  filters: [],
  cols: [],
  rows: [
    { field: "Region", group: null },
    { field: "Product", group: null },
  ],
  values: [{ field: "Amount", agg: "sum", format: null }],
  layout: "compact",
  totals: true,
};

function setup(o: { saved?: PivotFieldsSaved; state?: PivotFieldState; deferred?: boolean } = {}) {
  const state = ref<PivotFieldState | null>(o.state ?? STATE);
  const deferred = ref(o.deferred ?? false);
  const fields: PivotFieldsPort = {
    saved: ref(o.saved ?? SAVED),
    state,
    deferred,
    change: vi.fn((fn: (s: PivotFieldState) => PivotFieldState) => (state.value = fn(state.value!))),
    apply: vi.fn(async () => true),
    close: vi.fn(),
    setDeferred: vi.fn((on: boolean) => (deferred.value = on)),
    model: fakePivotModel,
  };
  const w = mount(PivotFieldPanel, { props: { fields }, attachTo: document.body });
  return { w, state, fields };
}

/** A DataTransfer stand-in for jsdom. */
function transfer() {
  const data = new Map<string, string>();
  return {
    get types() {
      return [...data.keys()];
    },
    setData: (k: string, v: string) => void data.set(k, v),
    getData: (k: string) => data.get(k) ?? "",
    effectAllowed: "",
  };
}

const zone = (s: PivotFieldState, z: "rows" | "cols") => s[z].map((a) => a.field);

describe("PivotFieldPanel", () => {
  it("shows the fields, the areas in order and the chips, with the class hooks", () => {
    const { w } = setup();
    const panel = w.get('[data-testid="canvas-pivot-fields"]');
    expect(panel.classes()).toContain("pivot-panel");
    expect(panel.attributes("aria-label")).toBe("PivotTable fields");
    expect(w.get("header").text()).toContain("PivotTable fields · PivotTable1");
    expect(w.findAll("[data-field]").map((x) => x.attributes("data-field"))).toEqual(["Region", "Product", "Amount", "Date"]);
    expect(w.findAll("section.zone").map((x) => x.get(".zone-title").text())).toEqual(["Filters", "Columns", "Rows", "Values"]);
    expect(w.get('[data-testid="canvas-pivot-chip-values-0"]').text()).toContain("Sum Amount");
    expect(w.get('[data-testid="canvas-pivot-chip-rows-1"]').attributes("aria-label")).toBe("Product in Rows");
    expect(w.get('[data-testid="canvas-pivot-field-Region"]').element).toHaveProperty("checked", true);
    expect(w.get('[data-testid="canvas-pivot-field-Date"]').element).toHaveProperty("checked", false);
    for (const c of ["field-list", "field-search", "zones", "chip-wrap", "chip", "icon-btn"]) expect(w.find(`.${c}`).exists(), c).toBe(true);
    expect(w.find('[data-testid="canvas-pivot-fields-help"]').exists()).toBe(true);
    expect(w.find('[data-testid="canvas-pivot-update"]').exists()).toBe(false);
    expect(w.find(".notice").exists()).toBe(false);
    w.unmount();
  });

  it("drags a field from the list onto an area, a chip onto another, and a chip back to the list", async () => {
    const { w, state } = setup();
    let dt = transfer();
    await w.get('[data-field="Product"]').trigger("dragstart", { dataTransfer: dt });
    await w.get('[data-testid="canvas-pivot-zone-cols"]').trigger("drop", { dataTransfer: dt });
    expect(zone(state.value!, "cols")).toEqual(["Product"]);
    expect(zone(state.value!, "rows")).toEqual(["Region"]);

    dt = transfer();
    await w.get('[data-field="Date"]').trigger("dragstart", { dataTransfer: dt });
    await w.get('[data-testid="canvas-pivot-chip-rows-0"]').trigger("drop", { dataTransfer: dt });
    expect(zone(state.value!, "rows")).toEqual(["Date", "Region"]);

    dt = transfer();
    await w.get('[data-testid="canvas-pivot-chip-rows-1"]').trigger("dragstart", { dataTransfer: dt });
    expect(dt.effectAllowed).toBe("move");
    await w.get('[data-testid="canvas-pivot-zone-filters"]').trigger("drop", { dataTransfer: dt });
    expect(state.value!.filters).toEqual(["Region"]);
    expect(zone(state.value!, "rows")).toEqual(["Date"]);

    dt = transfer();
    await w.get('[data-testid="canvas-pivot-chip-filters-0"]').trigger("dragstart", { dataTransfer: dt });
    await w.get('[data-testid="canvas-pivot-field-list"]').trigger("drop", { dataTransfer: dt });
    expect(state.value!.filters).toEqual([]);
    w.unmount();
  });

  it("accepts a drag over an area only with its own data, and ignores an empty drop", async () => {
    const { w, fields } = setup();
    const ours = transfer();
    ours.setData("application/x-amba-office-pivot-field", "{}");
    const over = (dataTransfer: unknown) => {
      const e = new Event("dragover", { cancelable: true, bubbles: true });
      Object.defineProperty(e, "dataTransfer", { value: dataTransfer });
      w.get('[data-testid="canvas-pivot-zone-rows"]').element.dispatchEvent(e);
      return e.defaultPrevented;
    };
    expect(over(ours)).toBe(true);
    expect(over(transfer())).toBe(false);
    await w.get('[data-testid="canvas-pivot-zone-rows"]').trigger("drop", { dataTransfer: transfer() });
    expect(fields.change).not.toHaveBeenCalled();
    w.unmount();
  });

  it("moves chips with the keyboard only", async () => {
    const { w, state } = setup();
    await w.get('[data-testid="canvas-pivot-chip-rows-1"]').trigger("keydown", { key: "ArrowLeft" });
    expect(zone(state.value!, "rows")).toEqual(["Product", "Region"]);
    expect(document.activeElement).toBe(w.get('[data-testid="canvas-pivot-chip-rows-0"]').element);
    await w.get('[data-testid="canvas-pivot-chip-rows-0"]').trigger("keydown", { key: "ArrowUp" });
    expect(zone(state.value!, "rows")).toEqual(["Product", "Region"]);
    await w.get('[data-testid="canvas-pivot-chip-rows-0"]').trigger("keydown", { key: "Enter" });
    expect(w.get('[data-testid="canvas-pivot-menu-rows-0"]').classes()).toContain("chip-menu");
    expect(w.findAll('[data-testid^="canvas-pivot-move-"]').map((b) => b.text())).toEqual(["Filters", "Columns", "Values"]);
    await w.get('[data-testid="canvas-pivot-move-cols"]').trigger("click");
    expect(zone(state.value!, "cols")).toEqual(["Product"]);
    expect(w.get('[data-testid="canvas-pivot-chip-cols-0"]').attributes("aria-label")).toBe("Product in Columns");
    expect(document.activeElement).toBe(w.get('[data-testid="canvas-pivot-chip-cols-0"]').element);
    expect(w.find(".chip-menu").exists()).toBe(false);
    await w.get('[data-testid="canvas-pivot-chip-cols-0"]').trigger("keydown", { key: "Delete" });
    expect(state.value!.cols).toEqual([]);
    w.unmount();
  });

  it("sets a value's aggregate and number format from its menu, and unticks a field", async () => {
    const { w, state } = setup();
    await w.get('[data-testid="canvas-pivot-chip-menu-values-0"]').trigger("click");
    const sum = w.get('[data-testid="canvas-pivot-agg-sum"]');
    expect(sum.classes()).toContain("on");
    expect(sum.attributes("aria-checked")).toBe("true");
    expect(w.findAll('[data-testid^="canvas-pivot-agg-"]').map((b) => b.text())).toEqual(["Sum", "Count", "Average", "Min", "Max"]);
    await w.get('[data-testid="canvas-pivot-agg-average"]').trigger("click");
    expect(state.value!.values[0].agg).toBe("average");
    expect(w.get('[data-testid="canvas-pivot-chip-values-0"]').text()).toContain("Average Amount");
    expect(w.find(".chip-menu").exists()).toBe(false);

    await w.get('[data-testid="canvas-pivot-chip-menu-values-0"]').trigger("click");
    expect(w.findAll('[data-testid="canvas-pivot-format"] option').map((o) => o.text())).toEqual(["General", "#,##0", "#,##0.00", "0%", "0.0"]);
    await w.get('[data-testid="canvas-pivot-format"]').setValue("0%");
    expect(state.value!.values[0].format).toBe("0%");
    await w.get('[data-testid="canvas-pivot-chip-menu-values-0"]').trigger("click");
    await w.get('[data-testid="canvas-pivot-chip-menu-values-0"]').trigger("click");
    expect(w.find(".chip-menu").exists()).toBe(false);

    await w.get('[data-testid="canvas-pivot-field-Region"]').setValue(false);
    expect(zone(state.value!, "rows")).toEqual(["Product"]);
    await w.get('[data-testid="canvas-pivot-field-Amount"]').setValue(false);
    expect(state.value!.values).toEqual([]);
    await w.get('[data-testid="canvas-pivot-field-Amount"]').setValue(true);
    expect(state.value!.values.map((v) => v.field)).toEqual(["Amount"]);
    w.unmount();
  });

  it("groups a date field by quarters and a number field by a step; an unknown aggregate shows as is", async () => {
    const state: PivotFieldState = {
      ...STATE,
      rows: [{ field: "Date", group: null }],
      cols: [{ field: "Amount", group: null }],
      values: [{ field: "Amount", agg: "stdDev", format: null }],
    };
    const { w, state: s } = setup({ state });
    expect(w.get('[data-testid="canvas-pivot-chip-values-0"]').text()).toContain("stdDev Amount");
    await w.get('[data-testid="canvas-pivot-chip-menu-rows-0"]').trigger("click");
    expect(w.get('[data-testid="canvas-pivot-menu-rows-0"]').find(".menu-head").text()).toBe("Group…");
    await w.get('[data-testid="canvas-pivot-group-quarters"]').trigger("click");
    expect(s.value!.rows[0].group).toBe("quarters");
    expect(w.get('[data-testid="canvas-pivot-chip-rows-0"]').text()).toContain("Date (Quarters)");
    await w.get('[data-testid="canvas-pivot-chip-menu-rows-0"]').trigger("click");
    expect(w.get('[data-testid="canvas-pivot-group-quarters"]').classes()).toContain("on");
    await w.get('[data-testid="canvas-pivot-group-none"]').trigger("click");
    expect(s.value!.rows[0].group).toBeNull();

    await w.get('[data-testid="canvas-pivot-chip-menu-cols-0"]').trigger("click");
    const menu = w.get('[data-testid="canvas-pivot-menu-cols-0"]');
    expect(menu.find('[data-testid="canvas-pivot-group-quarters"]').exists()).toBe(false);
    await menu.get('[data-testid="canvas-pivot-group-interval"]').setValue("25");
    await menu.get(".menu-row button").trigger("click");
    expect(s.value!.cols[0].group).toBe("range:25");
    expect(w.get('[data-testid="canvas-pivot-chip-cols-0"]').text()).toContain("Amount (step 25)");
    await w.get('[data-testid="canvas-pivot-chip-menu-cols-0"]').trigger("click");
    await w.get('[data-testid="canvas-pivot-group-interval"]').setValue("0");
    await w.get(".chip-menu .menu-row button").trigger("click");
    expect(s.value!.cols[0].group).toBeNull();
    w.unmount();
  });

  it("filters the list, sets layout and totals, defers with Update, and closes with Esc", async () => {
    const { w, state, fields } = setup();
    await w.get('[data-testid="canvas-pivot-fields-search"]').setValue("  re ");
    expect(w.findAll("[data-field]").map((x) => x.attributes("data-field"))).toEqual(["Region"]);
    await w.get('[data-testid="canvas-pivot-layout"]').setValue("tabular");
    expect(state.value!.layout).toBe("tabular");
    await w.get('[data-testid="canvas-pivot-totals"]').setValue(false);
    expect(state.value!.totals).toBe(false);
    await w.get('[data-testid="canvas-pivot-defer"]').setValue(true);
    expect(fields.setDeferred).toHaveBeenCalledWith(true);
    const update = w.get('[data-testid="canvas-pivot-update"]');
    expect(update.classes()).toEqual(expect.arrayContaining(["pivot-btn", "primary"]));
    await update.trigger("click");
    expect(fields.apply).toHaveBeenCalledTimes(1);

    await w.get('[data-testid="canvas-pivot-chip-rows-0"]').trigger("keydown", { key: " " });
    expect(w.find(".chip-menu").exists()).toBe(true);
    await w.get('[data-testid="canvas-pivot-fields"]').trigger("keydown", { key: "Escape" });
    expect(w.find(".chip-menu").exists()).toBe(false);
    expect(fields.close).not.toHaveBeenCalled();
    await w.get('[data-testid="canvas-pivot-fields"]').trigger("keydown", { key: "Escape" });
    expect(fields.apply).toHaveBeenCalledTimes(2);
    expect(fields.close).toHaveBeenCalledTimes(1);
    expect(w.emitted("done")).toHaveLength(1);
    await w.get('[data-testid="canvas-pivot-fields-close"]').trigger("click");
    expect(fields.close).toHaveBeenCalledTimes(2);
    w.unmount();
  });

  it("keeps keys inside the panel", async () => {
    const { w } = setup();
    const outside = vi.fn();
    document.body.addEventListener("keydown", outside);
    await w.get('[data-testid="canvas-pivot-chip-rows-0"]').trigger("keydown", { key: "a" });
    expect(outside).not.toHaveBeenCalled();
    document.body.removeEventListener("keydown", outside);
    w.unmount();
  });

  it("locks the panel with the host's notice", () => {
    const { w } = setup({ saved: { ...SAVED, notice: "This pivot uses an OLAP source." } });
    expect(w.get(".notice").text()).toBe("This pivot uses an OLAP source.");
    expect(w.get(".notice").attributes("role")).toBe("status");
    expect(w.get('[data-testid="canvas-pivot-field-Region"]').attributes("disabled")).toBeDefined();
    expect(w.get('[data-testid="canvas-pivot-layout"]').attributes("disabled")).toBeDefined();
    expect(w.get('[data-testid="canvas-pivot-totals"]').attributes("disabled")).toBeDefined();
    expect(w.get('[data-field="Region"]').attributes("draggable")).toBe("false");
    expect(w.get('[data-testid="canvas-pivot-chip-rows-0"]').attributes("draggable")).toBe("false");
    w.unmount();
  });

  it("speaks Vietnamese", async () => {
    const state = ref<PivotFieldState | null>({ ...STATE, rows: [{ field: "Date", group: "months" }] });
    const fields: PivotFieldsPort = { saved: ref(SAVED), state, deferred: ref(true), change: () => {}, apply: () => {}, close: () => {}, setDeferred: () => {}, model: fakePivotModel };
    const Host = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(PivotFieldPanel, { fields });
      },
    });
    const w = mount(Host, { attachTo: document.body });
    expect(w.get("header").text()).toContain("Trường pivot · PivotTable1");
    expect(w.findAll(".zone-title").map((x) => x.text())).toEqual(["Lọc", "Cột", "Hàng", "Giá trị"]);
    expect(w.get('[data-testid="canvas-pivot-chip-rows-0"]').text()).toContain("Date (Tháng)");
    expect(w.get('[data-testid="canvas-pivot-chip-values-0"]').text()).toContain("Tổng Amount");
    expect(w.get('[data-testid="canvas-pivot-update"]').text()).toBe("Cập nhật");
    expect(w.get('[data-testid="canvas-pivot-fields-search"]').attributes("placeholder")).toBe("Tìm trường");
    w.unmount();
  });
});
