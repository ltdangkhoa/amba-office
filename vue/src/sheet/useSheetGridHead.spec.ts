// A large sheet's first layout covers its head (`complete: false`); the grid shows it at
// once and swaps the exact layout in when the host's whole read arrives, dropping the head's tiles.
// A completion for another file, sheet or version, or after the grid closed, is never applied.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, ref } from "vue";
import { fakeWorkbook, layoutData, memoryPort, recordingContext } from "./sheetPort.testkit";
import { useSheetGrid } from "./useSheetGrid";
import type { PerfLayout } from "amba-office-render";
import type { SheetComplete, SheetGridPort, SheetLayoutData, SheetSource } from "./sheetPorts";

const api = { layout: vi.fn<SheetSource["layout"]>(), tile: vi.fn<SheetSource["tile"]>(), drawings: vi.fn<SheetSource["drawings"]>() };
const file = memoryPort(() => "Big.xlsx", api);

const cells = Array.from({ length: 5_000 }, (_, r) => ({ row: r, col: 0, value: r }));
const book = fakeWorkbook([{ name: "Dài", cells }]);
const whole = (version: string): SheetLayoutData => layoutData(book, null, { fileVersion: version, complete: true, rowsRead: null });
const head = (version: string): SheetLayoutData => ({ ...whole(version), lastRow: 2_499, complete: false, rowsRead: 2_500 });
const done = (version: string, over: Partial<SheetComplete> = {}): SheetComplete => ({ sheetIndex: 0, fileVersion: version, layout: whole(version), error: null, ...over });

