// A committed text whose check has not answered yet: which keys go on to the next cell, whose
// check a host is asked about, and what becomes of the text when no answer comes or another file
// is shown.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createCellEditor, goesOn, type CellEditorVerdict } from "./cellEditor.js";
import { createEditHistory, IDLE_WAIT_MS } from "./editHistory.js";

function setup() {
  const at = { row: 0, col: 0 };
  let file = "one";
  const writes: string[] = [];
  const notices: string[] = [];
  const answers: Array<{ yes: (v: CellEditorVerdict) => void; fail: (e: unknown) => void }> = [];
  const notify = (key: string, p?: Record<string, string | number>) => void notices.push([key, p?.error].filter(Boolean).join(" "));
  const history = createEditHistory({
    transport: {
      async writeCells(sheet, cells) {
        writes.push(...cells.map((c) => `${file}:${sheet}!${c.row},${c.col}=${c.value}`));
        return { fileVersion: `v${writes.length + 1}`, revisionId: "r", cells: cells.map((c) => ({ ...c, previous: "" })), recalculated: 0 };
      },
      revertOwnerEdit: async () => ({ fileVersion: "v0", revisionId: "r" }),
    },
    fileVersion: () => "v1",
    sheetName: () => "S",
    reload: () => {},
    notify,
  });
  const ed = createCellEditor({
    history,
    sheetName: () => "S",
    file: () => file,
    active: () => ({ ...at }),
    cellAt: () => null,
    editable: () => true,
    move: (dr, dc) => {
      at.row += dr;
      at.col += dc;
    },
    focusGrid: () => {},
    select: (row, col) => Object.assign(at, { row, col }),
    notify,
    validate: () => new Promise<CellEditorVerdict>((yes, fail) => answers.push({ yes, fail })),
  });
  return { ed, history, at, writes, notices, answers, show: (f: string) => (file = f) };
}

const tick = () => vi.advanceTimersByTimeAsync(0);
beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("goesOn", () => {
  const k = (key: string, over = {}) => goesOn({ key, ...over });
  it("is every key pressed anew but Esc and a modifier alone; not Enter or Tab held down", () => {
    for (const key of ["a", " ", "=", "đ", "Delete", "Backspace", "F2", "ArrowDown", "Home", "PageDown", "F5", "Enter", "Tab"]) expect(k(key), key).toBe(true);
    expect(k("Process", { keyCode: 229 })).toBe(true);
    for (const key of ["v", "V", "z", "x", "y", "c", "b", "ArrowDown"]) expect(k(key, { metaKey: true }), key).toBe(true);
    for (const key of ["Shift", "Meta", "Control", "Alt", "CapsLock", "Escape"]) expect(k(key), key).toBe(false);
    for (const key of ["Enter", "Tab"]) expect(k(key, { repeat: true }), key).toBe(false);
    expect(k("ArrowDown", { altKey: true })).toBe(true);
  });
});

describe("leaving a pending check", () => {
  it("holds other edits back until the answer, as a commit that waits does", async () => {
    const t = setup();
    t.ed.open("a");
    void t.ed.commit("down");
    expect(t.history.state().waiting).toBe(false);
    t.ed.leaveCheck();
    expect(t.history.state().waiting).toBe(true);
    t.answers[0].yes(true);
    await tick();
    expect([t.history.state().waiting, t.writes]).toEqual([false, ["one:S!0,0=a"]]);
  });

  it("does nothing without one", () => {
    const { ed } = setup();
    expect(ed.leaveCheck()).toBe(false);
    ed.open("a");
    expect(ed.leaveCheck()).toBe(false);
    expect(ed.state().editing).not.toBeNull();
  });

  it("tells a host whose check it is", async () => {
    const t = setup();
    t.ed.open("a");
    void t.ed.commit("down");
    expect(t.ed.checkOf("S", 0, 0, "a")).toBe("open");
    t.ed.leaveCheck();
    expect(t.ed.checkOf("S", 0, 0, "a")).toBe("left");
    t.ed.open("b");
    void t.ed.commit("down");
    expect([t.ed.checkOf("S", 0, 0, "a"), t.ed.checkOf("S", 1, 0, "b")]).toEqual(["left", "open"]);
    t.ed.cancel();
    expect(t.ed.checkOf("S", 1, 0, "b")).toBe("gone");
    t.answers[0].yes(true);
    await tick();
    expect(t.ed.checkOf("S", 0, 0, "a")).toBe("gone");
    expect(t.writes).toEqual(["one:S!0,0=a"]);
  });

  it("no answer: the text is back in its cell with a notice, and a late yes writes nothing", async () => {
    const t = setup();
    t.ed.open("a");
    void t.ed.commit("down");
    t.ed.leaveCheck();
    await vi.advanceTimersByTimeAsync(IDLE_WAIT_MS + 1);
    expect(t.notices).toEqual(["canvas_edit_failed the check of the value did not answer"]);
    expect(t.ed.state()).toMatchObject({ draft: "a", editing: { row: 0, col: 0, kept: true } });
    t.answers[0].yes(true);
    await tick();
    expect(t.writes).toEqual([]);
  });

  it("another file is shown when the answer comes: nothing is written there, the text is said", async () => {
    const t = setup();
    t.ed.open("a");
    void t.ed.commit("down");
    t.show("two");
    t.ed.leaveCheck();
    t.answers[0].yes(true);
    await tick();
    expect(t.writes).toEqual([]);
    expect(t.notices).toEqual(["canvas_edit_failed S!A1: a"]);
    expect(t.ed.state().editing).toBeNull();
  });

  it("a text changed without a key during its check is checked again as a whole", async () => {
    const t = setup();
    t.ed.open("a");
    void t.ed.commit("down");
    t.ed.setDraft("ab");
    t.answers[0].yes(true);
    await tick();
    expect(t.writes).toEqual([]);
    t.answers[1].yes(true);
    await tick();
    expect(t.writes).toEqual(["one:S!0,0=ab"]);
    expect(t.at).toEqual({ row: 1, col: 0 });
  });

  it("a text changed without a key and then left is checked and written as it is now", async () => {
    const t = setup();
    t.ed.open("a");
    void t.ed.commit("down");
    t.ed.setDraft("ab");
    t.ed.leaveCheck();
    t.answers[0].yes(true);
    await tick();
    expect(t.writes).toEqual([]);
    t.answers[1].yes(true);
    await tick();
    expect(t.writes).toEqual(["one:S!0,0=ab"]);
  });

  it("a failed check of an open cell says so and keeps the cell open", async () => {
    const t = setup();
    t.ed.open("a");
    const done = expect(t.ed.commit("down")).rejects.toThrow("unreadable");
    t.answers[0].fail(new Error("unreadable"));
    await done;
    expect(t.notices).toEqual(["canvas_edit_failed unreadable"]);
    expect(t.ed.state()).toMatchObject({ draft: "a", checking: false, editing: { row: 0, col: 0 } });
  });
});
