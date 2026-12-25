// A paint request re-armed every frame (a resize or font notice, a scroll event that
// did not move) must not repaint the whole sheet each time; only a changed frame paints.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, ref } from "vue";
import { fakeWorkbook, layoutData, memoryPort, recordingContext } from "./sheetPort.testkit";
import type { SheetGridPort, SheetSource } from "./sheetPorts";
import { resolveChartFont } from "amba-office-render";
import { useSheetGrid } from "./useSheetGrid";

const api = { layout: vi.fn<SheetSource["layout"]>(), tile: vi.fn<SheetSource["tile"]>(), drawings: vi.fn<SheetSource["drawings"]>() };
const requestFonts = vi.fn<(font: string) => void>();
const perf: SheetGridPort["perf"] = { sink: () => null, layout: () => {} };

const cells = [...Array.from({ length: 200 }, (_, c) => ({ row: 1, col: c, value: c * 1000 })), { row: 3, col: 0, value: 4, text: "4", formula: "2+2", amba: "" }];
const book = fakeWorkbook([{ name: "Rộng", cells }]);

describe("canvas grid paint loop", () => {
  let frames: Array<() => void> = [];
  let w: VueWrapper | null = null;
  const runFrames = () => {
    const due = frames;
    frames = [];
    for (const f of due) f();
  };

  beforeEach(() => {
    frames = [];
    vi.stubGlobal("requestAnimationFrame", (cb: () => void) => frames.push(cb));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
    api.layout.mockImplementation(async (sheet) => layoutData(book, sheet));
    api.tile.mockImplementation(async (sheet, r) => book.tile(sheet, r.row, r.col, r.rows, r.cols));
    api.drawings.mockResolvedValue({ drawings: [] });
  });

  afterEach(() => {
    w?.unmount();
    w = null;
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  async function mountGrid(over: { onGrid?: (g: ReturnType<typeof useSheetGrid>) => void; computedMarks?: () => boolean; port?: Partial<SheetGridPort> } = {}) {
    const { port } = memoryPort(() => "Wide.xlsx", api, { fonts: { preload: async () => {}, onLoaded: () => () => {}, request: requestFonts }, perf, ...over.port });
    const rec = recordingContext();
    Object.assign(rec.ctx, { canvas: { width: 800, height: 600 } });
    let grid!: ReturnType<typeof useSheetGrid>;
    const Host = defineComponent({
      setup() {
        const scroller = ref<HTMLElement | null>(null);
        const canvas = ref<HTMLCanvasElement | null>(null);
        grid = useSheetGrid({
          host: port,
          computedMarks: over.computedMarks,
          sheetName: () => undefined,
          locale: () => "en",
          showFormulas: () => false,
          fileVersion: () => "1:1",
          selection: () => ({ firstRow: 0, firstCol: 0, lastRow: 0, lastCol: 0 }),
          scroller,
          canvas,
          context: () => rec.ctx,
        });
        over.onGrid?.(grid);
        return () => h("div", { ref: scroller }, [h("canvas", { ref: canvas })]);
      },
    });
    w = mount(Host, { attachTo: document.body });
    for (let i = 0; i < 6; i++) {
      await flushPromises();
      runFrames();
    }
    return { grid, rec };
  }

  it("a re-armed paint with nothing changed draws nothing", async () => {
    const { grid, rec } = await mountGrid();
    expect(grid.frameStats().frames).toBeGreaterThan(0);
    const painted = grid.frameStats().frames;
    const drawn = rec.calls.length;
    // A resize, font or scroll notice every frame for a while, the view never moving.
    for (let i = 0; i < 30; i++) {
      grid.schedule();
      runFrames();
    }
    expect(grid.frameStats().frames).toBe(painted);
    expect(rec.calls.length).toBe(drawn);
  });

  it("a changed frame still paints, and flush always paints", async () => {
    const { grid } = await mountGrid();
    const painted = grid.frameStats().frames;
    grid.scrollTo(300, 0);
    runFrames();
    expect(grid.frameStats().frames).toBe(painted + 1);
    grid.resetCold();
    runFrames();
    expect(grid.frameStats().frames).toBe(painted + 2);
    grid.flush();
    expect(grid.frameStats().frames).toBe(painted + 3);
  });

  it("resetCold does nothing without the measuring hooks", async () => {
    const { grid } = await mountGrid({ port: { perf: undefined } });
    const painted = grid.frameStats().frames;
    const cached = grid.frameStats().tiles?.cached;
    expect(cached).toBeGreaterThan(0);
    grid.resetCold();
    runFrames();
    expect(grid.frameStats().frames).toBe(painted);
    expect(grid.frameStats().tiles?.cached).toBe(cached);
  });

  const marks = (rec: ReturnType<typeof recordingContext>) => rec.calls.filter((c) => c.op === "fillRect" && c.fillStyle === "#6B8FD6").length;

  it("marks the values the crate computed when asked to", async () => {
    const { rec } = await mountGrid({ computedMarks: () => true });
    expect(marks(rec)).toBeGreaterThan(0);
  });

  it("paints no such mark by default", async () => {
    const { grid, rec } = await mountGrid();
    expect(grid.frameStats().frames).toBeGreaterThan(0);
    expect(marks(rec)).toBe(0);
  });

  it("tells the host each decoded tile, each shown layout and the bytes held, until it closes", async () => {
    const live = { layout: vi.fn(), tile: vi.fn() };
    const stop = vi.fn();
    let bytes = () => -1;
    const { grid } = await mountGrid({ port: { live, memory: (read) => ((bytes = read), stop) } });
    expect(live.layout.mock.calls.map(([l]) => l)).toEqual([grid.layout.value]);
    expect(live.tile).toHaveBeenCalledTimes(grid.frameStats().tiles!.cached);
    expect(bytes()).toBe(grid.frameStats().tiles!.bytes);
    expect(bytes()).toBeGreaterThan(0);
    w?.unmount();
    w = null;
    expect(stop).toHaveBeenCalledTimes(1);
    expect(bytes()).toBe(0);
  });

  it("reads a tile client's tiles from the file it was made for", async () => {
    const file = ref("A.xlsx");
    const asked: string[] = [];
    const sourceOf = (name: string): SheetSource => ({
      layout: async (s) => layoutData(book, s),
      tile: async (s, r) => (asked.push(name), book.tile(s, r.row, r.col, r.rows, r.cols)),
      drawings: async () => ({ drawings: [] }),
    });
    const { grid } = await mountGrid({ port: { fileKey: () => file.value, source: () => sourceOf(file.value) } });
    expect(new Set(asked)).toEqual(new Set(["A.xlsx"]));
    asked.length = 0;
    // The file changes; a cell asked for before the watcher runs still comes from the old one.
    file.value = "B.xlsx";
    await grid.cellLoaded(5_000, 0);
    expect(asked[0]).toBe("A.xlsx");
  });

  it("asks for the drawings' fonts before the charts show, and logs one that does not decode", async () => {
    const list = readFileSync(resolve(import.meta.dirname, "../../../tests/fixtures/display_v1.bin")).toString("base64");
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    // The golden list has an opacity group: no layer canvas in jsdom.
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    const at = { from: { row: 2, col: 1, dx: 5, dy: 3 }, to: null, width: 297.5, height: 421, native: true };
    api.drawings.mockResolvedValue({ drawings: [{ id: 2, name: "Chart 1", kind: "chart", ...at, ambd: list }, { id: 3, name: "Hỏng", kind: "chart", ...at, ambd: btoa("nope") }] });
    let shown: { value: unknown[] } | null = null;
    const whileAsking: Array<{ font: string; charts: number }> = [];
    requestFonts.mockImplementation((font) => void whileAsking.push({ font, charts: shown?.value.length ?? -1 }));
    const { grid } = await mountGrid({ onGrid: (g) => (shown = g.charts) });

    expect(grid.charts.value.map((c) => [c.id, c.kind, c.anchor])).toEqual([[2, "chart", -1]]);
    const fonts = grid.charts.value[0].list.fonts.map((f) => resolveChartFont(f, 12));
    expect(fonts.length).toBeGreaterThan(0);
    for (const font of fonts) expect(whileAsking).toContainEqual({ font, charts: 0 });
    expect(warn).toHaveBeenCalledWith("Chart Hỏng could not be decoded:", expect.anything());
  });

  it("unmount drops the sheet layout and geometry", async () => {
    const { grid } = await mountGrid();
    expect(grid.layout.value).not.toBeNull();
    expect(grid.geometry.value).not.toBeNull();
    w?.unmount();
    w = null;
    // Whatever still holds the closed grid's state (a listener, a pending promise) no longer holds the sheet.
    expect(grid.layout.value).toBeNull();
    expect(grid.geometry.value).toBeNull();
  });
});
