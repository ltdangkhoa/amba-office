// Column and row sizes over a host in memory: a drag on a header boundary, one write with its undo
// step, the whole sheet's default size, and a host without the call.
import { afterEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, ref, shallowRef } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { SHEET_COLS, SHEET_ROWS, SheetGeometry, type CellRect } from "amba-office-render";
import { sheetText, useSheetResize, type SheetResizeOptions } from ".";

const layout = { lastRow: 9, lastCol: 9, defaultRowHeight: 15, defaultColWidth: 9, rowsHiddenByDefault: false, rows: [], cols: [], frozen: null, showGridLines: true, merges: [], sheetIndex: 0, fileVersion: "v1" };
const whole: CellRect = { firstRow: 0, firstCol: 0, lastRow: SHEET_ROWS - 1, lastCol: SHEET_COLS - 1 };

let done: (() => void) | null = null;
let locale = "en";
afterEach(() => {
  locale = "en";
  done?.();
  done = null;
});

async function make(over: Partial<SheetResizeOptions["edit"]> = {}, selection: CellRect | null = null) {
  const calls = {
    resize: vi.fn(async (..._: unknown[]) => ({ fileVersion: "v2", revisionId: "r1", cols: [], rows: [] }) as never),
    resizeDefault: vi.fn(async (..._: unknown[]) => ({ fileVersion: "v2", revisionId: "r1" }) as never),
    revertOwnerEdit: vi.fn(async () => ({ fileVersion: "v3", revisionId: "u1" })),
  };
  const can = ref(true);
  const steps: unknown[] = [];
  const preview = { settle: vi.fn(), drop: vi.fn() };
  const geometry = SheetGeometry.fromLayout(layout as never);
  let resize!: ReturnType<typeof useSheetResize>;
  const wrapper = mount(
    defineComponent({
      setup() {
        const scroller = ref<HTMLElement | null>(null);
        resize = useSheetResize({
          edit: { ...calls, ...over },
          geometry: shallowRef(geometry),
          view: ref({ scrollLeft: 0, scrollTop: 0, width: 800, height: 400 } as never),
          scroller,
          sheetName: () => "Data",
          selection: () => selection,
          showFormulas: () => false,
          canResize: () => can.value,
          saving: () => false,
          grid: { previewSizes: () => preview, textWidth: () => 10, cellAt: () => null, isLoaded: () => true, cellLoaded: async () => null },
          editor: { send: (call) => call("v1") as never, record: (s) => void steps.push(s) },
          locale: () => locale,
          label: (axis, size, px) => sheetText(axis === "col" ? "canvas_resize_width" : "canvas_resize_height", { size, px }),
        });
        return () => h("div", { ref: scroller, tabindex: 0 });
      },
    }),
    { attachTo: document.body },
  );
  done = () => wrapper.unmount();
  await nextTick();
  const grid = wrapper.element as HTMLElement;
  /** The right edge of the first column. */
  const edge = geometry.headerW + geometry.cols.offset(1);
  const fire = (on: EventTarget, type: string, x: number) => on.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: 5 }));
  return { resize, calls, can, steps, grid, edge, fire };
}

describe("useSheetResize", () => {
  it("shows the size while dragging and writes it once at the release", async () => {
    const { resize, calls, steps, grid, edge, fire } = await make();
    fire(grid, "pointermove", edge);
    expect(grid.style.cursor).toBe("col-resize");
    fire(grid, "pointerdown", edge);
    fire(window, "pointermove", edge + 30);
    expect(resize.dragging.value).toBe(true);
    expect(resize.guide.value).toMatchObject({ axis: "col", label: expect.stringMatching(/^Width: \d+\.\d\d \(\d+ pixels\)$/) });
    fire(window, "pointerup", edge + 30);
    await flushPromises();
    expect(calls.resize).toHaveBeenCalledTimes(1);
    expect(calls.resize.mock.calls[0]).toMatchObject(["Data", [{ col: 0 }], [], "v1"]);
    expect(steps).toHaveLength(1);
    expect(resize.guide.value).toBeNull();
  });

  it("the size has the person's decimal sign", async () => {
    locale = "vi";
    const { resize, grid, edge, fire } = await make();
    fire(grid, "pointerdown", edge);
    fire(window, "pointermove", edge + 30);
    expect(resize.guide.value).toMatchObject({ label: expect.stringMatching(/^Width: \d+,\d\d \(\d+ pixels\)$/) });
    fire(window, "pointerup", edge + 30);
    await flushPromises();
  });

  it("sets the default width when the whole sheet is selected", async () => {
    const { calls, grid, edge, fire } = await make({}, whole);
    fire(grid, "pointerdown", edge);
    fire(window, "pointermove", edge + 30);
    fire(window, "pointerup", edge + 30);
    await flushPromises();
    expect(calls.resize).not.toHaveBeenCalled();
    expect(calls.resizeDefault).toHaveBeenCalledWith("Data", { colWidth: expect.any(Number) }, "v1");
  });

  it("drops the drag and the cursor when the file may no longer be written", async () => {
    const { resize, calls, can, grid, edge, fire } = await make();
    fire(grid, "pointermove", edge);
    fire(grid, "pointerdown", edge);
    fire(window, "pointermove", edge + 30);
    expect(resize.dragging.value).toBe(true);
    can.value = false;
    await nextTick();
    expect(resize.dragging.value).toBe(false);
    expect(grid.style.cursor).toBe("");
    fire(window, "pointerup", edge + 30);
    await flushPromises();
    expect(calls.resize).not.toHaveBeenCalled();
  });

  it("never grabs a boundary on a host without the call", async () => {
    const { resize, grid, edge, fire } = await make({ resize: undefined });
    fire(grid, "pointermove", edge);
    expect(grid.style.cursor).toBe("");
    fire(grid, "pointerdown", edge);
    expect(resize.dragging.value).toBe(false);
  });
});
