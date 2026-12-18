// Point mode over a fake host: a session (draft, mode, edited cell), a caret, a 20 x 6 grid with
// 40 px row headers, 20 px column headers, 64 px columns and 20 px rows, and two sheets. Clicks,
// drags, arrows, F4, the add gesture per platform, sheet switches and the coloured boxes.
import { describe, expect, it, vi } from "vitest";
import { Axis } from "../grid/axis.js";
import { SheetGeometry, type CellRect, type Merge } from "../grid/geometry.js";
import { createCellEditor, EDIT_SESSION_ATTR, type CellEditorKey, type EditorMode } from "./cellEditor.js";
import { createEditHistory } from "./editHistory.js";
import { findRefs, REF_COLORS } from "./formulaRefs.js";
import {
  argSeparator,
  createFormulaPoint,
  formulaSessionOf,
  isFormulaDraft,
  isOffSheet,
  refBoxes,
  type FormulaPoint,
  type FormulaSession,
  type PointGeometry,
  type PointPointer,
} from "./formulaPoint.js";

type Cell = { row: number; col: number };

function harness(o: { mac?: boolean; merges?: Merge[]; geometry?: boolean } = {}) {
  const geo = new SheetGeometry({ rows: new Axis(20, 20), cols: new Axis(6, 64), headerW: 40, headerH: 20, merges: o.merges ?? [] });
  const view = { width: 600, height: 300, scrollLeft: 0, scrollTop: 0 };
  const h = {
    editing: null as Cell | null,
    draft: "",
    mode: "edit" as EditorMode,
    sheets: ["KQKD", "Sổ cái"],
    sheet: 0,
    /** The focused field's caret (null: none, the draft's end is used). */
    caret: null as number | null,
    caretSets: [] as Array<[number, number]>,
    reveals: [] as Cell[],
    focus: 0,
    returns: [] as Array<{ index: number; cell: Cell }>,
  };
  // eslint-disable-next-line prefer-const
  let point: FormulaPoint;
  // The host's watch on the draft runs after every change (here at once).
  const session: FormulaSession = {
    editing: () => h.editing,
    draft: () => h.draft,
    setDraft: (d) => {
      h.draft = d;
      point.draftChanged(d);
    },
    mode: () => h.mode,
    setMode: (m) => (h.mode = m),
  };
  point = createFormulaPoint({
    session,
    geometry: () => (o.geometry === false ? null : geo),
    view: () => view,
    sheetName: () => h.sheets[h.sheet],
    sheetNames: () => h.sheets,
    mac: o.mac ?? true,
    caret: (target) => {
      const t = target as { selectionStart?: unknown } | undefined;
      return t && typeof t.selectionStart === "number" ? t.selectionStart : h.caret;
    },
    setCaret: (start, end) => {
      h.caret = start;
      h.caretSets.push([start, end]);
    },
    focusField: () => h.focus++,
    reveal: (row, col) => h.reveals.push({ row, col }),
    pointAt: (e) => ({ x: e.clientX, y: e.clientY }),
    returnTo: (index, cell) => {
      h.returns.push({ index, cell });
      h.sheet = index;
    },
  });

  /** Typing a first key opens the editor in enter mode. */
  const open = (row: number, col: number, initial: string) => {
    const old = h.editing;
    h.editing = { row, col };
    h.draft = initial;
    h.mode = "enter";
    h.caret = initial.length;
    point.editingChanged(h.editing, old);
  };
  const close = () => {
    const old = h.editing;
    h.editing = null;
    point.editingChanged(null, old);
  };
  /** Typed text goes to the end; the caret follows. */
  const type = (t: string) => {
    h.draft += t;
    h.caret = h.draft.length;
    point.draftChanged(h.draft);
  };
  const at = (row: number, col: number) => ({ clientX: 40 + col * 64 + 5, clientY: 20 + row * 20 + 5 });
  const down = (row: number, col: number, init: Partial<PointPointer> = {}): PointPointer & { started: boolean } => {
    const e = { button: 0, ...at(row, col), preventDefault: vi.fn(), stopPropagation: vi.fn(), ...init, started: false };
    e.started = point.pointerDown(e);
    return e;
  };
  const click = (row: number, col: number, init: Partial<PointPointer> = {}) => {
    const e = down(row, col, init);
    point.pointerUp();
    return e;
  };
  const drag = (from: Cell, to: Cell, init: Partial<PointPointer> = {}) => {
    const e = down(from.row, from.col, init);
    point.pointerMove(at(to.row, to.col));
    point.pointerUp();
    return e;
  };
  const key = (k: string, init: Partial<CellEditorKey> = {}) => {
    const e = { key: k, preventDefault: vi.fn(), ...init };
    return { e, used: point.onKey(e) };
  };
  /** The host shows another sheet; false: it commits the session. */
  const showSheet = (i: number) => {
    h.sheet = i;
    return point.keepsEditing();
  };
  return { h, point, geo, view, open, close, type, click, drag, down, key, showSheet, at };
}

