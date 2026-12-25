// The headless fill handle over a fake transport and a real edit history: the handle's box, the
// drag's outline and tooltip, the toggle (at the release and mid-drag), the double-click, the
// undo step, and the cases where nothing is offered or written.
import { describe, expect, it } from "vitest";
import { Axis } from "../grid/axis.js";
import { DEFAULT_STYLE, type CellRef } from "../grid/cellSource.js";
import { SheetGeometry, type CellRect } from "../grid/geometry.js";
import { createEditHistory } from "./editHistory.js";
import type { FillTransport, RawCell, SheetRange, SpreadsheetFillPreview } from "./editTransport.js";
import { createFillHandle, fillDownEnd, FILL_HANDLE_PX, fillHandleBox, fillPreviewBoxes, fillTableBound, fillTarget, fillTipAt, type FillHandleOptions } from "./fillHandle.js";

const range = (firstRow: number, lastRow: number, firstCol: number, lastCol: number) => ({ firstRow, lastRow, firstCol, lastCol });

/** A fake file: every accepted write bumps the version. */
function fakeTransport() {
  let n = 1;
  const t = {
    fills: [] as Array<{ sheet: string; source: SheetRange; target: SheetRange; toggle: boolean; base: string }>,
    previews: [] as Array<{ sheet: string; source: SheetRange; target: SheetRange; toggle: boolean }>,
    puts: [] as Array<{ sheet: string; cells: RawCell[]; base: string }>,
    reverts: [] as Array<{ id: string; base: string }>,
    preview: async (_toggle: boolean): Promise<SpreadsheetFillPreview> => ({ text: "103", mode: null }),
    refuse: null as unknown,
    revision: "rev" as string | null,
    after: null as RawCell[] | null,
    async writeCells(): Promise<never> {
      throw new Error("not used");
    },
    async fill(sheet: string, source: SheetRange, target: SheetRange, toggle: boolean, base: string) {
      t.fills.push({ sheet, source, target, toggle, base });
      if (t.refuse) {
        const e = t.refuse;
        t.refuse = null;
        throw e;
      }
      n += 1;
      const cell = { row: target.lastRow, col: target.lastCol, value: 103, style: 0 };
      return { fileVersion: `v${n}`, revisionId: t.revision, recalculated: 0, before: [{ ...cell, value: null }], after: t.after ?? [cell] };
    },
    async previewFill(sheet: string, source: SheetRange, target: SheetRange, toggle: boolean) {
      t.previews.push({ sheet, source, target, toggle });
      return t.preview(toggle);
    },
    async putCells(sheet: string, cells: RawCell[], base: string) {
      t.puts.push({ sheet, cells, base });
      n += 1;
      return { fileVersion: `v${n}`, revisionId: "rev_put" };
    },
    async revertOwnerEdit(id: string, base: string) {
      t.reverts.push({ id, base });
      n += 1;
      return { fileVersion: `v${n}`, revisionId: "rev_undo" };
    },
  };
  return t;
}

