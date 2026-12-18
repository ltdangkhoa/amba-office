// The zoom control and the resize guide: the presets, `set` with a number, the tall variant;
// the guide line and size tip of a column and a row resize, nothing while idle; vi strings.
import { describe, expect, it } from "vitest";
import { defineComponent, h } from "vue";
import { mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import ResizeGuide from "./ResizeGuide.vue";
import ZoomControl from "./ZoomControl.vue";

describe("ZoomControl", () => {
  it("lists the presets, shows the current one and emits set with a number", async () => {
    const w = mount(ZoomControl, { props: { pct: 100, options: [50, 75, 100, 150] } });
    const sel = w.get('[data-testid="canvas-zoom"]');
    expect(w.findAll("option").map((o) => o.text())).toEqual(["50%", "75%", "100%", "150%"]);
    expect((sel.element as HTMLSelectElement).value).toBe("100");
    expect(sel.attributes("aria-label")).toBe("Zoom");
    expect(sel.classes()).toContain("canvas-zoom-select");
    expect(sel.classes()).toContain("ao:h-[24px]");
    expect(sel.classes()).not.toContain("tall");
    await sel.setValue("150");
    expect(w.emitted("set")).toEqual([[150]]);
  });

  it("is 28 px tall with `tall`", () => {
    const w = mount(ZoomControl, { props: { pct: 100, options: [100], tall: true } });
    const cls = w.get('[data-testid="canvas-zoom"]').classes();
    expect(cls).toContain("tall");
    expect(cls).toContain("ao:h-[28px]");
    expect(cls).not.toContain("ao:h-[24px]");
  });

  it("speaks Vietnamese when the host provides vi", () => {
    const w = mount(
      defineComponent({
        setup() {
          provideOfficeI18n("vi");
          return () => h(ZoomControl, { pct: 100, options: [100] });
        },
      }),
    );
    expect(w.get('[data-testid="canvas-zoom"]').attributes("title")).toBe("Thu phóng");
  });
});

describe("ResizeGuide", () => {
  it("draws nothing while no boundary is dragged", () => {
    const w = mount(ResizeGuide, { props: { guide: null } });
    expect(w.find('[data-testid="canvas-resize-guide"]').exists()).toBe(false);
    expect(w.find('[data-testid="canvas-resize-tip"]').exists()).toBe(false);
  });

  it("draws a column guide and its size tip beside it", () => {
    const w = mount(ResizeGuide, { props: { guide: { axis: "col", pos: 120, label: "Width: 12.5 (105 px)" } } });
    const line = w.get('[data-testid="canvas-resize-guide"]');
    expect(line.classes()).toEqual(expect.arrayContaining(["resize-guide", "col"]));
    expect((line.element as HTMLElement).style.left).toBe("119px");
    expect((line.element as HTMLElement).style.width).toBe("0px");
    const tip = w.get('[data-testid="canvas-resize-tip"]');
    expect(tip.text()).toBe("Width: 12.5 (105 px)");
    expect((tip.element as HTMLElement).style.left).toBe("126px");
  });

  it("draws a row guide across", () => {
    const w = mount(ResizeGuide, { props: { guide: { axis: "row", pos: 40, label: "Height: 30" } } });
    const line = w.get('[data-testid="canvas-resize-guide"]');
    expect(line.classes()).toContain("row");
    expect((line.element as HTMLElement).style.top).toBe("39px");
    expect((w.get('[data-testid="canvas-resize-tip"]').element as HTMLElement).style.top).toBe("46px");
  });
});
