// Opening a sheet shows `opening` only when it takes longer than 300 ms, until its
// first viewport tiles answer; it clears on error and on close, and a stale load never clears a
// newer one's indicator. `readingWhole` shows while a head-first sheet's whole read runs.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, ref } from "vue";
import { fakeWorkbook, layoutData, memoryPort, recordingContext } from "./sheetPort.testkit";
import { useSheetGrid } from "./useSheetGrid";
import { SHOW_AFTER_MS } from "./delayedFlag";
import type { SheetLayoutData, SheetSource } from "./sheetPorts";

const api = { layout: vi.fn<SheetSource["layout"]>(), tile: vi.fn<SheetSource["tile"]>(), drawings: vi.fn<SheetSource["drawings"]>() };
const file = memoryPort(() => "Book.xlsx", api);

const book = fakeWorkbook([
  { name: "A", cells: [{ row: 0, col: 0, value: 1 }] },
  { name: "B", cells: Array.from({ length: 50 }, (_, r) => ({ row: r, col: 0, value: r })) },
]);

type Pending<T> = { promise: Promise<T>; resolve: (v: T) => void; reject: (e: unknown) => void };
function deferred<T>(): Pending<T> {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((a, b) => ((resolve = a), (reject = b)));
  return { promise, resolve, reject };
}