function setup(over: Partial<FillHandleOptions> = {}) {
  const transport = fakeTransport();
  const history = createEditHistory({ transport: transport as unknown as FillTransport & { writeCells: never }, fileVersion: () => "v1", sheetName: () => "KQKD", reload: () => {}, notify: () => {} });
  // 20 rows of 20 px, 6 columns of 64 px, headers 40 × 20: cell (r, c) starts at (40 + 64c, 20 + 20r).
  const geo = new SheetGeometry({ rows: new Axis(20, 20), cols: new Axis(6, 64), headerW: 40, headerH: 20 });
  const view = { width: 600, height: 300, scrollLeft: 0, scrollTop: 0 };
  let sel: CellRect = { firstRow: 1, lastRow: 1, firstCol: 1, lastCol: 1 };
  const flags = { canFill: true, ready: true };
  const selected: CellRect[] = [];
  const data = new Set<string>();
  const fill = createFillHandle({
    transport: transport as FillTransport,
    writer: history,
    geometry: () => geo,
    view: () => view,
    selection: () => sel,
    sheetName: () => "KQKD",
    canFill: () => flags.canFill,
    ready: () => flags.ready,
    pointAt: (e) => ({ x: e.clientX, y: e.clientY }),
    cellLoaded: async (r, c) => (data.has(`${r}:${c}`) ? ({ cell: { row: r, col: c, value: { kind: "number", value: 1 } }, style: DEFAULT_STYLE } as unknown as CellRef) : null),
    selectRect: (r) => selected.push(r),
    ...over,
  });
  const at = (row: number, col: number, mods: Partial<{ ctrlKey: boolean; altKey: boolean }> = {}) => ({ clientX: 40 + 64 * col + 10, clientY: 20 + 20 * row + 5, ctrlKey: false, altKey: false, ...mods });
  const press = (mods: Partial<{ button: number }> = {}) => {
    const e = { button: 0, clientX: 0, clientY: 0, ctrlKey: false, altKey: false, prevented: false, stopped: false, preventDefault: () => (e.prevented = true), stopPropagation: () => (e.stopped = true), ...mods };
    return e;
  };
  /** Presses the handle, moves to the cell and (unless `hold`) releases there. */
  async function drag(row: number, col: number, mods: Partial<{ ctrlKey: boolean; altKey: boolean }> = {}, hold = false) {
    expect(fill.pointerDown(press())).toBe(true);
    fill.pointerMove(at(row, col, mods));
    await settle();
    if (!hold) {
      fill.pointerUp(at(row, col, mods));
      await settle();
    }
  }
  return { fill, history, transport, geo, view, flags, selected, data, drag, at, press, select: (r: CellRect) => (sel = r) };
}

const settle = () => new Promise((r) => setTimeout(r, 0));
const label = (m: "series" | "copy") => (m === "series" ? "Series" : "Copy");

