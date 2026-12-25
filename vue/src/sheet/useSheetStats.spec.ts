// The stats of a selection: the loaded tiles at once, the host's exact read after a rest, the
// remembered pick, and a host without the call.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref, shallowRef, type EffectScope } from "vue";
import type { CellRect, SheetGeometry, SpreadsheetSelectionStats } from "amba-office-render";
import { STATS_DELAY_MS, useSheetStats, type SheetStatsOptions } from ".";

const rect = (lastRow: number): CellRect => ({ firstRow: 0, firstCol: 0, lastRow, lastCol: 0 });
const exactStats = (sum: number): SpreadsheetSelectionStats => ({
  count: 3,
  numericCount: 3,
  sum,
  average: 2,
  min: 1,
  max: 3,
  texts: { sum: `${sum}.00`, average: "2.00", min: "1.00", max: "3.00" },
  date: false,
  partial: false,
});

let scope: EffectScope;
let store: Record<string, string>;
beforeEach(() => {
  vi.useFakeTimers();
  store = {};
  vi.stubGlobal("localStorage", { getItem: (k: string) => store[k] ?? null, setItem: (k: string, v: string) => void (store[k] = v) });
  scope = effectScope();
});
afterEach(() => {
  scope.stop();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function make(over: Partial<SheetStatsOptions> = {}) {
  const ranges = ref([rect(2)]);
  const read = vi.fn(async (..._: unknown[]) => exactStats(6));
  const stats = scope.run(() =>
    useSheetStats({
      edit: { readSelectionStats: read },
      file: { has: () => true },
      geometry: shallowRef({ lastRow: 9, lastCol: 9, rows: { hidden: () => false }, cols: { hidden: () => false } } as unknown as SheetGeometry),
      ranges: () => ranges.value,
      cell: { loaded: () => true, at: (row) => ({ cell: { value: { kind: "number", value: row + 1 } } }) as never },
      sheetName: () => "Data",
      locale: () => "en",
      fileVersion: () => "v1",
      exact: () => true,
      ...over,
    }),
  )!;
  return { stats, ranges, read };
}
const rest = () => vi.advanceTimersByTimeAsync(STATS_DELAY_MS);

describe("useSheetStats", () => {
  it("reads the exact stats once the selection rests", async () => {
    const { stats, ranges, read } = make();
    ranges.value = [rect(1)];
    await nextTick();
    ranges.value = [rect(2)];
    await rest();
    expect(read.mock.calls).toEqual([["Data", [rect(2)], "en"]]);
    expect(stats.visible.value).toBe(true);
    expect(stats.stats.value).toMatchObject({ sum: 6, approx: false, texts: { sum: "6.00" } });
    ranges.value = [rect(0)];
    await nextTick();
    expect(stats.visible.value).toBe(false);
  });

  it("drops the answer for a selection that is gone", async () => {
    const answers: Array<(s: SpreadsheetSelectionStats) => void> = [];
    const { stats, ranges } = make({ edit: { readSelectionStats: () => new Promise((resolve) => void answers.push(resolve)) } });
    await rest();
    ranges.value = [rect(3)];
    await rest();
    answers[1](exactStats(10));
    answers[0](exactStats(6));
    await rest();
    expect(stats.stats.value?.sum).toBe(10);
  });

  it("keeps the stats of the loaded tiles when the exact read fails or is not for this file", async () => {
    const failed = make({ edit: { readSelectionStats: () => Promise.reject(new Error("busy")) } });
    const plain = make({ exact: () => false });
    await rest();
    expect(failed.stats.stats.value?.sum).toBe(6);
    expect(plain.stats.stats.value?.sum).toBe(6);
    expect(plain.stats.visible.value).toBe(true);
    expect(plain.read).not.toHaveBeenCalled();
  });

  it("remembers the pick under the host's key only", () => {
    store["host.stats"] = '["sum","max"]';
    const kept = make({ storageKey: "host.stats" });
    expect(kept.stats.shown.value).toEqual(["sum", "max"]);
    kept.stats.toggle("sum");
    expect(store).toEqual({ "host.stats": '["max"]' });
    const own = make();
    own.stats.toggle("sum");
    expect(own.stats.shown.value).not.toContain("sum");
    expect(store).toEqual({ "host.stats": '["max"]' });
  });

  it("shows no bar on a host without the call", async () => {
    const { stats } = make({ edit: {} });
    await rest();
    expect(stats.visible.value).toBe(false);
    expect(stats.stats.value).toBeNull();
  });
});