describe("formula point mode", () => {
  it("a click inserts a cell, a drag a range; an operator starts the next reference; elsewhere a click is not pointing", () => {
    const t = harness();
    t.open(4, 0, "=");
    const c = t.click(1, 1);
    expect(c.started).toBe(true);
    expect(c.preventDefault).toHaveBeenCalled();
    expect(c.stopPropagation).toHaveBeenCalled();
    expect(t.h.draft).toBe("=B2");
    expect(t.h.caretSets.at(-1)).toEqual([3, 3]);
    // A second click while the reference is still pointed replaces it; a drag makes a range.
    t.drag({ row: 1, col: 2 }, { row: 3, col: 3 });
    expect(t.h.draft).toBe("=C2:D4");
    t.type("+");
    t.click(0, 0);
    expect(t.h.draft).toBe("=C2:D4+A1");
    // Not at an insert place: the click is the grid's (the host commits).
    t.type("*2");
    const plain = t.click(5, 5);
    expect(plain.started).toBe(false);
    expect(plain.preventDefault).not.toHaveBeenCalled();
    expect(t.h.draft).toBe("=C2:D4+A1*2");
  });

  it("a drag past the grid's edge points at the nearest cell; moves within the same cell write nothing", () => {
    const t = harness();
    t.open(0, 0, "=");
    t.down(2, 2);
    const writes: string[] = [];
    t.point.pointerMove(t.at(2, 2));
    expect(t.h.draft).toBe("=C3");
    t.point.pointerMove({ clientX: 10_000, clientY: 5 });
    writes.push(t.h.draft);
    expect(t.point.dragging()).toBe(true);
    t.point.pointerUp();
    expect(t.point.dragging()).toBe(false);
    // x clamps to the last visible column (F), y to the first row under the header.
    expect(writes).toEqual(["=C1:F3"]);
    // After the release, moves do nothing.
    t.point.pointerMove(t.at(5, 0));
    expect(t.h.draft).toBe("=C1:F3");
  });

  it("only a primary press on a cell points; presses in the session's views, headers or without geometry are left alone", () => {
    const t = harness();
    t.open(0, 0, "=");
    expect(t.click(1, 1, { button: 2 }).started).toBe(false);
    const inEditor = { closest: (s: string) => (s === `[${EDIT_SESSION_ATTR}]` ? {} : null) };
    expect(t.click(1, 1, { target: inEditor }).started).toBe(false);
    expect(t.click(1, 1, { clientX: 10 }).started).toBe(false); // row header
    expect(t.h.draft).toBe("=");
    const none = harness({ geometry: false });
    none.open(0, 0, "=");
    expect(none.click(1, 1).started).toBe(false);
  });

  it("a click sets enter mode and grows over merges; Shift+click extends the pointed reference", () => {
    const t = harness({ merges: [{ firstRow: 2, firstCol: 2, lastRow: 3, lastCol: 3 }] });
    t.open(0, 0, "=SUM(");
    t.h.mode = "edit";
    t.click(1, 1);
    expect(t.h.mode).toBe("enter");
    expect(t.h.draft).toBe("=SUM(B2");
    t.click(2, 2, { shiftKey: true });
    expect(t.h.draft).toBe("=SUM(B2:D4");
    // Shift without a pointed reference starts one.
    t.type(",");
    t.click(5, 0, { shiftKey: true });
    expect(t.h.draft).toBe("=SUM(B2:D4,A6");
  });

  it("arrows point in enter mode from the edited cell, Shift extends; edit mode leaves them to the caret", () => {
    const t = harness();
    t.open(2, 2, "=");
    expect(t.key("ArrowDown").used).toBe(true);
    expect(t.h.draft).toBe("=C4");
    expect(t.h.reveals.at(-1)).toEqual({ row: 3, col: 2 });
    t.key("ArrowLeft");
    expect(t.h.draft).toBe("=B4");
    t.key("ArrowDown", { shiftKey: true });
    t.key("ArrowRight", { shiftKey: true });
    expect(t.h.draft).toBe("=B4:C5");
    t.h.mode = "edit";
    const caretKey = t.key("ArrowLeft");
    expect(caretKey.used).toBe(false);
    expect(caretKey.e.preventDefault).not.toHaveBeenCalled();
    expect(t.h.draft).toBe("=B4:C5");
    // Typing ends the point; an operator then points again from the edited cell.
    t.type("+");
    t.h.mode = "enter";
    t.key("ArrowUp");
    expect(t.h.draft).toBe("=B4:C5+C2");
  });

  it("arrows with a modifier, outside a formula, off an insert place or on another sheet are not pointing", () => {
    const t = harness();
    t.open(2, 2, "=");
    for (const mod of ["metaKey", "ctrlKey", "altKey"] as const) expect(t.key("ArrowDown", { [mod]: true }).used).toBe(false);
    t.type("A1");
    t.h.caret = 2; // inside the typed reference
    expect(t.key("ArrowDown").used).toBe(false);
    t.close();
    t.open(2, 2, "7");
    expect(t.key("ArrowDown").used).toBe(false);
    expect(t.key("F4").used).toBe(false);
    t.close();
    t.open(2, 2, "=SUM(");
    expect(t.showSheet(1)).toBe(true);
    expect(t.key("ArrowDown").used).toBe(false);
  });

  it("arrows stop at the sheet's edges", () => {
    const t = harness();
    t.open(0, 0, "=");
    t.key("ArrowUp");
    t.key("ArrowLeft");
    expect(t.h.draft).toBe("=A1");
  });

  it("nothing points while an IME composes", () => {
    const t = harness();
    t.open(0, 0, "=");
    expect(t.key("ArrowDown", { isComposing: true }).used).toBe(false);
    expect(t.key("ArrowDown", { keyCode: 229 }).used).toBe(false);
    expect(t.h.draft).toBe("=");
  });

  it("F4 cycles $ on the reference at the key's field caret and selects it; without a reference it is not used", () => {
    const t = harness();
    t.open(0, 0, "=");
    t.type("B2+1");
    t.h.caret = 3;
    const k = t.key("F4");
    expect(k.used).toBe(true);
    expect(k.e.preventDefault).toHaveBeenCalled();
    expect(t.h.draft).toBe("=$B$2+1");
    expect(t.h.caretSets.at(-1)).toEqual([1, 5]);
    t.key("F4");
    expect(t.h.draft).toBe("=B$2+1");
    // The formula bar's field is the key's target: its caret counts.
    t.key("F4", { target: { selectionStart: 2 } });
    expect(t.h.draft).toBe("=$B2+1");
    expect(t.key("F4", { ctrlKey: true }).used).toBe(false);
    t.h.caret = 6;
    expect(t.key("F4").used).toBe(false);
  });

  it("F4 ends the pointed reference: the next click inserts instead of replacing", () => {
    const t = harness();
    t.open(0, 0, "=");
    t.click(1, 1);
    t.key("F4");
    expect(t.h.draft).toBe("=$B$2");
    t.h.caret = 5;
    t.type("+");
    t.click(2, 2);
    expect(t.h.draft).toBe("=$B$2+C3");
  });

  it("another sheet's tab keeps the session while pointing; the reference is quoted; the end returns to the edited sheet", () => {
    const t = harness();
    t.open(3, 1, "=");
    t.type("SUM(");
    expect(t.point.state().editSheet).toBe("KQKD");
    const changes: Array<string | null> = [];
    t.point.onChange((s) => changes.push(s.editSheet));
    expect(t.showSheet(1)).toBe(true);
    expect(t.h.focus).toBe(1); // the field gets the focus back
    expect(t.point.offSheet()).toBe(true);
    t.drag({ row: 1, col: 0 }, { row: 4, col: 1 });
    expect(t.h.draft).toBe("=SUM('Sổ cái'!A2:B5");
    t.type(")");
    // The host commits to the edited sheet, then the session ends here.
    t.close();
    expect(t.h.returns).toEqual([{ index: 0, cell: { row: 3, col: 1 } }]);
    expect(changes).toEqual([null]);
    expect(t.point.offSheet()).toBe(false);
  });

  it("a value edit, or a formula not at an insert place, does not survive a sheet switch and stays on the clicked sheet (Excel); back on the edited sheet it does", () => {
    const t = harness();
    t.open(2, 0, "7");
    expect(t.showSheet(1)).toBe(false);
    // The host commits; the session then ends on the clicked sheet, which stays shown.
    t.close();
    expect(t.h.returns).toEqual([]);
    expect(t.h.sheet).toBe(1);
    t.h.sheet = 0;
    t.open(2, 0, "=A1");
    expect(t.showSheet(1)).toBe(false);
    t.close();
    expect(t.h.returns).toEqual([]);
    expect(t.h.sheet).toBe(1);
    t.h.sheet = 0;
    t.open(2, 0, "=SUM(");
    expect(t.showSheet(1)).toBe(true);
    t.type("1");
    expect(t.showSheet(0)).toBe(true); // back home: kept whatever the caret
    expect(t.showSheet(0)).toBe(true);
    expect(t.point.keepsEditing()).toBe(true);
    t.close();
    expect(t.h.returns).toEqual([]);
  });

  it("a kept session that stops pointing and then leaves for a third sheet commits there and stays; the next kept session returns again", () => {
    const t = harness();
    t.h.sheets = ["KQKD", "Sổ cái", "Thuế"];
    t.open(1, 1, "=SUM(");
    expect(t.showSheet(1)).toBe(true);
    t.type("1");
    expect(t.showSheet(2)).toBe(false);
    t.close();
    expect(t.h.returns).toEqual([]);
    expect(t.h.sheet).toBe(2);
    // A new session forgets the earlier switch: its kept visit returns home.
    t.h.sheet = 0;
    t.open(4, 2, "=");
    expect(t.showSheet(2)).toBe(true);
    t.close();
    expect(t.h.returns).toEqual([{ index: 0, cell: { row: 4, col: 2 } }]);
  });

  it("a refused switch that is followed by a kept one returns home at the end", () => {
    const t = harness();
    t.open(0, 0, "=A1");
    expect(t.showSheet(1)).toBe(false);
    // The host's commit was refused (validation): the session stays open; the owner types on.
    t.type("+");
    expect(t.showSheet(1)).toBe(true);
    t.close();
    expect(t.h.returns).toEqual([{ index: 0, cell: { row: 0, col: 0 } }]);
  });

  it("no session: nothing is kept, nothing points", () => {
    const t = harness();
    expect(t.point.keepsEditing()).toBe(false);
    expect(t.point.pointing()).toBe(false);
    expect(t.point.refs()).toEqual([]);
    expect(t.click(1, 1).started).toBe(false);
  });

  it("a session ending on another sheet that no longer exists stays where it is", () => {
    const t = harness();
    t.open(0, 0, "=");
    t.h.sheets = ["Sổ cái"];
    t.h.sheet = 0;
    t.close();
    expect(t.h.returns).toEqual([]);
  });

  it("⌘+click adds a separate reference, ⌘+drag a range; a plain click replaces only the last; Ctrl+click on a Mac replaces", () => {
    const t = harness({ mac: true });
    t.open(8, 4, "=");
    t.type("SUM(");
    t.click(0, 0);
    expect(t.h.draft).toBe("=SUM(A1");
    t.click(2, 2, { metaKey: true });
    expect(t.h.draft).toBe("=SUM(A1,C3");
    t.drag({ row: 2, col: 2 }, { row: 4, col: 3 }, { metaKey: true });
    expect(t.h.draft).toBe("=SUM(A1,C3,C3:D5");
    t.click(4, 4);
    expect(t.h.draft).toBe("=SUM(A1,C3,E5");
    t.click(5, 4, { ctrlKey: true });
    expect(t.h.draft).toBe("=SUM(A1,C3,E6");
    expect(new Set(t.point.refs().map((r) => r.color)).size).toBe(3);
  });

  it("Ctrl+click adds off a Mac, after a typed reference and on another sheet; `;` drafts keep `;`; ⌘ is not the gesture there", () => {
    const t = harness({ mac: false });
    t.open(8, 4, "=");
    t.type("SUM(B2");
    expect(t.point.afterRef()).toBe(true);
    t.click(2, 2, { ctrlKey: true });
    expect(t.h.draft).toBe("=SUM(B2,C3");
    expect(t.showSheet(1)).toBe(true);
    t.click(3, 1, { ctrlKey: true });
    expect(t.h.draft).toBe("=SUM(B2,C3,'Sổ cái'!B4");
    t.close();
    t.h.sheet = 0;
    t.open(9, 4, "=");
    t.type("IF(A1;");
    t.click(1, 1);
    t.click(2, 1, { ctrlKey: true });
    expect(t.h.draft).toBe("=IF(A1;B2;B3");
    // ⌘ off a Mac, right after a reference but not at an insert place: no point.
    t.type("+1");
    t.h.caret = t.h.draft.length;
    expect(t.click(4, 4, { metaKey: true }).started).toBe(false);
  });

  it("the add gesture needs a reference right before the caret", () => {
    const t = harness({ mac: true });
    t.open(0, 0, "=1+");
    expect(t.point.afterRef()).toBe(false);
    t.click(1, 1, { metaKey: true });
    expect(t.h.draft).toBe("=1+B2"); // a plain insert: no separator
  });

  it("typing ends the pointed reference; the host's own echo of a written draft does not", () => {
    const t = harness();
    t.open(0, 0, "=");
    t.click(1, 1);
    t.point.draftChanged("=B2"); // the host's watch, late
    t.click(2, 2);
    expect(t.h.draft).toBe("=C3");
    t.type("+");
    t.h.caret = 2; // back inside C3, not an insert place
    expect(t.point.pointing()).toBe(false);
  });

  it("references are found only in a formula draft of an open session", () => {
    const t = harness();
    t.open(6, 0, "=");
    t.type("A1+B2+a1+'Sổ cái'!C3");
    expect(t.point.refs().map((r) => r.text)).toEqual(["A1", "B2", "a1", "'Sổ cái'!C3"]);
    t.close();
    expect(t.point.refs()).toEqual([]);
  });
});

