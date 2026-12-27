// The headless resize flow over a fake file and a real edit history: the cursor over a header
// boundary, the drag's guide and label, the release's write painted before it lands, whole
// columns, AutoFit, hidden columns, the jitter slop, read-only grids, coalesced writes and their
// undo steps, the undo fallback, automatic rows and the replay hook.
import { describe, expect, it } from "vitest";
import { Axis } from "../grid/axis.js";
import { DEFAULT_STYLE, type CellRef } from "../grid/cellSource.js";
import { SheetGeometry, type CellRect } from "../grid/geometry.js";
import { createEditHistory } from "./editHistory.js";
import type { ResizeTransport, SpreadsheetColSize, SpreadsheetDefaultSize, SpreadsheetRowSize } from "./editTransport.js";
import { storedColWidth } from "./resize.js";
import { SHEET_COLS, SHEET_ROWS } from "./structureEdit.js";
import { createResizeFlow, resizeGuide, type ResizeFlowOptions, type ResizePointer } from "./resizeFlow.js";

const tick = async (n = 6) => {
  for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
};

/** A fake file: widths and heights written land in it; every write bumps the version. */
function fakeFile() {
  let version = 1;
  const f = {
    cols: new Map<number, number>(),
    rows: new Map<number, number | null>(),
    snapshots: {} as Record<string, { cols: Map<number, number>; rows: Map<number, number | null> }>,
    resizes: [] as Array<{ sheet: string; cols: SpreadsheetColSize[]; rows: SpreadsheetRowSize[]; base: string }>,
    reverts: [] as Array<{ id: string; base: string }>,
    hold: null as null | Promise<void>,
    refuse: null as unknown,
    revertRefuse: null as unknown,
    revision: true,
    version: () => `v${version}`,
    async writeCells(): Promise<never> {
      throw new Error("not used");
    },
    async resize(sheet: string, cols: SpreadsheetColSize[], rows: SpreadsheetRowSize[], base: string) {
      f.resizes.push({ sheet, cols, rows, base });
      if (f.hold) await f.hold;
      if (f.refuse) {
        const e = f.refuse;
        f.refuse = null;
        throw e;
      }
      if (base !== `v${version}`) throw { kind: "conflict", message: "changed", currentVersion: `v${version}` };
      f.snapshots[`rev${version}`] = { cols: new Map(f.cols), rows: new Map(f.rows) };
      version++;
      const out = {
        fileVersion: `v${version}`,
        revisionId: f.revision ? `rev${version - 1}` : null,
        cols: cols.map((c) => ({ ...c, previous: f.cols.get(c.col) ?? 9.140625 })),
        rows: rows.map((r) => ({ ...r, previous: f.rows.get(r.row) ?? null, shown: r.height ?? 15 })),
      };
      for (const c of cols) f.cols.set(c.col, c.width);
      for (const r of rows) f.rows.set(r.row, r.height);
      return out;
    },
    async revertOwnerEdit(id: string, base: string) {
      f.reverts.push({ id, base });
      if (f.revertRefuse) {
        const e = f.revertRefuse;
        f.revertRefuse = null;
        throw e;
      }
      if (base !== `v${version}`) throw { kind: "conflict", message: "changed", currentVersion: `v${version}` };
      ({ cols: f.cols, rows: f.rows } = f.snapshots[id]);
      version++;
      return { fileVersion: `v${version}`, revisionId: `undo${version}` };
    },
  };
  return f;
}

/** A pointer event that records whether it was consumed. */
function ev(clientX: number, clientY: number, button = 0) {
  const e = { button, clientX, clientY, prevented: false, stopped: false, preventDefault: () => (e.prevented = true), stopPropagation: () => (e.stopped = true) };
  return e as ResizePointer & { prevented: boolean; stopped: boolean };
}

const label = (axis: "col" | "row", size: string, px: number) => `${axis === "col" ? "Width" : "Height"}: ${size} (${px} pixels)`;

/**
 * Columns 64 px, rows 20 px, headers 40 × 20; `lastRow` 9, `lastCol` 4. A: 40–104, B: 104–168…
 * Cells: A2 "Doanh thu" (9 × 7 px), B2 "1.200".
 */
