/**
 * Specs only (not published): the tools for drawings, charts, links, notes and pivot tables over a
 * host in memory and the editor's own model, on a sheet `Data` with a picture (row 1), a chart (row
 * 5), a linked shape (row 9) and a pivot table at A1:C5.
 */
import { useSheetCalculate } from "./useSheetCalculate";
import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, h, ref, shallowRef } from "vue";
import { SheetGeometry, type CellRect, type GridChart, type PivotPanel, type SpreadsheetSheetNotes } from "amba-office-render";
import { fakeWorkbook } from "./sheetPort.testkit";
import {
  sheetText,
  useSheetCellActions,
  useSheetDrawings,
  useSheetEditor,
  useSheetLinks,
  useSheetPivot,
  useSheetPivotCreate,
  useSheetPivotFields,
  type SheetEditTransport,
  type SheetPromptQuestion,
  type SheetTextKey,
  type SheetTextParams,
} from ".";

export const SUMMARY = { type: "column", title: "Sales", legend: "right", axisTitles: { category: "Month", value: null }, series: [{ values: "B2:B6", categories: "A2:A6" }] };
const drawing = (anchor: number, kind: string, row: number, more: object = {}) => ({ id: anchor + 2, anchor, name: `Object ${anchor}`, kind, from: { row, col: 1, dx: 0, dy: 0 }, width: 100, height: 40, native: true, list: { items: [] }, ...more }) as unknown as GridChart;
export const PICTURE = drawing(0, "picture", 1);
export const CHART = drawing(1, "chart", 5, { chart: SUMMARY });
export const SHAPE = drawing(2, "shape", 9, { link: { url: "https://example.com/a", tooltip: "Go" } });
export const NOTES: SpreadsheetSheetNotes = {
  comments: [{ row: 1, col: 1, author: "Ann", text: "Check", byAgent: false, done: false, replies: [] }],
  links: [{ row: 2, col: 1, lastRow: 2, lastCol: 1, url: "https://example.com/b", location: null }],
} as unknown as SpreadsheetSheetNotes;
export const PANEL = {
  sheet: "Data",
  name: "PT",
  location: "A1:C5",
  fields: [
    { name: "Name", kind: "text" },
    { name: "Qty", kind: "number" },
  ],
  rows: [{ field: "Name", group: null }],
  cols: [],
  values: [{ field: "Qty", agg: "sum", format: null }],
  filters: [],
  layout: "compact",
  totals: true,
  notice: null,
} as unknown as PivotPanel;

const WRITES = ["moveDrawing", "deleteDrawing", "setDrawingLink", "editChart", "addChart", "editNote", "clearContents", "refreshPivot", "createPivot", "editPivot", "revertOwnerEdit", "writeCells"] as const;