describe("canvas grid, loading indicator", () => {
  let w: VueWrapper | null = null;
  const sheet = ref<string>("A");
  let layouts: Array<{ sheet: string | null; d: Pending<SheetLayoutData> }> = [];
  let tiles: Array<{ d: Pending<ArrayBuffer>; args: Parameters<SheetSource["tile"]> }> = [];

  beforeEach(() => {
    vi.useFakeTimers();
    sheet.value = "A";
    layouts = [];
    tiles = [];
    vi.stubGlobal("requestAnimationFrame", (cb: () => void) => setTimeout(cb, 0));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
    api.layout.mockImplementation((s) => {
      const d = deferred<SheetLayoutData>();
      layouts.push({ sheet: s, d });
      return d.promise;
    });
    api.tile.mockImplementation((...args) => {
      const d = deferred<ArrayBuffer>();
      tiles.push({ d, args });
      return d.promise;
    });
    api.drawings.mockResolvedValue({ drawings: [] });
  });

  afterEach(() => {
    w?.unmount();
    w = null;
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  async function tick(ms = 0) {
    await vi.advanceTimersByTimeAsync(ms);
    await flushPromises();
  }

  function mountGrid() {
    const rec = recordingContext();
    let grid!: ReturnType<typeof useSheetGrid>;
    const Host = defineComponent({
      setup() {
        const scroller = ref<HTMLElement | null>(null);
        const canvas = ref<HTMLCanvasElement | null>(null);
        grid = useSheetGrid({
          host: file.port,
          sheetName: () => sheet.value,
          locale: () => "en",
          showFormulas: () => false,
          fileVersion: () => "1:1",
          selection: () => null,
          scroller,
          canvas,
          context: () => rec.ctx,
        });
        return () => h("div", { ref: scroller }, [h("canvas", { ref: canvas })]);
      },
    });
    w = mount(Host, { attachTo: document.body });
    return grid;
  }

  const layoutOf = (s: string, over: Partial<SheetLayoutData> = {}) => layoutData(book, s, over, s === "B" ? 1 : 0);
  /** Answers every tile asked so far. */
  async function answerTiles() {
    for (const t of tiles.splice(0)) {
      const [s, r] = t.args;
      t.d.resolve(await book.tile(s, r.row, r.col, r.rows, r.cols));
    }
    await tick(1);
  }

  it("a fast open never shows the indicator", async () => {
    const grid = mountGrid();
    await tick(100);
    layouts[0].d.resolve(layoutOf("A"));
    await tick(1);
    await answerTiles();
    expect(grid.opening.value).toBe(false);
    await tick(1_000);
    expect(grid.opening.value).toBe(false);
  });

  it("a slow open shows it after 300 ms, until the first viewport tiles answer", async () => {
    const grid = mountGrid();
    await tick(SHOW_AFTER_MS - 10);
    expect(grid.opening.value).toBe(false);
    await tick(20);
    expect(grid.opening.value).toBe(true);
    layouts[0].d.resolve(layoutOf("A"));
    await tick(1);
    // The layout is in, its tiles are not: the grid would paint blank, so it stays up.
    expect(grid.layout.value).not.toBeNull();
    expect(grid.opening.value).toBe(true);
    await answerTiles();
    expect(grid.opening.value).toBe(false);
  });

  it("clears on an error", async () => {
    const grid = mountGrid();
    await tick(SHOW_AFTER_MS + 10);
    expect(grid.opening.value).toBe(true);
    layouts[0].d.reject(new Error("broken"));
    await tick(1);
    expect(grid.opening.value).toBe(false);
    expect(grid.error.value).toBe("broken");
  });

  it("clears when the grid closes", async () => {
    const grid = mountGrid();
    await tick(SHOW_AFTER_MS + 10);
    expect(grid.opening.value).toBe(true);
    w!.unmount();
    w = null;
    expect(grid.opening.value).toBe(false);
  });

  it("a stale load answering late never clears the newer sheet's indicator", async () => {
    const grid = mountGrid();
    await tick(SHOW_AFTER_MS + 10);
    sheet.value = "B";
    await tick(1);
    expect(layouts.map((l) => l.sheet)).toEqual(["A", "B"]);
    expect(grid.opening.value).toBe(true);
    // The old sheet's answer (and its error) changes nothing.
    layouts[0].d.resolve(layoutOf("A"));
    await tick(1);
    await answerTiles();
    expect(grid.opening.value).toBe(true);
    layouts[1].d.resolve(layoutOf("B"));
    await tick(1);
    expect(grid.opening.value).toBe(true);
    await answerTiles();
    expect(grid.opening.value).toBe(false);
    expect(grid.layout.value?.sheetIndex).toBe(1);
  });

  it("a sheet change while the indicator shows keeps it up for the new sheet (no flicker)", async () => {
    const grid = mountGrid();
    await tick(SHOW_AFTER_MS + 10);
    sheet.value = "B";
    await tick(1);
    expect(grid.opening.value).toBe(true);
    layouts[0].d.reject(new Error("stale"));
    await tick(1);
    expect(grid.opening.value).toBe(true);
    expect(grid.error.value).toBeNull();
  });

  it("shows the still-reading state while a head-first sheet is read whole, then clears it", async () => {
    const grid = mountGrid();
    layouts[0].d.resolve(layoutOf("B", { lastRow: 9, complete: false, rowsRead: 10 }));
    await tick(1);
    await answerTiles();
    expect(grid.opening.value).toBe(false);
    expect(grid.readingWhole.value).toBe(false);
    await tick(SHOW_AFTER_MS);
    expect(grid.readingWhole.value).toBe(true);
    file.complete({ sheetIndex: 1, fileVersion: "1:1", layout: layoutOf("B"), error: null });
    await tick(1);
    expect(grid.readingWhole.value).toBe(false);
  });

  it("a whole read that fails also ends the still-reading state; a sheet change ends it too", async () => {
    const grid = mountGrid();
    layouts[0].d.resolve(layoutOf("B", { lastRow: 9, complete: false, rowsRead: 10 }));
    await tick(1);
    await answerTiles();
    await tick(SHOW_AFTER_MS);
    expect(grid.readingWhole.value).toBe(true);
    vi.spyOn(console, "warn").mockImplementation(() => {});
    file.complete({ sheetIndex: 1, fileVersion: "1:1", layout: null, error: "too big" });
    await tick(1);
    expect(grid.readingWhole.value).toBe(false);

    sheet.value = "B";
    await tick(1);
    layouts[1].d.resolve(layoutOf("B", { lastRow: 9, complete: false, rowsRead: 10 }));
    await tick(1);
    await answerTiles();
    await tick(SHOW_AFTER_MS);
    expect(grid.readingWhole.value).toBe(true);
    sheet.value = "A";
    await tick(1);
    expect(grid.readingWhole.value).toBe(false);
  });
});
