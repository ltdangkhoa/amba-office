// How many cells the grid keeps of a large sheet, and which of them never go.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick } from "vue";
import { encodeTile } from "../../../render-ts/src/grid/tileEncoder.testkit";
import { cellsInUse } from "./cellsInUse";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import type { SheetSource } from "./sheetPorts";
import { CELL_BYTES, VIEW_CELL_BYTES } from "./useSheetGrid";
import { useSheetShell, type SheetShell } from "./useSheetShell";

const ROWS = 24_000;
let w: VueWrapper | null = null;
const settle = async () => {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await nextTick();
  }
};

beforeEach(() => {
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => (queueMicrotask(() => cb(0)), 1));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
});
afterEach(() => {
  w?.unmount();
  w = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** A sheet of 24,000 rows whose 30 columns are all filled. */
async function open(viewer: boolean) {
  const sheets = [{ name: "Big", cells: [{ row: ROWS - 1, col: 29, value: 1 }] }];
  const { host } = memoryShell(sheets, { viewer });
  const source = host.grid.source()!;
  const tile: SheetSource["tile"] = async (_s, r) => {
    const rows = Math.max(0, Math.min(ROWS, r.row + r.rows) - r.row);
    const cols = Math.max(0, Math.min(30, r.col + r.cols) - r.col);
    const cells = Array.from({ length: rows * cols }, (_, i) => ({ row: r.row + Math.floor(i / cols), col: r.col + (i % cols), value: i, text: `${i}.00` }));
    return encodeTile({ row0: r.row, col0: r.col, rowCount: r.rows, colCount: r.cols, styles: [{}], cells } as never);
  };
  host.grid.source = () => ({ ...source, tile });
  let shell!: SheetShell;
  w = mount(defineComponent({
    setup() {
      shell = useSheetShell({ host, sheets: () => sheets.map(({ name }) => ({ name })), emptySheet: (name) => ({ name }), showFormulas: () => undefined, context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never });
      shell.attach();
      return () => h(SheetEditor, { shell });
    },
  }), { attachTo: document.body });
  await settle();
  const scroll = async () => {
    let most = 0;
    for (let row = 0; row < ROWS; row += 200) {
      shell.grid.scrollTo(0, row * 20);
      await settle();
      most = Math.max(most, shell.grid.frameStats().tiles!.bytes);
      expect(shell.grid.isLoaded(Math.floor(shell.grid.view.value.scrollTop / 20) + 5, 3)).toBe(true);
    }
    return most;
  };
  return { shell, scroll };
}

describe("a sheet of 720,000 filled cells", () => {
  it.each([["edited", false, CELL_BYTES], ["only shown", true, VIEW_CELL_BYTES]] as const)("%s, keeps cells up to its bound, and the selected ones", async (name, viewer, bound) => {
    const { shell, scroll } = await open(viewer);
    shell.sel.select(3, 2);
    await settle();
    const most = await scroll();
    if (process.env.MEM_REPORT) console.log(`sheet ${name}: ${(most / 1048576).toFixed(1)} MB, ${shell.grid.frameStats().tiles!.cached} tiles`);
    expect(most).toBeLessThanOrEqual(bound);
    expect(most).toBeGreaterThan(bound / 2);
    expect([shell.grid.isLoaded(3, 2), shell.grid.isLoaded(3000, 2)]).toEqual([true, false]);
  });

  it("keeps nothing once it is closed", async () => {
    const { shell } = await open(true);
    w!.unmount();
    w = null;
    expect([shell.grid.frameStats().tiles, shell.grid.frameStats().measure, shell.grid.cellAt(0, 0)]).toEqual([null, null, null]);
  });
});

it("the cells in use: a selection up to 10,000 cells, and those around the texts of this sheet that are not written", () => {
  const all = { firstRow: 0, lastRow: 99_999, firstCol: 0, lastCol: 9 };
  const owed = [{ sheet: "A", row: 500, col: 5, value: "x" }, { sheet: "B", row: 9, col: 9, value: "y" }];
  expect(cellsInUse("A", [all, { ...all, firstCol: 20 }], owed, null)).toEqual([
    { firstRow: 0, lastRow: 999, firstCol: 0, lastCol: 9 },
    { firstRow: 460, lastRow: 540, firstCol: 0, lastCol: 45 },
  ]);
  expect(cellsInUse("A", [], [], { row: 7, col: 0, original: "" })).toEqual([{ firstRow: 0, lastRow: 47, firstCol: 0, lastCol: 40 }]);
  expect(cellsInUse("A", [], [], { row: 7, col: 0, original: "", sheet: "B" })).toEqual([]);
});
