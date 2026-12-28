import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { mount } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { h, nextTick } from "vue";
import type { FormatControl } from "../format-bar";
import OfficeToolTabs from "./OfficeToolTabs.vue";
import type { ToolTab } from "./toolTabs";

const btn = (id: string, fold?: number): FormatControl & { kind: "button" } => ({ kind: "button", id, icon: "mdi:x", label: `Do ${id}`, shortcut: `⌘${id}`, fold });
const TABS: ToolTab[] = [
  { id: "home", label: "Home", controls: [btn("bold"), btn("clear", 1)], help: "Tip" },
  { id: "insert", label: "Insert", controls: [btn("picture")] },
  { id: "view", label: "View", controls: [{ kind: "custom", id: "zoom", label: "Zoom" }] },
];
const TABLE: ToolTab = { id: "table", label: "Table", context: true, controls: [btn("rowAbove")] };

const resized = new Map<Element, (e: unknown[]) => void>();
function show(props: Record<string, unknown> = {}) {
  vi.stubGlobal("ResizeObserver", class {
    constructor(private cb: (e: unknown[]) => void) {}
    observe(el: Element) {
      resized.set(el, this.cb);
    }
    disconnect() {}
  });
  const w = mount(OfficeToolTabs, { props: { tabs: TABS, end: [btn("find")], ...props }, slots: { status: () => h("i", "saved"), "control-zoom": () => h("b", { class: "zoom" }) }, attachTo: document.body });
  const by = (id: string) => w.find(`[data-testid='${id}']`);
  const tab = (id: string) => by(`tool-tab-${id}`);
  /** The commands a person sees, with the ones always there. */
  const seen = () => w.findAll("[data-testid^='fb-'], .zoom").filter((c) => !c.element.closest("[hidden]") && !c.attributes("data-testid")?.startsWith("fb-help")).map((c) => c.attributes("data-testid") ?? "zoom");
  return { w, by, tab, seen };
}
afterEach(() => {
  document.body.innerHTML = "";
  vi.unstubAllGlobals();
});

