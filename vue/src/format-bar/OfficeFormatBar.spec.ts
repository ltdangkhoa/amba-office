// The office format bar, independent of any app: it draws the adapter's
// controls, reports run(id, value), keeps recent colours, and moves secondary controls into a
// "more" menu when narrow.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount } from "@vue/test-utils";
import { defineComponent, h, nextTick } from "vue";
import { provideOfficeI18n } from "../i18n";
import OfficeFormatBar from "./OfficeFormatBar.vue";
import { pushRecent, splitControls, type FormatControl } from "./formatBar";

const controls: FormatControl[] = [
  { kind: "select", id: "font", label: "Font", value: "Calibri", options: [{ value: "Arial", label: "Arial" }], width: 120 },
  { kind: "toggle", id: "bold", icon: "mdi:format-bold", label: "Bold", shortcut: "⌘B", active: true },
  { kind: "color", id: "fill", icon: "mdi:format-color-fill", label: "Fill", value: "FFFF00", noneLabel: "No fill", recentLabel: "Recent" },
  { kind: "separator", id: "sep", secondary: true },
  { kind: "menu", id: "borders", icon: "mdi:border-all-variant", label: "Borders", options: [{ value: "all", label: "All" }, { value: "none", label: "None", groupStart: true }], secondary: true },
  { kind: "button", id: "clear", icon: "mdi:format-clear", label: "Clear", secondary: true },
];

let observed: ((w: number) => void) | null = null;

function mountBar(props: Record<string, unknown> = {}) {
  return mount(OfficeFormatBar, {
    props: { controls, label: "Format", moreLabel: "More", help: "Tip", ...props },
    attachTo: document.body,
    global: { stubs: { Icon: { template: "<span />" } } },
  });
}

