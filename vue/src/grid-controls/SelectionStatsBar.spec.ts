// The selection stats bar: the shown stats in Excel's order with "≈" when estimated, a click
// copying the value, the ⌄ menu toggling stats and closing on an outside press, a host text
// function, the help tip, and vi strings.
import { afterEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick } from "vue";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import SelectionStatsBar from "./SelectionStatsBar.vue";
import { selectionStatText, type SelectionStats } from "./gridControls";

const stats = (over: Partial<SelectionStats> = {}): SelectionStats => ({
  count: 1234,
  numericCount: 3,
  texts: { sum: "6,00", average: "2,00", min: "1,00", max: "3,00" },
  approx: false,
  ...over,
});

let w: VueWrapper | null = null;
afterEach(() => {
  w?.unmount();
  w = null;
});

const shownStats = () => w!.findAll("[data-stat]").map((b) => `${b.attributes("data-stat")}=${b.find(".sel-stat-value").text()}`);

describe("SelectionStatsBar", () => {
  it("shows the picked stats in Excel's order and leaves out those with nothing to show", () => {
    w = mount(SelectionStatsBar, { props: { stats: stats(), shown: ["max", "sum", "count"] }, attachTo: document.body });
    expect(w.get('[data-testid="sheet-stats"]').classes()).toContain("sel-stats");
    expect(shownStats()).toEqual(["sum=6,00", "count=1,234", "max=3,00"]);
    expect(w.get('[data-stat="sum"] .sel-stat-label').text()).toBe("Sum:");
    expect(w.get('[data-stat="sum"]').attributes("title")).toBe("Click to copy");
    w.setProps({ stats: stats({ numericCount: 0 }) });
    return nextTick().then(() => expect(shownStats()).toEqual(["count=1,234"]));
  });

  it("marks estimated stats with ≈ and copies the value without it", async () => {
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    w = mount(SelectionStatsBar, { props: { stats: stats({ approx: true }), shown: ["sum", "count"] }, attachTo: document.body });
    expect(shownStats()).toEqual(["sum=≈6,00", "count=≈1,234"]);
    await w.get('[data-stat="sum"]').trigger("click");
    await flushPromises();
    expect(writeText).toHaveBeenCalledWith("6,00");
    expect(w.emitted("copied")).toEqual([["6,00"]]);
  });

  it("uses the host's stat text when given", () => {
    const statText = vi.fn((s: SelectionStats, k: string) => `${k}:${s.count}`);
    w = mount(SelectionStatsBar, { props: { stats: stats(), shown: ["min"], statText }, attachTo: document.body });
    expect(shownStats()).toEqual(["min=min:1234"]);
    expect(statText).toHaveBeenCalledWith(expect.objectContaining({ count: 1234 }), "min", "en");
  });

  it("the ⌄ menu lists every stat, toggles one, and closes on a press outside", async () => {
    w = mount(SelectionStatsBar, { props: { stats: stats(), shown: ["sum"] }, attachTo: document.body });
    const btn = w.get('[data-testid="sheet-stats-menu"]');
    expect(btn.attributes("aria-label")).toBe("Choose the stats shown");
    await btn.trigger("click");
    expect(btn.attributes("aria-expanded")).toBe("true");
    const items = w.findAll('[role="menuitemcheckbox"]');
    expect(items.map((i) => i.text())).toEqual(["Sum", "Average", "Count", "Numerical count", "Min", "Max"]);
    expect(items.map((i) => i.attributes("aria-checked"))).toEqual(["true", "false", "false", "false", "false", "false"]);
    await w.get('[data-stat-toggle="max"]').trigger("change");
    expect(w.emitted("toggle")).toEqual([["max"]]);
    document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    await nextTick();
    expect(w.find('[role="menu"]').exists()).toBe(false);
    await btn.trigger("click");
    await btn.trigger("click");
    expect(w.find('[role="menu"]').exists()).toBe(false);
  });

  it("shows the help tip", () => {
    w = mount(SelectionStatsBar, { props: { stats: stats(), shown: ["sum"] }, attachTo: document.body });
    expect(w.find('[data-testid="sheet-stats-help"]').exists()).toBe(true);
  });

  it("speaks Vietnamese, with numbers in the locale", () => {
    w = mount(
      defineComponent({
        setup() {
          provideOfficeI18n("vi");
          return () => h(SelectionStatsBar, { stats: stats(), shown: ["sum", "numericCount"] });
        },
      }),
      { attachTo: document.body },
    );
    expect(w.get('[data-stat="sum"] .sel-stat-label').text()).toBe("Tổng:");
    expect(w.get('[data-stat="numericCount"] .sel-stat-label').text()).toBe("Đếm số:");
    expect(w.get('[data-testid="sheet-stats-menu"]').attributes("aria-label")).toBe("Chọn số liệu hiển thị");
    expect(selectionStatText(stats(), "count", "vi")).toBe("1.234");
  });
});

describe("selectionStatText", () => {
  it("writes counts in the locale and the other stats as given, ≈ when estimated", () => {
    expect(selectionStatText(stats(), "count", "en")).toBe("1,234");
    expect(selectionStatText(stats(), "numericCount", "en")).toBe("3");
    expect(selectionStatText(stats(), "average", "en")).toBe("2,00");
    expect(selectionStatText(stats({ numericCount: 0 }), "sum", "en")).toBeNull();
    expect(selectionStatText(stats({ approx: true }), "max", "en")).toBe("≈3,00");
  });
});
