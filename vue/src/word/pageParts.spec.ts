import { describe, expect, it } from "vitest";
import { CANVAS_PIXELS, pageParts, type PartsInput } from "./pageParts";

const GAP = 16;
/** Ten pages of `w` × `h` CSS px, the window at `scrollTop`. */
const input = (w: number, h: number, view: number, scrollTop: number, dpr = 2, moving = 0): PartsInput => ({
  pages: Array.from({ length: 10 }, (_, p) => p), top: (p) => 24 + p * (h + GAP), height: () => h, width: w, scrollTop, view, dpr, moving,
});
const total = (i: PartsInput) => [...pageParts(i).values()].reduce((n, p) => n + p.height, 0) * i.width * i.dpr;

describe("the parts of pages that are drawn", () => {
  it.each([
    ["a laptop", 1200, 800],
    ["a large screen", 2512, 1440],
    ["a small window", 700, 300],
    ["a tall window", 1100, 2000],
  ])("on %s cover the window and stay within the bound", (_, w, view) => {
    for (const dpr of [1, 1.25, 1.5, 2, 3]) {
      for (const [pw, ph] of [[w, Math.round(w * 1.414)], [w, Math.round(w * 0.5625)], [w / 3, Math.round((w / 3) * 1.294)]]) {
        const bound = Math.max(CANVAS_PIXELS, 2 * (view + 200) * pw * dpr * dpr);
        for (let top = 0; top < 6 * ph; top += 97) for (const moving of [0, 240, -240]) {
          const i = input(pw, ph, view, top, dpr, moving);
          // A device pixel of rounding for each page.
          expect(total(i)).toBeLessThanOrEqual(bound + 10 * pw * dpr);
          for (const [p, part] of pageParts(i)) {
            const [a, b] = [Math.max(0, top - i.top(p)), Math.min(ph, top + view - i.top(p))];
            if (b <= a) continue;
            expect(part.top).toBeLessThanOrEqual(a * dpr);
            expect(part.top + part.height).toBeGreaterThanOrEqual(Math.round(b * dpr) - 1);
          }
        }
      }
    }
  });

  it("reach farther to the side a fast scroll goes to, with no more pixels", () => {
    const reach = (moving: number) => {
      const i = input(1588, 2246, 800, 3000, 2, moving);
      const part = pageParts(i).get(1)!;
      return [3000 - i.top(1) - part.top / 2, part.top / 2 + part.height / 2 + i.top(1) - 3800, part.height];
    };
    const [rest, down, up] = [reach(0), reach(240), reach(-240)];
    expect(down[1]).toBeGreaterThanOrEqual(700);
    expect(up[0]).toBeGreaterThanOrEqual(700);
    expect(Math.min(rest[0], rest[1])).toBeGreaterThanOrEqual(400);
    // Up to one step more where a step begins.
    expect(Math.max(down[2], up[2])).toBeLessThanOrEqual(rest[2] + 800);
    // Slow, or a jump: as at rest.
    expect([reach(60), reach(5000)]).toEqual([rest, rest]);
  });

  it("change once in half a window, and are the same objects until then", () => {
    let [now, changes] = [pageParts(input(1588, 2246, 800, 3000)), 0];
    for (let top = 3000; top < 3800; top += 10) {
      const next = pageParts(input(1588, 2246, 800, top), now);
      if (next !== now) changes++;
      now = next;
    }
    // Twice at the upper edge, twice at the lower one.
    expect(changes).toBeLessThanOrEqual(4);
  });

  it("leave a page that is not taller than the window whole, and one far away without pixels", () => {
    const parts = pageParts(input(397, 561, 800, 0));
    expect([parts.get(0), parts.get(1), parts.get(5)]).toEqual([{ top: 0, height: 1122 }, { top: 0, height: 1122 }, { top: 0, height: 0 }]);
  });
});