function setup(o: { colRuns?: Array<{ first: number; last: number; size: number }>; rowRuns?: Array<{ first: number; last: number; size: number }>; over?: Partial<ResizeFlowOptions> } = {}) {
  const file = fakeFile();
  const notices: string[] = [];
  const history = createEditHistory({ transport: file, fileVersion: () => "v1", sheetName: () => "KQKD", reload: () => {}, notify: (k) => notices.push(k) });
  const geo = new SheetGeometry({ rows: new Axis(40, 20, o.rowRuns ?? []), cols: new Axis(10, 64, o.colRuns ?? []), headerW: 40, headerH: 20, lastRow: 9, lastCol: 4 });
  const view = { width: 600, height: 300, scrollLeft: 0, scrollTop: 0 };
  const cells = new Map<string, CellRef>([
    ["1:0", { cell: { text: "Doanh thu", formula: null } as CellRef["cell"], style: DEFAULT_STYLE }],
    ["1:1", { cell: { text: "1.200", formula: null } as CellRef["cell"], style: DEFAULT_STYLE }],
  ]);
  const loaded = new Set<number>();
  const g = {
    sel: null as CellRect | null,
    canResize: true,
    sheet: "KQKD" as string | undefined,
    cursor: "",
    cursorSets: 0,
    previews: [] as Array<{ cols: Map<number, number>; rows: Map<number, number>; state: "shown" | "settled" | "dropped"; version?: string }>,
    loads: 0,
  };
  const flow = createResizeFlow({
    transport: file as ResizeTransport,
    writer: history,
    geometry: () => geo,
    view: () => view,
    sheetName: () => g.sheet,
    selection: () => g.sel,
    showFormulas: () => false,
    canResize: () => g.canResize,
    saving: () => history.state().saving,
    pointAt: (e) => ({ x: e.clientX, y: e.clientY }),
    grid: {
      previewSizes: (cols, rows) => {
        const p = { cols, rows, state: "shown" as "shown" | "settled" | "dropped", version: undefined as string | undefined };
        g.previews.push(p);
        return { settle: (v) => ((p.state = "settled"), (p.version = v)), drop: () => (p.state = "dropped") };
      },
      textWidth: (_s, t) => [...t].length * 7,
      cellAt: (r, c) => cells.get(`${r}:${c}`) ?? null,
      isLoaded: (r) => loaded.has(Math.floor(r / 32)),
      cellLoaded: async (r, c) => {
        g.loads++;
        loaded.add(Math.floor(r / 32));
        return cells.get(`${r}:${c}`) ?? null;
      },
    },
    label,
    setCursor: (c) => {
      g.cursorSets++;
      g.cursor = c;
    },
    ...o.over,
  });
  /** Press, move and release (the host forwards the window's moves while the press returned true). */
  const drag = async (x0: number, y0: number, x1: number, y1: number) => {
    const down = ev(x0, y0);
    const grabbed = flow.pointerDown(down);
    flow.pointerMove({ clientX: x1, clientY: y1 });
    const guide = flow.guide();
    flow.pointerUp();
    await tick();
    return { down, grabbed, guide };
  };
  return { file, history, notices, geo, flow, g, drag };
}

