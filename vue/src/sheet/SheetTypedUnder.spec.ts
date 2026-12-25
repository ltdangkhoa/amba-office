// The sheet is read again while a text is typed in it: only another writer's change of what is
// written in that very cell, or of where it is, stands between the text and its Enter.
import { describe, expect, it } from "vitest";
import { nextTick, ref } from "vue";
import { openWriters, settle, stubPage } from "./sheetWriters.testkit";

stubPage();
const READ = ["layout Jan", "tile Jan", "tile Jan", "tile Jan"];
/** Keys, and the calls they led to. */
const CALLS: Record<string, string[]> = {
  "a Enter b Enter c Enter": ["Jan!B2=a on v1", ...READ, "Jan!B3=b on v2", ...READ, "Jan!B4=c on v3", ...READ],
  "a Tab b Tab c Enter": ["Jan!B2=a on v1", ...READ, "Jan!C2=b on v2", ...READ, "Jan!D2=c on v3", ...READ],
  "a ArrowDown b ArrowRight c ArrowUp": ["Jan!B2=a on v1", ...READ, "Jan!B3=b on v2", ...READ, "Jan!C3=c on v3", ...READ],
  "a Enter Enter Enter b Escape c Enter": ["Jan!B2=a on v1", ...READ, "Jan!B4=c on v2", ...READ],
  "a Enter … ArrowUp b Enter … F2 x Enter": ["Jan!B2=a on v1", ...READ, "Jan!B2=b on v2", ...READ, "Jan!B3==1+1x on v3", ...READ],
};
const book = () => [
  { name: "Jan", cells: [{ row: 0, col: 0, value: "Item" }, { row: 0, col: 1, value: "Price" }, { row: 1, col: 0, value: "pen" }, { row: 1, col: 1, value: "old" }, { row: 2, col: 0, value: "cup" }, { row: 2, col: 1, value: 2, formula: "1+1" }, { row: 4, col: 0, value: "jar" }] },
  { name: "Feb", cells: [{ row: 0, col: 0, value: "f" }] },
];
const start = async (row = 1, col = 1, tools = {}) => {
  const t = await openWriters(book() as never, tools);
  t.at(row, col);
  return t;
};

