// The AutoFilter layer over a fake host port: a button per header cell (▾, a funnel when the
// column filters, `open` on the open one), the popover under its button and kept inside the
// view, and every popover action calling the port and emitting `done`.
import { describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, ref } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import AutoFilterLayer from "./AutoFilterLayer.vue";
import type { AutoFilterPort, FilterButton, FilterPopoverState } from "./sortFilter";

const box = (left: number) => ({ left, top: 20, width: 80, height: 20 });
const BUTTONS: FilterButton[] = [
  { col: 0, box: box(40), filtered: false, key: ":0" },
  { col: 1, box: box(120), filtered: true, key: ":1" },
  { col: 27, box: box(600), filtered: false, table: "Sales", key: "Sales:27" },
];

function port() {
  const popover = ref<FilterPopoverState | null>(null);
  const p: AutoFilterPort = {
    buttons: ref(BUTTONS),
    popover,
    openFor: vi.fn((b: FilterButton) => {
      popover.value = { col: b.col, key: b.key, box: b.box, values: { items: ["a", "b"], blank: false, truncated: false }, checked: ["a", "b"], blankChecked: false, other: true, filtered: b.filtered, column: null };
    }),
    close: vi.fn(() => (popover.value = null)),
    apply: vi.fn(async () => true),
    applyRule: vi.fn(async () => true),
    clear: vi.fn(async () => true),
    sortBy: vi.fn(async () => true),
  };
  return { p, popover };
}

const mountLayer = (p: AutoFilterPort, props: Record<string, unknown> = {}) =>
  mount(AutoFilterLayer, { props: { filter: p, viewWidth: 700, viewHeight: 400, ...props }, attachTo: document.body });

