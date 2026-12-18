// The [?] help tip: hover and keyboard focus show the text, a tap toggles it, and screen readers
// reach the text through aria-describedby while the tip is closed.
import { afterEach, describe, expect, it } from "vitest";
import { defineComponent, h } from "vue";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import HelpTip from "./HelpTip.vue";

const TEXT = "Giá mặc định.\nEndpoint theo vùng đắt hơn 10%.";
let w: VueWrapper | null = null;

function mountTip(props: Record<string, unknown> = {}, locale = "vi") {
  const Root = defineComponent({
    setup() {
      provideOfficeI18n(locale);
      return () => h(HelpTip, { text: TEXT, testid: "tip", ...props });
    },
  });
  w = mount(Root, { attachTo: document.body });
  return w;
}
const content = () => document.body.querySelector('[data-testid="tip-content"]');
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

afterEach(() => {
  w?.unmount();
  w = null;
  document.body.innerHTML = "";
});

describe("HelpTip", () => {
  it("links the text to the button for screen readers, closed", () => {
    const tip = mountTip();
    const button = tip.get('[data-testid="tip"]');
    expect(button.element.tagName).toBe("BUTTON");
    expect(button.attributes("aria-label")).toBe("Giải thích thêm");
    const id = button.attributes("aria-describedby");
    expect(id).toBeTruthy();
    expect(document.getElementById(id!)?.textContent).toBe(TEXT);
    expect(content()).toBeNull();
  });

  it("uses the provided locale and an explicit label", () => {
    expect(mountTip({}, "en").get('[data-testid="tip"]').attributes("aria-label")).toBe("More info");
    w?.unmount();
    expect(mountTip({ label: "Why?" }).get('[data-testid="tip"]').attributes("aria-label")).toBe("Why?");
  });

  it("opens on keyboard focus and closes on blur", async () => {
    const tip = mountTip();
    await tip.get('[data-testid="tip"]').trigger("focus");
    await flushPromises();
    expect(content()?.textContent).toContain("đắt hơn 10%");
    await tip.get('[data-testid="tip"]').trigger("blur");
    await flushPromises();
    expect(content()).toBeNull();
  });

  it("opens on mouse hover", async () => {
    const tip = mountTip();
    await tip.get('[data-testid="tip"]').trigger("pointermove", { pointerType: "mouse" });
    await wait(220);
    await flushPromises();
    expect(content()?.textContent).toContain("Giá mặc định.");
  });

  it("toggles on tap", async () => {
    const tip = mountTip();
    const button = tip.get('[data-testid="tip"]');
    await button.trigger("pointerdown", { pointerType: "touch" });
    await button.element.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    await flushPromises();
    expect(content()).not.toBeNull();
    await button.trigger("pointerdown", { pointerType: "touch" });
    await button.element.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    await flushPromises();
    expect(content()).toBeNull();
  });

  it("lets a host class replace the tip's default layer", async () => {
    const tip = mountTip({ contentClass: "z-[1200]" });
    await tip.get('[data-testid="tip"]').trigger("focus");
    await flushPromises();
    const cls = content()!.className;
    expect(cls).toContain("z-[1200]");
    expect(cls).not.toContain("ao:z-50");
    expect(cls).toContain("ao:bg-popover");
    expect(cls).not.toContain("ao:bg-primary");
  });
});