describe("refBoxes", () => {
  const geo = new SheetGeometry({ rows: new Axis(20, 20), cols: new Axis(6, 64), headerW: 40, headerH: 20 });
  const view = { width: 600, height: 300, scrollLeft: 0, scrollTop: 0 };

  it("colours the references on the shown sheet, equal ones alike; another sheet's are not drawn", () => {
    const refs = findRefs("=A1+B2+a1+'Sổ cái'!C3");
    const boxes = refBoxes(geo, view, refs, "KQKD", "KQKD");
    expect(boxes.map((b) => b.color)).toEqual([REF_COLORS[0], REF_COLORS[1], REF_COLORS[0]]);
    expect(boxes.map((b) => b.key)).toEqual(["0:0", "1:0", "2:0"]);
    expect(boxes[1]).toMatchObject({ left: 40 + 64, top: 20 + 20, width: 64, height: 20 });
    // On the other sheet only its reference shows, matched case-insensitively.
    expect(refBoxes(geo, view, refs, "sổ CÁI", "KQKD").map((b) => b.key)).toEqual(["3:0"]);
  });

  it("clips to the sheet, drops references past it, and is empty without geometry or references", () => {
    const refs = findRefs("=E19:Z99+Z1");
    const boxes = refBoxes(geo, { ...view, height: 600 }, refs, "S", "S");
    expect(boxes).toHaveLength(1);
    expect(boxes[0]).toMatchObject({ left: 40 + 4 * 64, width: 2 * 64, top: 20 + 18 * 20, height: 2 * 20 });
    expect(refBoxes(null, view, refs, "S", "S")).toEqual([]);
    expect(refBoxes(geo, view, [], "S", "S")).toEqual([]);
  });

  it("an app-shaped geometry fits", () => {
    const g: PointGeometry = geo;
    const rect: CellRect = { firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 0 };
    expect(g.boxes(rect, view)).toHaveLength(1);
  });
});

