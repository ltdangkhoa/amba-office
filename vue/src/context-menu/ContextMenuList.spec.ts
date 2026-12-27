import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, type VueWrapper } from "@vue/test-utils";
import { nextTick } from "vue";
import ContextMenuList from "./ContextMenuList.vue";
import type { ContextMenuItem } from "./contextMenuModel";

const run = vi.fn();
const leaf = (id: string, extra: Partial<ContextMenuItem> = {}): ContextMenuItem => ({ id, label: id, run: () => run(id), ...extra });
const ITEMS: ContextMenuItem[] = [
  leaf("copy", { shortcut: "⌘C", icon: "mdi:content-copy" }),
  leaf("insert-menu", { children: [leaf("above"), leaf("below"), leaf("gone", { disabled: true })] }),
  leaf("find", { separatorBefore: true }),
  leaf("hide", { disabled: true, hint: "File .xls không hỗ trợ ẩn hoặc hiện sheet." }),
];

let w: VueWrapper | null = null;
const row = (id: string) => document.querySelector<HTMLButtonElement>(`[data-item-id="${id}"]`)!;
const sub = () => document.querySelector<HTMLElement>("[data-ctx-submenu]");
const key = (k: string, el: Element = document.activeElement ?? document.body) => {
  el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
};
const flush = async () => {
  await nextTick();
  await nextTick();
};

function box(left: number, top: number, w_: number, h: number): DOMRect {
  return { left, top, right: left + w_, bottom: top + h, width: w_, height: h, x: left, y: top, toJSON: () => ({}) } as DOMRect;
}

beforeEach(() => {
  document.body.innerHTML = "";
  run.mockClear();
  vi.stubGlobal("innerWidth", 1000);
  vi.stubGlobal("innerHeight", 700);
  w = mount(ContextMenuList, { props: { items: ITEMS }, attachTo: document.body });
});

afterEach(() => {
  w?.unmount();
  w = null;
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("ContextMenuList", () => {
  it("renders a separator, a fixed icon column and a right-aligned shortcut", () => {
    expect(document.querySelector("[role=separator]")).not.toBeNull();
    expect(row("copy").querySelector(".ctx-shortcut")?.textContent).toBe("⌘C");
    // Rows with and without an icon keep the same label column.
    expect(row("find").querySelector(".ctx-icon")).not.toBeNull();
    expect(row("copy").querySelector(".ctx-icon")).not.toBeNull();
  });

  it("says which entries are chosen, and nothing of those that cannot be", async () => {
    await w!.setProps({ items: [leaf("bold", { checked: true }), leaf("italic", { checked: false }), leaf("copy")] });
    expect(["bold", "italic", "copy"].map((id) => [row(id).getAttribute("role"), row(id).getAttribute("aria-checked")])).toEqual([
      ["menuitemcheckbox", "true"],
      ["menuitemcheckbox", "false"],
      ["menuitem", null],
    ]);
  });

  it("a disabled item with a hint shows why as its tooltip", () => {
    expect(row("hide").disabled).toBe(true);
    expect(row("hide").title).toBe("File .xls không hỗ trợ ẩn hoặc hiện sheet.");
    expect(row("copy").hasAttribute("title")).toBe(false);
  });

  it("opens a submenu on → and focuses its first row; ← closes it and returns the focus", async () => {
    row("insert-menu").focus();
    key("ArrowRight");
    await flush();
    await flush();
    expect(sub()).not.toBeNull();
    expect(document.activeElement).toBe(row("above"));
    key("ArrowDown");
    expect(document.activeElement).toBe(row("below"));
    key("ArrowDown"); // the disabled row is skipped: wraps to the first
    expect(document.activeElement).toBe(row("above"));
    key("ArrowLeft");
    await flush();
    expect(sub()).toBeNull();
    expect(document.activeElement).toBe(row("insert-menu"));
  });

  it("opens on Enter, runs a submenu item on Enter and closes on Escape without closing the menu", async () => {
    const close = vi.fn();
    w!.unmount();
    w = mount(ContextMenuList, { props: { items: ITEMS }, attachTo: document.body, attrs: { onCloseAll: close } });
    row("insert-menu").focus();
    key("Enter");
    await flush();
    await flush();
    key("Escape");
    await flush();
    expect(sub()).toBeNull();
    expect(close).not.toHaveBeenCalled();
    key("Enter");
    await flush();
    await flush();
    key("ArrowDown");
    const picked = w!.emitted("pick");
    key("Enter");
    expect(w!.emitted("pick")?.length ?? 0).toBe((picked?.length ?? 0) + 1);
    expect((w!.emitted("pick")!.slice(-1)[0][0] as ContextMenuItem).id).toBe("below");
    row("copy").focus();
    key("Escape");
    expect(close).toHaveBeenCalledTimes(1);
  });

  it("opens on hover after a short delay", async () => {
    vi.useFakeTimers();
    row("insert-menu").dispatchEvent(new MouseEvent("mouseenter", { clientX: 10, clientY: 40 }));
    expect(sub()).toBeNull();
    vi.advanceTimersByTime(200);
    await flush();
    expect(sub()).not.toBeNull();
  });

  it("flips left and up when there is no room on the right or below", async () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      if (this.hasAttribute("data-ctx-submenu")) return box(0, 0, 200, 300);
      if (this.dataset.itemId === "insert-menu") return box(800, 600, 190, 30);
      return box(0, 0, 0, 0);
    });
    row("insert-menu").focus();
    key("ArrowRight");
    await flush();
    await flush();
    const style = sub()!.style;
    const left = parseFloat(style.left);
    const top = parseFloat(style.top);
    expect(left + 200).toBeLessThanOrEqual(802); // left of the parent row
    expect(left).toBeGreaterThanOrEqual(8);
    expect(top + 300).toBeLessThanOrEqual(700 - 8); // inside the window below
    expect(top).toBeLessThan(600); // flipped up
  });
});
