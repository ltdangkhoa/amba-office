// Find in the grid, headless: the host searches (one search in flight, the latest query searched
// once it is back, a scope change searches again, Enter waits for the answer, a capped answer
// reads "N+"), the jump rule, the replace key and the find box keys.
import { describe, expect, it, vi } from "vitest";
import type { FindTransport } from "./editTransport.js";
import {
  cellsOfFlat,
  createCellFind,
  findAnswerOf,
  findJumpIndex,
  findSearch,
  findTotalText,
  isReplaceKey,
  type CellFindOptions,
  type FindAnswer,
  type FindBoxKey,
  type FindPageAnswer,
} from "./findCells.js";

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

async function settle() {
  for (let i = 0; i < 10; i++) await Promise.resolve();
}

function key(k: string, over: Partial<FindBoxKey> = {}) {
  const e = { key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, prevented: false, preventDefault: () => (e.prevented = true), ...over };
  return e;
}

function setup(search: (q: string) => Promise<FindAnswer>, over: Partial<CellFindOptions> = {}) {
  let scope = "S1\u0000v1";
  let active = { row: 0, col: 0 };
  const go = vi.fn((c: { row: number; col: number }) => (active = c));
  const focusGrid = vi.fn();
  const find = createCellFind({ search, scope: () => scope, active: () => active, go, focusGrid, ...over });
  return {
    find,
    go,
    focusGrid,
    setScope: (s: string) => (scope = s),
    setActive: (c: { row: number; col: number }) => (active = c),
  };
}

describe("find rules", () => {
  it("turns the host's flat [row, col, …] into cells", () => {
    expect(cellsOfFlat([3, 1, 7, 0])).toEqual([{ row: 3, col: 1 }, { row: 7, col: 0 }]);
    expect(cellsOfFlat([3, 1, 7])).toEqual([{ row: 3, col: 1 }]);
    expect(cellsOfFlat([])).toEqual([]);
    expect(findAnswerOf({ cells: [0, 2], truncated: true })).toEqual({ cells: [{ row: 0, col: 2 }], truncated: true });
  });

  it("the replace key is Ctrl+H or ⇧⌘H; plain ⌘H is macOS's Hide and is not taken", () => {
    const k = (over: Partial<FindBoxKey>) => isReplaceKey(key("h", over));
    expect(k({ ctrlKey: true })).toBe(true);
    expect(k({ metaKey: true, shiftKey: true, key: "H" })).toBe(true);
    expect(k({ metaKey: true })).toBe(false);
    expect(k({})).toBe(false);
    expect(k({ ctrlKey: true, altKey: true })).toBe(false);
    expect(k({ ctrlKey: true, metaKey: true })).toBe(false);
    expect(k({ ctrlKey: true, key: "g" })).toBe(false);
  });

  it("jumps from the current match, else after / before the active cell, wrapping", () => {
    const list = [{ row: 0, col: 0 }, { row: 2, col: 1 }, { row: 2, col: 4 }, { row: 5, col: 3 }];
    expect(findJumpIndex([], { row: 0, col: 0 }, -1, 1)).toBe(-1);
    // Still on the current match: step from it, wrapping both ways.
    expect(findJumpIndex(list, { row: 5, col: 3 }, 3, 1)).toBe(0);
    expect(findJumpIndex(list, { row: 0, col: 0 }, 0, -1)).toBe(3);
    expect(findJumpIndex(list, { row: 2, col: 1 }, 1, 1)).toBe(2);
    // Moved away: the first match after (or before) the active cell in row-major order.
    expect(findJumpIndex(list, { row: 2, col: 1 }, 0, 1)).toBe(2);
    expect(findJumpIndex(list, { row: 2, col: 2 }, -1, 1)).toBe(2);
    expect(findJumpIndex(list, { row: 9, col: 0 }, -1, 1)).toBe(0);
    expect(findJumpIndex(list, { row: 2, col: 2 }, -1, -1)).toBe(1);
    expect(findJumpIndex(list, { row: 0, col: 0 }, -1, -1)).toBe(3);
    // A stale index past the end counts as none.
    expect(findJumpIndex(list, { row: 1, col: 0 }, 9, 1)).toBe(1);
  });

  it("the count reads N+ when the host stopped at its cap", () => {
    expect(findTotalText(3, false)).toBe("3");
    expect(findTotalText(20000, true)).toBe("20000+");
  });

  it("findSearch asks the host's find with the sheet and the locale; nothing without a file", async () => {
    const t: FindTransport = { find: vi.fn(async () => ({ cells: [3, 1, 7, 0], truncated: false })) };
    const search = findSearch(t, { hasFile: () => true, sheetName: () => "Sổ", locale: () => "vi" });
    expect(await search("doanh")).toEqual({ cells: [{ row: 3, col: 1 }, { row: 7, col: 0 }], truncated: false });
    expect(t.find).toHaveBeenCalledWith("Sổ", "doanh", "vi");
    await findSearch(t, { hasFile: () => true, sheetName: () => undefined, locale: () => "en" })("x");
    expect(t.find).toHaveBeenLastCalledWith(null, "x", "en");
    (t.find as ReturnType<typeof vi.fn>).mockClear();
    expect(await findSearch(t, { hasFile: () => false, sheetName: () => undefined, locale: () => "vi" })("x")).toEqual({ cells: [], truncated: false });
    expect(t.find).not.toHaveBeenCalled();
  });
});

