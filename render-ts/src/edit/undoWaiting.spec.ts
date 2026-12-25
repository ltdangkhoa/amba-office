// An undo pressed while typed cells wait to be written: it takes the last cell typed, or nothing.
// When one of the cells it waited for is refused, no earlier step is taken in its place.
import { describe, expect, it } from "vitest";
import { createCellEditor, type CellEditorOptions } from "./cellEditor.js";
import { createEditHistory } from "./editHistory.js";

const settle = async () => {
  for (let i = 0; i < 4; i++) await new Promise((r) => setTimeout(r, 0));
};

/** A file with a slow save: each write is answered by `land`, or refused by `refuse`. */
function setup(over: Partial<CellEditorOptions> = {}) {
  let version = "v0";
  let n = 0;
  const file: Record<string, string> = {};
  const before: Record<string, Record<string, string>> = {};
  const open: Array<{ land: () => void; refuse: () => void }> = [];
  const said: string[] = [];
  const slow = (change: () => void) =>
    new Promise<never>((resolve, reject) => {
      open.push({
        land() {
          const id = `r${++n}`;
          before[id] = { ...file };
          change();
          version = `v${n}`;
          resolve({ fileVersion: version, revisionId: id, cells: [] } as never);
        },
        refuse: () => reject({ kind: "invalid", message: "not here" }),
      });
    });
  const transport = {
    writeCells: (_s: string, cells: Array<{ row: number; value: string }>) => slow(() => cells.forEach((c) => (file[c.row] = c.value))),
    revertOwnerEdit: (id: string) =>
      slow(() => {
        for (const k of Object.keys(file)) delete file[k];
        Object.assign(file, before[id]);
      }),
  };
  const history = createEditHistory({ transport, fileVersion: () => version, sheetName: () => "Data", reload: () => {}, notify: (k) => said.push(k) });
  const active = { row: 0, col: 0 };
  const editor = createCellEditor({
    history,
    sheetName: () => "Data",
    active: () => active,
    cellAt: () => null,
    editable: () => true,
    readOnly: () => history.readOnly(),
    move: (dr) => void (active.row += dr),
    focusGrid: () => {},
    notify: (k) => said.push(k),
    ...over,
  });
  const next = async (how: "land" | "refuse") => {
    open.shift()?.[how]();
    await settle();
  };
  return {
    file,
    said,
    history,
    editor,
    /** One text below the other, each before the one above is saved. */
    type(...texts: string[]) {
      for (const text of texts) {
        editor.open(text);
        void editor.commit("down");
      }
    },
    slow,
    undo: () => void history.undo(),
    redo: () => void history.redo(),
    next,
    async all() {
      for (let i = 0; i < 8; i++) await next("land");
    },
  };
}

describe("undo while typed cells wait", () => {
  it("nothing refused: it takes the last cell, a second press the one before", async () => {
    const t = setup();
    t.type("A", "B", "C");
    t.undo();
    await t.all();
    expect(t.file).toEqual({ 0: "A", 1: "B" });
    const two = setup();
    two.type("A", "B", "C");
    two.undo();
    two.undo();
    await two.all();
    expect(two.file).toEqual({ 0: "A" });
  });

  it.each([1, 2])("the last cell is refused: %i presses take no earlier step", async (presses) => {
    const t = setup();
    t.type("A", "B", "C");
    for (let i = 0; i < presses; i++) t.undo();
    await t.next("land");
    await t.next("land");
    await t.next("refuse");
    await t.all();
    expect(t.file).toEqual({ 0: "A", 1: "B" });
    // What the user sees: the notice of the refusal, and the text that waits.
    expect(t.said).toEqual(["canvas_edit_failed"]);
    expect(t.editor.state().kept).toMatchObject([{ row: 2, value: "C" }]);
    // The next press is a new one.
    t.editor.cancel();
    t.undo();
    await t.all();
    expect(t.file).toEqual({ 0: "A" });
  });

  it.each([1, 2])("a cell in between is refused: %i presses take the one after it and nothing before", async (presses) => {
    const t = setup();
    t.type("A", "B", "C");
    for (let i = 0; i < presses; i++) t.undo();
    await t.next("land");
    await t.next("refuse");
    await t.all();
    expect(t.file).toEqual({ 0: "A" });
  });

  it("a press that undid nothing leaves the steps to redo", async () => {
    const t = setup();
    t.type("A", "B");
    await t.all();
    t.undo();
    await t.all();
    expect(t.file).toEqual({ 0: "A" });
    t.type("C");
    t.undo();
    await t.next("refuse");
    expect(t.file).toEqual({ 0: "A" });
    t.editor.cancel();
    t.redo();
    await t.all();
    expect(t.file).toEqual({ 0: "A", 1: "B" });
  });

  it("a table row that Tab asked for is refused: the step before it stays", async () => {
    let t!: ReturnType<typeof setup>;
    const grow = async () => !!(await t.history.send(() => t.slow(() => {})));
    t = setup({ tableRowAtTab: (row) => (row === 1 ? () => grow() : null) });
    t.type("A");
    await t.next("land");
    // The text of the cell is as it was: only the row is asked for.
    t.editor.open();
    void t.editor.commit("right");
    t.undo();
    await t.next("refuse");
    await t.all();
    expect(t.file).toEqual({ 0: "A" });
    t.undo();
    await t.all();
    expect(t.file).toEqual({});
  });

  it("a cell its rule refuses counts as one", async () => {
    let answer!: (v: boolean) => void;
    const t = setup({ validate: (_s, row) => (row === 1 ? new Promise<boolean>((r) => (answer = r)) : true) });
    t.type("A", "B");
    t.editor.leaveCheck();
    t.undo();
    await t.next("land");
    answer(false);
    await t.all();
    expect(t.file).toEqual({ 0: "A" });
  });

  it("another write under way that is refused: the step before it stays", async () => {
    const t = setup();
    t.type("A");
    await t.all();
    void t.history.write("Data", [{ row: 5, col: 0, value: "x" }]);
    t.undo();
    await t.next("refuse");
    await t.all();
    expect(t.file).toEqual({ 0: "A" });
  });
});
