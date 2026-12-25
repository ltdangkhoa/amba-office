import { describe, expect, it } from "vitest";
import { ScrollAccumulator, innerScrollTakes, normalizeWheel } from "./virtualScroll.js";

const page = { width: 800, height: 600 };
const w = (deltaX: number, deltaY: number, deltaMode = 0, shiftKey = false) => ({ deltaX, deltaY, deltaMode, shiftKey });

describe("normalizeWheel", () => {
  it("keeps trackpad pixel deltas as they are", () => {
    expect(normalizeWheel(w(1.5, -12.25), 20, page)).toEqual({ dx: 1.5, dy: -12.25 });
  });

  it("turns mouse line deltas into rows and page deltas into the visible box", () => {
    expect(normalizeWheel(w(0, 3, 1), 20, page)).toEqual({ dx: 0, dy: 60 });
    expect(normalizeWheel(w(-1, 1, 2), 20, page)).toEqual({ dx: -800, dy: 600 });
  });

  it("scrolls sideways on shift+wheel unless the event already is horizontal", () => {
    expect(normalizeWheel(w(0, 3, 1, true), 20, page)).toEqual({ dx: 60, dy: 0 });
    expect(normalizeWheel(w(40, 0, 0, true), 20, page)).toEqual({ dx: 40, dy: 0 });
  });
});

describe("ScrollAccumulator", () => {
  const max = { left: 1000, top: 5000 };

  it("adds deltas until the paint takes them, clamped to the range", () => {
    const a = new ScrollAccumulator();
    expect(a.take({ left: 0, top: 0 }, max)).toBeNull();
    a.add({ dx: 0, dy: 30 });
    a.add({ dx: -5, dy: 12.5 });
    expect(a.take({ left: 0, top: 100 }, max)).toEqual({ left: 0, top: 142.5 });
    expect(a.pending).toBe(false);
    a.add({ dx: 0, dy: 9999 });
    expect(a.take({ left: 0, top: 100 }, max)).toEqual({ left: 0, top: 5000 });
  });

  it("moves both axes in one paint when a sideways swipe turns vertical", () => {
    const a = new ScrollAccumulator();
    a.add({ dx: 40, dy: 0 });
    a.add({ dx: 6, dy: 25 });
    expect(a.take({ left: 0, top: 0 }, max)).toEqual({ left: 46, top: 25 });
  });

  it("carries the sub-pixel part the scroller rounded away, not the clamped part", () => {
    const a = new ScrollAccumulator();
    a.carry({ left: 0, top: 142.5 }, { left: 0, top: 142 }, max);
    expect(a.take({ left: 0, top: 142 }, max)).toEqual({ left: 0, top: 142.5 });
    a.carry({ left: 0, top: 5000 }, { left: 0, top: 4999.5 }, max);
    a.carry({ left: 0, top: 300 }, { left: 0, top: 120 }, max);
    expect(a.pending).toBe(false);
  });
});

describe("innerScrollTakes", () => {
  function box(over: Partial<Record<"scrollTop" | "scrollHeight" | "clientHeight", number>>, overflowY = "auto") {
    const el = document.createElement("div");
    el.style.overflowY = overflowY;
    for (const [k, v] of Object.entries(over)) Object.defineProperty(el, k, { value: v, configurable: true, writable: true });
    return el;
  }

  it("leaves the wheel to a scrollable list that can still move that way", () => {
    const root = document.createElement("div");
    const list = box({ scrollTop: 0, scrollHeight: 400, clientHeight: 100 });
    const item = document.createElement("span");
    list.appendChild(item);
    root.appendChild(list);
    expect(innerScrollTakes(item, root, { dx: 0, dy: 10 })).toBe(true);
    // At its top, an upward wheel goes to the grid.
    expect(innerScrollTakes(item, root, { dx: 0, dy: -10 })).toBe(false);
  });

  it("takes the wheel over the cells and over boxes that do not scroll", () => {
    const root = document.createElement("div");
    const plain = box({ scrollTop: 0, scrollHeight: 400, clientHeight: 100 }, "hidden");
    root.appendChild(plain);
    expect(innerScrollTakes(plain, root, { dx: 0, dy: 10 })).toBe(false);
    expect(innerScrollTakes(root, root, { dx: 0, dy: 10 })).toBe(false);
  });
});