describe("createCellFind", () => {
  it("typing while a search runs searches only the latest query, once", async () => {
    const first = deferred<FindAnswer>();
    const search = vi.fn((q: string) => (q === "d" ? first.promise : Promise.resolve({ cells: [{ row: 4, col: 1 }], truncated: false })));
    const t = setup(search);
    t.find.setQuery("d");
    t.find.setQuery("do");
    t.find.setQuery("doa");
    await settle();
    expect(search.mock.calls.map((c) => c[0])).toEqual(["d"]);
    first.resolve({ cells: [{ row: 1, col: 0 }], truncated: false });
    await settle();
    expect(search.mock.calls.map((c) => c[0])).toEqual(["d", "doa"]);
    expect(t.find.matches()).toEqual([{ row: 4, col: 1 }]);
  });

  it("Enter waits for the answer and jumps; another sheet or version searches again", async () => {
    const answer = deferred<FindAnswer>();
    const search = vi.fn(() => answer.promise);
    const t = setup(search);
    t.find.setQuery("x");
    const jumped = t.find.next();
    answer.resolve({ cells: [{ row: 2, col: 3 }, { row: 9, col: 0 }], truncated: false });
    await jumped;
    expect(t.go).toHaveBeenLastCalledWith({ row: 2, col: 3 });
    expect(t.find.state().index).toBe(0);

    search.mockReturnValue(Promise.resolve({ cells: [], truncated: false }));
    t.setScope("S2\u0000v1");
    t.find.rescope();
    await settle();
    expect(search).toHaveBeenCalledTimes(2);
    expect(t.find.matches()).toEqual([]);
    expect(t.find.state().index).toBe(-1);
  });

  it("an empty query clears without asking; a capped answer reads N+; a failed search finds nothing", async () => {
    const search = vi.fn().mockResolvedValueOnce({ cells: [{ row: 0, col: 0 }], truncated: true }).mockRejectedValueOnce(new Error("gone"));
    const t = setup(search);
    t.find.setQuery("   ");
    await settle();
    expect(search).not.toHaveBeenCalled();
    t.find.setQuery("a");
    await settle();
    expect(t.find.total()).toBe("1+");
    t.find.setQuery("b");
    await settle();
    expect(t.find.matches()).toEqual([]);
    t.find.setQuery("");
    await settle();
    expect(search).toHaveBeenCalledTimes(2);
  });

  it("the same query and scope are not searched twice; the query is trimmed", async () => {
    const search = vi.fn(async () => ({ cells: [{ row: 1, col: 1 }], truncated: false }));
    const t = setup(search);
    t.find.setQuery(" doanh ");
    await settle();
    expect(search).toHaveBeenCalledWith("doanh");
    t.find.setQuery("doanh");
    await settle();
    await t.find.refresh();
    expect(search).toHaveBeenCalledTimes(1);
    t.find.rescope();
    await settle();
    expect(search).toHaveBeenCalledTimes(1);
  });

  it("next / previous walk the matches and a new query has no current match", async () => {
    const search = vi.fn(async () => ({ cells: [{ row: 0, col: 0 }, { row: 2, col: 1 }, { row: 5, col: 3 }], truncated: false }));
    const t = setup(search);
    t.setActive({ row: 1, col: 0 });
    t.find.setQuery("x");
    await t.find.next();
    expect(t.go).toHaveBeenLastCalledWith({ row: 2, col: 1 });
    await t.find.next();
    expect(t.go).toHaveBeenLastCalledWith({ row: 5, col: 3 });
    await t.find.next();
    expect(t.go).toHaveBeenLastCalledWith({ row: 0, col: 0 });
    await t.find.prev();
    expect(t.go).toHaveBeenLastCalledWith({ row: 5, col: 3 });
    expect(t.find.marks()).toEqual({ matches: t.find.matches(), current: 2 });
    // Nothing to go to: no jump, no current match.
    search.mockResolvedValueOnce({ cells: [], truncated: false });
    t.find.setQuery("y");
    expect(t.find.state().index).toBe(-1);
    await t.find.next();
    expect(t.go).toHaveBeenCalledTimes(4);
    expect(t.find.state().index).toBe(-1);
    expect(t.find.marks()).toBeNull();
    t.find.setIndex(-1);
  });

  it("open shows the bar with a menu's text; close clears it, closes the replace row and focuses the grid", async () => {
    const search = vi.fn(async () => ({ cells: [{ row: 1, col: 1 }], truncated: false }));
    const onClose = vi.fn();
    const t = setup(search, { onClose });
    const seen: boolean[] = [];
    const off = t.find.onChange((s) => seen.push(s.shown));
    t.find.open();
    expect(t.find.state()).toMatchObject({ shown: true, query: "" });
    t.find.open("  doanh thu ");
    expect(t.find.query()).toBe("doanh thu");
    t.find.open("   ");
    expect(t.find.query()).toBe("doanh thu");
    await settle();
    expect(t.find.matches()).toHaveLength(1);
    t.find.close();
    await settle();
    expect(t.find.state()).toMatchObject({ shown: false, query: "", matches: [] });
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(t.focusGrid).toHaveBeenCalledTimes(1);
    off();
    const n = seen.length;
    t.find.open();
    expect(seen).toHaveLength(n);
  });

  it("keys in the find box: Enter / Shift+Enter jump, Escape closes, the replace key, ⌘F selects", async () => {
    const search = vi.fn(async () => ({ cells: [{ row: 0, col: 0 }, { row: 2, col: 1 }], truncated: false }));
    const onReplace = vi.fn();
    const selectInput = vi.fn();
    const t = setup(search, { onReplace, selectInput });
    t.find.open("x");
    const enter = key("Enter");
    expect(t.find.handleKey(enter)).toBe(true);
    expect(enter.prevented).toBe(true);
    await settle();
    expect(t.go).toHaveBeenLastCalledWith({ row: 2, col: 1 });
    t.find.handleKey(key("Enter", { shiftKey: true }));
    await settle();
    expect(t.go).toHaveBeenLastCalledWith({ row: 0, col: 0 });
    const h = key("h", { ctrlKey: true });
    expect(t.find.handleKey(h)).toBe(true);
    expect(h.prevented).toBe(true);
    expect(onReplace).toHaveBeenCalledTimes(1);
    expect(t.find.handleKey(key("f", { metaKey: true }))).toBe(true);
    expect(t.find.handleKey(key("F", { ctrlKey: true }))).toBe(true);
    expect(selectInput).toHaveBeenCalledTimes(2);
    const a = key("a");
    expect(t.find.handleKey(a)).toBe(false);
    expect(a.prevented).toBe(false);
    expect(t.find.handleKey(key("Escape"))).toBe(true);
    expect(t.find.state().shown).toBe(false);
    expect(t.focusGrid).toHaveBeenCalled();
  });
});

