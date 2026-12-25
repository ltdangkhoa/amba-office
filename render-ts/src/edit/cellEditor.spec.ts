// The headless cell editor session over a fake transport: opening (enter vs edit mode), keys in
// the editor and on the grid, the commit (no write when unchanged, closed parentheses, the move,
// validation, typed dates), its undo step (revision revert, pinned at commit time) and the
// read-only states.
import { describe, expect, it, vi } from "vitest";
import type { CellRef } from "../grid/cellSource.js";
import { createCellEditor, EDIT_SESSION_ATTR, standbyIgnores, standbyKey, type CellEditorKey, type CellEditorOptions, type EditorTextField } from "./cellEditor.js";
import { BUSY_MS, createEditHistory, type EditHistoryOptions } from "./editHistory.js";
import { NUMBERS_VI_VN, numbersOf, plainNumberText, type OfficeLocale } from "./numberLocale.js";
import { isBinarySaveRefusal, type SpreadsheetCellEditResult, type SpreadsheetCellInput } from "./editTransport.js";
import { initialSelection, moveSelection, selectionIsRange, type SelectionAxis, type SelectionGeometry, type SelectionState } from "./selectionModel.js";

/** A 100 x 26 sheet without hidden rows, columns or merges. */
const axis = (count: number): SelectionAxis => ({
  count,
  hidden: () => false,
  nextVisible: (i) => i,
  prevVisible: (i) => i,
  step: (i, n) => Math.max(0, Math.min(count - 1, i + n)),
});
const GEO: SelectionGeometry = { rows: axis(100), cols: axis(26), lastRow: 99, lastCol: 25, mergeAt: () => null, expand: (r) => r };

const textCell = (t: string): CellRef => ({ cell: { value: { kind: "text", value: t }, text: t, formula: null } }) as unknown as CellRef;
const formulaCell = (f: string, shown: number): CellRef => ({ cell: { value: { kind: "number", value: shown }, text: String(shown), formula: f } }) as unknown as CellRef;
const dateCell = (serial: number, edit: string): CellRef => ({ cell: { value: { kind: "number", value: serial }, text: edit, formula: null, edit } }) as unknown as CellRef;

