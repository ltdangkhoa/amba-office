// Typing on while a cell is saved: the next cell opens during the write, whole commits run one
// after the other, and a text that cannot be written is kept.
import { describe, expect, it } from "vitest";
import type { CellRef } from "../grid/cellSource.js";
import { createCellEditor, type CellEditorKey, type CellEditorOptions } from "./cellEditor.js";
import { createEditHistory, IDLE_WAIT_MS } from "./editHistory.js";
import type { SpreadsheetCellEditResult, SpreadsheetCellInput } from "./editTransport.js";

const flush = () => new Promise((r) => setTimeout(r, 0));
const key = (k: string, mods: Partial<CellEditorKey> = {}): CellEditorKey => ({ key: k, preventDefault: () => {}, ...mods });

/** A file whose writes land when the test says so. */
function setup(over: Partial<CellEditorOptions> = {}, cells: Record<string, string> = {}) {
  let n = 1;
  let layout = "v1";
  let shownFile = "f1";
  let sheet = "S";
  let now = 0;
  const active = { row: 0, col: 0 };
  const timers: Array<{ at: number; fn: () => void; live: boolean }> = [];
  const notices: string[] = [];
  const log: string[] = [];
  const pending: Array<{ land: () => Promise<unknown>; fail: (e: unknown) => Promise<unknown> }> = [];
  /** One write: refused when it is not based on the file's version, else done when it lands. */
  function write<T>(name: string, base: string, answer: () => T): Promise<T & { fileVersion: string }> {
    log.push(name);
    return new Promise((resolve, reject) => {
      pending.push({
        land: () => {
          if (base !== `v${n}`) reject({ kind: "conflict", message: "changed" });
          else resolve({ ...answer(), fileVersion: `v${++n}` });
          return flush();
        },
        fail: (e) => (reject(e), flush()),
      });
    });
  }
  const history = createEditHistory({
    transport: {
      writeCells: (on: string, list: SpreadsheetCellInput[], base: string) =>
        write(list.map((c) => `${on}!${c.row},${c.col}=${c.value}`).join(), base, () => ({ revisionId: `r${n + 1}`, cells: list.map((c) => ({ ...c, previous: "" })), recalculated: 0 })) as Promise<SpreadsheetCellEditResult>,
      revertOwnerEdit: (id: string, base: string) => write(`revert ${id}`, base, () => ({ revisionId: "x" })),
    },
    fileVersion: () => layout,
    sheetName: () => sheet,
    reload: () => {},
    notify: (k) => notices.push(k),
    clock: () => now,
    setTimer: (fn, ms) => {
      // The end of a write's turn comes by itself.
      if (!ms) return setTimeout(fn, 0);
      const t = { at: now + ms, fn, live: true };
      timers.push(t);
      return t;
    },
    clearTimer: (t) => ((t as { live: boolean }).live = false),
  });
  const ed = createCellEditor({
    history,
    file: () => shownFile,
    sheetName: () => sheet,
    active: () => ({ ...active }),
    cellAt: (r, c) => ({ cell: { value: { kind: "text", value: cells[`${r},${c}`] ?? "" }, formula: null } }) as unknown as CellRef,
    editable: () => true,
    move: (dr, dc) => ((active.row += dr), (active.col += dc)),
    select: (row, col) => Object.assign(active, { row, col }),
    focusGrid: () => {},
    notify: (k, p) => notices.push(p?.error ? `${k}: ${p.error}` : k),
    ...over,
  });
  /** Types `text` into the active cell and presses Enter. */
  const type = (text: string) => {
    expect(ed.handleGridKey(key(text[0]))).toBe(true);
    ed.setDraft(text);
    ed.handleEditorKey(key("Enter"));
  };
  const relayout = (v = `v${n}`) => {
    const prev = layout;
    layout = v;
    history.fileVersionChanged(v, prev);
    return flush();
  };
  return {
    ed,
    history,
    type,
    log,
    notices,
    active,
    cells,
    relayout,
    write,
    land: () => pending.shift()!.land(),
    fail: (e: unknown = { kind: "failed", message: "disk full" }) => pending.shift()!.fail(e),
    outside: () => void n++,
    showFile: (f: string) => (shownFile = f),
    showSheet: (s: string) => (sheet = s),
    advance: (ms: number) => {
      now += ms;
      for (const t of timers) if (t.live && t.at <= now) (t.live = false), t.fn();
      return flush();
    },
  };
}

