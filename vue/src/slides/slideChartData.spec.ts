// The numbers of a chart on a slide are shown and read with the signs of the language, as those of cells are.
import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, h, type FunctionalComponent } from "vue";
import { describe, expect, it } from "vitest";
import { provideSlidePort, slideText, type SlidePort, type SlideTextKey } from "./index";
import SlideChartDataDialog from "./SlideChartDataDialog.vue";

const Slot: FunctionalComponent = (_, { slots }) => h("div", slots.default?.());

async function open(locale: string) {
  const data = { categories: ["A", "B", "C"], series: [{ name: "S", values: [12.345, null, -1234.5] }] };
  const port = {
    t: (key: string) => slideText(key as SlideTextKey),
    host: () => ({ chartData: async () => ({ data, editable: true }) }),
    locale: () => locale,
    dialog: { Dialog: Slot, DialogContent: Slot, DialogTitle: Slot, DialogDescription: Slot },
  } as unknown as SlidePort<SlideTextKey>;
  const w = mount(defineComponent({ setup: () => (provideSlidePort(port), () => h(SlideChartDataDialog, { slide: 0, shapeId: 4 })) }));
  await flushPromises();
  const cell = (r: number) => w.get<HTMLInputElement>(`[data-testid='slides-chart-cell-0-${r}']`);
  return {
    texts: () => [0, 1, 2].map((r) => cell(r).element.value),
    invalid: () => [0, 1, 2].filter((r) => cell(r).attributes("aria-invalid") === "true"),
    type: (r: number, text: string) => cell(r).setValue(text),
    warned: () => w.find("[data-testid='slides-chart-invalid']").exists(),
    /** The values that are saved; null when nothing is. */
    save: async () => {
      const button = w.get<HTMLButtonElement>("[data-testid='slides-chart-save']");
      if (button.element.disabled) return null;
      await button.trigger("click");
      const [saved] = w.findComponent(SlideChartDataDialog).emitted("save")!.at(-1) as [typeof data];
      return saved.series[0].values;
    },
  };
}

describe("the numbers of a chart on a slide", () => {
  it.each<[string, string, string[], string, number]>([
    ["a decimal comma", "vi", ["12,345", "", "-1234,5"], "1.234.567,5", 1234567.5],
    ["a decimal comma, a group of three", "vi", ["12,345", "", "-1234,5"], "1.234", 1234],
    ["a decimal comma, a point that can only be one", "vi-VN", ["12,345", "", "-1234,5"], "0.125", 0.125],
    ["a decimal point", "en", ["12.345", "", "-1234.5"], "1,234", 1234],
  ])("%s", async (_name, locale, shown, typed, value) => {
    const t = await open(locale);
    expect(t.texts()).toEqual(shown);
    expect(await t.save()).toEqual([12.345, null, -1234.5]);
    await t.type(1, typed);
    expect(await t.save()).toEqual([12.345, value, -1234.5]);
  });

  it("what is no number is marked, and nothing is saved until it is one", async () => {
    const t = await open("en");
    expect(t.invalid()).toEqual([]);
    for (const text of ["12,5", "0,500", "abc", "0x10"]) {
      await t.type(1, text);
      expect([t.invalid(), t.warned(), await t.save()], text).toEqual([[1], true, null]);
    }
    await t.type(1, " ");
    expect([t.invalid(), t.warned(), await t.save()]).toEqual([[], false, [12.345, null, -1234.5]]);
  });
});
