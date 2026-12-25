// The grid's find asks the host (`SheetSearchPort`): one search in flight, the latest query searched once it is back, a sheet or
// file change searches again, Enter waits for the answer, a capped answer reads "N+".
import { describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import type { FindAnswer } from "amba-office-render";
import type { SheetFindPage, SheetSearchPort } from "./sheetEditPorts";
import { FIND_FIRST_PAGE, FIND_MAX, FIND_PAGE, hostFindPages, useSheetFind, type HostPageSearch } from "./useSheetFind";

const api = { find: vi.fn<SheetFindPage>(), cancel: vi.fn<SheetSearchPort["cancel"]>(async () => {}) };

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

async function settle() {
  for (let i = 0; i < 8; i++) await Promise.resolve();
  await nextTick();
}

function setup(search: (q: string) => Promise<FindAnswer>, cancel?: (release?: boolean) => void) {
  const scope = ref("S1\u0000v1");
  const active = ref({ row: 0, col: 0 });
  const go = vi.fn((c: { row: number; col: number }) => (active.value = c));
  const s = effectScope();
  const find = s.run(() => useSheetFind({ search, cancel, scope: () => scope.value, active: () => active.value, go, focusGrid: () => {} }))!;
  return { find, scope, go, stop: () => s.stop() };
}

describe("useSheetFind", () => {
  it("typing while a search runs searches only the latest query, once", async () => {
    const first = deferred<FindAnswer>();
    const search = vi.fn((q: string) => (q === "d" ? first.promise : Promise.resolve({ cells: [{ row: 4, col: 1 }], truncated: false })));
    const t = setup(search);
    t.find.query.value = "d";
    await nextTick();
    t.find.query.value = "do";
    await nextTick();
    t.find.query.value = "doa";
    await settle();
    expect(search.mock.calls.map((c) => c[0])).toEqual(["d"]);
    first.resolve({ cells: [{ row: 1, col: 0 }], truncated: false });
    await settle();
    expect(search.mock.calls.map((c) => c[0])).toEqual(["d", "doa"]);
    expect(t.find.matches.value).toEqual([{ row: 4, col: 1 }]);
    t.stop();
  });

  it("Enter waits for the answer and jumps; another sheet or version searches again", async () => {
    const answer = deferred<FindAnswer>();
    const search = vi.fn(() => answer.promise);
    const t = setup(search);
    t.find.query.value = "x";
    await nextTick();
    const jumped = t.find.next();
    answer.resolve({ cells: [{ row: 2, col: 3 }, { row: 9, col: 0 }], truncated: false });
    await jumped;
    expect(t.go).toHaveBeenLastCalledWith({ row: 2, col: 3 });
    expect(t.find.index.value).toBe(0);

    search.mockReturnValue(Promise.resolve({ cells: [], truncated: false }));
    t.scope.value = "S2\u0000v1";
    await settle();
    expect(search).toHaveBeenCalledTimes(2);
    expect(t.find.matches.value).toEqual([]);
    expect(t.find.index.value).toBe(-1);
    t.stop();
  });

  it("an empty query clears without asking; a capped answer reads N+; a failed search finds nothing", async () => {
    const search = vi.fn().mockResolvedValueOnce({ cells: [{ row: 0, col: 0 }], truncated: true }).mockRejectedValueOnce(new Error("gone"));
    const t = setup(search);
    t.find.query.value = "   ";
    await settle();
    expect(search).not.toHaveBeenCalled();
    t.find.query.value = "a";
    await settle();
    expect(t.find.total.value).toBe("1+");
    t.find.query.value = "b";
    await settle();
    expect(t.find.matches.value).toEqual([]);
    t.find.query.value = "";
    await settle();
    expect(search).toHaveBeenCalledTimes(2);
    t.stop();
  });

  // The core pages (`searchPage`): the first page at once as "N+", the rest in the background.
  const flatPage = (start: number, n: number, next: [number, number] | null) => ({ cells: Array.from({ length: n }, (_, i) => [start + i, 1]).flat(), truncated: false, next });
  const host = () => ({ file: { has: () => true }, search: api, sheetName: () => "S", locale: () => "en" });
  function setupPages(searchPage: HostPageSearch) {
    const active = ref({ row: 0, col: 0 });
    const s = effectScope();
    const find = s.run(() => useSheetFind({ searchPage, cancel: searchPage.cancel, scope: () => "S\u0000v1", active: () => active.value, go: (c) => (active.value = c), focusGrid: () => {} }))!;
    return { find, stop: () => s.stop() };
  }

  it("hostFindPages asks the first page small, later ones from the cursor, under one id per search", async () => {
    api.find.mockReset();
    api.cancel.mockClear();
    api.find.mockResolvedValueOnce(flatPage(0, 2, [7, 1])).mockResolvedValueOnce(flatPage(7, 1, null));
    const page = hostFindPages(host());
    const c = new AbortController();
    expect(await page("kh", null, c.signal)).toEqual({ cells: [{ row: 0, col: 1 }, { row: 1, col: 1 }], next: [7, 1] });
    expect(await page("kh", [7, 1], c.signal)).toEqual({ cells: [{ row: 7, col: 1 }], next: null });
    const asks = api.find.mock.calls.map((x) => x[3]);
    expect(asks[0]).toMatchObject({ from: null, limit: FIND_FIRST_PAGE });
    expect(asks[1]).toMatchObject({ from: [7, 1], limit: FIND_PAGE, searchId: asks[0].searchId });
    // Its abort cancels that search in the host.
    c.abort();
    expect(api.cancel).toHaveBeenCalledWith(asks[0].searchId, false);
    // The replace row's one-shot search: a capped answer stays "N+" (its next page fails).
    const once = hostFindPages(host(), () => async () => ({ cells: [{ row: 3, col: 3 }], truncated: true }));
    const d = new AbortController();
    expect(await once("x", null, d.signal)).toEqual({ cells: [{ row: 3, col: 3 }], next: "capped" });
    await expect(once("x", "capped", d.signal)).rejects.toThrow();
  });

  it("shows the first page as N+ and loads the rest in the background up to the cap", async () => {
    api.find.mockReset();
    api.find.mockImplementation(async (_s, _q, _l, ask) => {
      const at = ask.from?.[0] ?? 0;
      return flatPage(at, ask.limit, [at + ask.limit, 1]);
    });
    vi.useFakeTimers();
    try {
      const t = setupPages(hostFindPages(host()));
      t.find.query.value = "kh";
      await vi.waitFor(() => expect(t.find.matches.value.length).toBeGreaterThan(0));
      expect(t.find.total.value).toBe(`${FIND_FIRST_PAGE}+`);
      for (let i = 0; i < 20 && t.find.matches.value.length < FIND_MAX; i++) {
        await vi.runAllTimersAsync();
        await settle();
      }
      expect(t.find.matches.value).toHaveLength(FIND_MAX);
      expect(t.find.total.value).toBe(`${FIND_MAX}+`);
      const loaded = api.find.mock.calls.length;
      await vi.runAllTimersAsync();
      expect(api.find.mock.calls.length).toBe(loaded);
      t.stop();
    } finally {
      vi.useRealTimers();
    }
  });

  it("a search that ends on its first page reads its exact count", async () => {
    api.find.mockReset();
    api.find.mockResolvedValueOnce(flatPage(0, 100, null));
    const t = setupPages(hostFindPages(host()));
    t.find.query.value = "KH-00007";
    await vi.waitFor(() => expect(t.find.matches.value).toHaveLength(100));
    expect(t.find.total.value).toBe("100");
    expect(api.find).toHaveBeenCalledTimes(1);
    t.stop();
  });

  it("a new query cancels the running host search; closing the bar releases the host's finder", async () => {
    api.find.mockReset();
    api.cancel.mockClear();
    const first = deferred<{ cells: number[]; truncated: boolean; next: null }>();
    api.find.mockImplementationOnce(() => first.promise).mockResolvedValue({ cells: [2, 2], truncated: false, next: null });
    const t = setupPages(hostFindPages(host()));
    t.find.query.value = "d";
    await nextTick();
    const id = api.find.mock.calls[0][3].searchId;
    t.find.query.value = "do";
    await settle();
    expect(api.cancel).toHaveBeenCalledWith(id, false);
    // The host answers the cancelled page late: it is dropped, the latest query is searched.
    first.resolve({ cells: [1, 1], truncated: false, next: null });
    await vi.waitFor(() => expect(t.find.matches.value).toEqual([{ row: 2, col: 2 }]));
    expect(api.find.mock.calls.map((c) => c[1])).toEqual(["d", "do"]);
    t.find.close();
    expect(api.cancel).toHaveBeenLastCalledWith("", true);
    t.stop();
  });
});