describe("resize flow: cursor and drag", () => {
  it("over a header boundary the cursor is col-resize / row-resize, elsewhere the default", () => {
    const { flow, g } = setup();
    flow.hover({ clientX: 103, clientY: 10 });
    expect(g.cursor).toBe("col-resize");
    flow.hover({ clientX: 74, clientY: 10 });
    expect(g.cursor).toBe("");
    flow.hover({ clientX: 10, clientY: 41 });
    expect(g.cursor).toBe("row-resize");
    flow.hover({ clientX: 104, clientY: 50 });
    expect(g.cursor).toBe("");
    flow.hover({ clientX: 103, clientY: 10 });
    flow.leave();
    expect(g.cursor).toBe("");
  });

  it("a drag shows the guide and Excel's label, the release writes the width and paints it before the write lands", async () => {
    const { flow, g, file, history } = setup();
    const down = ev(104, 10);
    expect(flow.pointerDown(down)).toBe(true);
    expect([down.prevented, down.stopped, g.cursor]).toEqual([true, true, "col-resize"]);
    flow.pointerMove({ clientX: 154, clientY: 40 });
    expect(flow.guide()).toEqual({ axis: "col", pos: 154, label: "Width: 15.57 (114 pixels)" });
    expect(flow.state().drag).toMatchObject({ size: 114, moved: true });
    // The leave of a drag keeps its cursor; hovering during it changes nothing.
    flow.leave();
    flow.hover({ clientX: 300, clientY: 100 });
    expect(g.cursor).toBe("col-resize");
    expect(file.resizes).toHaveLength(0);
    flow.pointerUp();
    expect(flow.state().drag).toBeNull();
    expect(flow.guide()).toBeNull();
    // Painted at once, before the write returns.
    expect(g.previews[0].cols).toEqual(new Map([[0, storedColWidth(114)]]));
    await tick();
    expect(file.resizes[0]).toEqual({ sheet: "KQKD", cols: [{ col: 0, width: storedColWidth(114) }], rows: [], base: "v1" });
    expect(g.previews[0]).toMatchObject({ state: "settled", version: "v2" });
    expect(history.state().undoStack).toHaveLength(1);
    expect(history.state().undoStack[0].resize).toEqual({ cols: [{ col: 0, before: 9.140625, after: storedColWidth(114) }], rows: [] });

    // Undo reverts the write's revision (painting the old width); redo writes the width again.
    await history.undo();
    expect(file.reverts).toEqual([{ id: "rev1", base: "v2" }]);
    expect(file.resizes).toHaveLength(1);
    expect(g.previews[1].cols).toEqual(new Map([[0, 9.140625]]));
    expect(file.cols.get(0)).toBeUndefined();
    await history.redo();
    await tick();
    expect(file.resizes[1]).toMatchObject({ cols: [{ col: 0, width: storedColWidth(114) }], base: "v3" });
    // Redo's write has a new revision: undo again reverts that one.
    await history.undo();
    expect(file.reverts[1]).toEqual({ id: "rev3", base: "v4" });
  });

  it("a click on a boundary without a drag writes nothing; a row drag writes points", async () => {
    const { flow, file, drag, g } = setup();
    expect(flow.pointerDown(ev(104, 10))).toBe(true);
    flow.pointerUp();
    await tick();
    expect(file.resizes).toHaveLength(0);
    const r = await drag(10, 40, 10, 60);
    expect(r.guide?.label).toBe("Height: 30.00 (40 pixels)");
    expect(file.resizes[0]).toMatchObject({ cols: [], rows: [{ row: 0, height: 30 }] });
    expect(g.previews[0].rows).toEqual(new Map([[0, 30]]));
  });

  it("a pixel of jitter writes nothing; past the slop it follows every pixel", async () => {
    const { flow, file, drag } = setup();
    const r = await drag(104, 10, 105, 10);
    expect(r.guide?.pos).toBe(104);
    expect(file.resizes).toHaveLength(0);
    flow.pointerDown(ev(104, 10));
    flow.pointerMove({ clientX: 106, clientY: 10 });
    flow.pointerMove({ clientX: 105, clientY: 10 });
    expect(flow.state().drag).toMatchObject({ size: 65, moved: true });
    // Back to the old size: moved, but nothing to write.
    flow.pointerMove({ clientX: 104, clientY: 10 });
    flow.pointerUp();
    await tick();
    expect(file.resizes).toHaveLength(0);
  });

  it("only the main button grabs; a press off a boundary is the grid's", () => {
    const { flow } = setup();
    const right = ev(104, 10, 2);
    expect(flow.pointerDown(right)).toBe(false);
    expect(right.prevented).toBe(false);
    const cell = ev(200, 100);
    expect(flow.pointerDown(cell)).toBe(false);
    expect(cell.prevented).toBe(false);
  });
});