describe("OfficeToolTabs", () => {
  it("shows the first tab, a click another one; status and the right end stay", async () => {
    const { w, tab, seen } = show();
    expect(seen()).toEqual(["fb-find", "fb-bold", "fb-clear"]);
    await tab("insert").trigger("click", { detail: 1 });
    expect(seen()).toEqual(["fb-find", "fb-picture"]);
    await tab("view").trigger("click", { detail: 1 });
    expect(seen()).toEqual(["fb-find", "zoom"]);
    expect(w.text()).toContain("saved");
  });

  it("reports a command and that the document has the keys again; the host's own runs itself", async () => {
    const run = vi.fn();
    const { w, by } = show({ setup: { add: [{ tab: "end", control: btn("share"), run }] } });
    await by("fb-bold").trigger("click");
    await by("fb-find").trigger("click");
    await by("fb-share").trigger("click");
    expect(w.emitted("run")!.map((e) => e[0])).toEqual(["bold", "find"]);
    expect(w.emitted("done")).toHaveLength(3);
    expect(run).toHaveBeenCalledOnce();
  });

  it("keeps the document's focus on a press, and tells a screen reader what is what", () => {
    const { w, tab } = show();
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    tab("insert").element.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    expect(w.find("[role='tablist']").attributes("aria-label")).toBe("Commands");
    expect(w.findAll("[role='tab']").map((x) => [x.attributes("aria-selected"), x.attributes("tabindex")])).toEqual([["true", "0"], ["false", "-1"], ["false", "-1"]]);
    const panel = document.getElementById(tab("home").attributes("aria-controls")!)!;
    expect([panel.getAttribute("role"), panel.getAttribute("aria-labelledby")]).toEqual(["tabpanel", tab("home").attributes("id")]);
  });

  it("arrow keys, Home and End go through the tabs, and no plain key reaches the document", async () => {
    const heard = vi.fn();
    document.body.addEventListener("keydown", heard);
    const { w, tab } = show();
    (tab("home").element as HTMLElement).focus();
    const at = async (key: string) => {
      await w.find("[aria-selected='true']").trigger("keydown", { key });
      await nextTick();
      return (document.activeElement as HTMLElement).dataset.testid;
    };
    expect([await at("ArrowRight"), await at("End"), await at("ArrowRight"), await at("ArrowLeft"), await at("Home")]).toEqual(["tool-tab-insert", "tool-tab-view", "tool-tab-home", "tool-tab-view", "tool-tab-home"]);
    expect(heard).not.toHaveBeenCalled();
    await tab("home").trigger("keydown", { key: "z", metaKey: true });
    expect(heard).toHaveBeenCalledOnce();
    await tab("home").trigger("keydown", { key: "Escape" });
    expect(w.emitted("done")).toHaveLength(1);
    document.body.removeEventListener("keydown", heard);
  });

  it("a double-click folds the commands away, a click or another double-click brings them back", async () => {
    const { by, tab } = show();
    const twice = async (id: string) => {
      await tab(id).trigger("click", { detail: 1 });
      await tab(id).trigger("click", { detail: 2 });
      await tab(id).trigger("dblclick");
    };
    const folded = () => by("office-format-bar").attributes("hidden") !== undefined;
    await twice("home");
    expect(folded()).toBe(true);
    await tab("insert").trigger("click", { detail: 1 });
    expect(folded()).toBe(false);
    await twice("home");
    await twice("home");
    expect(folded()).toBe(false);
  });

  it("a tab for the selection comes without being opened, and gives way to the last one when it goes", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    const { w, by, tab, seen } = show();
    await tab("insert").trigger("click", { detail: 1 });
    await w.setProps({ tabs: [...TABS, TABLE] });
    expect(seen()).toEqual(["fb-find", "fb-picture"]);
    await tab("table").trigger("click", { detail: 1 });
    expect(seen()).toEqual(["fb-find", "fb-rowAbove"]);
    // Away for a moment, while the pages are laid out: it is open again.
    await w.setProps({ tabs: TABS });
    expect(seen()).toEqual(["fb-find", "fb-picture"]);
    await w.setProps({ tabs: [...TABS, TABLE] });
    expect(seen()).toEqual(["fb-find", "fb-rowAbove"]);
    // Left for good: another table does not open it.
    await w.setProps({ tabs: TABS });
    vi.setSystemTime(Date.now() + 5000);
    await w.setProps({ tabs: [...TABS, TABLE] });
    expect(seen()).toEqual(["fb-find", "fb-picture"]);
    expect(by("tool-tab-table").exists()).toBe(true);
    vi.useRealTimers();
  });

  it("has one [?], right of the tabs: the open tab's text, then the toolbar's own", async () => {
    const { w, by, tab } = show({ help: "Keys" });
    const texts = () => w.findAll("[data-help]").map((x) => x.attributes("data-help"));
    expect(texts()).toEqual(["Tip\n\nKeys"]);
    expect(by("tool-tabs-end").element.lastElementChild!.contains(by("tool-tabs-help").element)).toBe(true);
    await tab("insert").trigger("click", { detail: 1 });
    expect(texts()).toEqual(["Keys"]);
    await w.setProps({ help: undefined });
    expect(texts()).toEqual([]);
  });

  it("the more menu of a narrow bar says what each command does", async () => {
    const { w, by } = show();
    resized.get(by("tool-bar-home").element)!([{ contentRect: { width: 32 } }]);
    await nextTick();
    expect(by("tool-bar-home").find(".fb-items [data-testid='fb-clear']").exists()).toBe(false);
    await by("tool-bar-home").find("[data-testid='fb-more']").trigger("click");
    expect(by("fb-more-pop").text()).toContain("Do clear");
    expect(by("fb-more-pop").text()).toContain("⌘clear");
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await nextTick();
    expect(by("fb-more-pop").exists()).toBe(false);
    w.unmount();
  });

  it("knows its width without a size container, which costs a sheet's first frame a layout", async () => {
    const { w } = show();
    const root = w.find("[data-testid='office-tool-tabs']");
    const at = async (width: number) => {
      resized.get(root.element)!([{ contentRect: { width } }]);
      await nextTick();
      return ["narrow", "tight"].filter((c) => root.classes(c));
    };
    expect([await at(900), await at(640), await at(480), await at(700)]).toEqual([[], ["narrow"], ["narrow", "tight"], []]);
    const src = resolve(__dirname, "..");
    const files = (readdirSync(src, { recursive: true }) as string[]).filter((f) => /\.(vue|css)$/.test(f));
    expect(files.filter((f) => /@container|container-type|ao:@/.test(readFileSync(join(src, f), "utf8")))).toEqual([]);
  });
});
