// A ⌘-click where a linked picture or shape lies over a cell with a link of its own: the object is on
// top, so its link opens and the cell's does not. Over a cell without a link ⌘-click selects the object.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, nextTick } from "vue";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import { useSheetShell, type SheetShell } from "./useSheetShell";

let w: VueWrapper | null = null;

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

/** A linked shape over the cells of column B; the cells of `linked` (`row,col`) have links of their own. */
async function open(linked: string[]) {
  const did: string[] = [];
  const sheets = [{ name: "Data", cells: [{ row: 0, col: 0, value: "x" }] }];
  const memory = memoryShell(sheets);
  let shell!: SheetShell;
  const over = (x: number, y: number) => ((hit) => hit.area === "cell" && hit.col === 1)(shell.grid.geometry.value!.hit(x, y, shell.grid.view.value));
  const hasLink = (r: number, c: number) => linked.includes(`${r},${c}`);
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host: memory.host,
        sheets: () => [{ name: "Data" }],
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      shell.attach({
        pointer: {
          hasLink,
          drawingLink: (x, y, select) => over(x, y) && !!did.push(select ? "select shape" : "shape link"),
          dragDrawing: { move: () => void did.push("drag"), drop: () => {} },
        },
        click: (e, cell) => void (e.ctrlKey && cell && hasLink(cell.row, cell.col) && did.push("cell link")),
      });
      return () => h(SheetEditor, { shell });
    },
  });
  w = mount(Host, { attachTo: document.body });
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await nextTick();
  }
  const el = w.find<HTMLElement>('[data-testid="canvas-scroller"]').element;
  /** A press, a move when `drag`, a release and the click it makes on a cell. */
  function click(row: number, col: number, ctrlKey: boolean, drag = false) {
    const g = shell.grid.geometry.value!;
    const at = { clientX: g.colX(col, shell.grid.view.value) + 5, clientY: g.rowY(row, shell.grid.view.value) + 5, ctrlKey, button: 0, bubbles: true, cancelable: true };
    el.dispatchEvent(new PointerEvent("pointerdown", at));
    if (drag) window.dispatchEvent(new PointerEvent("pointermove", { ...at, clientX: at.clientX + 9 }));
    window.dispatchEvent(new PointerEvent("pointerup", at));
    el.dispatchEvent(new MouseEvent("click", at));
    return did.splice(0);
  }
  return { click };
}

describe("a click on a linked object over cells", () => {
  it("⌘-click opens the object's link, not that of the cell under it", async () => {
    const { click } = await open(["2,1", "2,0"]);
    expect(click(2, 1, true)).toEqual(["shape link"]);
    expect(click(2, 1, true, true)).toEqual(["shape link"]);
    // The next click beside it is the cell's again.
    expect(click(2, 0, true)).toEqual(["cell link"]);
  });

  it("⌘-click over a cell without a link selects the object, and may drag it", async () => {
    const { click } = await open(["2,0"]);
    expect(click(2, 1, true)).toEqual(["select shape"]);
    expect(click(2, 1, true, true)).toEqual(["select shape", "drag"]);
  });

  it("a plain click opens the object's link once", async () => {
    const { click } = await open(["2,1"]);
    expect(click(2, 1, false)).toEqual(["shape link"]);
  });
});