describe("AutoFilterLayer", () => {
  it("draws a button per header cell at its right edge; filtered and open marks", async () => {
    const { p } = port();
    const w = mountLayer(p);
    const btns = w.findAll('[data-testid="canvas-filter-btn"]');
    expect(btns).toHaveLength(3);
    expect(btns.map((b) => [b.attributes("data-col"), b.attributes("data-filtered"), b.attributes("data-table")])).toEqual([
      ["0", "0", undefined],
      ["1", "1", undefined],
      ["27", "0", "Sales"],
    ]);
    // A 16 px square at the cell's bottom-right corner (cell 40..120 × 20..40).
    expect(btns[0].attributes("style")).toContain("left: 103px");
    expect(btns[0].attributes("style")).toContain("top: 23px");
    expect(btns[0].attributes("style")).toContain("width: 16px");
    expect(btns[0].attributes("style")).toContain("height: 16px");
    expect(btns[0].classes()).toContain("ff-btn");
    expect(btns[0].classes()).not.toContain("filtered");
    expect(btns[1].classes()).toContain("filtered");
    expect(btns[0].attributes("aria-label")).toBe("Filter and sort this column");
    expect(btns[0].attributes("aria-expanded")).toBe("false");
    expect(w.find('[data-testid="canvas-filter-popover"]').exists()).toBe(false);

    await btns[1].trigger("click");
    expect(p.openFor).toHaveBeenCalledWith(BUTTONS[1]);
    await nextTick();
    const again = w.findAll('[data-testid="canvas-filter-btn"]');
    expect(again[1].classes()).toContain("open");
    expect(again[1].attributes("aria-expanded")).toBe("true");
    expect(again[0].classes()).not.toContain("open");
    w.unmount();
  });

  it("places the popover under its button, inside the view, titled by the column", async () => {
    const { p, popover } = port();
    const w = mountLayer(p);
    await w.findAll('[data-testid="canvas-filter-btn"]')[1].trigger("click");
    const pop = w.get('[data-testid="canvas-filter-popover"]');
    // right edge of the header cell (120 + 80) minus the popover width (248) → 0 at least
    expect(pop.attributes("style")).toContain("left: 0px");
    expect(pop.attributes("style")).toContain("top: 41px");
    expect(pop.attributes("aria-label")).toBe("Column B");
    popover.value = null;
    await w.findAll('[data-testid="canvas-filter-btn"]')[2].trigger("click");
    const far = w.get('[data-testid="canvas-filter-popover"]');
    expect(far.attributes("style")).toContain("left: 432px");
    expect(far.attributes("aria-label")).toBe("Column AB");
    w.unmount();
    // a short view: the popover moves up to stay inside it
    const { p: p2 } = port();
    const low = mountLayer(p2, { viewWidth: 300, viewHeight: 100 });
    await low.findAll('[data-testid="canvas-filter-btn"]')[2].trigger("click");
    const s = low.get('[data-testid="canvas-filter-popover"]').attributes("style");
    expect(s).toContain("left: 52px");
    expect(s).toContain("top: 0px");
    low.unmount();
  });

  it("a tall header row keeps a default-row-sized square at the bottom-right, the popover under it; a short row a smaller one", async () => {
    // A header row of 52.5 pt (70 px) and one of 9 pt (12 px).
    const tall = { left: 40, top: 20, width: 80, height: 70 };
    const short = { left: 120, top: 20, width: 80, height: 12 };
    const { p, popover } = port();
    p.buttons = ref<FilterButton[]>([
      { col: 0, box: tall, filtered: true, key: ":0" },
      { col: 1, box: short, filtered: false, key: ":1" },
    ]);
    const w = mountLayer(p);
    const [a, b] = w.findAll('[data-testid="canvas-filter-btn"]');
    const sa = a.attributes("style");
    expect(sa).toContain("left: 103px");
    expect(sa).toContain("top: 73px");
    expect(sa).toContain("width: 16px");
    expect(sa).toContain("height: 16px");
    const sb = b.attributes("style");
    expect(sb).toContain("left: 189px");
    expect(sb).toContain("top: 21px");
    expect(sb).toContain("width: 10px");
    expect(sb).toContain("height: 10px");
    await a.trigger("click");
    // Under the button (73 + 16), right edge on the cell's.
    const s = w.get('[data-testid="canvas-filter-popover"]').attributes("style");
    expect(s).toContain("top: 91px");
    expect(s).toContain("left: 0px");
    popover.value = null;
    w.unmount();
  });

  it("runs the popover's actions through the port and emits done", async () => {
    const { p } = port();
    const w = mountLayer(p, { otherNote: "Host note" });
    const open = async () => {
      if (!w.find('[data-testid="canvas-filter-popover"]').exists()) await w.findAll('[data-testid="canvas-filter-btn"]')[1].trigger("click");
    };
    await open();
    expect(w.get('[data-testid="canvas-filter-other"]').text()).toBe("Host note");
    await w.get('[data-testid="canvas-filter-sort-desc"]').trigger("click");
    expect(p.sortBy).toHaveBeenCalledWith(true);
    await w.get('[data-testid="canvas-filter-clear"]').trigger("click");
    expect(p.clear).toHaveBeenCalledTimes(1);
    await w.findAll('[data-testid="canvas-filter-item"]')[1].trigger("click");
    await w.get('[data-testid="canvas-filter-ok"]').trigger("click");
    expect(p.apply).toHaveBeenCalledWith(["b"], false, false, []);
    await w.get('[data-testid="canvas-filter-cancel"]').trigger("click");
    expect(p.close).toHaveBeenCalledTimes(1);
    await flushPromises();
    expect(w.emitted("done")).toHaveLength(4);
    expect(w.find('[data-testid="canvas-filter-popover"]').exists()).toBe(false);
    w.unmount();
  });

  it("speaks vi", async () => {
    const { p } = port();
    const Host = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(AutoFilterLayer, { filter: p, viewWidth: 700, viewHeight: 400 });
      },
    });
    const w = mount(Host, { attachTo: document.body });
    expect(w.get('[data-testid="canvas-filter-btn"]').attributes("title")).toBe("Lọc và sắp xếp cột này");
    await w.findAll('[data-testid="canvas-filter-btn"]')[0].trigger("click");
    expect(w.get('[data-testid="canvas-filter-popover"]').attributes("aria-label")).toBe("Cột A");
    w.unmount();
  });
});
