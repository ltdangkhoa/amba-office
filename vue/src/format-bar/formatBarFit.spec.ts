import { describe, expect, it } from "vitest";
import { fitControls, foldControls, GUESS_WIDTH, SEP_WIDTH, type FormatControl } from "./formatBar";

const btn = (id: string): FormatControl => ({ kind: "button", id, icon: "mdi:x", label: id });
const sep = (id: string): FormatControl => ({ kind: "separator", id });
const ids = (l: FormatControl[]) => l.map((c) => c.id);

// Every button is 26 px wide, every separator 7 px, and each item has a 1 px gap after it.
const controls = [btn("a"), btn("b"), sep("s1"), btn("c"), btn("d"), sep("s2"), btn("e"), btn("f")];
const WIDTH = (GUESS_WIDTH + 1) * 6 + (SEP_WIDTH + 1) * 2 - 1;

describe("fitControls (the sheet format bar's overflow menu)", () => {
  it("keeps everything inline when it fits", () => {
    const r = fitControls(controls, {}, WIDTH);
    expect(r.inline).toHaveLength(controls.length);
    expect(r.more).toEqual([]);
  });

  it("moves controls to the menu from the right end first, in order", () => {
    const r = fitControls(controls, {}, WIDTH - 1);
    expect(ids(r.more)).toContain("f");
    expect(ids(r.inline).slice(0, 2)).toEqual(["a", "b"]);
    // Inline plus menu is every control (separators in the menu are dropped).
    expect([...ids(r.inline), ...ids(r.more)].filter((i) => !i.startsWith("s"))).toEqual(["a", "b", "c", "d", "e", "f"]);
  });

  it("never ends the inline run with a separator and never puts one in the menu", () => {
    for (let w = 40; w < WIDTH; w += 5) {
      const r = fitControls(controls, {}, w);
      expect(r.inline[r.inline.length - 1]?.kind).not.toBe("separator");
      expect(r.more.some((c) => c.kind === "separator")).toBe(false);
    }
  });

  it("uses the measured widths, and what is inline plus the more button fits", () => {
    const widths = { a: 100, b: 100, c: 100, d: 100, e: 100, f: 100 };
    const avail = 330;
    const r = fitControls(controls, widths, avail);
    const used = r.inline.reduce((n, c) => n + (c.kind === "separator" ? SEP_WIDTH : (widths[c.id as keyof typeof widths] ?? 0)) + 1, 0);
    expect(used + 27).toBeLessThanOrEqual(avail + 1);
    expect(ids(r.more).length).toBeGreaterThan(0);
  });

  it("puts everything but the more button's room into the menu on a very narrow bar", () => {
    const r = fitControls(controls, {}, 20);
    expect(r.inline).toEqual([]);
    expect(ids(r.more)).toEqual(["a", "b", "c", "d", "e", "f"]);
  });
});

describe("foldControls (a bar whose controls say what goes first)", () => {
  const bar = [{ ...btn("a"), fold: false as const }, { ...btn("b"), fold: 1 }, sep("s1"), { ...btn("c"), fold: 2 }, { ...btn("d"), fold: 1 }, sep("s2"), btn("e"), btn("f")];

  it("folds the lowest number first, equal numbers together, and those without one before them, one by one", () => {
    const more = (w: number) => ids(foldControls(bar, {}, w).more);
    expect(more(WIDTH)).toEqual([]);
    expect(more(WIDTH - 1)).toEqual(["e", "f"]);
    expect(more(WIDTH + 100)).toEqual([]);
    expect(more(130)).toEqual(["b", "d", "e", "f"]);
    expect(more(60)).toEqual(["b", "c", "d", "e", "f"]);
  });

  it("keeps what never folds, whatever the width, and leaves no separator at an end", () => {
    for (let w = 1; w < WIDTH; w += 7) {
      const r = foldControls(bar, {}, w);
      expect(ids(r.inline)).toContain("a");
      expect(r.inline.at(-1)!.kind).not.toBe("separator");
      expect([...r.inline, ...r.more].filter((c) => c.kind !== "separator")).toHaveLength(6);
    }
  });
});
