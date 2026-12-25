// The user's own fast work is not a change from outside: a command chosen or finished while the last
// write is still saving is never answered with a conflict, whenever the grid hears of the versions of
// these writes (before the answer, after it, late and more than once), and what is written is written
// in order. What such a command does while a save runs (it waits, or it is not taken) is each tool's own rule.
import { afterEach, describe, expect, it } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { computed, defineComponent, h, ref, shallowRef } from "vue";
import type { CellRect } from "amba-office-render";
import { SheetGeometry } from "../../../render-ts/src/grid/geometry";
import { fakeWorkbook } from "../../../render-ts/src/grid/canvasTestKit.testkit";
import { sheetText, useSheetEditor, useSheetFillHandle, useSheetFormat, useSheetPaste, useSheetResize, useSheetSort, type SheetEditTransport } from ".";

const rect = (r: number, c: number, r2 = r, c2 = c): CellRect => ({ firstRow: r, firstCol: c, lastRow: r2, lastCol: c2 });
const PLAN = { range: rect(0, 0, 9, 2), header: false, headers: ["a", "b", "c"] };

/** When the grid reads the file again: the watcher's report of a write can come at any time around its answer. */
const REPORTS = ["with the answer", "before the answer", "late", "late and repeated"] as const;
type Reports = (typeof REPORTS)[number];

