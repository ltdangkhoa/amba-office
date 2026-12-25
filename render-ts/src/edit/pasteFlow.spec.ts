// The headless paste flow over a fake transport, a fake clipboard and a real edit history: the
// paste key and the native event, values only, tiling, the grid's own copy, the clipboard read,
// refusals and notices, the undo step, and cut (mark, move, refusals, cancel).
import { NUMBERS_VI_VN } from "./numberLocale.js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_STYLE, type CellRef } from "../grid/cellSource.js";
import type { CellRect } from "../grid/geometry.js";
import { createEditHistory } from "./editHistory.js";
import type { PasteTransport, SpreadsheetCutSource, SpreadsheetPasteResult } from "./editTransport.js";
import { clipboardChanged } from "./gridClipboardOwner.js";
import { rememberCopy, rememberText, type GridCopy } from "./pastePlan.js";
import { createPasteFlow, cutRefusalKey, PASTE_EVENT_MS, readClipboardApi, type ClipboardData, type PasteFlowOptions } from "./pasteFlow.js";
import type { SpreadsheetArea, SpreadsheetPasteCell } from "./pasteTypes.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol): CellRect => ({ firstRow, firstCol, lastRow, lastCol });

function ref(row: number, col: number, value: CellRef["cell"]["value"], formula: string | null = null, text: string | null = null): CellRef {
  return { cell: { row, col, flags: 0, style: 0, value, text, formula, color: null, align: "left", fill: null } as CellRef["cell"], style: DEFAULT_STYLE };
}

type PasteCall = { sheet: string; cells: SpreadsheetPasteCell[]; merges: SpreadsheetArea[]; valuesOnly: boolean; base: string; cutFrom?: SpreadsheetCutSource };

/** A fake file: every accepted write bumps the version; `refuse` rejects the next paste. */
function fakeTransport() {
  let n = 1;
  const pastes: PasteCall[] = [];
  const reverts: Array<{ id: string; base: string }> = [];
  const t = {
    pastes,
    reverts,
    refuse: null as unknown,
    noRevision: false,
    async writeCells(): Promise<never> {
      throw new Error("not used");
    },
    async paste(sheet: string, cells: SpreadsheetPasteCell[], merges: SpreadsheetArea[], valuesOnly: boolean, base: string, cutFrom?: SpreadsheetCutSource): Promise<SpreadsheetPasteResult> {
      pastes.push({ sheet, cells, merges, valuesOnly, base, ...(cutFrom ? { cutFrom } : {}) });
      if (t.refuse) {
        const e = t.refuse;
        t.refuse = null;
        throw e;
      }
      n += 1;
      const rows = cells.map((c) => c.row);
      const cols = cells.map((c) => c.col);
      return {
        fileVersion: `v${n}`,
        revisionId: t.noRevision ? null : `rev${n}`,
        recalculated: 0,
        cells: cells.length,
        area: { firstRow: Math.min(...rows), firstCol: Math.min(...cols), lastRow: Math.max(...rows), lastCol: Math.max(...cols) },
      };
    },
    async revertOwnerEdit(id: string, base: string) {
      reverts.push({ id, base });
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `rev${n}` };
    },
  };
  return t;
}