describe("canvas grid, head-first sheets", () => {
  let w: VueWrapper | null = null;
  const version = ref("1:1");

  beforeEach(() => {
    version.value = "1:1";
    vi.stubGlobal("requestAnimationFrame", (cb: () => void) => setTimeout(cb, 0));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
    api.layout.mockImplementation(async () => head(version.value));
    api.tile.mockImplementation(async (sheet, r) => book.tile(sheet, r.row, r.col, r.rows, r.cols));
    api.drawings.mockResolvedValue({ drawings: [] });
  });

  afterEach(() => {
    w?.unmount();
    w = null;
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  async function settle() {
    for (let i = 0; i < 6; i++) {
      await flushPromises();
      await new Promise((r) => setTimeout(r, 0));
    }
  }

  async function mountGrid(perf?: SheetGridPort["perf"]) {
    const rec = recordingContext();
    let grid!: ReturnType<typeof useSheetGrid>;
    const Host = defineComponent({
      setup() {
        const scroller = ref<HTMLElement | null>(null);
        const canvas = ref<HTMLCanvasElement | null>(null);
        grid = useSheetGrid({
          host: { ...file.port, perf },
          sheetName: () => undefined,
          locale: () => "en",
          showFormulas: () => false,
          fileVersion: () => version.value,
          selection: () => null,
          scroller,
          canvas,
          context: () => rec.ctx,
        });
        return () => h("div", { ref: scroller }, [h("canvas", { ref: canvas })]);
      },
    });
    w = mount(Host, { attachTo: document.body });
    await settle();
    return grid;
  }

  it("shows the head at once, then swaps the whole layout in and reloads the tiles", async () => {
    const grid = await mountGrid();
    expect(grid.layout.value?.complete).toBe(false);
    expect(grid.geometry.value?.lastRow).toBe(2_499);
    const tilesBefore = api.tile.mock.calls.length;
    expect(tilesBefore).toBeGreaterThan(0);

    file.complete(done("1:1"));
    await settle();
    expect(grid.layout.value?.complete).toBe(true);
    expect(grid.geometry.value?.lastRow).toBe(4_999);
    // The head's tiles are dropped: the viewport is asked again from the whole sheet.
    expect(api.tile.mock.calls.length).toBeGreaterThan(tilesBefore);
    // Scrolling to the end of the whole sheet asks for its last rows.
    const geo = grid.geometry.value!;
    grid.scrollTo(0, geo.rows.offset(4_990));
    grid.flush();
    await settle();
    expect(api.tile.mock.calls.some(([, r]) => r.row <= 4_990 && 4_990 < r.row + r.rows)).toBe(true);
  });

  it("records each shown layout to the measuring hooks: the head, then the whole sheet", async () => {
    const shown: PerfLayout[] = [];
    await mountGrid({ sink: () => null, layout: (l) => void shown.push(l) });
    file.complete(done("1:1"));
    await settle();
    expect(shown.map((l) => [l.sheetIndex, l.complete, l.rowsRead, l.lastRow, l.fileVersion])).toEqual([
      [0, false, 2_500, 2_499, "1:1"],
      [0, true, null, 4_999, "1:1"],
    ]);
  });

  it("applies a completion that arrived before the layout answer", async () => {
    let answer!: (l: SheetLayoutData) => void;
    api.layout.mockImplementationOnce(() => new Promise((r) => (answer = r)));
    const mounted = mountGrid();
    await flushPromises();
    file.complete(done("1:1"));
    answer(head("1:1"));
    const grid = await mounted;
    await settle();
    expect(grid.layout.value?.complete).toBe(true);
    expect(grid.geometry.value?.lastRow).toBe(4_999);
  });

  it("ignores a completion for another file, sheet or version", async () => {
    const grid = await mountGrid();
    file.complete(done("1:1"), "Other.xlsx");
    for (const e of [done("1:1", { sheetIndex: 1 }), done("0:9")]) file.complete(e);
    await settle();
    expect(grid.layout.value?.complete).toBe(false);
    expect(grid.geometry.value?.lastRow).toBe(2_499);
  });

  it("a reload that reads only the new head keeps the shown sheet until the whole one", async () => {
    const grid = await mountGrid();
    file.complete(done("1:1"));
    await settle();
    expect(grid.layout.value?.fileVersion).toBe("1:1");

    // An edit wrote the file: the new version's head comes first.
    version.value = "2:2";
    await settle();
    expect(grid.layout.value?.fileVersion).toBe("1:1");
    expect(grid.geometry.value?.lastRow).toBe(4_999);
    file.complete(done("2:2"));
    await settle();
    expect(grid.layout.value?.fileVersion).toBe("2:2");
    expect(grid.layout.value?.complete).toBe(true);
    expect(grid.geometry.value?.lastRow).toBe(4_999);
  });

  it("a sheet shown whole loads its cells once more for its marks, where it was scrolled to", async () => {
    api.layout.mockImplementation(async () => whole(version.value));
    const grid = await mountGrid();
    grid.scrollTo(0, grid.geometry.value!.rows.offset(3_000));
    grid.flush();
    await settle();
    const [at, asked, layouts] = [grid.view.value.scrollTop, api.tile.mock.calls.length, api.layout.mock.calls.length];
    expect(at).toBeGreaterThan(0);

    for (const e of [done("1:1", { sheetIndex: 1 }), done("0:9"), done("1:1", { layout: null, error: "broken" })]) file.complete(e);
    await settle();
    expect(api.tile.mock.calls.length).toBe(asked);

    file.complete(done("1:1"));
    await settle();
    expect(api.tile.mock.calls.slice(asked).some(([, r]) => r.row <= 3_000 && 3_000 < r.row + r.rows)).toBe(true);
    expect(grid.view.value.scrollTop).toBe(at);
    const once = api.tile.mock.calls.length;
    grid.flush();
    await settle();
    expect([api.tile.mock.calls.length, api.layout.mock.calls.length]).toEqual([once, layouts]);
  });

  it("marks that are ready before the layout answer, or while the file is looked at again, are not lost", async () => {
    let answer!: (l: SheetLayoutData) => void;
    const held = () => api.layout.mockImplementationOnce(() => new Promise((r) => (answer = r)));
    held();
    const shown: PerfLayout[] = [];
    const mounted = mountGrid({ sink: () => null, layout: (l) => void shown.push(l) });
    await flushPromises();
    file.complete(done("1:1"));
    answer(whole("1:1"));
    const grid = await mounted;
    await settle();
    expect(shown.length).toBe(2);

    held();
    const again = grid.reload();
    file.complete(done("1:1"));
    answer(whole("1:1"));
    await again;
    await settle();
    expect(shown.length).toBe(3);

    // The cells for the marks are on their way when the file turns out to be the same.
    let tile!: () => void;
    const gate = new Promise<void>((r) => (tile = r));
    api.tile.mockImplementation(async (sheet, r) => (await gate, book.tile(sheet, r.row, r.col, r.rows, r.cols)));
    file.complete(done("1:1"));
    api.layout.mockImplementation(async () => whole("1:1"));
    await grid.reload();
    tile();
    await settle();
    expect(shown.length).toBe(4);
  });

  it("a failed whole read shows the held-back head; a shown head stays", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const grid = await mountGrid();
    file.complete(done("1:1", { layout: null, error: "broken" }));
    await settle();
    expect(grid.layout.value?.complete).toBe(false);
    file.complete(done("1:1"));
    await settle();
    // Consumed by the failure: a later event for the same version no longer applies.
    expect(grid.layout.value?.complete).toBe(false);

    version.value = "3:3";
    await settle();
    expect(grid.layout.value?.fileVersion).toBe("1:1");
    file.complete(done("3:3", { layout: null, error: "broken" }));
    await settle();
    expect(grid.layout.value?.fileVersion).toBe("3:3");
    expect(grid.layout.value?.complete).toBe(false);
  });

  it("a completion after the grid closed is dropped", async () => {
    const grid = await mountGrid();
    w?.unmount();
    w = null;
    file.complete(done("1:1"));
    await settle();
    expect(grid.layout.value).toBeNull();
  });
});