/** A fake file: every accepted write bumps the version. `refuse` rejects the next write. */
function fakeTransport() {
  let n = 1;
  const t = {
    writes: [] as Array<{ sheet: string; cells: SpreadsheetCellInput[]; base: string }>,
    reverts: [] as Array<{ id: string; base: string; via: string }>,
    refuse: null as unknown,
    /** What the next write reports for each cell (previous input, previous format). */
    previous: new Map<string, { previous: string; previousFormat?: string; previousPlain?: boolean }>(),
    withRevision: true,
    async writeCells(sheet: string, cells: SpreadsheetCellInput[], base: string): Promise<SpreadsheetCellEditResult> {
      t.writes.push({ sheet, cells, base });
      if (t.refuse) {
        const e = t.refuse;
        t.refuse = null;
        throw e;
      }
      n += 1;
      return {
        fileVersion: `v${n}`,
        revisionId: t.withRevision ? `r${n}` : null,
        cells: cells.map((c) => ({ ...c, ...(t.previous.get(`${c.row},${c.col}`) ?? { previous: "" }) })),
        recalculated: 0,
      };
    },
    async revertOwnerEdit(id: string, base: string) {
      t.reverts.push({ id, base, via: "transport" });
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}` };
    },
  };
  return t;
}

/** A fake text field (a textarea) with a caret. */
function field(value: string, start = value.length, end = start): EditorTextField {
  const f: EditorTextField = {
    value,
    selectionStart: start,
    selectionEnd: end,
    selectionDirection: "none",
    setSelectionRange(a, b, d) {
      f.selectionStart = a;
      f.selectionEnd = b;
      f.selectionDirection = d ?? "none";
    },
    setRangeText(text, a, b) {
      f.value = f.value.slice(0, a) + text + f.value.slice(b);
      f.selectionStart = f.selectionEnd = a + text.length;
    },
  };
  return f;
}

type Key = CellEditorKey & { prevented: boolean; stopped: boolean };
const key = (k: string, mods: Partial<CellEditorKey> = {}): Key => {
  const e: Key = {
    key: k,
    prevented: false,
    stopped: false,
    preventDefault: () => void (e.prevented = true),
    stopPropagation: () => void (e.stopped = true),
    ...mods,
  };
  return e;
};

const flush = () => new Promise((r) => setTimeout(r, 0));

interface Setup {
  editor?: Partial<CellEditorOptions<Key>>;
  history?: Partial<EditHistoryOptions>;
  cells?: Record<string, CellRef>;
}

function setup(over: Setup = {}) {
  const transport = fakeTransport();
  let layout: string | undefined = "v1";
  let now = 1000;
  const timers: Array<{ at: number; fn: () => void; live: boolean }> = [];
  const notices: string[] = [];
  const edited: Array<{ sheet: string; row: number; col: number; value: string }> = [];
  let sel: SelectionState = initialSelection();
  let sheet = "S";
  let blocked = false;
  const focusGrid = vi.fn();
  const cells: Record<string, CellRef> = over.cells ?? { "0,0": textCell("Doanh thu"), "1,1": formulaCell("B2/4", 300) };
  const history = createEditHistory({
    transport,
    fileVersion: () => layout,
    sheetName: () => sheet,
    blocked: () => blocked,
    reload: () => {},
    notify: (k) => notices.push(k),
    onEdited: (e) => edited.push(e),
    clock: () => now,
    setTimer: (fn, ms) => {
      // The end of a write's turn comes by itself.
      if (!ms) return setTimeout(fn, 0);
      const t = { at: now + ms, fn, live: true };
      timers.push(t);
      return t;
    },
    clearTimer: (t) => ((t as { live: boolean }).live = false),
    ...over.history,
  });
  const ed = createCellEditor<Key>({
    history,
    sheetName: () => sheet,
    active: () => sel.active,
    cellAt: (r, c) => cells[`${r},${c}`] ?? null,
    editable: () => true,
    // The host's selection: a plain move collapses a range.
    move: (dr, dc) => (sel = moveSelection(GEO, sel, dr, dc)),
    focusGrid,
    onEdited: (e) => edited.push(e),
    ...over.editor,
  });
  return {
    ed,
    history,
    transport,
    notices,
    edited,
    focusGrid,
    sel: () => sel,
    select: (s: SelectionState) => (sel = s),
    setSheet: (s: string) => (sheet = s),
    setBlocked: (b: boolean) => (blocked = b),
    relayout: (v: string) => {
      const prev = layout;
      layout = v;
      history.fileVersionChanged(v, prev);
    },
    advance: (ms: number) => {
      now += ms;
      for (const t of timers) if (t.live && t.at <= now) (t.live = false), t.fn();
    },
  };
}

describe("opening the editor", () => {
  it("typing starts enter mode with the typed key; F2 and Enter open edit mode on the cell's input", () => {
    const t = setup();
    expect(t.ed.handleGridKey(key("7"))).toBe(true);
    expect(t.ed.state()).toMatchObject({ editing: { row: 0, col: 0, original: "Doanh thu", sheet: "S" }, draft: "7", mode: "enter", origin: "cell" });
    t.ed.cancel();
    t.select({ active: { row: 1, col: 1 }, anchor: { row: 1, col: 1 }, extra: [] });
    expect(t.ed.handleGridKey(key("F2"))).toBe(true);
    expect(t.ed.state()).toMatchObject({ draft: "=B2/4", mode: "edit" });
    t.ed.cancel();
    expect(t.ed.handleGridKey(key("Enter"))).toBe(true);
    expect(t.ed.state().mode).toBe("edit");
    t.ed.cancel();
    // Shift+Enter, a modifier, Alt and a composing key do not open it.
    expect(t.ed.handleGridKey(key("Enter", { shiftKey: true }))).toBe(false);
    expect(t.ed.handleGridKey(key("b", { metaKey: true }))).toBe(false);
    expect(t.ed.handleGridKey(key("x", { altKey: true }))).toBe(false);
    expect(t.ed.handleGridKey(key("d", { isComposing: true }))).toBe(false);
    expect(t.ed.handleGridKey(key("ArrowDown"))).toBe(false);
    expect(t.ed.state().editing).toBeNull();
    // Backspace opens an empty editor in enter mode.
    expect(t.ed.handleGridKey(key("Backspace"))).toBe(true);
    expect(t.ed.state()).toMatchObject({ draft: "", mode: "enter" });
  });

  it("a session opened from the formula bar keeps that origin; an open session is not reopened", () => {
    const t = setup();
    expect(t.ed.open(undefined, "bar")).toBe(true);
    expect(t.ed.state().origin).toBe("bar");
    expect(t.ed.open("x")).toBe(false);
    expect(t.ed.handleGridKey(key("x"))).toBe(false);
    expect(t.ed.state().draft).toBe("Doanh thu");
  });

  it("state is a new object per change and onChange hears every change until unsubscribed", () => {
    const t = setup();
    const seen: string[] = [];
    const off = t.ed.onChange((s) => seen.push(`${s.mode}:${s.draft}`));
    const before = t.ed.state();
    t.ed.open("a");
    t.ed.setDraft("ab");
    t.ed.setMode("edit");
    expect(t.ed.state()).not.toBe(before);
    off();
    t.ed.setDraft("abc");
    expect(seen).toEqual(["enter:a", "enter:ab", "edit:ab"]);
    // setEditing(null) drops the session without a commit or a focus change (another file).
    t.ed.setEditing(null);
    expect(t.ed.state().editing).toBeNull();
    expect(t.focusGrid).not.toHaveBeenCalled();
    expect(t.transport.writes).toEqual([]);
  });
});

describe("keys in the editor", () => {
  it("enter mode: an arrow commits and moves one cell; with a modifier it does not", async () => {
    const t = setup();
    t.ed.open("7");
    const right = key("ArrowRight");
    t.ed.handleEditorKey(right);
    await flush();
    expect(right.prevented).toBe(true);
    expect(t.transport.writes[0]).toEqual({ sheet: "S", cells: [{ row: 0, col: 0, value: "7" }], base: "v1" });
    expect(t.sel().active).toEqual({ row: 0, col: 1 });
    t.ed.open("8");
    t.ed.handleEditorKey(key("ArrowDown", { shiftKey: true, metaKey: true, target: field("8") }));
    await flush();
    expect(t.ed.state().editing).not.toBeNull();
    expect(t.transport.writes).toHaveLength(1);
  });

  it("edit mode: caret keys stay in the cell (cancelled when there is nothing to move); the editor stays open", () => {
    const t = setup();
    t.ed.handleGridKey(key("F2"));
    const ta = field("Doanh thu");
    // At the end Right has nothing to move: cancelled, so the host cannot scroll with it.
    const right = key("ArrowRight", { target: ta });
    t.ed.handleEditorKey(right);
    expect(right.prevented).toBe(true);
    const left = key("ArrowLeft", { target: ta });
    t.ed.handleEditorKey(left);
    expect(left.prevented).toBe(false); // the browser moves the caret
    const up = key("ArrowUp", { target: ta });
    t.ed.handleEditorKey(up);
    expect(up.prevented).toBe(true);
    expect(ta.selectionStart).toBe(0);
    t.ed.handleEditorKey(key("End", { target: ta }));
    expect(ta.selectionStart).toBe(9);
    t.ed.handleEditorKey(key("Home", { target: ta }));
    expect(ta.selectionStart).toBe(0);
    t.ed.handleEditorKey(key("ArrowDown", { target: ta }));
    expect(ta.selectionStart).toBe(9);
    // No text field: nothing done.
    const bare = key("ArrowLeft");
    t.ed.handleEditorKey(bare);
    expect(bare.prevented).toBe(false);
    expect(t.ed.state().editing).not.toBeNull();
    expect(t.transport.writes).toEqual([]);
    expect(t.sel().active).toEqual({ row: 0, col: 0 });
  });

  it("Up/Down move between lines of a multiline editor (the host says so, or the text has a break)", () => {
    const t = setup({ editor: { multiline: () => true } });
    t.ed.handleGridKey(key("F2"));
    const ta = field("Doanh thu", 3);
    const up = key("ArrowUp", { target: ta });
    t.ed.handleEditorKey(up);
    expect(up.prevented).toBe(false);
    const t2 = setup();
    t2.ed.handleGridKey(key("F2"));
    const down = key("ArrowDown", { target: field("a\nb", 0) });
    t2.ed.handleEditorKey(down);
    expect(down.prevented).toBe(false);
  });

  it("F2 toggles edit and enter mode; a click in the editor switches to edit mode", async () => {
    const t = setup();
    t.ed.handleGridKey(key("F2"));
    const f2 = key("F2");
    t.ed.handleEditorKey(f2);
    expect(f2.prevented).toBe(true);
    expect(t.ed.state().mode).toBe("enter");
    t.ed.handleEditorKey(key("F2"));
    expect(t.ed.state().mode).toBe("edit");
    t.ed.setDraft("Doanh thu thuần");
    t.ed.handleEditorKey(key("F2"));
    t.ed.handleEditorKey(key("ArrowDown"));
    await flush();
    expect(t.transport.writes[0].cells).toEqual([{ row: 0, col: 0, value: "Doanh thu thuần" }]);
    expect(t.sel().active).toEqual({ row: 1, col: 0 });
    t.ed.open("x");
    expect(t.ed.state().mode).toBe("enter");
    t.ed.onEditorPointer();
    expect(t.ed.state().mode).toBe("edit");
    // Without a session the pointer changes nothing.
    t.ed.cancel();
    t.ed.setMode("enter");
    t.ed.onEditorPointer();
    expect(t.ed.state().mode).toBe("enter");
  });

  it("Esc cancels without writing, stops the key and focuses the grid", () => {
    const t = setup();
    t.ed.handleGridKey(key("F2"));
    t.ed.setDraft("changed");
    const esc = key("Escape");
    t.ed.handleEditorKey(esc);
    expect(esc.prevented && esc.stopped).toBe(true);
    expect(t.ed.state().editing).toBeNull();
    expect(t.focusGrid).toHaveBeenCalledTimes(1);
    expect(t.transport.writes).toEqual([]);
  });

  it("Tab, Shift+Tab, Enter and Shift+Enter commit and move right, left, down, up", async () => {
    const t = setup();
    const moves: Array<[string, Partial<CellEditorKey>, { row: number; col: number }]> = [
      ["Tab", {}, { row: 0, col: 1 }],
      ["Enter", {}, { row: 1, col: 1 }],
      ["Tab", { shiftKey: true }, { row: 1, col: 0 }],
      ["Enter", { shiftKey: true }, { row: 0, col: 0 }],
    ];
    for (const [k, mods, to] of moves) {
      t.ed.open("1");
      const e = key(k, mods);
      t.ed.handleEditorKey(e);
      await flush();
      expect(e.prevented).toBe(true);
      expect(t.sel().active).toEqual(to);
    }
    expect(t.transport.writes).toHaveLength(4);
  });

  it("with a range selected, Enter and Tab commit to the active cell and the host's move collapses the range", async () => {
    const t = setup();
    t.select({ active: { row: 1, col: 1 }, anchor: { row: 0, col: 0 }, extra: [] });
    expect(selectionIsRange(null, t.sel())).toBe(true);
    t.ed.open("5");
    t.ed.handleEditorKey(key("Enter"));
    await flush();
    expect(t.transport.writes[0].cells).toEqual([{ row: 1, col: 1, value: "5" }]);
    expect(t.sel().active).toEqual({ row: 2, col: 1 });
    expect(selectionIsRange(null, t.sel())).toBe(false);
    t.select({ active: { row: 2, col: 1 }, anchor: { row: 4, col: 3 }, extra: [{ firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 0 }] });
    t.ed.open("6");
    t.ed.handleEditorKey(key("Tab"));
    await flush();
    expect(t.transport.writes[1].cells).toEqual([{ row: 2, col: 1, value: "6" }]);
    expect(t.sel()).toEqual({ active: { row: 2, col: 2 }, anchor: { row: 2, col: 2 }, extra: [] });
  });

  it("Alt+Enter and Ctrl+Enter break the line at the caret (Shift too); Cmd+Ctrl+Enter commits", async () => {
    const t = setup();
    t.ed.handleGridKey(key("F2"));
    const ta = field("Doanh thu", 5);
    const alt = key("Enter", { altKey: true, target: ta });
    t.ed.handleEditorKey(alt);
    expect(alt.prevented).toBe(true);
    expect(ta.value).toBe("Doanh\n thu");
    expect(ta.selectionStart).toBe(6);
    expect(t.ed.state().draft).toBe("Doanh\n thu");
    t.ed.handleEditorKey(key("Enter", { ctrlKey: true, shiftKey: true, target: ta }));
    expect(t.ed.state().draft).toBe("Doanh\n\n thu");
    expect(t.transport.writes).toEqual([]);
    // No text field (a formula bar that sends only keys): the break goes at the end of the draft.
    t.ed.handleEditorKey(key("Enter", { altKey: true }));
    expect(t.ed.state().draft).toBe("Doanh\n\n thu\n");
    t.ed.setDraft("Doanh\n\n thu");
    t.ed.handleEditorKey(key("Enter", { metaKey: true, ctrlKey: true, target: ta }));
    await flush();
    expect(t.transport.writes[0].cells).toEqual([{ row: 0, col: 0, value: "Doanh\n\n thu" }]);
  });

  it("keys are left to an IME while it composes: no commit, no move", async () => {
    const t = setup();
    t.ed.open("d");
    const composing = key("ArrowDown", { isComposing: true });
    t.ed.handleEditorKey(composing);
    t.ed.handleEditorKey(key("Enter", { isComposing: true }));
    t.ed.handleEditorKey(key("ArrowRight", { keyCode: 229 }));
    await flush();
    expect(composing.prevented).toBe(false);
    expect(t.ed.state().editing).not.toBeNull();
    expect(t.sel().active).toEqual({ row: 0, col: 0 });
    expect(t.transport.writes).toEqual([]);
  });

  it("the host's editorKey (formula point mode) takes a key first", async () => {
    const used = vi.fn((e: Key) => e.key === "ArrowRight");
    const t = setup({ editor: { editorKey: used } });
    t.ed.open("=");
    t.ed.handleEditorKey(key("ArrowRight"));
    await flush();
    expect(used).toHaveBeenCalledTimes(1);
    expect(t.ed.state().editing).not.toBeNull();
    t.ed.handleEditorKey(key("ArrowDown"));
    await flush();
    expect(t.ed.state().editing).toBeNull();
  });
});

describe("committing", () => {
  it("Enter writes through the history, focuses the grid, moves down and reports the cell", async () => {
    const t = setup();
    t.select({ active: { row: 1, col: 1 }, anchor: { row: 1, col: 1 }, extra: [] });
    t.ed.handleGridKey(key("Enter"));
    t.ed.setDraft("1500");
    t.ed.handleEditorKey(key("Enter"));
    await flush();
    expect(t.transport.writes).toEqual([{ sheet: "S", cells: [{ row: 1, col: 1, value: "1500" }], base: "v1" }]);
    expect(t.ed.state().editing).toBeNull();
    expect(t.focusGrid).toHaveBeenCalledTimes(1);
    expect(t.sel().active).toEqual({ row: 2, col: 1 });
    expect(t.edited).toEqual([{ sheet: "S", row: 1, col: 1, value: "1500" }]);
    expect(t.history.state().undoStack).toHaveLength(1);
  });

  it("no write when nothing changed (the selection still moves)", async () => {
    const t = setup();
    t.ed.handleGridKey(key("F2"));
    t.ed.handleEditorKey(key("Tab"));
    await flush();
    expect(t.transport.writes).toEqual([]);
    expect(t.history.state().undoStack).toEqual([]);
    expect(t.sel().active).toEqual({ row: 0, col: 1 });
  });

  it("closes open parentheses of a formula before writing", async () => {
    const t = setup();
    t.ed.open("=SUM(A1,'Sổ cái'!B4");
    await t.ed.commit(null);
    expect(t.transport.writes[0].cells).toEqual([{ row: 0, col: 0, value: "=SUM(A1,'Sổ cái'!B4)" }]);
  });

  it("an edit pointed at another sheet commits to the edited sheet and does not move the selection", async () => {
    const t = setup();
    t.ed.open("=");
    t.setSheet("Other");
    t.ed.setDraft("='Other'!A1");
    t.ed.handleEditorKey(key("Enter"));
    await flush();
    expect(t.transport.writes[0].sheet).toBe("S");
    expect(t.sel().active).toEqual({ row: 0, col: 0 });
  });

  it("Delete clears the active cell", async () => {
    const t = setup();
    expect(t.ed.handleGridKey(key("Delete"))).toBe(true);
    await flush();
    expect(t.transport.writes[0].cells).toEqual([{ row: 0, col: 0, value: "" }]);
  });

  it("a blur commits, unless the focus went to the session's other view", async () => {
    const t = setup();
    t.ed.open("x");
    const bar = { closest: (sel: string) => (sel === `[${EDIT_SESSION_ATTR}]` ? {} : null) };
    t.ed.onEditorBlur({ relatedTarget: bar });
    await flush();
    expect(t.ed.state().editing).not.toBeNull();
    t.ed.onEditorBlur({ relatedTarget: { closest: () => null } });
    await flush();
    expect(t.ed.state().editing).toBeNull();
    expect(t.transport.writes).toHaveLength(1);
    // No session: nothing.
    t.ed.onEditorBlur();
    await flush();
    expect(t.transport.writes).toHaveLength(1);
  });

  it("a refused write records nothing, leaves the notice to the history and brings its text back", async () => {
    const t = setup();
    t.transport.refuse = { kind: "failed", message: "disk full" };
    t.ed.open("1");
    await t.ed.commit(null);
    expect(t.ed.state()).toMatchObject({ draft: "1", editing: { row: 0, col: 0, kept: true } });
    expect(t.history.state().undoStack).toEqual([]);
    expect(t.notices).toEqual(["canvas_edit_failed"]);
    expect(t.edited).toEqual([]);
  });
});

describe("validation", () => {
  it("a refusal keeps the editor open on the typed text; an allowed value is written", async () => {
    let allow = false;
    const validate = vi.fn(() => allow);
    const t = setup({ editor: { validate } });
    t.ed.open("Khác");
    t.ed.handleEditorKey(key("Enter"));
    await flush();
    expect(validate).toHaveBeenCalledWith("S", 0, 0, "Khác");
    expect(t.ed.state()).toMatchObject({ editing: { row: 0, col: 0 }, draft: "Khác" });
    expect(t.transport.writes).toEqual([]);
    expect(t.sel().active).toEqual({ row: 0, col: 0 });
    expect(t.focusGrid).not.toHaveBeenCalled();
    allow = true;
    t.ed.handleEditorKey(key("Enter"));
    await flush();
    expect(t.transport.writes).toHaveLength(1);
    expect(t.sel().active).toEqual({ row: 1, col: 0 });
  });

  it("a \"cancel\" answer (Excel's Cancel) closes the editor without a write; the cell keeps its value", async () => {
    let answer: boolean | "cancel" = "cancel";
    const validate = vi.fn(async () => answer);
    const t = setup({ editor: { validate } });
    t.ed.open("Tím");
    t.ed.handleEditorKey(key("Enter"));
    await flush();
    expect(validate).toHaveBeenCalledTimes(1);
    expect(t.ed.state().editing).toBeNull();
    expect(t.transport.writes).toEqual([]);
    expect(t.focusGrid).toHaveBeenCalledTimes(1);
    // The selection does not move on a cancel.
    expect(t.sel().active).toEqual({ row: 0, col: 0 });
    // A synchronous cancel too.
    answer = "cancel";
    const sync = setup({ editor: { validate: () => "cancel" } });
    sync.ed.open("x");
    await sync.ed.commit("down");
    expect(sync.ed.state().editing).toBeNull();
    expect(sync.transport.writes).toEqual([]);
  });

  it("Delete clears without a validation (as in Excel); Backspace then Enter is validated", async () => {
    const validate = vi.fn(() => false);
    const t = setup({ editor: { validate } });
    expect(t.ed.handleGridKey(key("Delete"))).toBe(true);
    await flush();
    expect(validate).not.toHaveBeenCalled();
    expect(t.transport.writes[0].cells).toEqual([{ row: 0, col: 0, value: "" }]);
    const b = setup({ editor: { validate } });
    expect(b.ed.handleGridKey(key("Backspace"))).toBe(true);
    b.ed.handleEditorKey(key("Enter"));
    await flush();
    expect(validate).toHaveBeenCalledWith("S", 0, 0, "");
    expect(b.ed.state().editing).not.toBeNull();
    expect(b.transport.writes).toEqual([]);
  });

  it("an unchanged value is not validated", async () => {
    const validate = vi.fn(() => false);
    const t = setup({ editor: { validate } });
    t.ed.open();
    await t.ed.commit("down");
    expect(validate).not.toHaveBeenCalled();
    expect(t.ed.state().editing).toBeNull();
  });

  it("a second commit while an async validation is pending is dropped (blur after Enter)", async () => {
    let answer!: (ok: boolean) => void;
    const validate = vi.fn(() => new Promise<boolean>((r) => (answer = r)));
    const t = setup({ editor: { validate } });
    t.ed.open("Có");
    const first = t.ed.commit("down");
    expect(t.ed.state().checking).toBe(true);
    await t.ed.commit(null); // the blur: dropped at once
    expect(validate).toHaveBeenCalledTimes(1);
    answer(true);
    await first;
    expect(t.ed.state().checking).toBe(false);
    expect(t.transport.writes).toHaveLength(1);
    expect(t.sel().active).toEqual({ row: 1, col: 0 });
  });

  it("a session dropped while the validation is pending writes nothing", async () => {
    let answer!: (ok: boolean) => void;
    const t = setup({ editor: { validate: () => new Promise<boolean>((r) => (answer = r)) } });
    t.ed.open("Có");
    const first = t.ed.commit(null);
    t.ed.setEditing(null);
    answer(true);
    await first;
    expect(t.transport.writes).toEqual([]);
  });

  it("a rejected validation clears the pending flag", async () => {
    const t = setup({ editor: { validate: () => Promise.reject(new Error("rule unreadable")) } });
    t.ed.open("x");
    await expect(t.ed.commit(null)).rejects.toThrow("rule unreadable");
    expect(t.ed.state().checking).toBe(false);
    expect(t.ed.state().editing).not.toBeNull();
  });
});

describe("the undo step of a commit", () => {
  it("reverts the write's revision (the previous values previewed), redo writes the input again", async () => {
    const preview = vi.fn(() => ({ settle: vi.fn(), drop: vi.fn() }));
    const t = setup({ editor: { preview } });
    t.transport.previous.set("0,0", { previous: "Doanh thu" });
    t.ed.open("5");
    await t.ed.commit("down");
    expect(t.history.state().undoStack[0].cells).toEqual([{ row: 0, col: 0, before: "Doanh thu", after: "5" }]);
    t.relayout("v2"); // the reload of our own write
    await t.history.undo();
    expect(t.transport.reverts).toEqual([{ id: "r2", base: "v2", via: "transport" }]);
    expect(preview).toHaveBeenCalledWith([{ row: 0, col: 0, value: "Doanh thu" }]);
    expect(t.edited.at(-1)).toEqual({ sheet: "S", row: 0, col: 0, value: "Doanh thu" });
    t.relayout("v3");
    await t.history.redo();
    expect(t.transport.writes.at(-1)).toEqual({ sheet: "S", cells: [{ row: 0, col: 0, value: "5" }], base: "v3" });
    // Redo made a new revision: the next undo reverts that one.
    t.relayout("v4");
    await t.history.undo();
    expect(t.transport.reverts.at(-1)).toEqual({ id: "r4", base: "v4", via: "transport" });
  });

  it("the revert goes through the history's transport, which names the file at undo time; a host that switches files clears the history first", async () => {
    const t = setup();
    t.ed.open("5");
    await t.ed.commit(null);
    t.relayout("v2");
    await t.history.undo();
    expect(t.transport.reverts).toEqual([{ id: "r2", base: "v2", via: "transport" }]);
    // Another edit, then the host shows another file: it clears the history (as on a path
    // change), so no undo can revert a revision of the earlier file through the new one.
    await t.history.redo();
    expect(t.history.state().undoStack).toHaveLength(1);
    t.history.clearHistory();
    await t.history.undo();
    expect(t.transport.reverts).toHaveLength(1);
  });

  it("a write without a revision is undone by writing the previous input back", async () => {
    const t = setup();
    t.transport.withRevision = false;
    t.transport.previous.set("0,0", { previous: "Doanh thu" });
    t.ed.open("5");
    await t.ed.commit(null);
    expect(t.history.state().undoStack[0].replay).toBeUndefined();
    t.relayout("v2");
    await t.history.undo();
    expect(t.transport.writes.at(-1)!.cells).toEqual([{ row: 0, col: 0, value: "Doanh thu" }]);
  });

  it("a typed date records the number format it replaced (beforeFormat), and its undo sets it back", async () => {
    const t = setup({ cells: { "0,0": dateCell(45000, "") } });
    t.transport.withRevision = false;
    t.transport.previous.set("0,0", { previous: "45000", previousFormat: "General" });
    t.ed.open("09/12/2025");
    await t.ed.commit(null);
    expect(t.history.state().undoStack[0].cells).toEqual([{ row: 0, col: 0, before: "45000", after: "09/12/2025", beforeFormat: "General" }]);
    t.relayout("v2");
    await t.history.undo();
    expect(t.transport.writes.at(-1)!.cells).toEqual([{ row: 0, col: 0, value: "45000", format: "General" }]);
  });

  it("a formula that was stored plain goes back as a plain one, not as a typed one; its redo is typed again", async () => {
    const t = setup();
    t.transport.withRevision = false;
    t.transport.previous.set("0,0", { previous: "=$A$1:$A$9*2", previousPlain: true });
    t.ed.open("5");
    await t.ed.commit(null);
    t.relayout("v2");
    await t.history.undo();
    expect(t.transport.writes.at(-1)!.cells).toEqual([{ row: 0, col: 0, value: "=$A$1:$A$9*2", plain: true }]);
    t.relayout("v3");
    await t.history.redo();
    expect(t.transport.writes.at(-1)!.cells).toEqual([{ row: 0, col: 0, value: "5" }]);
  });

  it("a date cell opens on its editor text", () => {
    const t = setup({ cells: { "0,0": dateCell(45999, "09/12/2025") } });
    t.ed.handleGridKey(key("F2"));
    expect(t.ed.state().draft).toBe("09/12/2025");
  });

  it("Cmd/Ctrl+Z undoes, Shift+Cmd+Z and Ctrl+Y redo from the grid", async () => {
    const t = setup();
    const undo = vi.spyOn(t.history, "undo");
    const redo = vi.spyOn(t.history, "redo");
    const ed = createCellEditor<Key>({ history: t.history, sheetName: () => "S", active: () => ({ row: 0, col: 0 }), cellAt: () => null, editable: () => true, move: () => {}, focusGrid: () => {} });
    expect(ed.handleGridKey(key("z", { metaKey: true }))).toBe(true);
    expect(ed.handleGridKey(key("Z", { metaKey: true, shiftKey: true }))).toBe(true);
    expect(ed.handleGridKey(key("y", { ctrlKey: true }))).toBe(true);
    expect([undo.mock.calls.length, redo.mock.calls.length]).toEqual([1, 2]);
  });
});

describe("read-only", () => {
  it("no editor opens while a busy refusal holds the grid read-only, again after BUSY_MS", async () => {
    const t = setup();
    t.transport.refuse = { kind: "busy", message: "agent writing" };
    t.ed.open("1");
    await t.ed.commit(null);
    expect(t.notices).toEqual(["canvas_edit_busy_notice"]);
    // The refused text is back; given up, no other one opens yet.
    expect(t.ed.state()).toMatchObject({ draft: "1", editing: { kept: true } });
    t.ed.cancel();
    expect(t.ed.handleGridKey(key("2"))).toBe(false);
    expect(t.ed.open()).toBe(false);
    t.advance(BUSY_MS + 10);
    expect(t.ed.handleGridKey(key("2"))).toBe(true);
  });

  it("nothing opens while the host blocks (another writer) or a write is saving", () => {
    const t = setup();
    t.setBlocked(true);
    expect(t.ed.open()).toBe(false);
    t.setBlocked(false);
    t.history.setSaving(true);
    expect(t.ed.open()).toBe(false);
    t.history.setSaving(false);
    expect(t.ed.open()).toBe(true);
  });

  it("a locked file (not editable) opens nothing and undoes nothing: keys go back to the host", () => {
    const t = setup({ editor: { editable: () => false } });
    for (const k of [key("x"), key("F2"), key("Enter"), key("Delete"), key("Backspace"), key("z", { metaKey: true }), key("y", { ctrlKey: true })]) {
      expect(t.ed.handleGridKey(k)).toBe(false);
    }
    expect(t.ed.open("1")).toBe(false);
    expect(t.ed.state().editing).toBeNull();
    expect(t.transport.writes).toEqual([]);
    expect(t.transport.reverts).toEqual([]);
  });

  it("the host's readOnly replaces the history's", () => {
    const t = setup({ editor: { readOnly: () => true } });
    expect(t.ed.open()).toBe(false);
  });
});

describe("the field that waits for text", () => {
  const kind = (key: string, more: Partial<CellEditorKey> = {}) => standbyKey({ key, preventDefault() {}, ...more });

  it("types plain characters itself; every other key is the grid's", () => {
    for (const key of ["d", "Ư", "7", "=", " "]) expect(kind(key), key).toBe("text");
    expect(kind("A", { shiftKey: true })).toBe("text");
    for (const key of ["Enter", "Tab", "Escape", "F2", "Delete", "Backspace", "ArrowDown"]) expect(kind(key), key).toBe("key");
    for (const mod of [{ metaKey: true }, { ctrlKey: true }, { altKey: true }]) expect(kind("v", mod)).toBe("key");
  });

  it("knows the keys of an input method", () => {
    expect(kind("d", { keyCode: 229 })).toBe("text");
    for (const key of ["Process", "Dead", "Enter"]) expect(kind(key, { keyCode: 229 }), key).toBe("composing");
    for (const key of ["d", "ArrowDown", "Escape"]) expect(kind(key, { isComposing: true }), key).toBe("composing");
  });

  it("takes text only", () => {
    for (const t of ["insertText", "insertCompositionText", "insertFromComposition", "insertReplacementText", "deleteCompositionText", "", undefined]) expect(standbyIgnores(t), t).toBe(false);
    for (const t of ["historyUndo", "historyRedo", "deleteContentBackward", "insertLineBreak", "insertParagraph", "insertFromPaste", "insertFromDrop", "insertFromYank", "formatBold"]) expect(standbyIgnores(t), t).toBe(true);
  });
});

describe("binary save refusals", () => {
  it("are recognised by their code at the start of the message", () => {
    expect(isBinarySaveRefusal("xls_structure_unsupported: `Sổ` has comments whose cells cannot move in .xls yet")).toBe(true);
    expect(isBinarySaveRefusal(" xlsb_shared_formula_unsupported: C2 anchors a shared formula")).toBe(true);
    expect(isBinarySaveRefusal("gate_bin_rejected: ledger")).toBe(false);
    expect(isBinarySaveRefusal("failed: xls_edit_unsupported")).toBe(false);
  });

  it("a commit refused by a binary save gets the format notice through the history", async () => {
    const t = setup({ history: { isFormatRefusal: isBinarySaveRefusal } });
    t.transport.refuse = { kind: "invalid", message: "xls_edit_unsupported: rich text" };
    t.ed.open("1");
    await t.ed.commit(null);
    expect(t.notices).toEqual(["canvas_xls_refused"]);
  });
});

describe("a decimal number and the signs of the person", () => {
  const numberCell = (value: number, edit?: string): CellRef => ({ cell: { value: { kind: "number", value }, text: "", formula: null, edit } }) as unknown as CellRef;
  /** A1 holds 12.345, B1 12.34, as the host writes them for an editor. */
  const open12 = (locale: OfficeLocale = "vi") => {
    const text = (n: number) => (numbersOf(locale).decimal === "," ? plainNumberText(n, numbersOf(locale)) : undefined);
    const lang = { now: locale };
    const t = setup({ cells: { "0,0": numberCell(12.345, text(12.345)), "0,1": numberCell(12.34, text(12.34)) }, editor: { locale: () => lang.now } });
    return { ...t, lang };
  };
  const written = (t: Pick<ReturnType<typeof open12>, "transport">) => t.transport.writes.map((w) => w.cells[0].value);

  it("an edit of it is written as it stands", async () => {
    const t = open12();
    t.ed.open();
    expect(t.ed.state().draft).toBe("12,345");
    t.ed.setDraft("12,346");
    expect(t.ed.input()).toBe("12,346");
    await t.ed.commit();
    expect(written(t)).toEqual(["12,346"]);
    // A dot stands between thousands, also in an edit: nothing is guessed from what was there.
    t.ed.open();
    t.ed.setDraft("12.346");
    await t.ed.commit();
    expect(written(t)).toEqual(["12,346", "12.346"]);
  });

  it("a formula typed with `;` is written in the form of the file, and typed over that form it is no change", async () => {
    const formula = { cell: { value: { kind: "number", value: 1.5 }, text: "1,5", formula: "IF(A1,1.5,2)" } } as unknown as CellRef;
    const t = setup({ cells: { "0,0": formula }, editor: { locale: () => "vi" } });
    t.ed.open();
    expect(t.ed.state().draft).toBe("=IF(A1,1.5,2)");
    t.ed.setDraft("=IF(A1;1,5;2");
    expect([t.ed.input(), t.ed.writes("=IF(A1,1.5,2)")]).toEqual(["=IF(A1,1.5,2)", true]);
    await t.ed.commit();
    expect(written(t)).toEqual([]);
    t.ed.open();
    t.ed.setDraft("=IF(A1;2,5;2)*1,5");
    await t.ed.commit();
    expect(written(t)).toEqual(["=IF(A1,2.5,2)*1.5"]);
  });

  it("nothing changed is no write", async () => {
    const t = open12();
    t.ed.open();
    t.ed.setDraft("12,34");
    t.ed.setDraft("12,345");
    await t.ed.commit();
    expect(written(t)).toEqual([]);
  });

  it("a time shown in whole seconds keeps its parts of a second when nothing is changed", async () => {
    const t = setup({ cells: { "0,0": numberCell(46000.500002893519, "09/12/2025 12:00:00") }, editor: { locale: () => "vi" } });
    t.ed.open();
    await t.ed.commit();
    expect(written(t)).toEqual([]);
  });

  it("a new text is read as an edited one is: over the cell, over all of the open text, after emptying it", async () => {
    const t = open12();
    t.ed.open("1");
    t.ed.setDraft("1,234");
    await t.ed.commit();
    t.ed.open();
    t.ed.setDraft("1,235");
    await t.ed.commit();
    t.ed.open();
    t.ed.setDraft("");
    t.ed.setDraft("1,236");
    await t.ed.commit();
    expect(written(t)).toEqual(["1,234", "1,235", "1,236"]);
  });

  it("in a text cell an edit keeps exactly what is typed", async () => {
    // Text, also of a cell with another format, and a number in a cell with the format `@`.
    for (const cell of [textCell("12.34"), numberCell(12.34, "12.34")]) {
      const t = setup({ cells: { "0,0": cell }, editor: { locale: () => "vi" } });
      t.ed.open();
      t.ed.setDraft("12.345");
      await t.ed.commit();
      expect(written(t)).toEqual(["12.345"]);
    }
    for (const [was, typed] of [["1.25", "1.250"], ["12,50", "12,500"]]) {
      const t = setup({ cells: { "0,0": textCell(was) }, editor: { locale: () => "vi" } });
      t.ed.open();
      t.ed.setDraft(typed);
      await t.ed.commit();
      expect(written(t)).toEqual([typed]);
    }
    const same = setup({ cells: { "0,0": textCell("12.345") }, editor: { locale: () => "vi" } });
    same.ed.open();
    expect(same.ed.state().draft).toBe("12.345");
    await same.ed.commit();
    expect(written(same)).toEqual([]);
  });

  it("in English nothing is added", async () => {
    const t = open12("en");
    t.ed.open();
    t.ed.setDraft("12.346");
    await t.ed.commit();
    expect(written(t)).toEqual(["12.346"]);
  });

  const cells = (t: Pick<ReturnType<typeof open12>, "transport">) => t.transport.writes.map((w) => w.cells[0]);

  it("a setting changed while the cell is edited: the text is written with the signs it was typed with", async () => {
    const t = open12("vi");
    t.ed.open();
    t.ed.setDraft("1.234");
    t.lang.now = "en";
    await t.ed.commit();
    expect(cells(t)).toEqual([{ row: 0, col: 0, value: "1.234", numbers: NUMBERS_VI_VN }]);
    // One opened after the change has the signs of now, which the host knows.
    t.ed.open("7");
    t.ed.setDraft("7.125");
    await t.ed.commit();
    expect(cells(t)[1]).toEqual({ row: 0, col: 0, value: "7.125" });
  });

  it("undo and redo write a text with its own signs, whatever the setting is by then", async () => {
    const t = open12("vi");
    t.transport.withRevision = false;
    t.transport.previous.set("0,0", { previous: "12,345" });
    t.ed.open();
    t.ed.setDraft("1.234");
    await t.ed.commit();
    t.lang.now = "en";
    await t.history.undo();
    await t.history.redo();
    expect(cells(t).slice(1)).toEqual([
      { row: 0, col: 0, value: "12,345", numbers: NUMBERS_VI_VN },
      { row: 0, col: 0, value: "1.234", numbers: NUMBERS_VI_VN },
    ]);
  });

  it("an undo by revision, then a redo after the setting changed", async () => {
    const t = open12("vi");
    t.ed.open();
    t.ed.setDraft("1.234");
    await t.ed.commit();
    t.lang.now = "en";
    await t.history.undo();
    expect(t.transport.reverts).toHaveLength(1);
    await t.history.redo();
    expect(cells(t).at(-1)).toEqual({ row: 0, col: 0, value: "1.234", numbers: NUMBERS_VI_VN });
  });

  it("a text that waits says its signs", () => {
    const t = open12("vi");
    t.ed.open();
    t.ed.setDraft("1.234");
    t.lang.now = "en";
    expect(t.ed.owed()).toEqual([{ sheet: "S", row: 0, col: 0, value: "1.234", numbers: NUMBERS_VI_VN }]);
  });
});