describe("another writer's change is read while a cell is typed", () => {
  it("the same cell: the bar shows their value, typing goes on, and Enter writes once it could be read", async () => {
    const t = await start();
    await t.type("mi");
    await t.set(1, 1, "theirs");
    expect([t.cell(), t.bar()]).toEqual([["B2", "mi"], "canvas_kept_changed B2 theirs"]);
    await t.type("ne");
    await t.key("Enter");
    expect([t.cell(), t.writes()]).toEqual([["B2", "mine"], []]);
    t.readBar();
    await t.key("Enter");
    expect([t.cell(), t.writes().length, t.read(1, 1), t.bar()]).toEqual([null, 1, "mine", null]);
  });

  it("another cell, in the same row too: no bar, one write", async () => {
    const t = await start();
    await t.type("mine");
    await t.set(1, 0, "pencil");
    await t.set(4, 1, "9");
    expect(t.bar()).toBeNull();
    await t.key("Enter");
    expect([t.cell(), t.writes().length, t.read(1, 1), t.read(1, 0)]).toEqual([null, 1, "mine", "pencil"]);
  });

  it("only a new result or another format: no bar", async () => {
    const t = await start(2, 1);
    await t.type("7");
    await t.outside((cells) => cells.map((c) => (c.row === 2 && c.col === 1 ? { ...c, value: 99, text: "99.00", edit: "9900%" } : c)) as never);
    expect(t.bar()).toBeNull();
    await t.key("Enter");
    expect(t.read(2, 1)).toBe("7");
  });

  it("a formula was replaced by its value: that is a change", async () => {
    const t = await start(2, 1);
    await t.type("7");
    await t.set(2, 1, "2");
    expect(t.bar()).toBe("canvas_kept_changed B3 2");
  });

  it("a cell a formula spills into has a new result: no bar", async () => {
    const ranges = ref([{ firstRow: 2, firstCol: 1, lastRow: 3, lastCol: 1, formula: "1+1" }]);
    const t = await start(3, 1, { keys: { spill: { handleKey: () => false, ranges } } });
    await t.set(3, 1, "result 1");
    await t.type("7");
    await t.set(3, 1, "result 2");
    expect(t.bar()).toBeNull();
  });

  it("both typed the same: nothing shown, nothing written", async () => {
    const t = await start();
    await t.type("same");
    await t.set(1, 1, "same");
    expect(t.bar()).toBeNull();
    await t.key("Enter");
    expect([t.cell(), t.bar(), t.writes()]).toEqual([null, null, []]);
  });

  it("both typed the same, and the write met theirs: nothing shown, nothing written again", async () => {
    const t = await start();
    const go = t.slow();
    await t.type("same");
    await t.key("Enter");
    await t.write("Jan", [{ row: 1, col: 1, value: "same" }]);
    await go();
    expect([t.cell(), t.bar(), t.writes().length, t.shell.editor.owed()]).toEqual([null, null, 1, []]);
  });

  it("they put the old value back: no question is left", async () => {
    const t = await start();
    await t.type("mine");
    await t.set(1, 1, "theirs");
    await t.set(1, 1, "old");
    expect(t.bar()).toBeNull();
    await t.key("Enter");
    expect(t.read(1, 1)).toBe("mine");
  });

  it("a press elsewhere does not write over it: the text waits", async () => {
    const t = await start();
    await t.type("mine");
    await t.set(1, 1, "theirs");
    await t.leave();
    expect([t.cell(), t.writes(), t.bar()]).toEqual([null, [], "canvas_kept_waiting B2 mine"]);
  });

  it("a held Enter does not write it, however long it is held", async () => {
    const t = await start();
    await t.type("mine");
    await t.set(1, 1, "theirs");
    t.readBar();
    for (let i = 0; i < 3; i++) await t.key("Enter", { repeat: true });
    expect([t.cell(), t.writes()]).toEqual([["B2", "mine"], []]);
    await t.key("Enter");
    expect(t.read(1, 1)).toBe("mine");
  });

  it("the text waits for its turn behind a check when they change its cell: it is not written", async () => {
    let yes!: (ok: boolean) => void;
    const t = await start(1, 1, { validate: () => new Promise<boolean>((r) => (yes = r)) });
    await t.type("mine");
    await t.key("Enter");
    t.shell.editor.leaveCheck();
    await t.set(1, 1, "theirs");
    yes(true);
    await settle();
    expect([t.writes(), t.read(1, 1), t.cell()]).toEqual([[], "theirs", null]);
    await t.click("back");
    expect([t.cell(), t.bar()]).toEqual([["B2", "mine"], "canvas_kept_changed B2 theirs"]);
  });
});

describe("the session's own writes reach the cell while it is typed", () => {
  it("a write on its way, read before and after its answer: no bar", async () => {
    const t = await start();
    const go = t.slow();
    await t.type("first");
    await t.key("Enter");
    t.at(1, 1);
    await t.type("second");
    await go();
    expect(t.bar()).toBeNull();
    await t.key("Enter");
    expect([t.read(1, 1), t.bar(), t.writes().length]).toEqual(["second", null, 2]);
  });

  it("a paste or an undo that lands meanwhile: no bar", async () => {
    const t = await start();
    await t.type("mine");
    const { editor } = t.shell;
    await editor.send(async () => t.write("Jan", [{ row: 1, col: 1, value: "pasted" }]));
    editor.record({ sheet: "Jan", cells: [], changes: [{ firstRow: 1, firstCol: 1, lastRow: 1, lastCol: 1 }] });
    await settle();
    expect([t.read(1, 1), t.bar()]).toEqual(["pasted", null]);
    await editor.send(async () => t.write("Jan", [{ row: 1, col: 1, value: "old" }]));
    await settle();
    expect(t.bar()).toBeNull();
    await t.key("Enter");
    expect([t.read(1, 1), t.bar()]).toEqual(["mine", null]);
  });

  it("their change of another cell comes in the same version as the own write: no bar", async () => {
    const t = await start();
    await t.type("first");
    // The own version is never shown: the next one read is theirs, with both in it.
    t.shell.grid.reload = async () => {};
    const go = t.slow();
    await t.key("Enter");
    t.at(1, 1);
    await t.type("second");
    await go();
    await t.set(4, 1, "9");
    expect(t.bar()).toBeNull();
  });
});

