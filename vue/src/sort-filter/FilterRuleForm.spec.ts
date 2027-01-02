// The number and date rule form over a host's rule model, and its entry in the filter popover:
// the modes and operators labelled by the package (render-style `canvas_` keys or package keys),
// the draft read from the column's rule, the rule written back, the keys, and vi labels.
import { describe, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import { mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import FilterPopover from "./FilterPopover.vue";
import FilterRuleForm from "./FilterRuleForm.vue";
import type { CustomOp, FilterColumn, FilterRuleDraft, FilterRuleKind, FilterRuleModel, FilterValues } from "./sortFilter";

// A small model shaped like a host's (amba-office-render's `filterRule`): label keys with and
// without the `canvas_` prefix, a draft from the column's rule, and the rule a draft writes.
const ruleModel: FilterRuleModel = {
  draft: (kind, column) => {
    const d: FilterRuleDraft = { mode: "custom", and: true, conds: [{ op: kind === "number" ? "greaterThan" : "equal", val: "" }, { op: "", val: "" }], top: true, percent: false, n: "10" };
    if (column?.dynamic) d.mode = column.dynamic.type;
    else if (column?.top10) Object.assign(d, { mode: "top10", top: column.top10.top, percent: column.top10.percent, n: String(column.top10.val) });
    return d;
  },
  ruleOf: (kind: FilterRuleKind, d) => {
    if (d.mode === "top10") {
      const n = Number(d.n);
      return n > 0 ? { top10: { top: d.top, percent: d.percent, val: n } } : null;
    }
    if (d.mode !== "custom") return { dynamic: { type: d.mode } };
    const conds = [];
    for (const [i, c] of d.conds.entries()) {
      if (!c.op) {
        if (i === 0) return null;
        continue;
      }
      const raw = String(c.val ?? "").trim();
      if (!raw || (kind === "number" && !Number.isFinite(Number(raw)))) return null;
      conds.push({ op: c.op as CustomOp, val: kind === "number" ? String(Number(raw)) : raw });
    }
    return { custom: { and: conds.length > 1 && d.and, conds } };
  },
  numberModes: [
    { mode: "custom", key: "canvas_filter_mode_custom" },
    { mode: "top10", key: "canvas_filter_mode_top10" },
    { mode: "aboveAverage", key: "filter_dyn_above_average" },
  ],
  dateModes: [
    { mode: "custom", key: "filter_mode_custom" },
    { mode: "thisMonth", key: "canvas_filter_dyn_this_month" },
    { mode: "lastMonth", key: "canvas_filter_dyn_last_month" },
    { mode: "Q1", key: "canvas_filter_dyn_quarter", params: { n: 1 } },
    { mode: "M12", key: "canvas_filter_dyn_month", params: { n: 12 } },
  ],
  numberOps: [
    { op: "equal", key: "canvas_filter_op_eq" },
    { op: "greaterThan", key: "canvas_filter_op_gt" },
    { op: "lessThan", key: "canvas_filter_op_lt" },
  ],
  dateOps: [
    { op: "equal", key: "canvas_filter_op_date_eq" },
    { op: "greaterThan", key: "filter_op_date_after" },
  ],
  textOps: [
    { op: "equal", key: "canvas_filter_op_eq" },
    { op: "contains", key: "canvas_filter_op_contains" },
  ],
};

const col = (over: Partial<FilterColumn>): FilterColumn => ({ col: 1, values: [], blank: false, other: false, ...over });

describe("FilterRuleForm", () => {
  it("number: > 1000 And < 5000, OK emits the model's rule; Or with Enter; Back", async () => {
    const w = mount(FilterRuleForm, { props: { kind: "number", model: ruleModel }, attachTo: document.body });
    expect(w.findAll('[data-testid="canvas-filter-rule-mode"] option').map((o) => o.text())).toEqual(["Matching conditions", "Top 10…", "Above average"]);
    expect(w.findAll('[data-testid="canvas-filter-rule-op1"] option').map((o) => o.text())).toEqual(["equals", "is greater than", "is less than"]);
    expect(w.get('[data-testid="canvas-filter-rule-ok"]').attributes("disabled")).toBeDefined();
    expect(w.get('[data-testid="canvas-filter-rule-val2"]').attributes("disabled")).toBeDefined();
    await w.get('[data-testid="canvas-filter-rule-val1"]').setValue("1000");
    await w.get('[data-testid="canvas-filter-rule-op2"]').setValue("lessThan");
    expect(w.get('[data-testid="canvas-filter-rule-val2"]').attributes("disabled")).toBeUndefined();
    await w.get('[data-testid="canvas-filter-rule-val2"]').setValue("5000");
    await w.get('[data-testid="canvas-filter-rule-ok"]').trigger("click");
    expect(w.emitted("apply")?.[0]).toEqual([{ custom: { and: true, conds: [{ op: "greaterThan", val: "1000" }, { op: "lessThan", val: "5000" }] } }]);
    await w.get('[data-testid="canvas-filter-rule-or"]').setValue(true);
    await w.get('[data-testid="canvas-filter-rule-val1"]').trigger("keydown", { key: "Enter" });
    expect(w.emitted("apply")?.[1]).toEqual([{ custom: { and: false, conds: [{ op: "greaterThan", val: "1000" }, { op: "lessThan", val: "5000" }] } }]);
    await w.get('[data-testid="canvas-filter-rule-back"]').trigger("click");
    expect(w.emitted("back")).toHaveLength(1);
    w.unmount();
  });

  it("a number is typed as text: the model reads the signs, not the browser", () => {
    const w = mount(FilterRuleForm, { props: { kind: "number", model: ruleModel } });
    for (const n of [1, 2]) expect(w.get(`[data-testid="canvas-filter-rule-val${n}"]`).attributes()).toMatchObject({ type: "text", inputmode: "decimal" });
    const date = mount(FilterRuleForm, { props: { kind: "date", model: ruleModel } });
    expect(date.get('[data-testid="canvas-filter-rule-val1"]').attributes("inputmode")).toBeUndefined();
  });

  it("number: top 10 writes the model's top10 rule", async () => {
    const w = mount(FilterRuleForm, { props: { kind: "number", model: ruleModel }, attachTo: document.body });
    await w.get('[data-testid="canvas-filter-rule-mode"]').setValue("top10");
    expect(w.find('[data-testid="canvas-filter-rule-val1"]').exists()).toBe(false);
    expect(w.findAll('[data-testid="canvas-filter-rule-top"] option').map((o) => o.text())).toEqual(["Largest", "Smallest"]);
    await w.get('[data-testid="canvas-filter-rule-n"]').setValue("5");
    await w.get('[data-testid="canvas-filter-rule-percent"]').setValue("true");
    await w.get('[data-testid="canvas-filter-rule-ok"]').trigger("click");
    expect(w.emitted("apply")?.[0]).toEqual([{ top10: { top: true, percent: true, val: 5 } }]);
    w.unmount();
  });

  it("date: buckets with {n}, a date condition, a dynamic rule; Esc cancels", async () => {
    const w = mount(FilterRuleForm, { props: { kind: "date", model: ruleModel }, attachTo: document.body });
    const modes = w.findAll('[data-testid="canvas-filter-rule-mode"] option').map((o) => o.text());
    expect(modes).toEqual(["Matching conditions", "This month", "Last month", "Quarter 1", "Month 12"]);
    expect(w.get('[data-testid="canvas-filter-rule-val1"]').attributes("type")).toBe("date");
    await w.get('[data-testid="canvas-filter-rule-val1"]').setValue("2026-11-18");
    await w.get('[data-testid="canvas-filter-rule-ok"]').trigger("click");
    expect(w.emitted("apply")?.[0]).toEqual([{ custom: { and: false, conds: [{ op: "equal", val: "2026-11-18" }] } }]);
    await w.get('[data-testid="canvas-filter-rule-mode"]').setValue("lastMonth");
    expect(w.find('[data-testid="canvas-filter-rule-val1"]').exists()).toBe(false);
    await w.get('[data-testid="canvas-filter-rule-ok"]').trigger("click");
    expect(w.emitted("apply")?.[1]).toEqual([{ dynamic: { type: "lastMonth" } }]);
    await w.get('[data-testid="canvas-filter-rule-mode"]').trigger("keydown", { key: "Escape" });
    expect(w.emitted("cancel")).toHaveLength(1);
    w.unmount();
  });

  // No layout here: these classes are what keeps a long operator whole and the value inside the form.
  it.each(["number", "date"] as const)("%s: an operator is as wide as its texts, and the value goes below it when there is no room", (kind) => {
    const w = mount(FilterRuleForm, { props: { kind, model: ruleModel } });
    for (const n of [1, 2]) {
      const op = w.get(`[data-testid="canvas-filter-rule-op${n}"]`);
      const val = w.get(`[data-testid="canvas-filter-rule-val${n}"]`);
      expect(op.classes()).toEqual(expect.arrayContaining(["ao:flex-initial", "ao:min-w-0", "ao:max-w-full"]));
      expect(op.classes().join(" ")).not.toMatch(/\d+px\]?$|flex-\[/);
      expect(val.classes()).toEqual(expect.arrayContaining(["ao:grow", "ao:shrink", "ao:min-w-0", kind === "date" ? "ao:basis-[108px]" : "ao:basis-[72px]"]));
      expect(op.element.parentElement).toBe(val.element.parentElement);
      expect(op.element.parentElement!.className).toContain("ao:flex-wrap");
    }
  });

  it("text: conditions only, with what * and ? stand for; no value, no OK", async () => {
    const w = mount(FilterRuleForm, { props: { kind: "text", model: ruleModel }, attachTo: document.body });
    expect(w.find('[data-testid="canvas-filter-rule-mode"]').exists()).toBe(false);
    expect(w.findAll('[data-testid="canvas-filter-rule-op1"] option').map((o) => o.text())).toEqual(["equals", "contains"]);
    expect(w.get(".fr-hint").text()).toBe("* stands for any text, ? for one letter.");
    expect(w.get('[data-testid="canvas-filter-rule-ok"]').attributes("disabled")).toBeDefined();
    await w.vm.$nextTick();
    expect(document.activeElement).toBe(w.get('[data-testid="canvas-filter-rule-op1"]').element);
    w.unmount();
  });

  it("number: between has its two ends", async () => {
    const model = { ...ruleModel, numberModes: [...ruleModel.numberModes, { mode: "between", key: "canvas_filter_mode_between" as const }], ruleOf: vi.fn(() => ({ dynamic: { type: "x" } })) };
    const w = mount(FilterRuleForm, { props: { kind: "number", model } });
    await w.get('[data-testid="canvas-filter-rule-mode"]').setValue("between");
    expect(w.find('[data-testid="canvas-filter-rule-op1"]').exists()).toBe(false);
    await w.get('[data-testid="canvas-filter-rule-from"]').setValue("5");
    await w.get('[data-testid="canvas-filter-rule-to"]').setValue("20");
    expect(model.ruleOf).toHaveBeenLastCalledWith("number", expect.objectContaining({ mode: "between", conds: [expect.objectContaining({ val: "5" }), expect.objectContaining({ val: "20" })] }));
  });

  it("vi labels", () => {
    const Host = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(FilterRuleForm, { kind: "date", model: ruleModel });
      },
    });
    const w = mount(Host, { attachTo: document.body });
    expect(w.findAll('[data-testid="canvas-filter-rule-mode"] option').map((o) => o.text())).toEqual(["Theo điều kiện", "Tháng này", "Tháng trước", "Quý 1", "Tháng 12"]);
    expect(w.get('[data-testid="canvas-filter-rule-back"]').text()).toBe("Quay lại danh sách");
    expect(w.findAll('[data-testid="canvas-filter-rule-op1"] option').map((o) => o.text())).toEqual(["vào ngày", "sau ngày"]);
    w.unmount();
  });
});

