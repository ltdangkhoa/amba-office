// The cells of a sheet are asked for with the version of its layout. The file changes at any moment:
// cells of another version come marked, the grid shows them until the layout is read again, and has
// cells on screen however fast the file changes.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, ref } from "vue";
import { fakeWorkbook, layoutData, markOther, memoryPort, recordingContext } from "./sheetPort.testkit";
import { useSheetGrid } from "./useSheetGrid";
import type { SheetGridPort, SheetLayoutData, SheetSource } from "./sheetPorts";

const ROWS = 5_000;
/** The file: each version has its number in every cell. */
let now = 1;
/** Large sheets: the first layout of a version has its head only. */
let headFirst = false;
const calls: string[] = [];
/** Runs after a layout was read, or before a block is. */
let onLayout: () => void;
let onTile: () => void;
/** How long a layout takes to read; the next layout, or every block, waits for these. */
let layoutMs = 0;
let hold: Promise<void> | null = null;
let holdTile: Promise<void> | null = null;

const book = (v: number) => fakeWorkbook([{ name: "Data", cells: Array.from({ length: ROWS }, (_, row) => ({ row, col: 0, value: v * 10_000 + row })) }]);
const books = new Map<number, ReturnType<typeof book>>();
const bookOf = (v: number) => books.get(v) ?? (books.set(v, book(v)), books.get(v)!);
const layoutOf = (v: number): SheetLayoutData => layoutData(bookOf(v), null, { fileVersion: `v${v}`, complete: true, rowsRead: null });

const file: SheetSource = {
  async layout() {
    const v = now;
    calls.push(`layout v${v}`);
    const l = layoutOf(v);
    onLayout();
    const wait = hold;
    hold = null;
    await wait;
    if (layoutMs) await new Promise((r) => setTimeout(r, layoutMs));
    return headFirst ? { ...l, lastRow: 2_499, complete: false, rowsRead: 2_500 } : l;
  },
  async tile(sheet, r, _locale, version) {
    onTile();
    const other = version !== undefined && version !== `v${now}`;
    calls.push(other ? "marked" : "tile");
    const cells = bookOf(now).tile(sheet, r.row, r.col, r.rows, r.cols);
    await holdTile;
    return other ? markOther(cells) : cells;
  },
  drawings: async () => ({ drawings: [] }),
};
const memory = memoryPort(() => "Data.xlsx", file);
const count = (what: string) => calls.filter((c) => c === what).length;

