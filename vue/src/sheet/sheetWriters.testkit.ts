/** The real editor over a workbook in memory that another writer changes too, and every call it makes. */
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { cellA1 } from "amba-office-render";
import { afterEach, beforeEach, vi } from "vitest";
import { defineComponent, h, nextTick } from "vue";
import type { FakeSheet } from "../../../render-ts/src/grid/canvasTestKit.testkit";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import { useSheetShell, type SheetShell, type SheetTools } from "./useSheetShell";

let w: VueWrapper | null = null;

export function stubPage() {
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
}

export async function settle() {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await nextTick();
  }
}

type Cell = FakeSheet["cells"][number];

export async function openWriters(sheets: FakeSheet[], tools: SheetTools = {}) {
  const memory = memoryShell(sheets);
  const { edit, grid } = memory.host;
  const calls: string[] = [];
  let version = "v1";
  const write = async (sheet: string, cells: unknown[]) => {
    const res = await edit.writeCells(sheet, cells as never, "");
    version = res.fileVersion;
    return res;
  };
  let gate: Promise<void> | null = null;
  const source = grid.source()!;
  const host = {
    ...memory.host,
    grid: {
      ...grid,
      source: () => ({
        ...source,
        layout: (s: string | null) => (calls.push(`layout ${s}`), source.layout(s)),
        tile: (...a: Parameters<typeof source.tile>) => (calls.push(`tile ${a[0]}`), source.tile(...a)),
      }),
    },
    edit: {
      ...edit,
      async writeCells(sheet: string, cells: Array<{ row: number; col: number; value: string }>, base: string) {
        calls.push(cells.map((c) => `${sheet}!${cellA1(c.row, c.col)}=${c.value} on ${base}`).join());
        const wait = gate;
        gate = null;
        await wait;
        if (base !== version) throw { kind: "conflict", message: "changed" };
        return write(sheet, cells);
      },
    },
  };
  let shell!: SheetShell;
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host: host as never,
        sheets: () => sheets.map((s) => ({ name: s.name })),
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      shell.attach(tools);
      return () => h(SheetEditor, { shell });
    },
  });
  w = mount(Host, { attachTo: document.body });
  await settle();
  const field = w.find(".canvas-overlay textarea").element as HTMLTextAreaElement;
  const at = (row: number, col: number) => (shell.sel.select(row, col), shell.focusGrid());
  const press = (key: string, init: KeyboardEventInit = {}) => field.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
  /** Letters as a keyboard sends them, without a wait. */
  const letters = (text: string) => {
    for (const c of text) {
      press(c);
      field.setRangeText(c, field.selectionStart, field.selectionEnd, "end");
      field.dispatchEvent(new InputEvent("input", { bubbles: true, data: c, inputType: "insertText" }));
    }
  };
  const find = (id: string) => w!.find(`[data-testid='canvas-kept${id}']`);
  /** Another writer changes the first sheet's cells, and the grid reads the file again. */
  const outside = async (change: (cells: Cell[]) => Cell[]) => {
    sheets[0].cells = change(sheets[0].cells);
    await write(sheets[0].name, []);
    await shell.grid.reload();
    await settle();
  };
  return {
    shell, calls, marks: memory.marks, at, press, letters, outside, write,
    writes: () => calls.filter((c) => c.includes("=")),
    type: async (text: string) => (letters(text), settle()),
    key: async (k: string, init?: KeyboardEventInit) => (press(k, init), settle()),
    set: (row: number, col: number, value: string) => outside((cells) => [...cells.filter((c) => c.row !== row || c.col !== col), ...(value ? [{ row, col, value }] : [])]),
    /** Rows from `row` on move down by `by`. */
    rows: (row: number, by = 1) => outside((cells) => cells.map((c) => (c.row >= row ? { ...c, row: c.row + by } : c))),
    slow: () => {
      let go!: () => void;
      gate = new Promise<void>((r) => (go = r));
      return async () => (go(), settle());
    },
    cell: () => (shell.editor.editing.value ? [cellA1(shell.editor.editing.value.row, shell.editor.editing.value.col), field.value] : null),
    bar: () => (find("").exists() ? find("-text").text() : null),
    click: async (id: string) => (await find(`-${id}`).trigger("click"), settle()),
    readBar: () => void vi.spyOn(Date, "now").mockReturnValue(Date.now() + 5000),
    leave: async () => ((w!.find("[data-testid='canvas-scroller']").element as HTMLElement).focus(), settle()),
    read: (row: number, col: number) => memory.read(sheets[0].name, row, col),
  };
}
