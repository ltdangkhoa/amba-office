import { describe, expect, it, vi } from "vitest";
import type { DisplayList, GlyphRunItem } from "./ambd.js";
import { graphemes } from "./glyphRun.js";
import { FIND_IN_FLIGHT, FindController, findInCells, loadPageText, type FindHost, type FindProgressDetail } from "./find.js";
import { buildPageText, cellText, type PageText } from "./text.js";

const cells = (s: string) => graphemes(s);

function page(...lines: string[]): PageText {
  const items: GlyphRunItem[] = lines.map((text, i) => ({
    kind: "glyphs", font: 0, size: 20, color: 0xff, x: 10, y: 100 + 30 * i, letterSpacing: 0, text,
    glyphs: Array.from(text, (_, k) => ({ id: 1, x: k * 10, y: 0 })),
  }));
  const list: DisplayList = { version: 1, width: 600, height: 800, fonts: [], images: [], items, regions: [] };
  return buildPageText(list);
}

describe("findInCells", () => {
  it("folds case and NFC, and returns non-overlapping cell ranges", () => {
    expect(findInCells(cells("Café CAFÉ café"), "café")).toEqual([[0, 4], [5, 9], [10, 14]]);
    expect(findInCells(cells("CAFÉ café"), "café", { caseSensitive: true })).toEqual([[5, 9]]);
    expect(findInCells(cells("aaaa"), "aa")).toEqual([[0, 2], [2, 4]]);
    expect(findInCells(cells("abc"), "")).toEqual([]);
    // A grapheme whose fold is longer than itself still maps back to whole cells.
    expect(findInCells(["İ", "x"], "x")).toEqual([[1, 2]]);
  });

  it("matches whole words only when asked", () => {
    expect(findInCells(cells("cat catalog bobcat cat_ (cat)"), "cat", { wholeWord: true })).toEqual([[0, 3], [25, 28]]);
    expect(findInCells(cells("cat catalog"), "cat").length).toBe(2);
    expect(findInCells(cells("😀cat"), "cat", { wholeWord: true }).length).toBe(1);
  });

  it("matches across runs through the separators of the text model", () => {
    const t = page("hello", "world");
    const [m] = findInCells(t.cells.map((c) => c.text), "o\nw");
    expect(cellText(t, m[0], m[1])).toBe("o\nw");
  });
});

interface Pending {
  index: number;
  signal: AbortSignal;
  resolve(v: PageText | string | null): void;
}