/** `over` replaces calls of the host; `undefined` takes one away. */
export async function objectTools(over: Partial<Record<keyof SheetEditTransport, unknown>> = {}, name = "one.xlsx") {
  const sheet = ref<string | undefined>("Data");
  const file = ref(name);
  const version = ref("v0");
  const active = ref({ row: 1, col: 1 });
  const several = ref<CellRect | null>(null);
  const charts = ref([PICTURE, CHART, SHAPE]) as { value: GridChart[] } as ReturnType<typeof ref<GridChart[]>>;
  const sent: unknown[][] = [];
  const said: Array<[SheetTextKey, SheetTextParams | undefined]> = [];
  const opened: string[] = [];
  const asked: SheetPromptQuestion[] = [];
  const answers: Array<string | null | Promise<string | null>> = [];
  let n = 0;
  const write = (call: string) => async (...a: unknown[]) => {
    sent.push([call, ...a]);
    return { fileVersion: `own${++n}`, revisionId: `r${n}`, sheet: "Pivot1", name: "PT2", recalculated: 0, cells: [] };
  };
  const edit = {
    ...Object.fromEntries(WRITES.map((k) => [k, write(k)])),
    planSort: async () => ({ range: { firstRow: 0, firstCol: 0, lastRow: 9, lastCol: 1 }, header: true, headers: ["Name", "Qty"] }),
    readNotes: async () => NOTES,
    listPivots: async () => ({ fileVersion: "v", pivots: [{ sheet: "Data", name: "PT", location: "A1:C5", refreshable: true, notice: null }] }),
    pivotPanel: async () => ({ fileVersion: "v", panel: PANEL }),
    ...over,
  } as unknown as SheetEditTransport;
  const info = {
    has: () => true,
    key: () => file.value,
    name: () => file.value,
    editableFormat: () => true,
    sheetless: () => false,
    binaryExt: () => (/\.xlsb$/.test(file.value) ? (".xlsb" as const) : /\.xls$/.test(file.value) ? (".xls" as const) : null),
  };
  const notify = (key: SheetTextKey, params?: SheetTextParams) => void said.push([key, params]);
  const geometry = shallowRef(SheetGeometry.fromLayout(fakeWorkbook([{ name: "Data", cells: [{ row: 0, col: 0, value: "x" }] }]).layout(null)));
  const view = ref({ width: 900, height: 900, scrollLeft: 0, scrollTop: 0 });
  const scroller = ref<HTMLElement | null>(null);
  const activeSheetIndex = ref(0);
  const at = (c: GridChart) => ({ x: geometry.value.headerW + geometry.value.cols.offset(1) + 20, y: geometry.value.headerH + geometry.value.rows.offset(c.from.row) + 20 });

  function tools() {
    const editor = useSheetEditor({ edit, file: info, sheetName: () => sheet.value, fileVersion: () => version.value, active: () => active.value, cellAt: () => null, move: () => {}, reload: () => {}, focusGrid: () => {}, notify, tables: () => [] });
    const base = {
      editor,
      edit,
      file: info,
      geometry,
      view,
      sheetName: () => sheet.value,
      locale: () => "en",
      fileVersion: () => version.value,
      active: () => active.value,
      selection: () => several.value ?? { firstRow: active.value.row, lastRow: active.value.row, firstCol: active.value.col, lastCol: active.value.col },
      text: sheetText,
      notify,
    };
    const calculation = useSheetCalculate({ ...base, valuesWait: () => true });
    const drawings = useSheetDrawings({
      ...base,
      charts: charts as never,
      sheetNames: () => ["Data", "Other"],
      ranges: () => [several.value ?? { firstRow: active.value.row, lastRow: active.value.row, firstCol: active.value.col, lastCol: active.value.col }],
      region: async () => ({ firstRow: 0, firstCol: 0, lastRow: 6, lastCol: 2 }),
      repaint: () => {},
      ask: { prompt: async (q) => (asked.push(q), (await answers.shift()) ?? null) },
    });
    const links = useSheetLinks({
      scroller,
      tabs: () => [{ name: "Data" }, { name: "Other", state: "visible" }, { name: "Notes", state: "hidden" }],
      activeSheetIndex,
      ready: async () => {},
      select: (row, col) => (active.value = { row, col }),
      reveal: () => {},
      openUrl: (url) => void opened.push(url),
      pointAt: (e) => ({ x: e.clientX, y: e.clientY }),
      linkAt: drawings.linkAt,
      linkedAt: drawings.linkedAt,
      pick: drawings.press,
      enabled: () => !editor.editing.value,
      text: sheetText,
      warn: (text) => void said.push([text as SheetTextKey, undefined]),
    });
    const cells = useSheetCellActions({ ...base, jump: links.jumpTo, openUrl: (url) => void opened.push(url) });
    const pivot = useSheetPivot(base);
    const fields = useSheetPivotFields({ ...base, pivotAt: pivot.atActive, debounceMs: 5 });
    const create = useSheetPivotCreate({ ...base, showSheet: async () => {} });
    return { editor, calculation, drawings, links, cells, pivot, fields, create };
  }
  let made!: ReturnType<typeof tools>;
  mount(defineComponent({ setup: () => ((made = tools()), () => h("div", { ref: scroller })) }), { attachTo: document.body });
  await flushPromises();

  return {
    ...made,
    sheet,
    file,
    version,
    active,
    several,
    charts,
    activeSheetIndex,
    scroller,
    sent,
    said,
    opened,
    asked,
    answers,
    at,
    keys: () => said.map(([key]) => key),
    /** Selects drawing `c` as a click does. */
    pick(c: GridChart) {
      const p = at(c);
      return made.drawings.pick(p.x, p.y);
    },
    /** Another sheet is shown, with its own active cell. */
    async other() {
      sheet.value = "Other";
      active.value = { row: 0, col: 0 };
      await flushPromises();
    },
    /** Someone else wrote the file. */
    async outside() {
      version.value = "outside";
      await flushPromises();
    },
    /** Another file is shown. */
    async otherFile() {
      file.value = "two.xlsx";
      await flushPromises();
    },
  };
}
export type ObjectTools = Awaited<ReturnType<typeof objectTools>>;