describe("resize flow: what a resize applies to", () => {
  it("with whole columns selected, dragging one of them sizes them all; dragging to 0 hides", async () => {
    const { file, drag, g } = setup();
    g.sel = { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 1, lastCol: 3 };
    // C's right edge (232) dragged to 30 px.
    await drag(232, 10, 198, 10);
    const w30 = storedColWidth(30);
    expect(file.resizes[0].cols).toEqual([1, 2, 3].map((col) => ({ col, width: w30 })));
    // A column outside the selection: only itself, and 0 hides it.
    await drag(360, 10, 100, 10);
    expect(file.resizes[1]).toMatchObject({ cols: [{ col: 4, width: 0 }], base: "v2" });
  });

  it("a double-click fits the column to its widest text, the row to its content; an empty column at the default width is left as it is", async () => {
    const { flow, file, g } = setup();
    const e = ev(104, 10);
    flow.doubleClick(e);
    expect([e.prevented, e.stopped]).toEqual([true, true]);
    await tick();
    // "Doanh thu": 9 × 7 px + 5 px of padding and gridline = 68 px; the tiles were loaded first.
    expect(file.resizes[0].cols).toEqual([{ col: 0, width: storedColWidth(68) }]);
    expect(g.loads).toBe(1);
    flow.doubleClick(ev(10, 40));
    await tick();
    expect(file.resizes[1]).toMatchObject({ cols: [], rows: [{ row: 0, height: null }] });
    // An automatic row: its shown height is painted once the write returns.
    expect(g.previews.at(-1)).toMatchObject({ rows: new Map([[0, 15]]), state: "settled", version: "v3" });
    flow.doubleClick(ev(296, 10));
    await tick();
    expect(file.resizes).toHaveLength(2);
    // Off a boundary a double-click is the grid's.
    const off = ev(200, 100);
    flow.doubleClick(off);
    expect(off.prevented).toBe(false);
  });

  it("AutoFit of an empty column, hidden or widened, sets the sheet's default width (Excel)", async () => {
    // Column E (index 4) is widened to 150 px and has no text.
    const { flow, file, g, geo } = setup({ colRuns: [{ first: 4, last: 4, size: 150 }] });
    const right = geo.headerW + geo.cols.offset(5);
    flow.doubleClick(ev(right, 10));
    await tick();
    expect(file.resizes[0].cols).toEqual([{ col: 4, width: storedColWidth(64) }]);
    // In a whole-column selection, the empty widened one goes to the default with the others fitted.
    g.sel = { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 3, lastCol: 4 };
    flow.doubleClick(ev(right, 10));
    await tick();
    expect(file.resizes[1].cols).toEqual([{ col: 4, width: storedColWidth(64) }]);
  });

  it("with whole columns (rows) selected, a double-click on one of their boundaries fits every one of them in one write", async () => {
    const { flow, file, history, g } = setup();
    g.sel = { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 0, lastCol: 1 };
    flow.doubleClick(ev(104, 10));
    await tick();
    expect(file.resizes).toHaveLength(1);
    expect(file.resizes[0].cols.map((c) => c.col)).toEqual([0, 1]);
    expect(history.state().undoStack).toHaveLength(1);
    g.sel = { firstRow: 1, lastRow: 2, firstCol: 0, lastCol: SHEET_COLS - 1 };
    flow.doubleClick(ev(10, 80));
    await tick();
    expect(file.resizes[1].rows).toEqual([
      { row: 1, height: null },
      { row: 2, height: null },
    ]);
  });

  it("with row 1 hidden, a header-selected group of columns still fits as a whole", async () => {
    const { flow, file, g } = setup({ rowRuns: [{ first: 0, last: 0, size: 0 }] });
    g.sel = { firstRow: 1, lastRow: SHEET_ROWS - 1, firstCol: 0, lastCol: 1 };
    flow.doubleClick(ev(104, 10));
    await tick();
    expect(file.resizes[0].cols.map((c) => c.col)).toEqual([0, 1]);
  });

  it("a hidden column is grabbed on the double divider: a drag shows it at the dragged width, a double-click at the default width", async () => {
    const { flow, file, history, g, drag } = setup({ colRuns: [{ first: 2, last: 2, size: 0 }] });
    flow.hover({ clientX: 167, clientY: 10 });
    expect(g.cursor).toBe("col-resize");
    await drag(167, 10, 248, 10);
    expect(file.resizes[0].cols).toEqual([{ col: 2, width: storedColWidth(80) }]);
    await history.undo();
    flow.doubleClick(ev(170, 10));
    await tick();
    expect(file.resizes[1].cols).toEqual([{ col: 2, width: storedColWidth(64) }]);
  });
});