function host(count: number | null, start = 0) {
  const pending: Pending[] = [];
  const progress: FindProgressDetail[] = [];
  const revealed: [number, unknown][] = [];
  let inFlight = 0;
  let maxInFlight = 0;
  const h: FindHost = {
    pageCount: () => count,
    laidOut: () => count ?? 1,
    startPage: () => start,
    loadText: (index, signal) =>
      new Promise((resolve) => {
        inFlight++;
        maxInFlight = Math.max(maxInFlight, inFlight);
        pending.push({ index, signal, resolve: (v) => (inFlight--, resolve(v)) });
      }),
    changed: vi.fn(),
    progress: (d) => progress.push(d),
    reveal: (i, r) => revealed.push([i, r]),
  };
  return { h, pending, progress, revealed, max: () => maxInFlight };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

describe("FindController", () => {
  it("searches from the start page, wrapping, two pages at a time, and reports page by page", async () => {
    const { h, pending, progress, revealed, max } = host(4, 2);
    const f = new FindController(h);
    const done = f.find("needle");
    await tick();
    expect(pending.map((p) => p.index)).toEqual([2, 3]);
    const texts = [page("needle"), page("no"), page("x needle", "needle"), page("hay")];
    for (let k = 0; k < 4; k++) {
      const p = pending.shift()!;
      p.resolve(texts[p.index]);
      await tick();
    }
    expect(await done).toEqual({ total: 3, current: 1 });
    expect(max()).toBe(FIND_IN_FLIGHT);
    expect(progress.map((p) => p.searched)).toEqual([1, 2, 3, 4]);
    expect(progress[3]).toEqual({ searched: 4, total: 4, matches: 3 });
    // The first match found (page 2) is current and revealed once.
    expect(revealed).toEqual([[2, [2, 8]]]);
    expect(f.ranges(2)).toEqual({ all: [[2, 8], [9, 15]], current: [2, 8] });
    expect(f.step(1)).toEqual({ total: 3, current: 2 });
    expect(f.step(1)).toEqual({ total: 3, current: 0 });
    expect(f.ranges(0).current).toEqual([0, 6]);
    expect(f.step(-1)).toEqual({ total: 3, current: 2 });
    expect(revealed.length).toBe(4);
  });

  it("aborts the search on a new query or clear and resolves the old one empty", async () => {
    const { h, pending } = host(10);
    const f = new FindController(h);
    const first = f.find("a");
    await tick();
    const old = pending.splice(0);
    const second = f.find("b");
    expect(old.every((p) => p.signal.aborted)).toBe(true);
    for (const p of old) p.resolve(page("a"));
    expect(await first).toEqual({ total: 0, current: -1 });
    await tick();
    f.clear();
    expect(pending.every((p) => p.signal.aborted)).toBe(true);
    expect(await second).toEqual({ total: 0, current: -1 });
    expect(f.active()).toBe(false);
    expect(f.step(1)).toEqual({ total: 0, current: -1 });
  });

  it("searches an unknown count until a page loads as null", async () => {
    const { h, pending, progress } = host(null);
    const f = new FindController(h);
    const done = f.find("x");
    await tick();
    while (pending.length) {
      const p = pending.shift()!;
      p.resolve(p.index < 3 ? page("x") : null);
      await tick();
    }
    const r = await done;
    expect(r.total).toBe(3);
    expect(progress[progress.length - 1].searched).toBe(3);
  });

  it("counts plain-text pages and gives them boxes once their model arrives", async () => {
    const { h, pending, revealed } = host(1);
    const f = new FindController(h);
    const done = f.find("dog");
    await tick();
    pending.shift()!.resolve("a dog and a dog");
    expect(await done).toEqual({ total: 2, current: 0 });
    expect(revealed).toEqual([[0, null]]);
    expect(f.ranges(0).all).toEqual([]);
    f.onPageText(0, page("dog dog dog"));
    expect(f.ranges(0)).toEqual({ all: [[0, 3], [4, 7], [8, 11]], current: [0, 3] });
    expect(f.result()).toEqual({ total: 3, current: 0 });
  });

  it("treats a page that fails to load as having no matches", async () => {
    const h = host(2).h;
    h.loadText = async (i) => {
      if (i === 0) throw new Error("ipc");
      return page("hit");
    };
    expect(await new FindController(h).find("hit")).toEqual({ total: 1, current: 0 });
  });
});

describe("loadPageText", () => {
  it("prefers a known model, then fetchText, then the page's AMBD", async () => {
    const known = page("known");
    const store = vi.fn();
    const fetchPage = vi.fn(async () => null);
    const signal = new AbortController().signal;
    expect(await loadPageText({ known: () => known, store, fetchPage }, 0, signal)).toBe(known);
    const fetchText = vi.fn(async (i: number) => (i === 0 ? "plain" : null));
    expect(await loadPageText({ known: () => undefined, store, fetchText, fetchPage }, 0, signal)).toBe("plain");
    expect(await loadPageText({ known: () => undefined, store, fetchText, fetchPage }, 1, signal)).toBeNull();
    expect(fetchPage).toHaveBeenCalledTimes(1);
    // A real list: magic, version 1, size, no strings, fonts, images or items.
    const bytes = new Uint8Array([65, 77, 66, 68, 1, 0, 0, 0, 0, 0, 0x16, 0x44, 0, 0, 0x48, 0x44, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    const t = await loadPageText({ known: () => undefined, store, fetchPage: async () => bytes.buffer }, 3, signal);
    expect(t).toMatchObject({ width: 600, height: 800, cells: [] });
    expect(store).toHaveBeenCalledWith(3, t);
  });
});