describe("fill handle", () => {
  it("fillTarget extends the source in the direction the pointer went furthest", () => {
    const src = { firstRow: 2, lastRow: 3, firstCol: 1, lastCol: 1 };
    expect(fillTarget(src, 6, 1)).toEqual({ ...src, lastRow: 6 });
    expect(fillTarget(src, 0, 1)).toEqual({ ...src, firstRow: 0 });
    expect(fillTarget(src, 3, 4)).toEqual({ ...src, lastCol: 4 });
    expect(fillTarget(src, 2, 0)).toEqual({ ...src, firstCol: 0 });
    expect(fillTarget(src, 5, 2)).toEqual({ ...src, lastRow: 5 });
    expect(fillTarget(src, 3, 1)).toBeNull();
  });

  it("sits on the selection's bottom-right corner", () => {
    const t = setup();
    const box = fillHandleBox(t.geo, t.view, range(1, 1, 1, 1), () => true)!;
    expect(box.width).toBe(FILL_HANDLE_PX);
    expect(box.left + 4.5).toBe(t.geo.headerW + t.geo.cols.offset(2));
    expect(box.top + 4.5).toBe(t.geo.headerH + t.geo.rows.offset(2));
  });

  it("no handle without a geometry, when filling is off, or with the corner out of view", () => {
    const t = setup();
    let asked = 0;
    expect(fillHandleBox(null, t.view, range(1, 1, 1, 1), () => (asked++, true))).toBeNull();
    expect(asked).toBe(0); // read only with a geometry
    expect(fillHandleBox(t.geo, t.view, range(1, 1, 1, 1), () => false)).toBeNull();
    expect(fillHandleBox(t.geo, { ...t.view, scrollTop: 400 }, range(1, 1, 1, 1), () => true)).toBeNull();
    expect(fillHandleBox(t.geo, { ...t.view, width: 100 }, range(1, 1, 1, 1), () => true)).toBeNull();
    // Whole columns (to row 1048576) and whole rows (to XFD) have no handle.
    expect(fillHandleBox(t.geo, t.view, range(0, 1_048_575, 1, 1), () => true)).toBeNull();
    expect(fillHandleBox(t.geo, t.view, range(1, 1, 0, 16_383), () => true)).toBeNull();
  });

  it("the redo of a fill sends its cells as the host gave them: a formula that was stored plain stays plain", async () => {
    const t = setup();
    t.transport.after = [{ row: 4, col: 1, value: null, formula: "$A$1:$A$9*2", style: 3, plain: true }];
    t.drag(4, 1);
    await settle();
    await t.history.undo();
    await t.history.redo();
    expect(t.transport.puts.at(-1)!.cells).toEqual(t.transport.after);
  });

  it("a drag down outlines the cells, shows the far value, and fills them with one undo step", async () => {
    const t = setup();
    await t.drag(4, 1, {}, true);
    expect(t.fill.dragging()).toBe(true);
    const target = t.fill.state().drag!.target;
    expect(target).toEqual(range(1, 4, 1, 1));
    expect(fillPreviewBoxes(t.geo, t.view, target).length).toBeGreaterThan(0);
    expect(t.fill.state().tip).toEqual({ text: "103", mode: null });
    expect(t.transport.previews[0]).toEqual({ sheet: "KQKD", source: range(1, 1, 1, 1), target: range(1, 4, 1, 1), toggle: false });
    t.fill.pointerUp(t.at(4, 1));
    await settle();
    expect(t.transport.fills).toEqual([{ sheet: "KQKD", source: range(1, 1, 1, 1), target: range(1, 4, 1, 1), toggle: false, base: "v1" }]);
    expect(t.fill.state()).toEqual({ drag: null, tip: null });
    expect(t.selected).toEqual([range(1, 4, 1, 1)]); // the filled range is selected
    expect(t.history.state().undoStack).toHaveLength(1);
    expect(t.history.state().undoStack[0].cells.map((c) => [c.row, c.col])).toEqual([
      [1, 1],
      [4, 1],
    ]);
    // Undo reverts the fill's revision (a blocked spill comes back too); redo writes the fill
    // again, and the next undo reverts that write's revision.
    await t.history.undo();
    expect(t.transport.reverts).toEqual([{ id: "rev", base: "v2" }]);
    expect(t.transport.puts).toEqual([]);
    await t.history.redo();
    expect(t.transport.puts).toEqual([{ sheet: "KQKD", cells: [{ row: 4, col: 1, value: 103, style: 0 }], base: "v3" }]);
    expect(t.history.state().undoStack).toHaveLength(1);
    await t.history.undo();
    expect(t.transport.reverts[1]).toEqual({ id: "rev_put", base: "v4" });
  });

  it("fills up, right and left, and Ctrl or ⌥ at the release toggles the series; back inside the source fills nothing", async () => {
    const t = setup();
    const cases: Array<[number, number, ReturnType<typeof range>, Partial<{ ctrlKey: boolean; altKey: boolean }>]> = [
      [0, 1, range(0, 2, 1, 1), {}],
      [2, 4, range(2, 2, 1, 4), { altKey: true }],
      [2, 0, range(2, 2, 0, 1), { ctrlKey: true }],
    ];
    for (const [row, col, target, mods] of cases) {
      t.select(range(2, 2, 1, 1));
      await t.drag(row, col, mods);
      const call = t.transport.fills[t.transport.fills.length - 1];
      expect(call.source).toEqual(range(2, 2, 1, 1));
      expect(call.target).toEqual(target);
      expect(call.toggle).toBe(!!(mods.altKey || mods.ctrlKey));
    }
    const before = t.transport.fills.length;
    await t.drag(2, 1);
    expect(t.transport.fills.length).toBe(before);
    expect(t.fill.state().tip).toBeNull();
  });

  it("⌥ pressed mid-drag without moving re-previews as toggled and names the mode; the release decides", async () => {
    const t = setup();
    t.transport.preview = async (toggle) => (toggle ? { text: "100", mode: "copy" } : { text: "103", mode: "series" });
    await t.drag(4, 1, {}, true);
    const tip = () => fillTipAt(fillPreviewBoxes(t.geo, t.view, t.fill.state().drag?.target), t.fill.state().tip, label)?.text;
    expect(tip()).toBe("103 · Series");
    t.fill.key({ key: "Alt", altKey: true, ctrlKey: false });
    await settle();
    expect(t.transport.previews[t.transport.previews.length - 1].toggle).toBe(true);
    expect(tip()).toBe("100 · Copy");
    // Let go before the release: the fill is not toggled.
    t.fill.key({ key: "Alt", altKey: false, ctrlKey: false });
    await settle();
    expect(tip()).toBe("103 · Series");
    t.fill.pointerUp(t.at(4, 1));
    await settle();
    expect(t.transport.fills[0].toggle).toBe(false);
    // Held at the release: toggled, even though the drag started without it.
    await t.drag(4, 1, {}, true);
    t.fill.pointerUp(t.at(4, 1, { altKey: true }));
    await settle();
    expect(t.transport.fills[1].toggle).toBe(true);
  });

  it("no mode label where toggling changes nothing; other keys and a repeated state change nothing; a blur lets go", async () => {
    const t = setup();
    await t.drag(4, 1, {}, true);
    const n = t.transport.previews.length;
    t.fill.key({ key: "Control", ctrlKey: true, altKey: false });
    await settle();
    expect(fillTipAt(fillPreviewBoxes(t.geo, t.view, t.fill.state().drag?.target), t.fill.state().tip, label)?.text).toBe("103");
    expect(t.fill.state().drag!.toggle).toBe(true);
    t.fill.key({ key: "Control", ctrlKey: true, altKey: false });
    t.fill.key({ key: "Shift", ctrlKey: false, altKey: false });
    expect(t.transport.previews.length).toBe(n + 1);
    t.fill.blur();
    expect(t.fill.state().drag!.toggle).toBe(false);
    t.fill.pointerUp(t.at(4, 1, { ctrlKey: true }));
    await settle();
    expect(t.transport.fills[0].toggle).toBe(true);
  });

  it("a key or a blur outside a drag changes nothing", () => {
    const t = setup();
    const seen: unknown[] = [];
    t.fill.onChange((s) => seen.push(s));
    t.fill.key({ key: "Alt", altKey: true, ctrlKey: false });
    t.fill.blur();
    expect(seen).toEqual([]);
  });

  it("the tooltip: the same target asks once; a late answer for an older target is dropped; a failed or empty preview shows none", async () => {
    const t = setup();
    const answers: Array<(p: SpreadsheetFillPreview) => void> = [];
    t.transport.preview = () => new Promise((r) => answers.push(r));
    t.fill.pointerDown(t.press());
    t.fill.pointerMove(t.at(4, 1));
    t.fill.pointerMove(t.at(4, 1));
    expect(t.transport.previews).toHaveLength(1);
    t.fill.pointerMove(t.at(5, 1));
    answers[1]({ text: "104", mode: null });
    await settle();
    answers[0]({ text: "103", mode: null });
    await settle();
    expect(t.fill.state().tip).toEqual({ text: "104", mode: null });
    t.transport.preview = async () => ({ text: null, mode: null });
    t.fill.pointerMove(t.at(6, 1));
    await settle();
    expect(t.fill.state().tip).toBeNull();
    t.transport.preview = async () => Promise.reject(new Error("gone"));
    t.fill.pointerMove(t.at(7, 1));
    await settle();
    expect(t.fill.state().tip).toBeNull();
    // An answer after the release shows nothing.
    t.transport.preview = () => new Promise((r) => answers.push(r));
    t.fill.pointerMove(t.at(8, 1));
    t.fill.cancel();
    answers[answers.length - 1]({ text: "x", mode: null });
    await settle();
    expect(t.fill.state()).toEqual({ drag: null, tip: null });
  });

  it("no preview without a file or a sheet", async () => {
    const t = setup();
    t.flags.ready = false;
    await t.drag(4, 1, {}, true);
    expect(t.transport.previews).toEqual([]);
    const u = setup({ sheetName: () => undefined });
    await u.drag(4, 1, {}, true);
    expect(u.transport.previews).toEqual([]);
    // Nor a fill.
    u.fill.pointerUp(u.at(4, 1));
    await settle();
    expect(u.transport.fills).toEqual([]);
  });

  it("a move past the view's edges clamps to the nearest cell; outside a drag a move does nothing", async () => {
    const t = setup();
    t.fill.pointerMove(t.at(4, 1));
    expect(t.fill.state().drag).toBeNull();
    t.fill.pointerDown(t.press());
    t.fill.pointerMove({ clientX: 100, clientY: 5000, ctrlKey: false, altKey: false });
    expect(t.fill.state().drag!.target).toEqual(range(1, 13, 1, 1)); // the last row in view
    t.fill.pointerMove({ clientX: 100, clientY: -50, ctrlKey: false, altKey: false });
    expect(t.fill.state().drag!.target).toEqual(range(0, 1, 1, 1));
  });

  it("a press only with the main button and while filling is on; it is consumed", () => {
    const t = setup();
    expect(t.fill.pointerDown(t.press({ button: 2 }))).toBe(false);
    t.flags.canFill = false;
    const e = t.press();
    expect(t.fill.pointerDown(e)).toBe(false);
    expect(e.prevented).toBe(false);
    t.flags.canFill = true;
    const ok = t.press();
    expect(t.fill.pointerDown(ok)).toBe(true);
    expect(ok.prevented && ok.stopped).toBe(true);
    expect(t.fill.state()).toEqual({ drag: { target: null, toggle: false }, tip: null });
    expect(setup({ geometry: () => null }).fill.pointerDown(t.press())).toBe(false);
  });

  it("a double-click fills down as far as the data beside the selection goes (left, else right)", async () => {
    const t = setup();
    for (let r = 2; r <= 6; r++) t.data.add(`${r}:0`);
    const e = { ctrlKey: false, altKey: false, prevented: false, preventDefault: () => (e.prevented = true), stopPropagation: () => {} };
    expect(await t.fill.doubleClick(e)).toBe(true);
    expect(e.prevented).toBe(true);
    expect(t.transport.fills[0].target).toEqual(range(1, 6, 1, 1));
    // Nothing on the left: the right column; ⌥ toggles.
    t.data.clear();
    for (let r = 2; r <= 3; r++) t.data.add(`${r}:2`);
    expect(await t.fill.doubleClick({ ...e, altKey: true })).toBe(true);
    expect(t.transport.fills[1]).toMatchObject({ target: range(1, 3, 1, 1), toggle: true });
    // No data beside: nothing.
    t.data.clear();
    expect(await t.fill.doubleClick(e)).toBe(false);
    expect(t.transport.fills).toHaveLength(2);
  });

  it("the double-click stops at the sheet's last row and does nothing while filling is off", async () => {
    const t = setup();
    for (let r = 2; r < 40; r++) t.data.add(`${r}:0`);
    const e = { ctrlKey: false, altKey: false, preventDefault: () => {}, stopPropagation: () => {} };
    t.flags.canFill = false;
    expect(await t.fill.doubleClick(e)).toBe(false);
    t.flags.canFill = true;
    expect(await t.fill.doubleClick(e)).toBe(true);
    expect(t.transport.fills[0].target).toEqual(range(1, 19, 1, 1));
  });

  it("fillDownEnd: Excel's rule (left wins over a longer right, the run must touch the source, ends before the first gap)", async () => {
    const cells = new Set<string>();
    const has = async (r: number, c: number) => cells.has(`${r}:${c}`);
    const src = range(1, 2, 2, 3); // C2:D3
    const put = (col: number, from: number, to: number) => {
      for (let r = from; r <= to; r++) cells.add(`${r}:${col}`);
    };
    put(1, 0, 7); // left (B1:B8), with a gap after row 8
    put(1, 9, 12);
    put(4, 0, 20); // right (E1:E21) is longer
    expect(await fillDownEnd(src, 6, 100, has)).toBe(7);
    // The left run stops at the source: the left column does not continue, the right one does.
    cells.clear();
    put(1, 0, 2);
    put(4, 3, 5);
    expect(await fillDownEnd(src, 6, 100, has)).toBe(5);
    // Data further down the left column, not touching the source, is not a region beside it.
    cells.clear();
    put(1, 5, 9);
    expect(await fillDownEnd(src, 6, 100, has)).toBe(-1);
    // Column A source: no left column; the last column: no right column.
    cells.clear();
    put(1, 1, 4);
    expect(await fillDownEnd(range(0, 0, 0, 0), 6, 100, has)).toBe(4);
    expect(await fillDownEnd(range(0, 0, 2, 2), 2, 100, has)).toBe(4);
    // The used range bounds the run; a source at its last row has nothing below.
    expect(await fillDownEnd(range(0, 0, 0, 0), 6, 3, has)).toBe(3);
    expect(await fillDownEnd(range(3, 3, 0, 0), 6, 3, has)).toBe(-1);
  });

  it("the double-click scans to the used range, with no fixed row cap", async () => {
    const rows = 130_000;
    const data = new Set<number>();
    for (let r = 2; r < 120_500; r++) data.add(r);
    const t = setup({
      geometry: () => new SheetGeometry({ rows: new Axis(rows, 20), cols: new Axis(6, 64), headerW: 40, headerH: 20 }),
      cellLoaded: async (r, c) => (c === 0 && data.has(r) ? ({ cell: { row: r, col: c, value: { kind: "number", value: 1 } }, style: DEFAULT_STYLE } as unknown as CellRef) : null),
    });
    const e = { ctrlKey: false, altKey: false, preventDefault: () => {}, stopPropagation: () => {} };
    expect(await t.fill.doubleClick(e)).toBe(true);
    expect(t.transport.fills[0].target).toEqual(range(1, 120_499, 1, 1));
    // The host's used range stops it earlier.
    const u = setup({ lastUsedRow: () => 4 });
    for (let r = 2; r <= 10; r++) u.data.add(`${r}:0`);
    expect(await u.fill.doubleClick(e)).toBe(true);
    expect(u.transport.fills[0].target).toEqual(range(1, 4, 1, 1));
  });

  it("inside a table the double-click stops at the table's last data row", async () => {
    // Table on A1:C7: header row 0, data 1–5, totals row 6; data beside it down to row 15.
    const table = { name: "T", range: { firstRow: 0, firstCol: 0, lastRow: 6, lastCol: 2 }, headerRows: 1, totalsRows: 1 };
    const t = setup({ tables: () => [table] });
    for (let r = 2; r <= 15; r++) t.data.add(`${r}:0`);
    const e = { ctrlKey: false, altKey: false, preventDefault: () => {}, stopPropagation: () => {} };
    expect(await t.fill.doubleClick(e)).toBe(true);
    expect(t.transport.fills[0].target).toEqual(range(1, 5, 1, 1));
    expect(fillTableBound([table], range(1, 1, 1, 1), 99)).toBe(5);
    // Outside the table, or a source leaving it: the used range only.
    expect(fillTableBound([table], range(8, 8, 1, 1), 99)).toBe(99);
    expect(fillTableBound([table], range(1, 1, 1, 4), 99)).toBe(99);
    expect(fillTableBound(null, range(1, 1, 1, 1), 99)).toBe(99);
  });

  it("a refused fill selects nothing and records no step; one that wrote nothing selects without a step", async () => {
    const t = setup();
    t.transport.refuse = { kind: "busy", message: "busy" };
    expect(await t.fill.fill(range(1, 1, 1, 1), range(1, 4, 1, 1), false)).toBe(false);
    expect(t.selected).toEqual([]);
    t.history.clearHistory();
    const u = setup();
    u.transport.after = [];
    expect(await u.fill.fill(range(1, 1, 1, 1), range(1, 4, 1, 1), false)).toBe(true);
    expect(u.selected).toEqual([range(1, 4, 1, 1)]);
    expect(u.history.state().undoStack).toHaveLength(0);
    u.flags.canFill = false;
    expect(await u.fill.fill(range(1, 1, 1, 1), range(1, 4, 1, 1), false)).toBe(false);
    expect(u.transport.fills).toHaveLength(1);
  });

  it("without a revision, undo writes the old cells back", async () => {
    const t = setup();
    t.transport.revision = null;
    await t.fill.fill(range(1, 1, 1, 1), range(1, 4, 1, 1), false);
    await t.history.undo();
    expect(t.transport.reverts).toEqual([]);
    expect(t.transport.puts).toEqual([{ sheet: "KQKD", cells: [{ row: 4, col: 1, value: null, style: 0 }], base: "v2" }]);
    // The put's revision is reverted by the next undo after a redo.
    await t.history.redo();
    await t.history.undo();
    expect(t.transport.reverts).toEqual([{ id: "rev_put", base: "v4" }]);
  });

  it("fillTipAt goes past the outline's far corner", () => {
    const boxes = [
      { left: 10, top: 10, width: 50, height: 20 },
      { left: 70, top: 0, width: 10, height: 60 },
    ];
    expect(fillTipAt(boxes, { text: "5", mode: "series" }, label)).toEqual({ left: 84, top: 62, text: "5 · Series" });
    expect(fillTipAt(boxes, null, label)).toBeNull();
    expect(fillTipAt([], { text: "5", mode: null }, label)).toBeNull();
    expect(fillPreviewBoxes(null, { width: 1, height: 1, scrollLeft: 0, scrollTop: 0 }, range(0, 0, 0, 0))).toEqual([]);
  });
});