describe("resize flow: read-only, refusals and other sheets", () => {
  it("while the owner may not write: no cursor, no grab, no write", async () => {
    const { flow, file, g } = setup();
    g.canResize = false;
    flow.hover({ clientX: 104, clientY: 10 });
    expect(g.cursor).toBe("");
    expect(flow.pointerDown(ev(104, 10))).toBe(false);
    flow.doubleClick(ev(104, 10));
    expect(await flow.resizeTo({ axis: "col", index: 0, start: 40, size: 64 }, 100)).toBe(false);
    await tick();
    expect(file.resizes).toHaveLength(0);
    expect(g.previews).toHaveLength(0);
  });

  it("disable() mid-drag ends it and clears the cursor; cancel() ends it quietly", async () => {
    const { flow, file, g } = setup();
    flow.pointerDown(ev(104, 10));
    flow.pointerMove({ clientX: 150, clientY: 10 });
    flow.disable();
    expect(flow.state().drag).toBeNull();
    expect(g.cursor).toBe("");
    flow.pointerUp();
    flow.pointerDown(ev(104, 10));
    flow.pointerMove({ clientX: 150, clientY: 10 });
    const sets = g.cursorSets;
    flow.cancel();
    expect(flow.state().drag).toBeNull();
    expect(g.cursorSets).toBe(sets);
    await tick();
    expect(file.resizes).toHaveLength(0);
  });

  it("a refused write drops the painted sizes and records no step", async () => {
    const { file, history, notices, g, drag } = setup();
    file.refuse = { kind: "invalid", message: "nope" };
    await drag(104, 10, 150, 10);
    expect(g.previews[0].state).toBe("dropped");
    expect(history.state().undoStack).toHaveLength(0);
    expect(notices).toContain("canvas_edit_failed");
  });

  it("AutoFit finds the widest text of a column the grid does not keep whole", async () => {
    const long = "a much longer text than the others";
    const geo = new SheetGeometry({ rows: new Axis(1000, 20, []), cols: new Axis(10, 64, []), headerW: 40, headerH: 20, lastRow: 899, lastCol: 0 });
    // One block of 200 rows at a time.
    let block = -1;
    const cellAt = (r: number): CellRef | null => (Math.floor(r / 200) === block ? { cell: { text: r === 150 ? long : "x", formula: null } as CellRef["cell"], style: DEFAULT_STYLE } : null);
    const fit = async (keepsAll: boolean) => {
      const { flow, file } = setup({
        over: {
          geometry: () => geo,
          grid: {
            previewSizes: () => ({ settle() {}, drop() {} }),
            textWidth: (_s, t) => t.length * 7,
            isLoaded: (r) => keepsAll || Math.floor(r / 200) === block,
            cellLoaded: async (r) => ((block = Math.floor(r / 200)), cellAt(r)),
            cellAt: (r) => (keepsAll ? { cell: { text: r === 150 ? long : "x", formula: null } as CellRef["cell"], style: DEFAULT_STYLE } : cellAt(r)),
          },
        },
      });
      expect(await flow.autofit({ axis: "col", index: 0, start: 40, size: 64 })).toBe(true);
      return file.resizes[0].cols;
    };
    expect(await fit(false)).toEqual(await fit(true));
  });

  it("no sheet: nothing written; another sheet's replay is not painted", async () => {
    const { flow, file, g } = setup();
    g.sheet = undefined;
    expect(await flow.resizeTo({ axis: "col", index: 0, start: 40, size: 64 }, 100)).toBe(false);
    expect(await flow.autofit({ axis: "col", index: 0, start: 40, size: 64 })).toBe(false);
    g.sheet = "KQKD";
    expect(await flow.replay("Other", { cols: [{ col: 0, before: 9.140625, after: 20 }], rows: [{ row: 3, before: null, after: 30 }] }, "after")).toBe(true);
    expect(file.resizes[0]).toEqual({ sheet: "Other", cols: [{ col: 0, width: 20 }], rows: [{ row: 3, height: 30 }], base: "v1" });
    expect(g.previews).toHaveLength(0);
  });

  it("replay writes one side without recording a step (the history's replayResize)", async () => {
    const { flow, file, history, g } = setup();
    const step = { cols: [{ col: 1, before: 9.140625, after: 20 }], rows: [{ row: 2, before: null, after: 30 }] };
    expect(await flow.replay("KQKD", step, "before")).toBe(true);
    expect(file.resizes[0]).toMatchObject({ cols: [{ col: 1, width: 9.140625 }], rows: [{ row: 2, height: null }] });
    // Only the fixed sizes are painted; the automatic row comes from the write's answer.
    expect(g.previews[0]).toMatchObject({ cols: new Map([[1, 9.140625]]), rows: new Map() });
    expect(history.state().undoStack).toHaveLength(0);
  });
});