describe("typing during a save", () => {
  it("opens the next cell at once and writes two and three quick commits in order", async () => {
    const t = setup();
    t.type("a");
    t.type("b");
    t.type("c");
    expect(t.log).toEqual(["S!0,0=a"]);
    expect(t.history.state().commits).toBe(3);
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!1,0=b"]);
    await t.land();
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!1,0=b", "S!2,0=c"]);
    expect(t.history.state()).toMatchObject({ commits: 0, saving: false });
    expect(t.notices).toEqual([]);
  });

  it("undo goes back one commit at a time, the last one first, after the queue", async () => {
    const t = setup();
    t.type("a");
    t.type("b");
    const undone = t.history.undo();
    // A cell typed now would mix with the undo.
    expect(t.ed.open()).toBe(false);
    expect(t.notices).toEqual(["canvas_edit_busy_notice"]);
    await t.land();
    expect(t.history.state().undoStack).toHaveLength(1);
    await t.land();
    expect(t.log.slice(2)).toEqual(["revert r3"]);
    await t.land();
    await undone;
    const again = t.history.undo();
    // It starts once the turn of the first one's write is over.
    await new Promise((r) => setTimeout(r, 5));
    await t.land();
    await again;
    expect(t.log.slice(2)).toEqual(["revert r3", "revert r2"]);
    expect(t.history.state().undoStack).toHaveLength(0);
  });

  it("starts the next commit only after the table writes of the one before and their reload", async () => {
    let t!: ReturnType<typeof setup>;
    t = setup({ tableExpandAt: (row) => (row === 0 ? () => t.history.send((base) => t.write("expand", base, () => ({}))) : null) });
    t.type("a");
    t.type("b");
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "expand"]);
    // The table's growth moves no cell: typing goes on.
    t.type("c");
    await t.land();
    expect(t.log).toHaveLength(2);
    await t.relayout();
    expect(t.log).toEqual(["S!0,0=a", "expand", "S!1,0=b"]);
    await t.land();
    await t.land();
    expect(t.log[3]).toBe("S!2,0=c");
  });

  it("stays closed, with a notice, while a write may move cells: a host step, a row added by Tab", async () => {
    let t!: ReturnType<typeof setup>;
    t = setup({ tableRowAtTab: () => () => t.history.send((base) => t.write("add row", base, () => ({}))) });
    t.history.setSaving(true);
    for (const k of ["x", "F2", "Delete"]) t.ed.handleGridKey(key(k));
    expect(t.notices).toEqual(Array(3).fill("canvas_edit_busy_notice"));
    t.history.setSaving(false);
    t.ed.open("last");
    t.ed.handleEditorKey(key("Tab"));
    expect(t.ed.open("x")).toBe(false);
    await t.land();
    expect(t.log).toEqual(["S!0,0=last", "add row"]);
    expect(t.ed.open("x")).toBe(false);
    await t.land();
    expect(t.ed.open("x")).toBe(true);
    expect(t.notices).toHaveLength(5);
  });

  it("never writes a waiting commit into another file: its text is shown", async () => {
    const t = setup();
    t.type("a");
    t.type("b");
    t.showFile("f2");
    t.ed.setEditing(null);
    t.history.clearHistory();
    await t.land();
    expect(t.log).toEqual(["S!0,0=a"]);
    expect(t.notices).toEqual(["canvas_edit_failed: S!A2: b"]);
    expect(t.history.state().undoStack).toHaveLength(0);
    expect(t.ed.state()).toMatchObject({ editing: null, kept: [] });
  });

  it("F2 shows the text being saved, and typing the old value back is written", async () => {
    const t = setup({}, { "0,0": "old" });
    t.type("=1+1");
    t.active.row = 0;
    t.ed.handleGridKey(key("F2"));
    expect(t.ed.state().draft).toBe("=1+1");
    t.ed.setDraft("old");
    t.ed.handleEditorKey(key("Enter"));
    await t.land();
    expect(t.log).toEqual(["S!0,0==1+1", "S!0,0=old"]);
    await t.land();
    // Written, but the tiles are not read again yet.
    t.cells["0,0"] = "stale";
    t.active.row = 0;
    t.ed.open();
    expect(t.ed.state().draft).toBe("old");
    t.ed.cancel();
    await t.relayout();
    t.ed.open();
    expect(t.ed.state().draft).toBe("stale");
  });

  it("Delete waits its turn like a typed text", async () => {
    const t = setup({}, { "1,0": "x" });
    t.type("a");
    expect(t.ed.handleGridKey(key("Delete"))).toBe(true);
    expect(t.log).toEqual(["S!0,0=a"]);
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!1,0="]);
    await t.land();
    expect(t.history.state().undoStack).toHaveLength(2);
  });
});

