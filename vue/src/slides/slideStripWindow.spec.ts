// The thumbnail strip's virtual window math.
import { describe, expect, it } from "vitest";
import { FALLBACK_VIEWPORT, fetchOrder, listHeight, OVERSCAN, revealScroll, slideTop, stripWindow, THUMB_GAP } from "./slideStripWindow";

const H = 74;
const STRIDE = H + THUMB_GAP;
const base = { offset: 40, stride: STRIDE, count: 300 };

describe("stripWindow", () => {
  it("covers the view and the overscan, never past the ends", () => {
    const top = stripWindow({ ...base, scrollTop: 0, viewport: 500 });
    expect(top.start).toBe(0);
    expect(top.firstVisible).toBe(0);
    // 500 px at 84 px each: slides 0..5 are in view (the sixth is cut), then the overscan.
    expect(top.lastVisible).toBe(5);
    expect(top.end).toBe(6 + OVERSCAN);
    const bottom = stripWindow({ ...base, scrollTop: 300 * STRIDE, viewport: 500 });
    expect(bottom.end).toBe(300);
    expect(bottom.lastVisible).toBe(299);
  });

  it("follows the scroll position past the strip's own header", () => {
    const w = stripWindow({ ...base, scrollTop: 40 + 100 * STRIDE + 10, viewport: 500 });
    expect(w.firstVisible).toBe(100);
    expect(w.start).toBe(100 - OVERSCAN);
    expect(w.lastVisible).toBe(106);
  });

  it("renders a bounded number of thumbnails whatever the deck size", () => {
    for (const scrollTop of [0, 5000, 12345, 24000]) {
      const w = stripWindow({ ...base, scrollTop, viewport: 700 });
      expect(w.end - w.start).toBeLessThanOrEqual(Math.ceil(700 / STRIDE) + 1 + 2 * OVERSCAN);
    }
  });

  it("assumes a tall viewport before the strip is measured, and handles an empty deck", () => {
    const w = stripWindow({ ...base, scrollTop: 0, viewport: 0 });
    expect(w.lastVisible).toBe(Math.ceil(FALLBACK_VIEWPORT / STRIDE) - 1);
    expect(stripWindow({ ...base, count: 0, scrollTop: 0, viewport: 500 })).toEqual({ start: 0, end: 0, firstVisible: 0, lastVisible: -1 });
  });
});

describe("list geometry", () => {
  it("keeps the full height: every thumbnail and the gaps between them", () => {
    expect(listHeight(300, H)).toBe(300 * STRIDE - THUMB_GAP);
    expect(listHeight(0, H)).toBe(0);
    expect(slideTop(7, H)).toBe(7 * STRIDE);
  });

  it("reveals a slide with the least scrolling, or none when it is in view", () => {
    const o = { viewport: 500, offset: 40, itemH: H };
    expect(revealScroll({ ...o, index: 2, scrollTop: 0 })).toBeNull();
    // Far below: its bottom edge (plus the margin) ends at the viewport's bottom.
    expect(revealScroll({ ...o, index: 200, scrollTop: 0 })).toBe(40 + 200 * STRIDE + H + 8 - 500);
    // Far above: its top edge (minus the margin) is the viewport's top.
    expect(revealScroll({ ...o, index: 3, scrollTop: 20000 })).toBe(40 + 3 * STRIDE - 8);
  });

  it("asks for what is in view first, then the overscan", () => {
    const w = stripWindow({ ...base, scrollTop: 40 + 50 * STRIDE, viewport: 500 });
    const order = fetchOrder(w);
    expect(order).toHaveLength(w.end - w.start);
    expect(new Set(order).size).toBe(order.length);
    const visible = order.slice(0, w.lastVisible - w.firstVisible + 1);
    expect(Math.min(...visible)).toBe(w.firstVisible);
    expect(Math.max(...visible)).toBe(w.lastVisible);
  });
});
