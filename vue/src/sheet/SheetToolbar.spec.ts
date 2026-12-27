// The sheet toolbar over the assembled editor: which command is in which tab, that each runs what its menu runs,
// what a file that cannot be edited keeps, a write on its way, and that no command is lost in a narrow window.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, ref, shallowRef } from "vue";
import type { ToolbarSetup } from "../tool-tabs";
import { SheetEditor, SheetToolbar, useSheetFormat, useSheetShell, useSheetTools, type SheetShell, type SheetShellPort, type SheetToolsOptions } from ".";
import type { SheetMenuItem } from "./sheetEditPorts";
import { memoryShell, recordingContext } from "./sheetPort.testkit";

let w: VueWrapper | null = null;
let seen: Map<Element, (e: unknown[]) => void>;

beforeEach(() => {
  seen = new Map();
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => (queueMicrotask(() => cb(0)), 1));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("ResizeObserver", class {
    constructor(private cb: (e: unknown[]) => void) {}
    observe(el: Element) {
      seen.set(el, this.cb);
    }
    unobserve() {}
    disconnect() {}
  });
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
});
afterEach(() => {
  w?.unmount();
  w = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function settle() {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await nextTick();
  }
}

const readout = { fontName: "Arial", fontSize: 11, bold: true, italic: false, underline: false, strike: false, fontColor: null, fill: null, hAlign: "general", vAlign: "bottom", wrap: false, numFormat: "General", numberKind: "general", merged: null, cellStyle: "Normal", styles: [] };
const ROWS = ["insert-rows-above", "insert-rows-below", "insert-cols-left", "insert-cols-right", "delete-rows", "delete-cols", "insert-cells", "delete-cells"];

async function open(o: { host?: Partial<SheetShellPort>; tools?: Partial<SheetToolsOptions> } = {}) {
  /** What ran, with the cell it was for. */
  const ran: string[] = [];
  const at = () => `${shell.sel.active.value.row},${shell.sel.active.value.col}`;
  const item = (id: string, more: Partial<SheetMenuItem> = {}): SheetMenuItem => {
    const cell = at();
    return { id, label: id, icon: "mdi:plus", run: () => void ran.push(`${id} ${cell}`), ...more };
  };
  const inTable = ref(false);
  const menuItems = () => [
    ...ROWS.map((id) => item(id)),
    item("clear-contents"),
    item("comment"),
    item("link", { disabled: true, hint: "not in this format" }),
    ...(inTable.value ? [item("table-rows-above"), item("table-rows-delete"), item("table-design-menu", { children: [item("table-opt-totals", { checked: true }), item("table-resize", { separatorBefore: true })] })] : [item("table-create")]),
    item("freeze-row"),
    item("unfreeze"),
    item("pivot-create"),
  ];
  const did = (name: string) => (...a: unknown[]) => void ran.push([name, ...a].join(" "));
  const chartOn = ref(false);
  const chart = { barControls: () => (chartOn.value ? [{ kind: "button" as const, id: "chart-data", icon: "mdi:table-edit", label: "Data" }, { kind: "separator" as const, id: "sep-chart" }] : []), runBar: (id: string) => id.startsWith("chart-") && (did(id)(), true) };
  const writes: unknown[] = [];
  let hold: Promise<void> | null = null;
  const sheets = [{ name: "Jan", cells: [{ row: 0, col: 0, value: "Item" }, { row: 3, col: 2, value: 12 }] }];
  const memory = memoryShell(sheets, o.host);
  Object.assign(memory.host.edit, { readCellFormat: async () => readout, format: async (_s: string, _r: unknown, action: unknown) => (writes.push(action), await hold, { fileVersion: "v1", revisionId: "f1", cleared: 0 }) });
  let shell!: SheetShell;
  w = mount(
    defineComponent({
      setup() {
        shell = useSheetShell({ host: memory.host, sheets: () => sheets.map((s) => ({ name: s.name })), emptySheet: (name) => ({ name }), showFormulas: () => undefined, context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never });
        shell.attach({ menuItems });
        const { editor, sel, grid } = shell;
        const format = useSheetFormat({ editor, edit: shell.host.edit, file: shell.host.file, sheetName: () => "Jan", locale: () => "en", active: () => sel.active.value, selection: () => sel.range.value, fileVersion: () => grid.layout.value?.fileVersion, text: shell.text, notify: () => {} });
        const sort = { offered: () => true, canEdit: () => true, quick: did("sort"), custom: did("sort custom"), menuItems: () => [] };
        const filter = { offered: () => true, canEdit: () => true, toggle: did("filter"), state: shallowRef(null), menuItems: () => [], handleKey: () => false };
        const tools = useSheetTools({
          shell, format, menuItems, chart, sort: sort as never, filter: filter as never,
          numberCheck: { checkable: () => true, running: ref(false) as never, run: did("check") as never },
          refreshPivots: () => ({ disabled: false, title: "", run: did("refresh") }),
          pdf: { offered: () => true, show: did("pdf") as never },
          tidy: { offered: () => true, counts: () => ({ cells: 1, styles: 2 }) as never, disabled: ref(false) as never, ask: did("tidy") as never },
          ...o.tools,
        });
        return () => h(SheetEditor, { shell }, { bar: () => h(SheetToolbar, { tools }) });
      },
    }),
    { attachTo: document.body },
  );
  await settle();
  await new Promise((r) => setTimeout(r, 200));
  await settle();
  const by = (id: string) => w!.find(`[data-testid='${id}']`);
  return {
    ...memory, shell, ran, writes, by, inTable, chartOn,
    off: (id: string) => (by(`fb-${id}`).element as HTMLButtonElement).disabled,
    press: async (...ids: string[]) => {
      for (const id of ids) await by(`fb-${id}`).trigger("click");
      await settle();
    },
    /** Writes wait until the answer is called. */
    holdWrites: () => {
      let go!: () => void;
      hold = new Promise((r) => (go = r));
      return go;
    },
  };
}
const shown = () => w!.findAll("[data-tool-tab]").map((p) => `${p.attributes("data-tool-tab")}: ${p.findAll(".fb-items [data-testid^='fb-'], .fb-items select").map((c) => c.attributes("data-testid")!.replace("fb-", "")).join(" ")}`);

describe("the tabs of the sheet toolbar", () => {
  it("have every command, over the formula row", async () => {
    await open();
    expect(shown()).toEqual([
      "home: undo redo painter font size bold italic underline strike fontColor fill borders merge align valign wrap number date thousands decimalsUp decimalsDown cellStyle clear clearContents",
      "insert: insertCells deleteCells table pivot comment link",
      "data: sort filter checkNumbers refreshPivots tidy",
      "view: canvas-zoom freeze exportPdf",
    ]);
    expect(w!.find("[data-testid='tool-tabs-end'] [data-testid='fb-find']").exists()).toBe(true);
    const [bar, row] = [w!.find("[data-testid='office-tool-tabs']").element, w!.find(".canvas-topbar").element];
    expect(bar.compareDocumentPosition(row) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("say how to edit in their [?]; the formula row then has none", async () => {
    await open();
    const tip = () => w!.find("[data-testid='tool-tabs-help']").attributes("data-help")!;
    expect(tip()).toBe("canvas_edit_tip\ncanvas_edit_tip_paste");
    expect(w!.find("[data-testid='canvas-edit-help']").exists()).toBe(false);
    expect(w!.find("[data-testid='canvas-chips']").exists()).toBe(false);
    await w!.find("[data-testid='tool-tab-data']").trigger("click");
    expect(tip()).toMatch(/^canvas_tidy_tip.*\n\ncanvas_edit_tip\n/);
  });

  it("have only what looks at the sheet in a file that is not edited", async () => {
    const e = await open({ host: { locked: () => true } });
    expect(shown()).toEqual(["view: canvas-zoom freeze exportPdf"]);
    expect([e.off("freeze"), e.off("find")]).toEqual([false, false]);
  });

  it("leave out what the host has no tool for", async () => {
    await open({ tools: { menuItems: undefined, sort: undefined, chart: undefined, numberCheck: undefined, refreshPivots: null, pdf: undefined, tidy: undefined, format: undefined } });
    expect(shown()).toEqual(["home: undo redo", "view: canvas-zoom"]);
  });

  it("take what the host hides, moves and adds, and its test ids", async () => {
    const run = vi.fn();
    const toolbar: ToolbarSetup = { hide: ["strike", "zoom"], move: { filter: { tab: "home", before: "undo" } }, add: [{ tab: "data", before: "sort", control: { kind: "button", id: "own", icon: "mdi:plus", label: "Own" }, run }] };
    const e = await open({ host: { toolbar }, tools: { testids: { exportPdf: "host-pdf" } } });
    expect(shown()[0]).toMatch(/^home: filter undo .* underline fontColor/);
    expect(shown().slice(2)).toEqual(["data: own sort checkNumbers refreshPivots tidy", "view: freeze"]);
    expect(e.by("host-pdf").exists()).toBe(true);
    await e.press("own");
    expect(run).toHaveBeenCalledOnce();
  });
});

describe("the commands of the sheet toolbar", () => {
  it("run what the cell menu runs, for the cells selected now", async () => {
    const e = await open();
    e.shell.sel.select(3, 2);
    await settle();
    await e.press("insertCells", "insertCells-insert-cols-left", "deleteCells", "deleteCells-delete-rows", "table", "pivot", "comment", "clearContents", "freeze", "freeze-freeze-row");
    expect(e.ran).toEqual(["insert-cols-left", "delete-rows", "table-create", "pivot-create", "comment", "clear-contents", "freeze-row"].map((id) => `${id} 3,2`));
    // Off in the menu, off here, with the reason.
    expect([e.off("link"), e.by("fb-link").attributes("aria-label") ?? e.by("fb-link").attributes("title")]).toEqual([true, expect.stringContaining("not in this format")]);
  });

  it("change with the table the cell is in", async () => {
    const e = await open();
    e.inTable.value = true;
    await settle();
    await e.press("insertCells", "insertCells-table-rows-above", "deleteCells", "deleteCells-table-rows-delete", "table");
    expect(e.by("fb-table-table-opt-totals").classes().join(" ")).toMatch(/\bon\b/);
    await e.press("table-table-resize");
    expect(e.ran).toEqual(["table-rows-above 0,0", "table-rows-delete 0,0", "table-resize 0,0"]);
  });

  it("run the tools of the host, and the grid has the focus again", async () => {
    const e = await open();
    await e.press("sort", "sort-desc", "filter", "checkNumbers", "refreshPivots", "tidy", "exportPdf");
    expect(e.ran).toEqual(["sort true", "filter", "check", "refresh", "tidy", "pdf"]);
    expect(e.by("canvas-scroller").element.contains(document.activeElement)).toBe(true);
    await e.press("bold");
    expect(e.writes).toEqual([{ kind: "style", style: { bold: false } }]);
    await e.press("find");
    expect(document.activeElement).toBe(e.by("canvas-find").element);
  });

  it("Chart comes with a chart and never opens itself", async () => {
    const e = await open();
    const tabs = () => w!.findAll(".office-tool-tabs [role='tab']").map((x) => x.attributes("data-testid")!.slice(9));
    expect(tabs()).toEqual(["home", "insert", "data", "view"]);
    e.chartOn.value = true;
    await settle();
    expect(tabs()).toEqual(["home", "insert", "data", "view", "chart"]);
    expect(e.by("tool-tab-home").attributes("aria-selected")).toBe("true");
    await e.press("chart-data");
    expect(e.ran).toEqual(["chart-data"]);
    e.chartOn.value = false;
    await settle();
    expect(tabs()).not.toContain("chart");
  });

  it("undo and redo are lit with something to undo or redo", async () => {
    const e = await open();
    expect([e.off("undo"), e.off("redo")]).toEqual([true, true]);
    await e.press("bold");
    expect([e.off("undo"), e.off("redo")]).toEqual([false, true]);
    await e.press("undo");
    expect([e.off("undo"), e.off("redo")]).toEqual([true, false]);
  });

  it("while a write runs nothing turns grey, and a command says why nothing happens", async () => {
    const e = await open();
    const go = e.holdWrites();
    await e.press("bold");
    expect(["bold", "insertCells", "sort", "table"].map(e.off)).toEqual([false, false, false, false]);
    await e.press("table");
    expect([e.ran, e.shell.notice.value]).toEqual([[], "canvas_edit_busy_notice"]);
    go();
    await settle();
    await e.press("table");
    expect(e.ran).toEqual(["table-create 0,0"]);
  });

  it("are grey while a cell is edited, but for the view", async () => {
    const e = await open();
    e.shell.editor.open();
    await settle();
    expect(["bold", "insertCells", "sort", "find", "exportPdf"].map(e.off)).toEqual([true, true, true, false, false]);
    expect(e.by("office-format-bar").attributes("aria-disabled")).toBe("true");
  });
});

it("folds what does not fit in a tab, the least used first, at every width", async () => {
  const e = await open();
  e.chartOn.value = true;
  await settle();
  for (const [tab, never] of [["home", ["fb-undo", "fb-redo", "fb-bold", "fb-italic", "fb-underline"]], ["insert", []], ["data", []], ["view", []], ["chart", []]] as const) {
    const bar = e.by(`tool-bar-${tab}`);
    const ids = (sel: string) => bar.findAll(`${sel} [data-testid^='fb-'], ${sel} select`).map((c) => c.attributes("data-testid")!);
    const all = ids(".fb-items");
    for (const width of [1400, 1000, 755, 520, 420, 150]) {
      seen.get(bar.element)!([{ contentRect: { width } }]);
      await nextTick();
      const inline = ids(".fb-items");
      expect(inline, `${tab} at ${width} px`).toEqual(expect.arrayContaining([...never]));
      if (tab === "home" && width === 755) expect(inline).toEqual(expect.arrayContaining(["fb-font", "fb-size", "fb-fontColor", "fb-fill", "fb-number", "fb-align"]));
      if (inline.length === all.length) continue;
      await bar.find("[data-testid='fb-more']").trigger("click");
      expect([...inline, ...ids(".fb-more-pop")].sort(), `${tab} at ${width} px`).toEqual([...all].sort());
      await bar.find("[data-testid='fb-more']").trigger("click");
    }
  }
});