function setup(reports: Reports) {
  // The file: its version and what was written, in order.
  const file = { version: "v0", log: [] as unknown[][] };
  const shown = ref("v0");
  const said: string[] = [];
  const open: Array<() => Promise<void>> = [];
  const late: string[] = [];
  let writes = 0;
  /** The grid has read the file: its version of now, or a late answer with that of a write before. */
  const read = (v = file.version) => void (shown.value = v);
  const write = (name: string) => (...a: unknown[]) =>
    new Promise((resolve, reject) => {
      const base = a.filter((x) => typeof x === "string" && /^v\d+$/.test(x)).pop();
      open.push(async () => {
        if (base !== file.version) return reject({ kind: "conflict", message: "changed" });
        file.version = `v${++writes}`;
        file.log.push([name, ...a.filter((x) => x !== base)]);
        if (reports === "before the answer") {
          read();
          await flushPromises();
        }
        if (reports.startsWith("late")) late.push(file.version);
        resolve({ fileVersion: file.version, revisionId: `r${writes}`, cells: [], rows: [], cols: [], after: [], before: [] });
      });
    });
  const edit = {
    ...Object.fromEntries(["writeCells", "paste", "fill", "putCells", "format", "resize", "resizeDefault", "sort", "revertOwnerEdit"].map((k) => [k, write(k)])),
    previewFill: async () => ({ text: "", mode: null }),
    readCellFormat: async () => null,
    planSort: async () => PLAN,
  } as unknown as SheetEditTransport;
  const sel = ref(rect(0, 0));
  const active = computed(() => ({ row: sel.value.firstRow, col: sel.value.firstCol }));
  const geometry = shallowRef(SheetGeometry.fromLayout(fakeWorkbook([{ name: "Data", cells: [{ row: 0, col: 0, value: "x" }] }]).layout(null)));
  const view = ref({ width: 900, height: 600, scrollLeft: 0, scrollTop: 0 });
  const scroller = ref<HTMLElement | null>(null);
  const info = { has: () => true, key: () => "one.xlsx", name: () => "one.xlsx", editableFormat: () => true, sheetless: () => false, binaryExt: () => null };
  const notify = (k: string) => void said.push(k);
  const point = (row: number, col: number) => {
    const g = geometry.value;
    const left = g.colX(col, view.value);
    const top = g.rowY(row, view.value);
    return { x: left + g.cols.size(col) / 2, y: top + g.rows.size(row) / 2, right: left + g.cols.size(col), bottom: top + g.rows.size(row) };
  };
  function tools() {
    const editor = useSheetEditor({
      edit,
      file: info,
      sheetName: () => "Data",
      fileVersion: () => shown.value,
      active: () => active.value,
      cellAt: () => null,
      move: (dr, dc) => void (sel.value = rect(sel.value.firstRow + dr, sel.value.firstCol + dc)),
      reload: () => (reports === "with the answer" ? read() : undefined),
      focusGrid: () => {},
      notify,
    });
    const canWrite = () => editor.editable.value && !editor.readOnly.value;
    const base = { edit, editor, file: info, sheetName: () => "Data", locale: () => "en", fileVersion: () => shown.value, selection: () => sel.value, active: () => active.value, text: sheetText, notify };
    const grid = { previewSizes: () => ({ settle() {}, drop() {} }), textWidth: () => 10, cellAt: () => null, isLoaded: () => true, cellLoaded: async () => null };
    const pointAt = (e: { clientX: number; clientY: number }) => ({ x: e.clientX, y: e.clientY });
    return {
      editor,
      paste: useSheetPaste({ ...base, ownCopy: { isSameFile: () => false, remember: () => {} } as never, selectRect: (r) => void (sel.value = { ...r }) }),
      fill: useSheetFillHandle({ ...base, geometry, view, canFill: () => canWrite() && !editor.editing.value && !editor.saving.value, pointAt, cellLoaded: async () => null, selectRect: (r: CellRect) => void (sel.value = { ...r }), modeLabel: (m: string) => m } as never),
      format: useSheetFormat(base as never),
      resize: useSheetResize({ ...base, geometry, view, scroller, showFormulas: () => false, canResize: canWrite, saving: () => editor.saving.value, grid, label: () => "" } as never),
      sort: useSheetSort(base as never),
    };
  }
  /** The late reports: each once a further write has begun or landed. */
  async function hear() {
    if (late.length < 2 && open.length === 0) return;
    const v = late.shift();
    for (let i = 0; v && i < (reports === "late and repeated" ? 2 : 1); i++) {
      read(v);
      await flushPromises();
    }
  }
  const t = {} as ReturnType<typeof tools>;
  mount(defineComponent({ setup: () => (Object.assign(t, tools()), () => h("div", { ref: scroller, class: "canvas-scroller" })) }), { attachTo: document.body });
  const pointer = (type: string, x: number, y: number) => new PointerEvent(type, { clientX: x, clientY: y, button: 0, bubbles: true, cancelable: true });
  return {
    ...t,
    file,
    said,
    select: (r: CellRect) => void (sel.value = r),
    /** Types `text` into the cell at (row, col), then Enter. */
    async type(row: number, col: number, text: string) {
      sel.value = rect(row, col);
      t.editor.open(text);
      void t.editor.commit("down");
      await flushPromises();
    },
    async pasteText(row: number, col: number, text: string) {
      sel.value = rect(row, col);
      const data = { getData: (k: string) => (k === "text/plain" ? text : "") };
      t.paste.onPaste({ target: scroller.value, preventDefault() {}, clipboardData: data } as never);
      await flushPromises();
    },
    /** Drags the fill handle of the selection down to `row`; `during` happens before the release. */
    async fillTo(row: number, during?: () => Promise<void>) {
      const s = sel.value;
      const from = point(s.lastRow, s.lastCol);
      const to = point(row, s.lastCol);
      t.fill.onDown(pointer("pointerdown", from.right, from.bottom));
      window.dispatchEvent(pointer("pointermove", to.x, to.y));
      await during?.();
      window.dispatchEvent(pointer("pointerup", to.x, to.y));
      await flushPromises();
    },
    /** Selects `r` with the pointer, as the painter waits for. */
    async sweep(r: CellRect) {
      scroller.value!.dispatchEvent(pointer("pointerdown", 1, 1));
      sel.value = r;
      window.dispatchEvent(pointer("pointerup", 1, 1));
      await new Promise((done) => setTimeout(done, 0));
      await flushPromises();
    },
    async widen(col: number, by: number, during?: () => Promise<void>) {
      const at = point(0, col);
      scroller.value!.dispatchEvent(pointer("pointerdown", at.right, 8));
      window.dispatchEvent(pointer("pointermove", at.right + by, 8));
      await during?.();
      window.dispatchEvent(pointer("pointerup", at.right + by, 8));
      await flushPromises();
    },
    /** The write under way lands and is answered. */
    async land() {
      await open.shift()?.();
      await flushPromises();
      await hear();
    },
    /** Everything lands, one write after the other. */
    async finish() {
      for (let i = 0; i < 20; i++) {
        await new Promise((done) => setTimeout(done, 0));
        await open.shift()?.();
        await flushPromises();
        await hear();
      }
      read();
      await flushPromises();
    },
  };
}
type T = ReturnType<typeof setup>;

afterEach(() => void (document.body.innerHTML = ""));

interface Case {
  run: (t: T) => Promise<void>;
  /** What is in the file afterwards, in order: the call and its cells. */
  wrote: string[];
  said?: string[];
}
const armed = async (t: T) => {
  t.select(rect(0, 0));
  t.format.run("painter", "lock");
  await t.type(4, 0, "7");
};