describe("helpers", () => {
  it("isFormulaDraft, isOffSheet, argSeparator", () => {
    expect(isFormulaDraft(true, "=A1")).toBe(true);
    expect(isFormulaDraft(false, "=A1")).toBe(false);
    expect(isFormulaDraft(true, "A1")).toBe(false);
    expect(isOffSheet(true, "A", "B")).toBe(true);
    expect(isOffSheet(true, "A", "A")).toBe(false);
    expect(isOffSheet(true, null, "B")).toBe(false);
    expect(isOffSheet(false, "A", "B")).toBe(false);
    expect(argSeparator("=SUM(A1,")).toBe(",");
    expect(argSeparator("=IF(A1;")).toBe(";");
    expect(argSeparator("=IF(A1;B2,")).toBe(",");
    expect(argSeparator("=")).toBe(",");
  });

  it("formulaSessionOf drives a headless cell editor", () => {
    const history = createEditHistory({
      transport: { writeCells: async () => ({ fileVersion: "v2", revisionId: null, cells: [], recalculated: 0 }), revertOwnerEdit: async () => ({ fileVersion: "v3", revisionId: "r3" }) },
      fileVersion: () => "v1",
      sheetName: () => "S",
      reload: () => {},
      notify: () => {},
    });
    const editor = createCellEditor({ history, sheetName: () => "S", active: () => ({ row: 1, col: 1 }), cellAt: () => null, editable: () => true, move: () => {}, focusGrid: () => {} });
    const session = formulaSessionOf(editor);
    editor.open("=");
    expect(session.editing()).toMatchObject({ row: 1, col: 1 });
    expect(session.mode()).toBe("enter");
    const point = createFormulaPoint({
      session,
      geometry: () => new SheetGeometry({ rows: new Axis(20, 20), cols: new Axis(6, 64), headerW: 40, headerH: 20 }),
      view: () => ({ width: 600, height: 300, scrollLeft: 0, scrollTop: 0 }),
      sheetName: () => "S",
      sheetNames: () => ["S"],
      mac: true,
      caret: () => null,
      setCaret: () => {},
      focusField: () => {},
      reveal: () => {},
      pointAt: (e) => ({ x: e.clientX, y: e.clientY }),
      returnTo: () => {},
    });
    point.editingChanged(session.editing(), null);
    const e = { key: "ArrowRight", preventDefault: vi.fn() };
    expect(point.onKey(e)).toBe(true);
    expect(editor.state().draft).toBe("=C2");
    session.setMode("edit");
    expect(editor.state().mode).toBe("edit");
  });
});