function setup(over: Partial<PasteFlowOptions> & { clipboard?: ClipboardData | null } = {}) {
  const transport = fakeTransport();
  const notices: Array<[string, Record<string, string | number> | undefined, boolean | undefined]> = [];
  const historyNotices: string[] = [];
  const history = createEditHistory({
    transport: transport as unknown as PasteTransport & { writeCells: never },
    fileVersion: () => "v1",
    sheetName: () => "KQKD",
    reload: () => {},
    notify: (k) => historyNotices.push(k),
  });
  let sel = rect(2, 1);
  let shown = "KQKD";
  const selected: CellRect[] = [];
  const timers: Array<{ fn: () => void; live: boolean }> = [];
  const readClipboard = vi.fn(async () => (over.clipboard === undefined ? null : over.clipboard));
  const flags = { canPaste: true, readOnly: false, sameFile: true };
  const flow = createPasteFlow({
    transport: transport as PasteTransport,
    writer: history,
    sheetName: () => shown,
    locale: () => "en",
    selection: () => sel,
    selectRect: (r) => selected.push(r),
    notify: (k, p, w) => notices.push([k, p, w]),
    canPaste: () => flags.canPaste,
    readOnly: () => flags.readOnly,
    saving: () => history.state().saving,
    isSameFile: () => flags.sameFile,
    readClipboard,
    setTimer: (fn) => {
      const t = { fn, live: true };
      timers.push(t);
      return t;
    },
    clearTimer: (t) => ((t as { live: boolean }).live = false),
    ...over,
  });
  /** Runs the timers that are still live (the paste key's wait for the native event). */
  const fire = () => {
    // Not those a timer starts: the clipboard's own limit begins when the key's wait ends.
    for (const t of [...timers]) if (t.live) (t.live = false), t.fn();
  };
  return {
    flow,
    history,
    transport,
    notices,
    historyNotices,
    selected,
    readClipboard,
    flags,
    fire,
    timers,
    select: (r: CellRect) => (sel = r),
    show: (name: string) => (shown = name),
  };
}

const settle = () => new Promise((r) => setTimeout(r, 0));
const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean }> = {}) => ({ key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...mods });
function pasteEvent(html: string | null, text: string | null, target?: unknown) {
  const ev = { target, defaultPrevented: false, clipboardData: { getData: (t: string) => (t === "text/html" ? html ?? "" : text ?? "") }, preventDefault: () => (ev.defaultPrevented = true) };
  return ev;
}

/** The grid's own copy of C2 (`=B2*2`) and B2 (1200) on KQKD, remembered as the copy the grid made. */
function ownCopy(over: Partial<GridCopy> = {}): GridCopy {
  const c: GridCopy = {
    text: "2.400",
    projectId: "p",
    filePath: "f.xlsx",
    sheet: "KQKD",
    rows: [1],
    firstCol: 2,
    refs: [[ref(1, 2, { kind: "number", value: 2400 }, "B2*2", "2.400")]],
    valuesOnly: false,
    ...over,
  };
  rememberCopy(c);
  return c;
}

/** What pasting this clipboard writes: the number the cell gets, else its text. */
async function pasted(html: string | null, text: string, locale: PasteFlowOptions["locale"] = () => "vi") {
  const t = setup({ locale });
  t.flow.onPaste(pasteEvent(html, text));
  await settle();
  return t.transport.pastes.flatMap((p) => p.cells.map((c) => c.raw ?? c.value));
}
const NAMED = '<table><tr><td x:num="12345">12,345</td></tr></table>';

describe("the same text on the clipboard, from here or from another program", () => {
  beforeEach(() => rememberCopy(null));
  afterEach(() => rememberCopy(null));

  it("a text copied out of a field gives way to a table that names its number", async () => {
    rememberText("12,345", "vi");
    expect(await pasted(NAMED, "12,345")).toEqual([12345]);
    // HTML without a table names nothing.
    expect(await pasted("<span>12,345</span>", "12,345")).toEqual([12.345]);
  });

  it("once the window was left, a text that can be two numbers is read as one from outside", async () => {
    for (const text of ["12,345", "1,5", "0,125"]) rememberText(text, "vi"), clipboardChanged(), expect(await pasted(null, text)).toEqual([{ "12,345": "12,345", "1,5": 1.5, "0,125": 0.125 }[text]]);
    rememberText("12,345", "vi");
    expect(await pasted(null, "12,345")).toEqual([12.345]);
  });

  it("a code with leading zeros copied out of a field stays a text", async () => {
    rememberText("0912345678", "vi");
    expect(await pasted(null, "0912345678")).toEqual(["'0912345678"]);
    rememberText("0,5", "vi");
    expect(await pasted(null, "0,5")).toEqual([0.5]);
  });

  it("a grid copy is known by the name its HTML carries", async () => {
    const own = { text: "12,345", refs: [[ref(1, 2, { kind: "number", value: 12.345 }, null, "12,345")]], id: "a" };
    const html = (id: string) => `<meta charset="utf-8"><table data-grid-copy="${id}"><tr><td>12,345</td></tr></table>`;
    ownCopy(own);
    clipboardChanged();
    expect(await pasted(html("a"), "12,345")).toEqual([12.345]);
    expect(await pasted(null, "12,345")).toEqual([12.345]);
    expect(await pasted(NAMED, "12,345")).toEqual([12345]);
    expect(await pasted(html("b"), "12,345")).toEqual(["12,345"]);
  });
});