describe("resize flow: coalesced writes and undo", () => {
  it("resizes made while a write is in flight are painted at once and join the next write: one undo step per write", async () => {
    const { file, history, notices, g, drag } = setup();
    let release: () => void = () => {};
    file.hold = new Promise((r) => (release = r));
    await drag(104, 10, 140, 10);
    expect(file.resizes).toHaveLength(1);
    file.hold = null;
    // B and C while A is written: painted, not sent yet, not refused (this fake geometry does not
    // take the painted sizes, so B and C keep their old edges).
    await drag(168, 10, 188, 10);
    await drag(232, 10, 242, 10);
    expect(g.previews.map((p) => [...p.cols])).toEqual([[[0, storedColWidth(100)]], [[1, storedColWidth(84)]], [[2, storedColWidth(74)]]]);
    expect(file.resizes).toHaveLength(1);
    release();
    await tick(12);
    expect(file.resizes).toHaveLength(2);
    expect(file.resizes[1]).toMatchObject({
      cols: [
        { col: 1, width: storedColWidth(84) },
        { col: 2, width: storedColWidth(74) },
      ],
      base: "v2",
    });
    expect(g.previews.map((p) => p.state)).toEqual(["settled", "settled", "settled"]);
    expect(notices).not.toContain("canvas_edit_busy_notice");
    expect(history.state().undoStack).toHaveLength(2);
    await history.undo();
    expect(file.reverts.at(-1)).toEqual({ id: "rev2", base: "v3" });
    await history.undo();
    expect(file.reverts.at(-1)).toEqual({ id: "rev1", base: "v4" });
  });

  it("a resize waits for another write of the file (whenIdle) and is then sent on its version", async () => {
    let saving = true;
    let idle: () => void = () => {};
    const { file, flow, drag } = setup({ over: { saving: () => saving, whenIdle: () => new Promise<void>((r) => (idle = r)) } });
    expect(flow.pending()).toBe(false);
    await drag(104, 10, 150, 10);
    expect(file.resizes).toHaveLength(0);
    expect(flow.pending()).toBe(true);
    saving = false;
    idle();
    await tick();
    expect(file.resizes).toHaveLength(1);
    expect(flow.pending()).toBe(false);
  });

  it("without whenIdle the flow checks saving() on a timer", async () => {
    let saving = true;
    const timers: Array<() => void> = [];
    const { file, drag } = setup({ over: { saving: () => saving, setTimer: (fn) => timers.push(fn) } });
    await drag(104, 10, 150, 10);
    expect(timers).toHaveLength(1);
    timers.shift()!();
    expect(timers).toHaveLength(1);
    saving = false;
    timers.shift()!();
    await tick();
    expect(file.resizes).toHaveLength(1);
  });

  it("undo after a later write of ours (no matching snapshot) writes the old sizes instead", async () => {
    const { file, history, drag } = setup();
    await drag(104, 10, 150, 10);
    // The revert is refused as a conflict on our own version: the old width is written instead.
    file.revertRefuse = { kind: "conflict", message: "later edit", currentVersion: "v2" };
    await history.undo();
    expect(file.resizes[1]).toMatchObject({ cols: [{ col: 0, width: 9.140625 }], base: "v2" });
    expect(history.state().redoStack).toHaveLength(1);
  });

  it("an outside conflict on undo is the history's: it clears", async () => {
    const { file, history, notices, drag } = setup();
    await drag(104, 10, 150, 10);
    file.revertRefuse = { kind: "conflict", message: "changed", currentVersion: "v9" };
    await history.undo();
    expect(file.resizes).toHaveLength(1);
    expect(notices).toContain("canvas_edit_conflict");
    expect(history.state().undoStack).toHaveLength(0);
  });

  it("without a revision undo writes the old sizes and redo the new ones", async () => {
    const { file, history, drag } = setup();
    file.revision = false;
    await drag(10, 40, 10, 70);
    await history.undo();
    await tick();
    expect(file.reverts).toHaveLength(0);
    expect(file.resizes[1].rows).toEqual([{ row: 0, height: null }]);
    await history.redo();
    await tick();
    expect(file.resizes[2].rows).toEqual([{ row: 0, height: 37.5 }]);
  });
});