const CASES: Record<string, Case> = {
  "typed cells in a row": {
    run: async (t) => {
      await t.type(0, 0, "7");
      await t.type(1, 0, "8");
      await t.type(2, 0, "9");
    },
    wrote: ["writeCells A1", "writeCells A2", "writeCells A3"],
  },
  "a column width right after a typed cell waits for it": {
    run: async (t) => {
      await t.type(0, 0, "7");
      await t.widen(1, 20);
      await t.widen(2, 20);
    },
    wrote: ["writeCells A1", "resize B,C"],
  },
  "a column width dragged while another write begins waits for it": {
    run: (t) => t.widen(1, 20, () => t.type(0, 0, "7")),
    wrote: ["writeCells A1", "resize B"],
  },
  // What is not taken while a write saves: no write, one notice for each action.
  "a second paste while the first saves is not taken": {
    run: async (t) => {
      await t.pasteText(0, 0, "one");
      await t.pasteText(1, 0, "two");
    },
    wrote: ["paste A1"],
    said: ["canvas_edit_busy_notice", "canvas_pasted"],
  },
  "a paste while a fill saves is not taken": {
    run: async (t) => {
      await t.fillTo(3);
      await t.pasteText(5, 0, "two");
    },
    wrote: ["fill A1:A4"],
    said: ["canvas_edit_busy_notice"],
  },
  "a fill released while a typed cell saves is not taken": {
    run: (t) => t.fillTo(3, () => t.type(0, 0, "7")),
    wrote: ["writeCells A1"],
    said: ["canvas_edit_busy_notice"],
  },
  "the painter over three ranges while a typed cell saves is not taken, and stays armed": {
    run: async (t) => {
      await armed(t);
      for (const r of [1, 2, 3]) await t.sweep(rect(r, 0));
      expect(t.format.painter.value).toEqual(rect(0, 0));
    },
    wrote: ["writeCells A5"],
    said: ["fmt_painter_armed", "canvas_edit_busy_notice", "canvas_edit_busy_notice", "canvas_edit_busy_notice"],
  },
  "a sort while a typed cell saves is not taken": {
    run: async (t) => {
      await t.type(0, 0, "7");
      void t.sort.quick(false);
      await flushPromises();
    },
    wrote: ["writeCells A1"],
    said: ["canvas_edit_busy_notice"],
  },
  // The same once each write has landed, though the grid may not have heard of it.
  "two pastes, a fill and a paste, one after the other": {
    run: async (t) => {
      await t.pasteText(0, 0, "one");
      await t.land();
      await t.pasteText(1, 0, "two");
      await t.land();
      await t.fillTo(3);
      await t.land();
      await t.pasteText(5, 0, "three");
    },
    wrote: ["paste A1", "paste A2", "fill A2:A4", "paste A6"],
    said: ["canvas_pasted", "canvas_pasted", "canvas_pasted"],
  },
  "the painter over three ranges, armed before the typed cell": {
    run: async (t) => {
      await armed(t);
      for (const r of [1, 2, 3]) {
        await t.land();
        await t.sweep(rect(r, 0));
      }
    },
    wrote: ["writeCells A5", "format A2", "format A3", "format A4"],
    said: ["fmt_painter_armed"],
  },
  "a sort whose dialog was open while cells were typed": {
    run: async (t) => {
      await t.sort.custom();
      await t.type(0, 0, "7");
      await t.type(1, 0, "8");
      await t.land();
      await t.land();
      void t.sort.confirm({ keyCol: 1, descending: false, header: false });
      await flushPromises();
    },
    wrote: ["writeCells A1", "writeCells A2", "sort A1:C10"],
    said: ["canvas_sorted"],
  },
};

const a1 = (row: number, col: number) => `${"ABCDEFGH"[col]}${row + 1}`;
/** A write as the cases name it. */
function brief([call, , first, second]: unknown[]): string {
  const area = (r: CellRect) => (r.firstRow === r.lastRow && r.firstCol === r.lastCol ? a1(r.firstRow, r.firstCol) : `${a1(r.firstRow, r.firstCol)}:${a1(r.lastRow, r.lastCol)}`);
  const item = (call === "fill" ? second : Array.isArray(first) ? first[0] : first) as CellRect & { row?: number; col?: number };
  if (call === "resize") return `resize ${(first as Array<{ col: number }>).map((c) => "ABCDEFGH"[c.col]).join(",")}`;
  return `${call} ${item.row !== undefined ? a1(item.row, item.col!) : area(item)}`;
}

describe.each(REPORTS)("the grid hears of a write %s", (reports) => {
  it.each(Object.keys(CASES))("%s", async (name) => {
    const t = setup(reports);
    await flushPromises();
    await CASES[name].run(t);
    await t.finish();
    expect([t.file.log.map(brief), t.said]).toEqual([CASES[name].wrote, CASES[name].said ?? []]);
  });
});