describe("paste flow", () => {
  beforeEach(() => rememberCopy(null));
  afterEach(() => rememberCopy(null));

  it("the paste key waits for the native event: Excel's HTML pastes values and formats at the active cell, selects them, and undo/redo replay it", async () => {
    const t = setup();
    expect(t.flow.handleKey(key("v", { metaKey: true }))).toBe(true);
    const html = `<style>.xl1{font-weight:700;mso-number-format:"0\\.0%";}</style><table><tr><td class=xl1 x:num="0.25">25.0%</td><td>Tổng</td></tr></table>`;
    const ev = pasteEvent(html, "25.0%\tTổng");
    t.flow.onPaste(ev);
    expect(ev.defaultPrevented).toBe(true);
    await settle();
    expect(t.transport.pastes).toEqual([
      {
        sheet: "KQKD",
        cells: [
          { row: 2, col: 1, value: "0.25", raw: 0.25, style: { bold: true, num_format: "0.0%" } },
          { row: 2, col: 2, value: "Tổng", style: {} },
        ],
        merges: [],
        valuesOnly: false,
        base: "v1",
      },
    ]);
    expect(t.selected).toEqual([rect(2, 1, 2, 2)]);
    expect(t.notices).toEqual([["canvas_pasted", { count: 2 }, undefined]]);
    expect(t.history.state().undoStack).toHaveLength(1);
    // The event cancelled the key's wait: no second paste from the clipboard.
    t.fire();
    await settle();
    expect(t.transport.pastes).toHaveLength(1);
    expect(t.readClipboard).not.toHaveBeenCalled();

    await t.history.undo();
    expect(t.transport.reverts).toEqual([{ id: "rev2", base: "v2" }]);
    expect(t.selected).toHaveLength(2);
    await t.history.redo();
    expect(t.transport.pastes).toHaveLength(2);
    expect(t.transport.pastes[1].base).toBe("v3");
    // Undo after redo reverts the new revision.
    await t.history.undo();
    expect(t.transport.reverts[1]).toEqual({ id: "rev4", base: "v4" });
    expect(t.historyNotices).toEqual(["canvas_edit_undone", "canvas_edit_redone", "canvas_edit_undone"]);
  });

  it("⇧ pastes values only; plain text is TSV; a multiple selection is tiled", async () => {
    const t = setup();
    t.select(rect(0, 0, 3, 1)); // A1:B4: four rows of the 1 × 2 block
    t.flow.handleKey(key("v", { metaKey: true, shiftKey: true }));
    t.flow.onPaste(pasteEvent("<table><tr><td style='font-weight:bold'>x</td><td>y</td></tr></table>", "x\ty"));
    await settle();
    const p = t.transport.pastes[0];
    expect(p.valuesOnly).toBe(true);
    expect(p.merges).toEqual([]);
    expect(p.cells).toHaveLength(8);
    expect(p.cells[0]).toEqual({ row: 0, col: 0, value: "x" });
    expect(p.cells[7]).toEqual({ row: 3, col: 1, value: "y" });
  });

  it("without a paste event the clipboard is read after PASTE_EVENT_MS; a menu paste reads it too", async () => {
    const t = setup({ clipboard: { html: null, text: "1,5\t2" } });
    t.select(rect(4, 0));
    t.flow.handleKey(key("v", { ctrlKey: true }));
    expect(PASTE_EVENT_MS).toBe(150);
    expect(t.readClipboard).not.toHaveBeenCalled();
    t.fire();
    await settle();
    expect(t.readClipboard).toHaveBeenCalledTimes(1);
    // en: "1,5" is no number with separators; it is pasted as typed.
    expect(t.transport.pastes[0].cells).toEqual([
      { row: 4, col: 0, value: "1,5" },
      { row: 4, col: 1, value: "2" },
    ]);
    await t.flow.paste(true);
    expect(t.readClipboard).toHaveBeenCalledTimes(2);
    expect(t.transport.pastes[1].valuesOnly).toBe(true);
  });

  it("a clipboard that answers too late is not pasted: a notice, no write, and the next paste works", async () => {
    let answer!: (c: ClipboardData) => void;
    const t = setup({ readClipboard: () => new Promise((r) => (answer = r)) });
    const late = t.flow.paste(false);
    await settle();
    expect(t.flow.state().pasting).toBe(true);
    t.fire();
    await late;
    expect([t.flow.state().pasting, t.notices.map((n) => n[0])]).toEqual([false, ["canvas_paste_denied"]]);
    answer({ html: null, text: "late" });
    await settle();
    expect([t.transport.pastes, t.history.state().undoStack]).toEqual([[], []]);
    await t.flow.paste(false, { html: null, text: "now" });
    expect(t.history.state().undoStack).toHaveLength(1);
  });

  it("a second paste key restarts the wait and keeps the last ⇧", async () => {
    const t = setup({ clipboard: { html: null, text: "x" } });
    t.flow.handleKey(key("v", { metaKey: true }));
    t.flow.handleKey(key("V", { metaKey: true, shiftKey: true }));
    expect(t.timers.filter((x) => x.live)).toHaveLength(1);
    t.fire();
    await settle();
    expect(t.transport.pastes).toHaveLength(1);
    expect(t.transport.pastes[0].valuesOnly).toBe(true);
  });

  it("the grid's own copy pastes its formula with the source cell and format", async () => {
    const t = setup();
    ownCopy();
    t.select(rect(3, 2));
    t.flow.handleKey(key("v", { metaKey: true }));
    t.flow.onPaste(pasteEvent(null, "2.400"));
    await settle();
    expect(t.transport.pastes[0].cells).toEqual([{ row: 3, col: 2, value: "=B2*2", from: [1, 2], styleFrom: "'KQKD'!C2" }]);
  });

  it("the own copy from another file shifts its formula but takes no formats", async () => {
    const t = setup();
    t.flags.sameFile = false;
    ownCopy();
    t.select(rect(3, 2));
    t.flow.onPaste(pasteEvent(null, "2.400"));
    await settle();
    expect(t.transport.pastes[0].cells).toEqual([{ row: 3, col: 2, value: "=B2*2", from: [1, 2] }]);
  });

  it("a menu paste of the grid's current own copy reads no clipboard", async () => {
    const t = setup({ clipboard: { html: null, text: "ngoài" } });
    ownCopy({ text: "1200", firstCol: 1, refs: [[ref(1, 1, { kind: "number", value: 1200 }, null, "1.200")]] });
    t.select(rect(4, 0));
    await t.flow.paste(true);
    expect(t.readClipboard).not.toHaveBeenCalled();
    expect(t.transport.pastes[0].valuesOnly).toBe(true);
    expect(t.transport.pastes[0].cells).toEqual([expect.objectContaining({ row: 4, col: 0, value: "1200" })]);
  });

  it("a copy made after the grid's own copy is read from the clipboard", async () => {
    const t = setup({ clipboard: { html: null, text: "ngoài" } });
    ownCopy({ text: "1200", firstCol: 1, refs: [[ref(1, 1, { kind: "number", value: 1200 }, null, "1.200")]] });
    clipboardChanged();
    t.select(rect(4, 0));
    await t.flow.paste(true);
    expect(t.readClipboard).toHaveBeenCalledTimes(1);
    expect(t.transport.pastes[0].cells).toEqual([{ row: 4, col: 0, value: "ngoài" }]);
  });

  it("read-only: a notice and no write; no paste where the grid may not paste", async () => {
    const t = setup({ clipboard: { html: null, text: "x" } });
    t.flags.readOnly = true;
    t.flow.onPaste(pasteEvent(null, "x"));
    await settle();
    expect(t.transport.pastes).toEqual([]);
    expect(t.notices).toEqual([["canvas_edit_busy_notice", undefined, true]]);

    t.flags.readOnly = false;
    t.flags.canPaste = false;
    expect(t.flow.canPaste()).toBe(false);
    expect(t.flow.handleKey(key("v", { metaKey: true }))).toBe(false);
    const ev = pasteEvent(null, "x");
    t.flow.onPaste(ev);
    expect(ev.defaultPrevented).toBe(false);
    await t.flow.paste(false);
    expect(t.transport.pastes).toEqual([]);
    expect(t.readClipboard).not.toHaveBeenCalled();
  });

  it("only the paste key: ⌥, no modifier or another letter is not one", () => {
    const t = setup();
    expect(t.flow.handleKey(key("v"))).toBe(false);
    expect(t.flow.handleKey(key("v", { metaKey: true, altKey: true }))).toBe(false);
    expect(t.flow.handleKey(key("c", { metaKey: true }))).toBe(false);
    expect(t.timers).toHaveLength(0);
  });

  it("a paste event in a text field is the field's", async () => {
    const t = setup();
    const field = document.createElement("textarea");
    const inner = document.createElement("span");
    const editable = document.createElement("div");
    editable.setAttribute("contenteditable", "");
    editable.appendChild(inner);
    for (const target of [field, inner]) {
      const ev = pasteEvent(null, "x", target);
      t.flow.onPaste(ev);
      expect(ev.defaultPrevented).toBe(false);
    }
    await settle();
    expect(t.transport.pastes).toEqual([]);
    // Any other target (the grid) pastes.
    const ev = pasteEvent(null, "x", document.createElement("div"));
    t.flow.onPaste(ev);
    expect(ev.defaultPrevented).toBe(true);
  });

  it("notices: a refused read, nothing to paste, too large, past the sheet's end", async () => {
    const t = setup();
    await t.flow.paste(false);
    expect(t.notices.pop()).toEqual(["canvas_paste_denied", undefined, true]);
    await t.flow.paste(false, { html: null, text: "" });
    expect(t.notices.pop()).toEqual(["canvas_paste_empty", undefined, true]);
    t.select(rect(0, 0, 1_048_575, 0));
    await t.flow.paste(false, { html: null, text: "x" });
    expect(t.notices.pop()).toEqual(["canvas_paste_too_big", { count: 1_048_576, max: 200_000 }, true]);
    t.select(rect(0, 16_383));
    await t.flow.paste(false, { html: null, text: "x\ty" });
    expect(t.notices.pop()).toEqual(["canvas_paste_outside", undefined, true]);
    expect(t.transport.pastes).toEqual([]);
    expect(t.flow.state().pasting).toBe(false);
  });

  it("one paste at a time and none while a write saves, each refused one with its notice; none without a sheet", async () => {
    const t = setup();
    const states: boolean[] = [];
    t.flow.onChange((s) => states.push(s.pasting));
    const a = t.flow.paste(false, { html: null, text: "a" });
    expect(t.flow.state().pasting).toBe(true);
    await t.flow.paste(false, { html: null, text: "b" });
    await a;
    expect(t.transport.pastes.map((p) => p.cells[0].value)).toEqual(["a"]);
    expect(states).toEqual([true, false]);

    t.history.setSaving(true);
    await t.flow.paste(false, { html: null, text: "c" });
    t.history.setSaving(false);
    t.show("");
    await t.flow.paste(false, { html: null, text: "d" });
    expect(t.transport.pastes).toHaveLength(1);
    expect(t.notices).toEqual([
      ["canvas_edit_busy_notice", undefined, true],
      ["canvas_pasted", { count: 1 }, undefined],
      ["canvas_edit_busy_notice", undefined, true],
    ]);
  });

  it("a write without a revision records no undo step; a refused write records none either", async () => {
    const t = setup();
    t.transport.noRevision = true;
    await t.flow.paste(false, { html: null, text: "a" });
    expect(t.history.state().undoStack).toHaveLength(0);
    expect(t.notices).toEqual([["canvas_pasted", { count: 1 }, undefined]]);
    t.transport.noRevision = false;
    t.transport.refuse = { kind: "failed", message: "disk full" };
    await t.flow.paste(false, { html: null, text: "a" });
    expect(t.history.state().undoStack).toHaveLength(0);
    expect(t.historyNotices).toEqual(["canvas_edit_failed"]);
  });

  it("a redo after the signs changed says how its texts were meant", async () => {
    let locale = "vi";
    const t = setup({ locale: () => locale });
    await t.flow.paste(false, { html: null, text: "1.234" });
    await t.history.undo();
    locale = "en";
    await t.history.redo();
    expect(t.transport.pastes.map((p) => p.cells)).toEqual([[{ row: 2, col: 1, value: "1.234" }], [{ row: 2, col: 1, value: "1.234", numbers: NUMBERS_VI_VN }]]);
  });

  it("undo and redo select the area only while its sheet is shown", async () => {
    const t = setup();
    await t.flow.paste(false, { html: null, text: "a" });
    t.show("Other");
    await t.history.undo();
    await t.history.redo();
    expect(t.selected).toEqual([rect(2, 1)]);
  });

  it("cut: the mark, then a paste of its copy moves the cells once to the top-left and clears the mark", async () => {
    const t = setup();
    ownCopy();
    t.flow.markCut(rect(1, 2));
    expect(t.flow.state().cutMark).toEqual({ sheet: "KQKD", rect: rect(1, 2), copy: expect.objectContaining({ text: "2.400" }) });
    expect(t.notices).toEqual([["canvas_cut_ready", undefined, undefined]]);
    t.select(rect(5, 4, 8, 4)); // a cut is not tiled
    t.flow.onPaste(pasteEvent(null, "2.400"));
    await settle();
    expect(t.transport.pastes[0]).toEqual({
      sheet: "KQKD",
      // A moved formula keeps its text (no `from`), its format comes from the source.
      cells: [{ row: 5, col: 4, value: "=B2*2", styleFrom: "'KQKD'!C2" }],
      merges: [],
      valuesOnly: false,
      base: "v1",
      cutFrom: { sheet: "KQKD", ...rect(1, 2) },
    });
    expect(t.notices.pop()).toEqual(["canvas_cut_pasted", { count: 1 }, undefined]);
    expect(t.flow.state().cutMark).toBeNull();
    // Redo of a move moves again.
    await t.history.undo();
    await t.history.redo();
    expect(t.transport.pastes[1].cutFrom).toEqual({ sheet: "KQKD", ...rect(1, 2) });
  });

  it("cut: values only pastes without moving and ends the cut, as any paste does in Excel", async () => {
    const t = setup();
    ownCopy();
    t.flow.markCut(rect(1, 2));
    const marks: boolean[] = [];
    t.flow.onChange((s) => marks.push(!!s.cutMark));
    await t.flow.paste(true, { html: null, text: "2.400" });
    expect(t.transport.pastes[0].cutFrom).toBeUndefined();
    expect(t.transport.pastes[0].valuesOnly).toBe(true);
    expect(t.flow.state().cutMark).toBeNull();
    // The mark goes before the write: the marching ants stop as the paste starts.
    expect(marks[0]).toBe(true);
    expect(marks.slice(1).every((m) => !m)).toBe(true);
    // An outside clipboard pasted as values ends it too.
    t.flow.markCut(rect(1, 2));
    await t.flow.paste(true, { html: null, text: "ngoài" });
    expect(t.flow.state().cutMark).toBeNull();
  });

  it("cut: another clipboard or another file drops the mark", async () => {
    const t = setup();
    ownCopy();
    t.flow.markCut(rect(1, 2));
    await t.flow.paste(false, { html: null, text: "ngoài" });
    expect(t.transport.pastes[0].cutFrom).toBeUndefined();
    expect(t.flow.state().cutMark).toBeNull();

    t.flow.markCut(rect(1, 2));
    t.flags.sameFile = false;
    await t.flow.paste(false, { html: null, text: "2.400" });
    expect(t.transport.pastes[1].cutFrom).toBeUndefined();
    expect(t.flow.state().cutMark).toBeNull();
  });

  it("cut: a newer own copy no longer moves the marked cells", async () => {
    const t = setup();
    ownCopy();
    t.flow.markCut(rect(1, 2));
    ownCopy(); // another copy of the same text
    await t.flow.paste(false, { html: null, text: "2.400" });
    expect(t.transport.pastes[0].cutFrom).toBeUndefined();
    expect(t.flow.state().cutMark).toBeNull();
  });

  it("cut: a refused move shows its reason and keeps the mark; other refusals go to the writer", async () => {
    const t = setup();
    ownCopy();
    t.flow.markCut(rect(1, 2));
    t.transport.refuse = { kind: "invalid", message: "cut refused [table]: part of Table1" };
    await t.flow.paste(false, { html: null, text: "2.400" });
    expect(t.notices.pop()).toEqual(["canvas_cut_refused_table", undefined, true]);
    expect(t.historyNotices).toEqual([]);
    expect(t.flow.state().cutMark).not.toBeNull();
    t.transport.refuse = { kind: "invalid", message: "something else" };
    await t.flow.paste(false, { html: null, text: "2.400" });
    expect(t.historyNotices).toEqual(["canvas_edit_failed"]);
  });

  it("cut: no mark without the grid's copy, while read-only or where the grid may not paste; Esc cancels", () => {
    const t = setup();
    t.flow.markCut(rect(1, 2));
    expect(t.flow.state().cutMark).toBeNull();
    ownCopy();
    t.flags.readOnly = true;
    t.flow.markCut(rect(1, 2));
    // Not marked, and said: a paste would write a copy.
    expect(t.notices.splice(0)).toEqual([["canvas_edit_busy_notice", undefined, true]]);
    t.flags.readOnly = false;
    t.flags.canPaste = false;
    t.flow.markCut(rect(1, 2));
    expect(t.flow.state().cutMark).toBeNull();
    expect(t.notices).toEqual([]);
    t.flags.canPaste = true;
    const r = rect(1, 2);
    t.flow.markCut(r);
    expect(t.flow.state().cutMark!.rect).not.toBe(r); // a copy of the rectangle
    expect(t.flow.cancelCut()).toBe(true);
    expect(t.flow.cancelCut()).toBe(false);
    expect(t.flow.state().cutMark).toBeNull();
  });

  it("cut: marked once its copy is made, and only when that is a copy of exactly its cells", () => {
    const t = setup();
    const mark = () => t.flow.state().cutMark;
    ownCopy();
    t.flow.markCut(rect(1, 2));
    // Pressed: the cut before it ends, and the copy before it marks nothing.
    const done = t.flow.beginCut(rect(1, 2));
    expect(mark()).toBeNull();
    ownCopy({ text: "new" });
    done();
    expect(mark()?.copy.text).toBe("new");

    const cells = ownCopy().refs[0][0];
    const others: Array<Partial<GridCopy>> = [{ sheet: "Other" }, { firstCol: 1 }, { rows: [2] }, { rows: [1, 2], refs: [[cells], [cells]] }, { refs: [[cells, cells]] }, { valuesOnly: true }];
    for (const other of others) {
      ownCopy(other);
      t.flow.markCut(rect(1, 2));
      expect(mark(), JSON.stringify(other)).toBeNull();
    }
    ownCopy();
    t.flags.sameFile = false;
    t.flow.markCut(rect(1, 2));
    expect(mark()).toBeNull();
  });

  it("cut: Esc or another cut while the copy is made leaves the first one unmarked", () => {
    const t = setup();
    ownCopy();
    const first = t.flow.beginCut(rect(1, 2));
    const second = t.flow.beginCut(rect(1, 2));
    first();
    expect(t.flow.state().cutMark).toBeNull();
    second();
    expect(t.flow.state().cutMark).not.toBeNull();
    const third = t.flow.beginCut(rect(1, 2));
    t.flow.cancelCut();
    third();
    expect(t.flow.state().cutMark).toBeNull();
  });

  it("cutRefusalKey reads the host's refusal", () => {
    expect(cutRefusalKey("cut refused [size]")).toBe("canvas_cut_refused_size");
    expect(cutRefusalKey("x: cut refused [array] y")).toBe("canvas_cut_refused_array");
    expect(cutRefusalKey("cut refused [sheet]")).toBe("canvas_cut_refused_sheet");
    expect(cutRefusalKey("cut refused [other]")).toBeNull();
    expect(cutRefusalKey("conflict")).toBeNull();
  });
});