describe("resizeGuide", () => {
  it("words the size with the host's label and the mdw of the sheet", () => {
    const b = { axis: "col" as const, index: 0, start: 40, size: 64 };
    expect(resizeGuide(null, 7, label)).toBeNull();
    expect(resizeGuide({ b, size: 64, moved: false }, 7, label)).toEqual({ axis: "col", pos: 104, label: "Width: 8.43 (64 pixels)" });
    expect(resizeGuide({ b, size: 72, moved: true }, 8, label)?.label).toBe("Width: 8.38 (72 pixels)");
    expect(resizeGuide({ b: { ...b, axis: "row", start: 20, size: 20 }, size: 0, moved: true }, 7, label)).toEqual({ axis: "row", pos: 20, label: "Height: 0.00 (0 pixels)" });
  });
});

describe("resize flow: the whole sheet sets the default size", () => {
  /** `setup` with a `resizeDefault` that records its calls and bumps the file's version. */
  function withDefault() {
    const calls: Array<{ sheet: string; size: SpreadsheetDefaultSize; base: string }> = [];
    let t: ReturnType<typeof setup> | null = null;
    t = setup({
      over: {
        transport: {
          resize: (...a: Parameters<ResizeTransport["resize"]>) => t!.file.resize(...a),
          revertOwnerEdit: (id: string, base: string) => t!.file.revertOwnerEdit(id, base),
          resizeDefault: async (sheet, size, base) => {
            calls.push({ sheet, size, base });
            // Through the fake file's version bump, with no sizes of its own.
            const r = await t!.file.resize(sheet, [], [], base);
            return { fileVersion: r.fileVersion, revisionId: r.revisionId };
          },
        },
      },
    });
    return { ...t, calls };
  }

  it("a column border drag on the whole sheet writes the default width once, as one undo step", async () => {
    const { drag, g, calls, file, history } = withDefault();
    g.sel = { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 0, lastCol: SHEET_COLS - 1 };
    await drag(104, 10, 154, 10);
    expect(calls).toEqual([{ sheet: "KQKD", size: { colWidth: storedColWidth(114) }, base: "v1" }]);
    // No per-column write.
    expect(file.resizes.every((r) => r.cols.length === 0 && r.rows.length === 0)).toBe(true);
    await history.undo();
    expect(file.reverts).toEqual([{ id: "rev1", base: "v2" }]);
    await history.redo();
    expect(calls.length).toBe(2);
  });

  it("a row border drag on the whole sheet writes the default height", async () => {
    const { drag, g, calls } = withDefault();
    g.sel = { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 0, lastCol: SHEET_COLS - 1 };
    // Row 1's bottom border at y 40, dragged to 70: 50 px = 37.5 pt.
    await drag(10, 40, 10, 70);
    expect(calls).toEqual([{ sheet: "KQKD", size: { rowHeight: 37.5 }, base: "v1" }]);
  });

  it("without resizeDefault, or without the whole sheet, the old writes stay", async () => {
    const { drag, g, file } = setup();
    g.sel = { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 0, lastCol: SHEET_COLS - 1 };
    await drag(10, 40, 10, 70);
    expect(file.resizes.map((r) => r.rows)).toEqual([[{ row: 0, height: 37.5 }]]);
    const d = withDefault();
    d.g.sel = { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 1, lastCol: 3 };
    // Column D's right border (D: 232–296).
    await d.drag(296, 10, 346, 10);
    expect(d.calls).toEqual([]);
    expect(d.file.resizes.map((r) => r.cols.map((c) => c.col))).toEqual([[1, 2, 3]]);
  });
});