/** A host that answers `all` in pages of `size`, the cursor being the next match `[row, col]`. */
function pager(all: Array<{ row: number; col: number }>, size: number) {
  const signals: AbortSignal[] = [];
  const searchPage = vi.fn(async (_q: string, from: unknown, signal: AbortSignal): Promise<FindPageAnswer> => {
    signals.push(signal);
    const at = from as [number, number] | null;
    const start = at === null ? 0 : all.findIndex((c) => c.row === at[0] && c.col === at[1]);
    const n = all[start + size];
    return { cells: all.slice(start, start + size), next: n ? [n.row, n.col] : null };
  });
  return { searchPage, signals };
}

const column = (n: number) => Array.from({ length: n }, (_, row) => ({ row, col: 0 }));

describe("createCellFind over a paged host search", () => {
  it("shows the first page at once, reads N+ until the last page, and next fetches past the loaded hits", async () => {
    const p = pager(column(7), 3);
    const t = setup(async () => ({ cells: [], truncated: false }), { searchPage: p.searchPage });
    t.find.setQuery("x");
    await settle();
    expect(p.searchPage).toHaveBeenCalledTimes(1);
    expect(p.searchPage).toHaveBeenLastCalledWith("x", null, expect.any(AbortSignal));
    expect(t.find.matches()).toHaveLength(3);
    expect(t.find.total()).toBe("3+");
    await t.find.next();
    expect(t.go).toHaveBeenLastCalledWith({ row: 1, col: 0 });
    await t.find.next();
    expect(t.go).toHaveBeenLastCalledWith({ row: 2, col: 0 });
    expect(p.searchPage).toHaveBeenCalledTimes(1);
    // On the last hit loaded: the next page comes first.
    await t.find.next();
    expect(p.searchPage).toHaveBeenCalledTimes(2);
    expect(p.searchPage).toHaveBeenLastCalledWith("x", [3, 0], expect.any(AbortSignal));
    expect(t.go).toHaveBeenLastCalledWith({ row: 3, col: 0 });
    expect(t.find.total()).toBe("6+");
    // The active cell moved past every loaded hit: pages until one lies after it.
    t.setActive({ row: 6, col: 0 });
    t.find.setIndex(-1);
    await t.find.next();
    expect(t.find.total()).toBe("7");
    expect(t.find.state().truncated).toBe(false);
    expect(t.go).toHaveBeenLastCalledWith({ row: 0, col: 0 });
    expect(await t.find.more()).toBe(false);
    expect(p.searchPage).toHaveBeenCalledTimes(3);
  });

  it("previous from the first hit wraps to the sheet's last match, loading every page", async () => {
    const p = pager(column(8), 3);
    const t = setup(async () => ({ cells: [], truncated: false }), { searchPage: p.searchPage });
    t.find.setQuery("x");
    await t.find.prev();
    expect(t.go).toHaveBeenLastCalledWith({ row: 7, col: 0 });
    expect(t.find.total()).toBe("8");
    expect(t.find.state().index).toBe(7);
    // more() pages on demand too.
    t.find.setQuery("y");
    await settle();
    expect(t.find.total()).toBe("3+");
    expect(await t.find.more()).toBe(true);
    expect(t.find.matches()).toHaveLength(6);
  });

  it("a new query, another scope and close abort the page in flight; its late answer is dropped", async () => {
    const pages: Array<ReturnType<typeof deferred<FindPageAnswer>>> = [];
    const signals: AbortSignal[] = [];
    const searchPage = vi.fn((_q: string, _from: unknown, signal: AbortSignal) => {
      signals.push(signal);
      const d = deferred<FindPageAnswer>();
      pages.push(d);
      return d.promise;
    });
    const t = setup(async () => ({ cells: [], truncated: false }), { searchPage });
    t.find.setQuery("d");
    t.find.setQuery("do");
    await settle();
    expect(searchPage.mock.calls.map((c) => c[0])).toEqual(["d", "do"]);
    expect(signals[0].aborted).toBe(true);
    expect(signals[1].aborted).toBe(false);
    pages[0].resolve({ cells: [{ row: 9, col: 9 }], next: null });
    pages[1].resolve({ cells: [{ row: 1, col: 1 }], next: [2, 2] });
    await settle();
    expect(t.find.matches()).toEqual([{ row: 1, col: 1 }]);
    expect(t.find.total()).toBe("1+");
    // A later page in flight is aborted by a scope change, then by close.
    void t.find.more();
    await settle();
    expect(signals).toHaveLength(3);
    t.setScope("S2\u0000v1");
    t.find.rescope();
    await settle();
    expect(signals[2].aborted).toBe(true);
    expect(signals).toHaveLength(4);
    pages[2].resolve({ cells: [{ row: 2, col: 2 }], next: null });
    await settle();
    expect(t.find.matches()).toEqual([{ row: 1, col: 1 }]);
    t.find.close();
    expect(signals[3].aborted).toBe(true);
    pages[3].resolve({ cells: [{ row: 5, col: 5 }], next: null });
    await settle();
    expect(t.find.matches()).toEqual([]);
  });

  it("a failed first page finds nothing; a failed later page keeps the hits loaded as N+", async () => {
    const searchPage = vi
      .fn()
      .mockRejectedValueOnce(new Error("gone"))
      .mockResolvedValueOnce({ cells: [{ row: 0, col: 0 }], next: [4, 0] })
      .mockRejectedValueOnce(new Error("gone"));
    const t = setup(async () => ({ cells: [], truncated: false }), { searchPage });
    t.find.setQuery("a");
    await settle();
    expect(t.find.matches()).toEqual([]);
    expect(t.find.total()).toBe("0");
    t.find.setQuery("b");
    await settle();
    expect(t.find.total()).toBe("1+");
    t.setActive({ row: 3, col: 0 });
    await t.find.next();
    expect(searchPage).toHaveBeenCalledTimes(3);
    expect(t.find.total()).toBe("1+");
    expect(t.go).toHaveBeenLastCalledWith({ row: 0, col: 0 });
    expect(await t.find.more()).toBe(false);
  });

  it("the one-shot host is untouched: more() fetches nothing", async () => {
    const search = vi.fn(async () => ({ cells: [{ row: 1, col: 1 }], truncated: true }));
    const t = setup(search);
    t.find.setQuery("x");
    await settle();
    expect(t.find.total()).toBe("1+");
    expect(await t.find.more()).toBe(false);
    expect(search).toHaveBeenCalledTimes(1);
  });
});
