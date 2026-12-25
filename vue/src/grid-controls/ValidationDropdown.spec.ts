// The ▾ button and value list of a list-validated cell: placement at the cell's right edge, the
// active item, pick / hover / toggle, the flip above the cell near the bottom, and vi strings.
import { describe, expect, it } from "vitest";
import { defineComponent, h, nextTick } from "vue";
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

  it("draws only the rows in view of a long list, opens on the active one and follows the scroll", async () => {
    const items = Array.from({ length: 10_000 }, (_, i) => `SKU-${i + 1}`);
    const w = mountList({ open: true, items, index: 7000 });
    await nextTick();
    const rows = () => w.findAll('[data-testid="canvas-validation-item"]').map((r) => Number(r.attributes("data-i")));
    const list = w.get('[data-testid="canvas-validation-list"]').element as HTMLElement;
    expect(rows().length).toBeLessThan(30);
    expect(rows()).toContain(7000);
    expect(w.get(".active").text()).toBe("SKU-7001");
    expect(list.scrollTop).toBeGreaterThan(0);
    const active = w.get(".active");
    expect([active.attributes("aria-posinset"), active.attributes("aria-setsize")]).toEqual(["7001", "10000"]);
    // The next row down scrolls by no more than a row; End and Home reach both ends.
    const at = list.scrollTop;
    await w.setProps({ index: 7001 });
    expect(list.scrollTop - at).toBeLessThanOrEqual(24);
    await w.setProps({ index: 9999 });
    expect(rows().at(-1)).toBe(9999);
    await w.setProps({ index: 0 });
    expect([list.scrollTop, rows()[0]]).toEqual([0, 0]);
    // The wheel moves the list without moving the active row.
    list.scrollTop = 24 * 500;
    await w.get('[data-testid="canvas-validation-list"]').trigger("scroll");
    expect(rows()).toContain(502);
    expect(rows()).not.toContain(0);
    expect(w.emitted("hover")).toBeUndefined();
    // Opened again on another cell's value, it starts there.
    await w.setProps({ open: false });
    await w.setProps({ open: true, index: 3 });
    expect(rows()).toContain(3);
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