describe("readClipboardApi", () => {
  const item = (data: Record<string, string>) => ({ types: Object.keys(data), getType: async (t: string) => ({ text: async () => data[t] }) });

  it("reads HTML and text with read(), the first of each", async () => {
    const clip = { read: async () => [item({ "text/html": "<table>", "text/plain": "a" }), item({ "text/plain": "b" })], readText: vi.fn() };
    expect(await readClipboardApi(clip)).toEqual({ html: "<table>", text: "a" });
    expect(clip.readText).not.toHaveBeenCalled();
  });

  it("falls back to readText() when read() is missing, refused or empty", async () => {
    expect(await readClipboardApi({ readText: async () => "t" })).toEqual({ html: null, text: "t" });
    expect(await readClipboardApi({ read: async () => Promise.reject(new Error("denied")), readText: async () => "t" })).toEqual({ html: null, text: "t" });
    expect(await readClipboardApi({ read: async () => [item({ "image/png": "x" })], readText: async () => "t" })).toEqual({ html: null, text: "t" });
  });

  it("null without a clipboard or when every read is refused", async () => {
    expect(await readClipboardApi(undefined)).toBeNull();
    expect(await readClipboardApi({ readText: async () => Promise.reject(new Error("denied")) })).toBeNull();
    expect(await readClipboardApi({})).toBeNull();
  });
});

describe("a paste next to a table grows it", () => {
  it("runs the table expansion after the paste as its own undo step", async () => {
    const grown: CellRect[] = [];
    let t!: ReturnType<typeof setup>;
    t = setup({
      tableExpandFor: (area) =>
        area.firstRow === 2
          ? async () => {
              grown.push(area);
              t.history.record({ sheet: "KQKD", cells: [], replay: async () => true });
            }
          : null,
    });
    await t.flow.paste(false, { html: null, text: "a\tb\nc\td" });
    expect(t.transport.pastes).toHaveLength(1);
    expect(grown).toEqual([rect(2, 1, 3, 2)]);
    expect(t.history.state().undoStack).toHaveLength(2);
    // Elsewhere: a plain paste.
    t.select(rect(9, 1));
    await t.flow.paste(false, { html: null, text: "x" });
    expect(grown).toHaveLength(1);
  });
});