describe("a text that cannot be written", () => {
  it("after a conflict nothing waiting is written: every text is kept, in order", async () => {
    const t = setup({}, { "3,0": "x" });
    t.type("a");
    t.type("b");
    t.type("c");
    t.ed.handleGridKey(key("Delete"));
    t.outside();
    await t.land();
    expect(t.notices).toEqual(["canvas_edit_conflict"]);
    await t.relayout();
    expect(t.ed.state().editing).toBeNull();
    expect(t.ed.state().kept.map((k) => [k.value, k.waits])).toEqual([["a", true], ["b", true], ["c", true]]);
    expect(t.ed.bringBack(t.ed.state().kept[0])).toBe(true);
    expect(t.ed.state()).toMatchObject({ draft: "a", editing: { row: 0, col: 0, kept: true } });
    // The window loses the focus: nobody has decided yet.
    t.ed.onEditorBlur({ relatedTarget: null });
    expect(t.log).toEqual(["S!0,0=a"]);
    t.ed.handleEditorKey(key("Enter"));
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!0,0=a"]);
    // The next one waits until it is asked for.
    expect(t.ed.state().editing).toBeNull();
    expect(t.ed.state().kept.map((k) => k.value)).toEqual(["b", "c"]);
    expect(t.notices).toEqual(["canvas_edit_conflict"]);
  });

  it("does the same when the reload after a conflict does not land in time", async () => {
    const t = setup();
    t.type("a");
    t.type("b");
    t.outside();
    await t.land();
    await t.advance(IDLE_WAIT_MS);
    expect(t.log).toEqual(["S!0,0=a"]);
    expect(t.ed.state()).toMatchObject({ editing: null, kept: [{ value: "a" }, { value: "b" }] });
  });

  it("shows all texts of a conflict in one notice when their file is no longer shown", async () => {
    const t = setup();
    t.type("a");
    t.type("b");
    t.type("c");
    t.outside();
    await t.land();
    t.showFile("f2");
    await t.relayout();
    expect(t.notices).toEqual(["canvas_edit_conflict", "canvas_edit_failed: S!A1: a; S!A2: b; S!A3: c"]);
    expect(t.ed.state()).toMatchObject({ editing: null, kept: [] });
  });

  it("a cell opened before a conflict is not written by its first Enter: it may have moved", async () => {
    const t = setup();
    t.type("a");
    t.ed.open("b");
    t.outside();
    await t.land();
    await t.relayout();
    t.ed.handleEditorKey(key("Enter"));
    await flush();
    expect(t.log).toEqual(["S!0,0=a"]);
    expect(t.notices).toEqual(["canvas_edit_conflict", "canvas_edit_conflict"]);
    expect(t.ed.state().editing).toBeNull();
    expect(t.ed.state().kept.map((k) => k.value)).toEqual(["a", "b"]);
    t.ed.bringBack(t.ed.state().kept[1]);
    t.ed.handleEditorKey(key("Enter"));
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!1,0=b"]);
    expect(t.ed.state().editing).toBeNull();
  });

  it("a conflict of a commit nobody waits for keeps its text too; back in its cell, Enter writes it", async () => {
    const t = setup();
    t.type("a");
    t.outside();
    await t.land();
    await t.relayout();
    expect(t.ed.state()).toMatchObject({ editing: null, kept: [{ row: 0, col: 0, value: "a", waits: true }] });
    t.active.row = 0;
    t.ed.open();
    expect(t.notices).toEqual(["canvas_edit_conflict"]);
    expect(t.log).toEqual(["S!0,0=a"]);
    t.ed.handleEditorKey(key("Enter"));
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!0,0=a"]);
    expect(t.ed.state()).toMatchObject({ editing: null, kept: [] });
  });

  it("the focus goes to another control: a text that came back waits, unwritten, and opens again with its cell", async () => {
    const t = setup();
    t.type("a");
    await t.fail();
    t.ed.onEditorBlur({ relatedTarget: { closest: () => null } });
    expect(t.ed.state()).toMatchObject({ editing: null, kept: [{ row: 0, col: 0, value: "a", waits: true }] });
    t.ed.reopenKept();
    expect(t.ed.state().editing).toBeNull();
    t.active.row = 0;
    t.ed.handleGridKey(key("F2"));
    expect(t.ed.state()).toMatchObject({ draft: "a", editing: { kept: true }, kept: [] });
    expect(t.log).toEqual(["S!0,0=a"]);
  });

  it("our own reload landing during a write is no conflict: all is written, without a notice", async () => {
    const t = setup();
    t.type("a");
    t.type("b");
    t.type("c");
    await t.land();
    // The reload of the first write lands while the second one is written.
    await t.relayout("v2");
    await t.land();
    await t.relayout("v3");
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!1,0=b", "S!2,0=c"]);
    expect(t.notices).toEqual([]);
    expect(t.history.state().undoStack).toHaveLength(3);
  });

  it("goes back into its cell when that is still selected, and stays until it is written", async () => {
    const t = setup();
    t.type("a");
    t.ed.open("b");
    void t.ed.commit(null);
    await t.land();
    await t.fail();
    expect(t.ed.state()).toMatchObject({ draft: "b", mode: "edit", editing: { row: 1, col: 0, kept: true } });
    expect(t.active).toEqual({ row: 1, col: 0 });
    void t.ed.commit(null);
    await t.fail();
    expect(t.ed.state()).toMatchObject({ draft: "b", editing: { row: 1, col: 0 } });
    t.ed.handleEditorKey(key("Enter"));
    await t.land();
    expect(t.ed.state().editing).toBeNull();
    expect(t.history.state().undoStack).toHaveLength(2);
  });

  it("is kept when its turn does not come in time", async () => {
    const t = setup();
    t.type("a");
    t.type("b");
    await t.advance(IDLE_WAIT_MS);
    expect(t.log).toEqual(["S!0,0=a"]);
    expect(t.notices).toEqual(["canvas_edit_busy_notice"]);
    expect(t.ed.state()).toMatchObject({ editing: null, kept: [{ row: 1, col: 0, value: "b" }] });
    expect(t.history.state().commits).toBe(1);
  });

  it("waits while another cell is open, and on another sheet", async () => {
    const t = setup();
    t.type("a");
    t.type("b");
    t.ed.open("c");
    await t.land();
    await t.fail();
    expect(t.ed.state()).toMatchObject({ draft: "c", kept: [{ sheet: "S", row: 1, col: 0, value: "b" }] });
    t.showSheet("Other");
    t.ed.cancel();
    const [text] = t.ed.state().kept;
    expect(t.ed.bringBack(text)).toBe(false);
    t.showSheet("S");
    t.ed.reopenKept();
    expect(t.ed.state().editing).toBeNull();
    expect(t.ed.bringBack(text)).toBe(true);
    expect(t.ed.state()).toMatchObject({ draft: "b", kept: [] });
  });

  it("dropKept forgets the texts of a sheet that is gone", async () => {
    const t = setup();
    t.type("a");
    t.type("b");
    t.showSheet("Other");
    await t.land();
    await t.fail();
    expect(t.notices).toEqual(["canvas_edit_failed"]);
    expect(t.ed.state().kept).toHaveLength(1);
    t.ed.dropKept("S");
    expect(t.ed.state().kept).toEqual([]);
  });

  it("a newer text of the same cell replaces it", async () => {
    const t = setup({}, { "0,0": "old" });
    t.type("a");
    t.active.row = 0;
    t.type("ab");
    await t.fail();
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!0,0=ab"]);
    expect(t.ed.state()).toMatchObject({ editing: null, kept: [] });
  });

  it("the next cell is typed when the answer comes: the letters stay there", async () => {
    const t = setup();
    t.type("a");
    await t.fail();
    expect(t.notices).toEqual(["canvas_edit_failed"]);
    expect(t.active).toEqual({ row: 1, col: 0 });
    t.type("b");
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!1,0=b"]);
    expect(t.ed.state().kept.map((k) => [k.value, k.waits])).toEqual([["a", true]]);
  });
});

