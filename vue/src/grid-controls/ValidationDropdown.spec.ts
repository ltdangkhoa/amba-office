// The ▾ button and value list of a list-validated cell: placement at the cell's right edge, the
// active item, pick / hover / toggle, the flip above the cell near the bottom, and vi strings.
import { describe, expect, it } from "vitest";
import { defineComponent, h } from "vue";
import { mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import ValidationDropdown from "./ValidationDropdown.vue";

const box = { left: 100, top: 40, width: 80, height: 22 };

function mountList(props: Partial<InstanceType<typeof ValidationDropdown>["$props"]> = {}) {
  return mount(ValidationDropdown, { props: { box, items: ["Đỏ", "Xanh", "Vàng"], open: false, index: 0, viewWidth: 800, viewHeight: 400, ...props } });
}

describe("ValidationDropdown", () => {
  it("shows the ▾ button at the cell's right edge and toggles on click", async () => {
    const w = mountList();
    const btn = w.get('[data-testid="canvas-validation-btn"]');
    const left = parseFloat((btn.element as HTMLElement).style.left);
    expect(left).toBeGreaterThan(box.left + box.width - 24);
    expect(left).toBeLessThan(box.left + box.width);
    expect(btn.classes()).toContain("vd-btn");
    expect(btn.classes()).not.toContain("open");
    expect(btn.attributes("aria-label")).toBe("Show the allowed values (Alt+↓)");
    expect(w.find('[data-testid="canvas-validation-list"]').exists()).toBe(false);
    await btn.trigger("click");
    expect(w.emitted("toggle")).toHaveLength(1);
  });

  it("lists the values on a solid surface, marks the active one and emits pick/hover", async () => {
    const w = mountList({ open: true, index: 1 });
    expect(w.get('[data-testid="canvas-validation-btn"]').classes()).toContain("open");
    const items = w.findAll('[data-testid="canvas-validation-item"]');
    expect(items.map((i) => i.text())).toEqual(["Đỏ", "Xanh", "Vàng"]);
    expect(items[1].classes()).toContain("active");
    expect(items[0].classes()).not.toContain("active");
    expect(items[1].attributes("aria-selected")).toBe("true");
    const list = w.get('[data-testid="canvas-validation-list"]');
    expect(list.attributes("role")).toBe("listbox");
    expect(list.classes()).toContain("ao:bg-card");
    // The list never takes a transparent inline background; its class fills it with the card colour.
    expect((list.element as HTMLElement).style.background).toBe("");
    await items[2].trigger("mousemove");
    await items[2].trigger("click");
    expect(w.emitted("hover")?.[0]).toEqual([2]);
    expect(w.emitted("pick")?.[0]).toEqual([2]);
  });

  it("flips above the cell when there is no room below", () => {
    const low = { left: 100, top: 360, width: 80, height: 22 };
    const w = mountList({ open: true, box: low });
    const top = parseFloat((w.get('[data-testid="canvas-validation-list"]').element as HTMLElement).style.top);
    expect(top).toBeLessThan(low.top);
    const high = mountList({ open: true });
    expect(parseFloat((high.get('[data-testid="canvas-validation-list"]').element as HTMLElement).style.top)).toBeGreaterThan(box.top + box.height);
  });

  it("speaks Vietnamese when the host provides vi", () => {
    const w = mount(
      defineComponent({
        setup() {
          provideOfficeI18n("vi");
          return () => h(ValidationDropdown, { box, items: ["A"], open: true, index: 0, viewWidth: 800, viewHeight: 400 });
        },
      }),
    );
    expect(w.get('[data-testid="canvas-validation-btn"]').attributes("title")).toBe("Hiện danh sách giá trị (Alt+↓)");
    expect(w.get('[data-testid="canvas-validation-list"]').attributes("aria-label")).toBe("Giá trị cho phép");
  });
});
