import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, type VueWrapper } from "@vue/test-utils";
import ContextMenu from "./ContextMenu.vue";
import type { ContextMenuItem } from "./contextMenuModel";

const run = vi.fn();
const item = (id: string, extra: Partial<ContextMenuItem> = {}): ContextMenuItem => ({ id, label: id, run: () => run(id), ...extra });
const ITEMS = [item("cut"), item("insert-menu", { children: [item("rows")] })];
const settle = () => new Promise((resolve) => setTimeout(resolve, 5));
const row = (id: string) => document.querySelector<HTMLButtonElement>(`[data-item-id="${id}"]`)!;

let w: VueWrapper;
let grid: HTMLButtonElement;
beforeEach(async () => {
  run.mockClear();
  document.body.innerHTML = "<button id='grid'></button>";
  grid = document.querySelector("#grid")!;
  grid.focus();
  w = mount(ContextMenu, { props: { at: { x: 5000, y: 20 }, items: ITEMS, label: "Cells" }, attachTo: document.body });
  await settle();
});
afterEach(() => w.unmount());

describe("ContextMenu", () => {
  it("opens inside the window with the focus on its first row", () => {
    const box = document.querySelector<HTMLElement>("[data-testid='context-menu']")!;
    expect(box.getAttribute("role")).toBe("menu");
    expect(box.style.visibility).toBe("visible");
    expect(parseFloat(box.style.left)).toBeLessThan(window.innerWidth);
    expect(document.activeElement).toBe(row("cut"));
  });

  it("gives the focus back, closes, and only then runs the picked item", async () => {
    row("cut").click();
    expect(w.emitted("close")).toHaveLength(1);
    expect(document.activeElement).toBe(grid);
    expect(run).not.toHaveBeenCalled();
    await settle();
    expect(run).toHaveBeenCalledWith("cut");
  });

  it("closes on Escape and on a press outside, not on one in a submenu", async () => {
    row("insert-menu").click();
    await settle();
    row("rows").dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(w.emitted("close")).toBeUndefined();
    grid.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(w.emitted("close")).toHaveLength(1);
    row("cut").focus();
    row("cut").dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    expect(w.emitted("close")).toHaveLength(2);
  });

  it("closes when the page under it scrolls, not when a text field scrolls inside itself", () => {
    document.body.appendChild(document.createElement("textarea")).dispatchEvent(new Event("scroll"));
    expect(w.emitted("close")).toBeUndefined();
    grid.dispatchEvent(new Event("scroll"));
    expect(w.emitted("close")).toHaveLength(1);
  });
});