describe("rows moved under a text", () => {
  it("by another writer, while it is typed: it goes with its cell, is said, and Enter writes it there", async () => {
    const t = await start();
    await t.type("mine");
    await t.rows(0);
    expect([t.cell(), t.bar()]).toEqual([["B3", "mine"], "canvas_kept_moved B3"]);
    await t.key("Enter");
    expect(t.writes()).toEqual([]);
    t.readBar();
    await t.key("Enter");
    expect([t.read(2, 1), t.read(1, 1), t.writes().length]).toEqual(["mine", "Price", 1]);
  });

  it("by the change that refuses its write: it waits for the cell that moved", async () => {
    const t = await start();
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    await t.rows(0);
    await go();
    expect([t.cell(), t.bar()]).toEqual([null, "canvas_kept_waiting B3 mine"]);
    await t.click("back");
    expect([t.cell(), t.bar(), t.writes().length, t.read(2, 1)]).toEqual([["B3", "mine"], "canvas_kept_moved B3", 1, "old"]);
  });

  it("nobody can tell where its cell is: Enter does not write, the text is offered", async () => {
    const t = await start(3, 1);
    await t.type("mine");
    // A row came right beside the empty one that is typed in.
    await t.rows(4);
    expect([t.cell(), t.bar()]).toEqual([["B4", "mine"], "canvas_kept_lost B4 mine"]);
    t.readBar();
    await t.key("Enter");
    expect([t.cell(), t.writes(), t.bar()]).toEqual([null, [], "canvas_kept_lost B4 mine"]);
    await t.click("back");
    expect([t.cell(), t.bar()]).toEqual([["B4", "mine"], "canvas_kept_place B4"]);
    t.readBar();
    await t.key("Enter");
    expect([t.read(3, 1), t.bar()]).toEqual(["mine", null]);
  });

  it("under a waiting text: by another writer, and by this session", async () => {
    const t = await start();
    await t.type("mine");
    await t.set(1, 1, "theirs");
    await t.leave();
    await t.rows(0);
    expect(t.bar()).toBe("canvas_kept_waiting B3 mine");
    const { editor } = t.shell;
    await editor.send(async () => {
      await t.rows(0);
      return t.write("Jan", []);
    });
    editor.record({ sheet: "Jan", cells: [], moves: ["Jan"] });
    await settle();
    expect(t.bar()).toBe("canvas_kept_waiting B4 mine");
    await t.click("back");
    expect([t.cell(), t.bar()]).toEqual([["B4", "mine"], "canvas_kept_changed B4 theirs"]);
  });

  it("while another sheet is shown: its address may be wrong by now, and the bar says so", async () => {
    const t = await start();
    await t.type("mine");
    await t.set(1, 1, "theirs");
    t.shell.activeSheetIndex.value = 1;
    await settle();
    expect(t.bar()).toBe("canvas_kept_waiting Jan!B2 mine");
    await t.rows(1);
    expect(t.bar()).toBe("canvas_kept_lost Jan!B2 mine");
    await t.click("back");
    expect([t.cell(), t.writes()]).toEqual([["B2", "mine"], []]);
    expect(t.bar()).toBe("canvas_kept_place B2");
  });
});

describe("nobody else writes", () => {
  /** Keys as fast as they come, then the rest: every call the editor makes, in order. */
  async function sequence(keys: string[]) {
    const t = await start();
    t.calls.length = 0;
    for (const k of keys) {
      if (k === "…") await settle();
      else if (/^[A-Z]/.test(k)) t.press(k);
      else t.letters(k);
      // Each key is an event of its own; nothing is waited for.
      await nextTick();
    }
    await settle();
    return { calls: t.calls, steps: t.shell.editor.undoStack.value.length, bar: t.bar() };
  }

  // The lists were recorded before texts were followed.
  it.each(Object.entries(CALLS))("%s: the same calls as before", async (keys, calls) => {
    expect(await sequence(keys.split(" "))).toEqual({ calls, steps: calls.filter((c) => c.includes("=")).length, bar: null });
  });
});
