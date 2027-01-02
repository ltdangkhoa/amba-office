// The filter column popover: the checklist with "(Select all)" and "(Blanks)", search (tones and
// đ ignored), keyboard, sort and clear, the loading and truncated notes, the note of a criterion
// the editor does not change (the host's text or the package's), and vi strings.
import { describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick } from "vue";
import { mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import FilterPopover from "./FilterPopover.vue";
import type { FilterValues } from "./sortFilter";

const values = (over: Partial<FilterValues> = {}): FilterValues => ({ items: ["Hà Nội", "Đà Nẵng", "Huế"], blank: true, truncated: false, ...over });

function mountPop(props: Partial<InstanceType<typeof FilterPopover>["$props"]> = {}) {
  return mount(FilterPopover, {
    props: { title: "Column B", values: values(), checked: ["Hà Nội", "Đà Nẵng", "Huế"], blankChecked: true, ...props },
    attachTo: document.body,
  });
}

const rows = (w: ReturnType<typeof mountPop>) => w.findAll('[data-testid="canvas-filter-item"]');
const texts = (w: ReturnType<typeof mountPop>) => rows(w).map((r) => r.text());
const checked = (w: ReturnType<typeof mountPop>) => rows(w).map((r) => r.attributes("aria-selected") === "true");

describe("FilterPopover", () => {
  it("lists select-all, the values and (Blanks), all ticked; OK with everything ticked clears", async () => {
    const w = mountPop();
    expect(texts(w)).toEqual(["(Select all)", "Hà Nội", "Đà Nẵng", "Huế", "(Blanks)"]);
    expect(checked(w)).toEqual([true, true, true, true, true]);
    expect(w.get('[data-testid="canvas-filter-popover"]').attributes("role")).toBe("dialog");
    expect(w.find('[data-testid="canvas-filter-clear"]').exists()).toBe(false);
    await w.get('[data-testid="canvas-filter-ok"]').trigger("click");
    expect(w.emitted("ok")?.[0]).toEqual([["Hà Nội", "Đà Nẵng", "Huế"], true, true, []]);
    w.unmount();
  });

  it("unticking a value and the blanks filters to the rest", async () => {
    const w = mountPop({ filtered: true });
    await rows(w)[2].trigger("click");
    await rows(w)[4].trigger("click");
    expect(checked(w)).toEqual([false, true, false, true, false]);
    await w.get('[data-testid="canvas-filter-ok"]').trigger("click");
    expect(w.emitted("ok")?.[0]).toEqual([["Hà Nội", "Huế"], false, false, []]);
    expect(w.find('[data-testid="canvas-filter-clear"]').exists()).toBe(true);
    await w.get('[data-testid="canvas-filter-clear"]').trigger("click");
    expect(w.emitted("clear")).toHaveLength(1);
    w.unmount();
  });

  it("lists dates by year, month and day; a group ticks its days", async () => {
    const days = ["2025-03-01", "2026-10-03", "2026-10-05", "2026-11-02"].map((day) => ({ day, text: day.split("-").reverse().join("/") }));
    const w = mountPop({ values: values({ items: ["later"], days, blank: false }), checked: ["later"], checkedDays: days.map((d) => d.day) });
    expect(texts(w)).toEqual(["(Select all)", "2026", "2025", "later"]);
    await rows(w)[1].get('[data-testid="canvas-filter-open-date"]').trigger("click");
    expect(texts(w)).toEqual(["(Select all)", "2026", "Month 10", "Month 11", "2025", "later"]);
    expect(checked(w).every(Boolean), "opening ticks nothing").toBe(true);
    await rows(w)[2].get('[data-testid="canvas-filter-open-date"]').trigger("click");
    expect(texts(w).slice(2, 5)).toEqual(["Month 10", "3", "5"]);
    await rows(w)[3].trigger("click");
    expect(checked(w)).toEqual([false, false, false, false, true, true, true, true]);
    const box = (i: number) => rows(w)[i].get("input").element as HTMLInputElement;
    expect([box(1).indeterminate, box(2).indeterminate, box(5).indeterminate]).toEqual([true, true, false]);
    await rows(w)[6].trigger("click");
    await w.get('[data-testid="canvas-filter-ok"]').trigger("click");
    expect(w.emitted("ok")?.[0]).toEqual([["later"], false, false, ["2026-10-05", "2026-11-02"]]);

    // A search opens what it finds, by the shown text, the year or the month.
    const search = w.get('[data-testid="canvas-filter-search"]');
    await search.setValue("03/10");
    expect(texts(w)).toEqual(["(Select all)", "2026", "Month 10", "3"]);
    await search.setValue("2025");
    expect(texts(w)).toEqual(["(Select all)", "2025", "Month 3", "1"]);
    w.unmount();
  });

  it("offers the colours of the fills and texts, and marks the one it filters by", async () => {
    const colored = values({ fills: ["none", "FFFF00"], inks: [] });
    const w = mountPop({ values: colored, colors: true, column: { col: 1, values: [], blank: false, other: false, color: { cell: true, color: "FFFF00" } } });
    const swatches = w.findAll('[data-testid="canvas-filter-color"]');
    expect(swatches.map((b) => [b.attributes("title"), b.attributes("aria-pressed")])).toEqual([["No fill", "false"], ["#FFFF00", "true"]]);
    expect(w.find('[data-testid="canvas-filter-rule-active"]').exists()).toBe(true);
    await swatches[0].trigger("click");
    expect(w.emitted("color")).toEqual([[true, "none"]]);
    await w.setProps({ values: values({ inks: ["none", "FF0000"] }) });
    expect(w.findAll('[data-testid="canvas-filter-color"]').map((b) => b.attributes("data-cell"))).toEqual(["false", "false"]);
    await w.setProps({ colors: false });
    expect(w.find('[data-testid="canvas-filter-color"]').exists()).toBe(false);
    w.unmount();
  });

  it("offers the icons of conditional formats where the host draws them", async () => {
    const icons = [{ set: "3Arrows", index: 2 }, { set: "3Arrows", index: 0 }];
    const drawIcon = vi.fn();
    const w = mountPop({ values: values({ icons }), column: { col: 1, values: [], blank: false, other: false, icon: { set: "3Arrows", index: 0 } } });
    const shown = () => w.findAll('[data-testid="canvas-filter-icon"]');
    expect(shown()).toHaveLength(0);
    await w.setProps({ drawIcon });
    expect(shown().map((b) => [b.attributes("aria-label"), b.attributes("aria-pressed")])).toEqual([["Icon 3", "false"], ["Icon 1", "true"]]);
    expect(drawIcon.mock.calls.map(([, icon]) => icon)).toEqual(icons);
    await shown()[0].trigger("click");
    expect(w.emitted("icon")).toEqual([[icons[0]]]);
    w.unmount();
  });

  it("opens and closes a year with the arrow keys", async () => {
    const w = mountPop({ values: values({ items: [], days: [{ day: "2026-10-03", text: "03/10/2026" }], blank: false }), checked: [], checkedDays: [] });
    const list = w.get('[role="listbox"]');
    await list.trigger("keydown", { key: "ArrowDown" });
    await list.trigger("keydown", { key: "ArrowRight" });
    expect(texts(w)).toEqual(["(Select all)", "2026", "Month 10"]);
    expect(rows(w)[1].attributes("aria-expanded")).toBe("true");
    await list.trigger("keydown", { key: "ArrowLeft" });
    expect(texts(w)).toEqual(["(Select all)", "2026"]);
    w.unmount();
  });

  it("select all unticks and ticks every value; nothing ticked disables OK", async () => {
    const w = mountPop();
    await rows(w)[0].trigger("click");
    expect(checked(w)).toEqual([false, false, false, false, false]);
    expect(w.get('[data-testid="canvas-filter-ok"]').attributes("disabled")).toBeDefined();
    await rows(w)[3].trigger("click");
    expect(checked(w)[0]).toBe(false);
    await rows(w)[0].trigger("click");
    expect(checked(w)).toEqual([true, true, true, true, true]);
    w.unmount();
  });

  it("search ignores tones and đ; OK keeps only the ticked matches", async () => {
    const w = mountPop({ checked: ["Hà Nội", "Huế"], blankChecked: false });
    await w.get('[data-testid="canvas-filter-search"]').setValue("da nang");
    expect(texts(w)).toEqual(["(Select all)", "Đà Nẵng"]);
    await rows(w)[0].trigger("click");
    await w.get('[data-testid="canvas-filter-ok"]').trigger("click");
    expect(w.emitted("ok")?.[0]).toEqual([["Đà Nẵng"], false, false, []]);
    await w.get('[data-testid="canvas-filter-search"]').setValue("zzz");
    expect(w.text()).toContain("No value matches");
    w.unmount();
  });

  it("is driven by the keyboard: arrows, Space, Enter, Esc", async () => {
    const w = mountPop();
    const search = w.get('[data-testid="canvas-filter-search"]');
    await nextTick();
    expect(document.activeElement).toBe(search.element);
    await search.trigger("keydown", { key: "ArrowDown" });
    expect(document.activeElement).toBe(w.get('[data-testid="canvas-filter-list"]').element);
    const list = w.get('[data-testid="canvas-filter-list"]');
    await list.trigger("keydown", { key: "ArrowDown" });
    expect(rows(w)[1].classes()).toContain("active");
    await list.trigger("keydown", { key: " " });
    expect(checked(w)[1]).toBe(false);
    await list.trigger("keydown", { key: "Enter" });
    expect(w.emitted("ok")?.[0]).toEqual([["Đà Nẵng", "Huế"], true, false, []]);
    await list.trigger("keydown", { key: "Escape" });
    expect(w.emitted("cancel")).toHaveLength(1);
    w.unmount();
  });

  it("sorts, says when the list is cut, and waits for the values", async () => {
    const w = mountPop({ values: values({ truncated: true }) });
    expect(w.get('[data-testid="canvas-filter-truncated"]').text()).toContain("3");
    await w.get('[data-testid="canvas-filter-sort-asc"]').trigger("click");
    await w.get('[data-testid="canvas-filter-sort-desc"]').trigger("click");
    expect(w.emitted("sort")).toEqual([[false], [true]]);
    w.unmount();
    const loading = mountPop({ values: null, checked: [] });
    expect(loading.find('[data-testid="canvas-filter-list"]').exists()).toBe(false);
    expect(loading.get('[data-testid="canvas-filter-ok"]').attributes("disabled")).toBeDefined();
    loading.unmount();
  });

  it("notes a criterion it does not change, with the host's text or its own", () => {
    const own = mountPop({ other: true, filtered: true });
    expect(own.get('[data-testid="canvas-filter-other"]').text()).toBe(
      "This column has a filter this editor cannot change. Pick values to replace it, or clear it.",
    );
    own.unmount();
    const host = mountPop({ other: true, otherNote: "Host note" });
    expect(host.get('[data-testid="canvas-filter-other"]').text()).toBe("Host note");
    expect(host.find('[data-testid="canvas-filter-rule-active"]').exists()).toBe(false);
    host.unmount();
  });

  it("keeps its class hooks: the title, the active and select-all rows, the primary OK", async () => {
    const w = mountPop();
    expect(w.get('[data-testid="canvas-filter-popover"]').classes()).toContain("fp");
    expect(w.get(".fp-title").attributes("title")).toBe("Column B");
    expect(rows(w)[0].classes()).toEqual(expect.arrayContaining(["fp-row", "active", "all"]));
    expect(rows(w)[1].classes()).not.toContain("active");
    expect(w.get('[data-testid="canvas-filter-ok"]').classes()).toEqual(expect.arrayContaining(["fp-btn", "primary"]));
    expect(w.get('[data-testid="canvas-filter-cancel"]').classes()).not.toContain("primary");
    w.unmount();
  });

  it("speaks vi", () => {
    const Host = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(FilterPopover, { title: "Cột B", values: values({ truncated: true }), checked: [], blankChecked: false, filtered: true, other: true });
      },
    });
    const w = mount(Host, { attachTo: document.body });
    expect(w.findAll('[data-testid="canvas-filter-item"]').map((r) => r.text())).toEqual(["(Chọn tất cả)", "Hà Nội", "Đà Nẵng", "Huế", "(Trống)"]);
    expect(w.get('[data-testid="canvas-filter-sort-asc"]').text()).toBe("Sắp xếp A → Z");
    expect(w.get('[data-testid="canvas-filter-clear"]').text()).toBe("Xoá lọc ở cột này");
    expect(w.get('[data-testid="canvas-filter-truncated"]').text()).toBe("Chỉ liệt kê 3 giá trị đầu");
    expect(w.get('[data-testid="canvas-filter-search"]').attributes("placeholder")).toBe("Tìm");
    expect(w.get('[data-testid="canvas-filter-cancel"]').text()).toBe("Huỷ");
    w.unmount();
  });
});