describe("FilterPopover rule entry", () => {
  const values = (kind: FilterValues["kind"]): FilterValues => ({ items: ["500", "1.500"], blank: false, truncated: false, kind });
  const mountPop = (kind: FilterValues["kind"], column?: FilterColumn, rules: FilterRuleModel | null = ruleModel) =>
    mount(FilterPopover, { props: { title: "Column B", values: values(kind), checked: ["500", "1.500"], blankChecked: false, column, rules: rules ?? undefined }, attachTo: document.body });

  it("offers Number filters on a number column and swaps the list for the form", async () => {
    const w = mountPop("number");
    const open = w.get('[data-testid="canvas-filter-rule-open"]');
    expect(open.text()).toBe("Number filters…");
    await open.trigger("click");
    expect(w.find('[data-testid="canvas-filter-list"]').exists()).toBe(false);
    await w.get('[data-testid="canvas-filter-rule-val1"]').setValue("1000");
    await w.get('[data-testid="canvas-filter-rule-ok"]').trigger("click");
    expect(w.emitted("rule")?.[0]).toEqual([{ custom: { and: false, conds: [{ op: "greaterThan", val: "1000" }] } }]);
    await w.get('[data-testid="canvas-filter-rule-back"]').trigger("click");
    expect(w.find('[data-testid="canvas-filter-list"]').exists()).toBe(true);
    w.unmount();
  });

  it("offers Date filters on a date column, Text filters when the model has them, nothing without a model, and notes an active rule", async () => {
    const d = mountPop("date", col({ dynamic: { type: "thisMonth" } }));
    expect(d.get('[data-testid="canvas-filter-rule-open"]').text()).toBe("Date filters…");
    expect(d.get('[data-testid="canvas-filter-rule-active"]').text()).toBe("This column filters by a rule, colour or icon. Pick values to replace it, or clear it.");
    await d.get('[data-testid="canvas-filter-rule-open"]').trigger("click");
    expect((d.get('[data-testid="canvas-filter-rule-mode"]').element as HTMLSelectElement).value).toBe("thisMonth");
    d.unmount();
    const text = mountPop("text");
    expect(text.get('[data-testid="canvas-filter-rule-open"]').text()).toBe("Text filters…");
    text.unmount();
    const t = mountPop("text", undefined, { ...ruleModel, textOps: undefined });
    expect(t.find('[data-testid="canvas-filter-rule-open"]').exists()).toBe(false);
    t.unmount();
    const none = mountPop("number", undefined, null);
    expect(none.find('[data-testid="canvas-filter-rule-open"]').exists()).toBe(false);
    none.unmount();
  });
});