describe("OfficeFormatBar", () => {
  beforeEach(() => {
    const store: Record<string, string> = {};
    vi.stubGlobal("localStorage", { getItem: (k: string) => store[k] ?? null, setItem: (k: string, v: string) => (store[k] = v), removeItem: () => {}, clear: () => {} });
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(private cb: (e: Array<{ contentRect: { width: number } }>) => void) {
          observed = (w) => this.cb([{ contentRect: { width: w } }]);
        }
        observe() {}
        disconnect() {}
      },
    );
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    document.body.innerHTML = "";
  });

  it("draws toggles with their state and shortcut, and reports a click", async () => {
    const w = mountBar();
    const bold = w.find("[data-testid='fb-bold']");
    expect(bold.attributes("aria-pressed")).toBe("true");
    expect(bold.attributes("title")).toBe("Bold (⌘B)");
    await bold.trigger("click");
    expect(w.emitted("run")?.[0]).toEqual(["bold", undefined]);
    expect(w.emitted("done")).toBeTruthy();
  });

  it("a colour pick is reported and remembered as recent; no colour is the empty value", async () => {
    const w = mountBar();
    await w.find("[data-testid='fb-fill']").trigger("click");
    await w.find("[data-testid='fb-color-C00000']").trigger("click");
    expect(w.emitted("run")?.[0]).toEqual(["fill", "C00000"]);
    expect(JSON.parse(localStorage.getItem("amba_format_recent_colors")!)).toEqual(["C00000"]);
    await w.find("[data-testid='fb-fill']").trigger("click");
    expect(w.find("[data-testid='fb-pop-fill']").text()).toContain("Recent");
    await w.find("[data-testid='fb-color-none']").trigger("click");
    expect(w.emitted("run")?.[1]).toEqual(["fill", ""]);
  });

  it("menus report the picked option and close; the combobox reports a typed value", async () => {
    const w = mountBar();
    await w.find("[data-testid='fb-borders']").trigger("click");
    await w.find("[data-testid='fb-borders-none']").trigger("click");
    expect(w.emitted("run")?.[0]).toEqual(["borders", "none"]);
    expect(w.find("[data-testid='fb-pop-borders']").exists()).toBe(false);
    const font = w.find("[data-testid='fb-font']");
    (font.element as HTMLInputElement).value = "Times New Roman";
    await font.trigger("input");
    await font.trigger("change");
    expect(w.emitted("run")?.[1]).toEqual(["font", "Times New Roman"]);
  });

  it("disabled bars report nothing", async () => {
    const w = mountBar({ disabled: true });
    await w.find("[data-testid='fb-bold']").trigger("click");
    expect(w.emitted("run")).toBeUndefined();
  });

  it("moves secondary controls into the more menu when narrow", async () => {
    const w = mountBar();
    expect(w.find("[data-testid='fb-more']").exists()).toBe(false);
    expect(w.find("[data-testid='fb-clear']").exists()).toBe(true);
    observed!(500);
    await w.vm.$nextTick();
    expect(w.find("[data-testid='fb-clear']").exists()).toBe(false);
    await w.find("[data-testid='fb-more']").trigger("click");
    await w.find("[data-testid='fb-clear']").trigger("click");
    expect(w.emitted("run")?.[0]).toEqual(["clear", undefined]);
    expect(splitControls(controls, true).more.map((c) => c.id)).toEqual(["borders", "clear"]);
  });

  it("a popup that the right end would cut off is moved left, and no further than the left end", async () => {
    const at = (left: number, right: number) => ({ left, right, width: right - left, top: 0, bottom: 20, height: 20, x: left, y: 0, toJSON: () => ({}) });
    const open = async (popLeft: number, clipLeft: number) => {
      const w = mountBar();
      const clip = document.createElement("div");
      clip.style.overflowX = "hidden";
      w.element.parentElement!.append(clip);
      clip.append(w.element);
      const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
        return (this === clip ? at(clipLeft, 500) : this.classList.contains("fb-pop") ? at(popLeft, popLeft + 180) : at(0, 20)) as DOMRect;
      });
      await w.find("[data-testid='fb-borders']").trigger("click");
      await nextTick();
      await nextTick();
      const moved = (w.find("[data-testid='fb-pop-borders']").element as HTMLElement).style.transform;
      spy.mockRestore();
      w.unmount();
      return moved;
    };
    expect(await open(100, 0)).toBe("");
    expect(await open(400, 0)).toBe("translateX(-84px)");
    expect(await open(400, 390)).toBe("translateX(-6px)");
  });

  it("keeps the more menu open for a double-click control (the painter's lock) until a press outside", async () => {
    const painter: FormatControl = { kind: "button", id: "painter", icon: "mdi:format-paint", label: "Painter", secondary: true, dblValue: "lock" };
    const w = mountBar({ controls: [...controls, painter] });
    observed!(500);
    await w.vm.$nextTick();
    await w.find("[data-testid='fb-more']").trigger("click");
    const b = w.find("[data-testid='fb-painter']");
    await b.trigger("click");
    await b.trigger("click");
    await b.trigger("dblclick");
    expect(w.emitted("run")).toEqual([["painter", undefined], ["painter", undefined], ["painter", "lock"]]);
    expect(w.find("[data-testid='fb-more-pop']").exists()).toBe(true);
    document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    await w.vm.$nextTick();
    expect(w.find("[data-testid='fb-more-pop']").exists()).toBe(false);
    w.unmount();
  });

  it("names the bar and its more button in the active locale unless the host does", async () => {
    const Host = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(OfficeFormatBar, { controls });
      },
    });
    const w = mount(Host, { attachTo: document.body, global: { stubs: { Icon: { template: "<span />" } } } });
    expect(w.find("[data-testid='office-format-bar']").attributes("aria-label")).toBe("Định dạng");
    observed!(500);
    await w.vm.$nextTick();
    expect(w.find("[data-testid='fb-more']").attributes("aria-label")).toBe("Định dạng khác");
    w.unmount();
    const en = mountBar({ label: undefined, moreLabel: undefined });
    expect(en.find("[data-testid='office-format-bar']").attributes("aria-label")).toBe("Format");
    expect(mountBar().find("[data-testid='office-format-bar']").attributes("aria-label")).toBe("Format");
  });

  it("keeps recent colours unique, newest first, and bounded", () => {
    let list: string[] = [];
    for (const c of ["aa0000", "00BB00", "AA0000", "1", "2", "3", "4", "5", "6", "7"]) list = pushRecent(list, c);
    expect(list.length).toBe(8);
    expect(list.filter((c) => c === "AA0000").length).toBe(1);
    expect(list[0]).toBe("7");
  });
});