describe("the texts on their way, in their cells", () => {
  /** What the session paints: `log` has every call, `now` what stands there. */
  function painted(over: Partial<CellEditorOptions> = {}, cells: Record<string, string> = {}) {
    const now = new Map<object, string>();
    const log: string[] = [];
    const settled: string[] = [];
    const preview: CellEditorOptions["preview"] = ([c]) => {
      const id = {};
      now.set(id, `${c.row},${c.col}=${c.value}`);
      log.push(now.get(id)!);
      return { settle: () => void settled.push(now.get(id)!), drop: () => void now.delete(id) };
    };
    return { ...setup({ preview, ...over }, cells), painted: log, settled, now: () => [...now.values()] };
  }

  it("a text whose write starts at once is painted once", async () => {
    const t = painted();
    t.type("a");
    await t.land();
    await t.relayout();
    t.type("b");
    await t.land();
    expect(t.painted).toEqual(["0,0=a", "1,0=b"]);
  });

  it("each until its write is answered; a second painting is not needed", async () => {
    const t = painted();
    t.type("a");
    t.type("b");
    t.type("c");
    expect(t.now()).toEqual(["0,0=a", "1,0=b", "2,0=c"]);
    // The grid takes the written ones away, once it has read them.
    await t.land();
    expect([t.now(), t.settled]).toEqual([["0,0=a", "1,0=b", "2,0=c"], ["0,0=a"]]);
    await t.fail();
    expect(t.now()).toEqual(["0,0=a", "2,0=c"]);
    await t.land();
    expect([t.settled, t.painted]).toEqual([["0,0=a", "2,0=c"], ["0,0=a", "1,0=b", "2,0=c"]]);
  });

  it("of two texts of one cell the newer one stays, over the write of the older one", async () => {
    const t = painted();
    t.type("a");
    t.type("b");
    t.active.row = 1;
    t.type("bb");
    expect(t.now()).toEqual(["0,0=a", "1,0=bb"]);
    const before = t.painted.length;
    await t.land();
    expect(t.log).toEqual(["S!0,0=a", "S!1,0=b"]);
    expect([t.now(), t.painted.length]).toEqual([["0,0=a", "1,0=bb"], before]);
  });

  it("not before its check has said yes, and never after a no", async () => {
    const answers: Array<(ok: boolean) => void> = [];
    const t = painted({ validate: (_s, row) => (row ? new Promise<boolean>((go) => answers.push(go)) : true) });
    t.type("a");
    t.type("b");
    t.ed.leaveCheck();
    t.type("c");
    t.ed.leaveCheck();
    await flush();
    expect(t.now()).toEqual(["0,0=a"]);
    answers[0](true);
    answers[1](false);
    await flush();
    expect(t.now()).toEqual(["0,0=a", "1,0=b"]);
  });

  it("not on another sheet or in another file, and gone when they are given up", async () => {
    const t = painted();
    t.ed.sheetRead(null, null, "v1");
    t.type("a");
    t.type("b");
    t.showSheet("Other");
    t.ed.sheetRead(null, null, "v1");
    expect(t.now()).toEqual([]);
    t.showSheet("S");
    t.ed.sheetRead(null, null, "v1");
    expect(t.now()).toEqual(["0,0=a", "1,0=b"]);
    t.ed.forget();
    expect(t.now()).toEqual([]);
  });
});