describe("cells of the layout's version", () => {
  let w: VueWrapper | null = null;

  beforeEach(() => {
    now = 1;
    headFirst = false;
    layoutMs = 0;
    hold = holdTile = null;
    calls.length = 0;
    onLayout = onTile = () => {};
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    vi.stubGlobal("requestAnimationFrame", (cb: () => void) => setTimeout(cb, 0));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
  });
  afterEach(() => {
    w?.unmount();
    w = null;
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  async function settle(ms = 10) {
    for (let i = 0; i < 8; i++) {
      await flushPromises();
      await vi.advanceTimersByTimeAsync(ms / 8);
    }
  }

  async function open(host: Partial<SheetGridPort> = {}) {
    let grid!: ReturnType<typeof useSheetGrid>;
    const reads: Array<string | undefined> = [];
    const Host = defineComponent({
      setup() {
        const scroller = ref<HTMLElement | null>(null);
        const canvas = ref<HTMLCanvasElement | null>(null);
        const rec = recordingContext();
        grid = useSheetGrid({ host: { ...memory.port, ...host }, sheetName: () => undefined, locale: () => "en", showFormulas: () => false, fileVersion: () => undefined, selection: () => null, scroller, canvas, context: () => rec.ctx, onRead: (_old, _next, v) => reads.push(v) });
        return () => h("div", { ref: scroller }, [h("canvas", { ref: canvas })]);
      },
    });
    w = mount(Host, { attachTo: document.body });
    await settle();
    /** The version whose cell stands at a row, null while there is none. */
    const at = (row: number) => {
      const v = grid.cellAt(row, 0)?.cell.value;
      return v?.kind === "number" ? Math.floor(v.value / 10_000) : null;
    };
    const scroll = async (row: number, wait = true) => {
      grid.scrollTo(0, grid.geometry.value!.rows.offset(row));
      grid.flush();
      if (wait) await settle();
    };
    return { grid, at, scroll, reads };
  }
  const shown = (g: { layout: { value: SheetLayoutData | null } }) => g.layout.value?.fileVersion;

  it("nothing changes: every block is asked for once, with the version, after one layout", async () => {
    const t = await open();
    await t.scroll(3_000);
    expect(t.at(3_000)).toBe(1);
    expect([count("layout v1"), count("marked")]).toEqual([1, 0]);
  });

  it("a host that knows no versions is asked as before", async () => {
    const asked: number[] = [];
    const plain = { ...file, layout: async () => ({ ...layoutOf(1), fileVersion: undefined }), tile: (...a: Parameters<SheetSource["tile"]>) => (asked.push(a.length), file.tile(...a)) };
    const t = await open({ source: () => plain });
    expect([t.at(0), new Set(asked)]).toEqual([1, new Set([3])]);
  });

  it("the file changed and the user scrolls: its cells are there at once, marked, then the new layout with its own", async () => {
    const t = await open();
    let answer!: () => void;
    hold = new Promise((r) => (answer = r));
    now = 2;
    await t.scroll(3_000);
    expect([shown(t.grid), t.at(0), t.at(3_000), t.grid.grounded(0, 0), t.grid.grounded(3_000, 0)]).toEqual(["v1", 1, 2, true, false]);
    answer();
    await settle();
    expect([shown(t.grid), t.at(3_000), t.grid.grounded(3_000, 0), count("layout v2"), t.grid.error.value]).toEqual(["v2", 2, true, 1, null]);
    expect(t.reads).toEqual(["v1", "v2"]);
  });

  it("the file changes between the first layout and its cells: the grid ends on the new version", async () => {
    onLayout = () => (now = 2);
    const t = await open();
    expect([shown(t.grid), t.at(0), t.grid.opening.value, t.grid.grounded(0, 0)]).toEqual(["v2", 2, false, true]);
  });

  it("a layout read before the change is answered after it: read again, once", async () => {
    const t = await open();
    let answer!: () => void;
    hold = new Promise((r) => (answer = r));
    void t.grid.reload();
    now = 2;
    await t.scroll(3_000);
    answer();
    await settle();
    expect([shown(t.grid), t.at(3_000), count("layout v2")]).toEqual(["v2", 2, 1]);
  });

  it("the own save is under way, then lands, while the user scrolls fast: no loop between layout and cells", async () => {
    const t = await open();
    for (let i = 1; i <= 40; i++) {
      // The file is replaced on disk first; the answer and its reload come later.
      if (i === 10) now = 2;
      if (i === 25) void t.grid.reload();
      await t.scroll(i * 100, false);
      await settle(2);
      expect(t.at(i * 100)).not.toBeNull();
    }
    await settle();
    expect([shown(t.grid), t.at(4_000)]).toEqual(["v2", 2]);
    // One for the marked cells, one for the reload every save ends with, which changes nothing.
    expect(count("layout v2")).toBe(2);
    expect(t.reads).toEqual(["v1", "v2"]);
  });

  it("the file changes before every block: there are cells all the same, and a try now and then", async () => {
    const t = await open();
    onTile = () => now++;
    await t.scroll(3_000);
    expect(t.at(3_000)).toBeGreaterThan(1);
    expect(t.grid.grounded(3_000, 0)).toBe(false);
    // Nothing is compared with such cells.
    expect(t.reads).toEqual(["v1"]);
    const layouts = calls.filter((c) => c.startsWith("layout")).length;
    expect(layouts).toBeLessThan(5);
    for (let i = 0; i < 60; i++) {
      await t.scroll((i * 700) % 4_500, false);
      await settle(1_000);
      expect(t.at((i * 700) % 4_500)).toBeGreaterThan(1);
    }
    expect(calls.filter((c) => c.startsWith("layout")).length - layouts).toBeLessThan(10);
    // Then it is quiet.
    onTile = () => {};
    await settle(20_000);
    expect([shown(t.grid), t.at(0) ?? now, t.grid.grounded(3_000, 0)]).toEqual([`v${now}`, now, true]);
    expect(t.reads.at(-1)).toBe(`v${now}`);
  });

  it("the file changes faster than a layout is read: no place on screen stays blank", async () => {
    const t = await open();
    layoutMs = 1_200;
    for (let i = 1; i <= 30; i++) {
      now++;
      void t.grid.reload();
      const row = (i * 900) % 4_500;
      await t.scroll(row, false);
      await settle(1_000);
      expect(t.at(row)).not.toBeNull();
    }
    await settle(5_000);
    expect([shown(t.grid), t.at(0)]).toEqual([`v${now}`, now]);
  });

  it("another write every second: each version is shown whole", async () => {
    const t = await open();
    for (let i = 0; i < 20; i++) {
      now++;
      await t.scroll((i * 900) % 4_500, false);
      await settle(1_000);
      expect([shown(t.grid), t.at((i * 900) % 4_500)]).toEqual([`v${now}`, now]);
    }
  });

  it("a large sheet whose new version takes long to read has cells meanwhile, and compares only its own", async () => {
    const t = await open();
    headFirst = true;
    now = 2;
    await t.scroll(3_000);
    expect([shown(t.grid), t.at(3_000), t.grid.grounded(3_000, 0), t.at(0), t.grid.grounded(0, 0)]).toEqual(["v1", 2, false, 1, true]);
    await t.scroll(4_500);
    expect(t.at(4_500)).toBe(2);
    memory.complete({ sheetIndex: 0, fileVersion: "v2", layout: layoutOf(2), error: null });
    await settle();
    expect([shown(t.grid), t.at(4_500), t.grid.grounded(4_500, 0)]).toEqual(["v2", 2, true]);
  });

  it("a cell read for a copy or a jump is there though the file changed", async () => {
    const t = await open();
    now = 2;
    const cell = await Promise.all([t.grid.cellLoaded(4_900, 0), settle()]);
    expect(cell[0]?.cell.value).toEqual({ kind: "number", value: 24_900 });
    expect(shown(t.grid)).toBe("v2");
  });

  it("the new layout cannot be read: the sheet stays, and it is tried again without a scroll", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const t = await open();
    now = 2;
    const layout = vi.spyOn(file, "layout").mockRejectedValueOnce(new Error("disk")).mockRejectedValueOnce(new Error("disk"));
    await t.scroll(3_000);
    expect([shown(t.grid), t.at(0), t.grid.error.value]).toEqual(["v1", 1, null]);
    await settle(1_100);
    expect([shown(t.grid), layout.mock.calls.length]).toEqual(["v1", 2]);
    await settle(1_100);
    expect([shown(t.grid), t.at(3_000), t.grid.grounded(3_000, 0)]).toEqual(["v2", 2, true]);
  });

  it.each(["layout", "cells"])("closed while the %s are read: nothing is read after it", async (what) => {
    const t = await open();
    let answer!: () => void;
    const wait = new Promise<void>((r) => (answer = r));
    if (what === "layout") hold = wait;
    else holdTile = wait;
    now = 2;
    void t.grid.reload();
    await settle();
    onTile = () => now++;
    w!.unmount();
    w = null;
    const before = calls.length;
    answer();
    await settle(60_000);
    // The call under way is answered; no other follows it.
    expect(calls.slice(before).filter((c) => c.startsWith("layout"))).toEqual([]);
    if (what === "layout") expect(calls.length).toBe(before);
    expect(vi.getTimerCount()).toBe(0);
  });
});
