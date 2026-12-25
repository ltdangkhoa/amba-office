// The grid goes away while texts are owed (`leave`): what `owed` lists at each point, that nothing
// is written over another writer's change, and that no text comes back into a cell.
import { describe, expect, it } from "vitest";
import type { CellRef } from "../grid/cellSource.js";
import { createCellEditor, type CellEditorOptions } from "./cellEditor.js";
import { createEditHistory } from "./editHistory.js";
import type { SpreadsheetCellInput } from "./editTransport.js";

const flush = () => new Promise((r) => setTimeout(r, 0));

/** A file on version `v1`; each write waits for `land` or `fail`. */
function setup(over: Partial<CellEditorOptions> = {}, closed?: () => boolean) {
  let n = 1;
  let layout = "v1";
  const active = { row: 0, col: 0 };
  const log: string[] = [];
  const notices: string[] = [];
  const pending: Array<{ land: () => void; fail: (e: unknown) => void }> = [];
  const history = createEditHistory({
    transport: {
      writeCells: (sheet: string, cells: SpreadsheetCellInput[], base: string) => {
        log.push(...cells.map((c) => `${sheet}!${c.row},${c.col}=${c.value} on ${base}`));
        return new Promise((resolve, reject) =>
          pending.push({
            land: () => (base === `v${n}` ? resolve({ fileVersion: `v${++n}`, revisionId: `r${n}`, recalculated: 0, cells: cells.map((c) => ({ ...c, previous: "" })) }) : reject({ kind: "conflict", message: "changed" })),
            fail: reject,
          }),
        );
      },
      revertOwnerEdit: async () => ({ fileVersion: `v${++n}`, revisionId: "x" }),
    },
    fileVersion: () => layout,
    sheetName: () => "S",
    reload: () => {},
    closed,
    notify: (k) => notices.push(k),
  });
  const ed = createCellEditor({
    history,
    file: () => "f",
    sheetName: () => "S",
    active: () => ({ ...active }),
    cellAt: () => ({ cell: { value: { kind: "text", value: "" }, formula: null } }) as unknown as CellRef,
    editable: () => true,
    move: () => {},
    focusGrid: () => {},
    notify: (k) => notices.push(k),
    ...over,
  });
  const type = (row: number, text: string) => {
    Object.assign(active, { row, col: 0 });
    expect(ed.open(text)).toBe(true);
  };
  const relayout = (v = `v${n}`) => {
    const before = layout;
    layout = v;
    history.fileVersionChanged(v, before);
  };
  return { ed, history, log, notices, type, relayout, outside: () => void n++, land: () => (pending.shift()!.land(), flush()), fail: (e: unknown) => (pending.shift()!.fail(e), flush()), texts: () => ed.owed().map((k) => `${k.row}=${k.value}`) };
}

describe("texts owed to the file", () => {
  it("the open cell, a commit on its way and one behind it, until each is written", async () => {
    const t = setup();
    expect(t.texts()).toEqual([]);
    t.type(0, "a");
    expect(t.texts()).toEqual(["0=a"]);
    void t.ed.commit(null);
    t.type(1, "=SUM(1");
    expect(t.texts()).toEqual(["0=a", "1==SUM(1)"]);
    void t.ed.commit(null);
    expect(t.texts()).toEqual(["0=a", "1==SUM(1)"]);
    await t.land();
    expect(t.texts()).toEqual(["1==SUM(1)"]);
    await t.land();
    expect(t.texts()).toEqual([]);
  });

  it("an unchanged or cancelled cell owes nothing; the newest text of a cell counts", async () => {
    const t = setup();
    t.type(0, "");
    expect(t.texts()).toEqual([]);
    t.ed.setDraft("x");
    t.ed.cancel();
    expect(t.texts()).toEqual([]);
    t.type(0, "old");
    void t.ed.commit(null);
    t.type(0, "new");
    expect(t.texts()).toEqual(["0=new"]);
  });

  it("a write that fails stays owed, out of its cell, and `forget` drops it", async () => {
    const t = setup();
    t.type(0, "a");
    void t.ed.commit(null);
    t.ed.leave(true);
    await t.fail({ kind: "io", message: "disk full" });
    expect(t.ed.state().editing).toBeNull();
    expect(t.texts()).toEqual(["0=a"]);
    t.ed.forget();
    t.ed.leave(false);
    expect(t.texts()).toEqual([]);
    t.ed.reopenKept();
    expect(t.ed.state().editing).toBeNull();
  });

  it("a refused check is owed, Cancel is not", async () => {
    for (const [answer, left] of [[false, ["0=a"]], ["cancel", []]] as const) {
      const t = setup({ validate: async () => answer });
      t.type(0, "a");
      void t.ed.commit(null);
      t.ed.leave(true);
      t.ed.leaveCheck();
      await flush();
      expect([t.texts(), t.log]).toEqual([left, []]);
    }
  });

  it("no cell opens while the grid goes away", () => {
    const t = setup();
    t.ed.leave(true);
    expect(t.ed.open("a")).toBe(false);
    t.ed.leave(false);
    expect(t.ed.open("a")).toBe(true);
  });
});

describe("another writer's change", () => {
  it("shown since the cell was opened: the text is not written over it", async () => {
    const t = setup();
    t.type(0, "mine");
    t.outside();
    t.relayout();
    t.ed.leave(true);
    void t.ed.commit(null);
    await flush();
    expect(t.log).toEqual([]);
    expect(t.texts()).toEqual(["0=mine"]);
  });

  it("the grid's own write is not one, whenever its layout comes", async () => {
    for (const early of [true, false]) {
      const t = setup();
      t.type(0, "a");
      void t.ed.commit(null);
      t.type(1, "b");
      if (early) t.relayout("v2");
      await t.land();
      if (!early) t.relayout("v2");
      t.ed.leave(true);
      void t.ed.commit(null);
      await flush();
      expect(t.log[1]).toBe("S!1,0=b on v2");
    }
  });

  it("with the grid staying, Enter writes on the version shown, as before", async () => {
    const t = setup();
    t.type(0, "mine");
    t.outside();
    t.relayout();
    void t.ed.commit(null);
    await flush();
    expect(t.log).toEqual(["S!0,0=mine on v2"]);
  });

  it("a conflict in a closed grid gives the texts behind it back without waiting for a reload", async () => {
    const t = setup({}, () => true);
    t.type(0, "a");
    void t.ed.commit(null);
    t.type(1, "b");
    void t.ed.commit(null);
    t.ed.leave(true);
    t.outside();
    await t.land();
    await flush();
    expect(t.log).toHaveLength(1);
    expect(t.texts().sort()).toEqual(["0=a", "1=b"]);
  });
});
