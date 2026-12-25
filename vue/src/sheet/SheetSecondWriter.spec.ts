// Another writer moves, sorts, deletes and replaces cells while texts are typed: no text is written
// beside another row, replaces a value nobody has seen, or goes without a word.
import { describe, expect, it, vi } from "vitest";
import type { SheetSource } from "./sheetPorts";
import { openWriters, settle, stubPage } from "./sheetWriters.testkit";

stubPage();
type Sheets = Parameters<typeof openWriters>[0];
/** Rows with a name each, all different, and a value. */
const people = (n: number) => [{ name: "Jan", cells: Array.from({ length: n }, (_, i) => [{ row: i, col: 0, value: `person ${String((i * 7919) % 997).padStart(3, "0")}` }, { row: i, col: 1, value: `v${i}` }]).flat() }];
const items = (n: number) => [{ name: "Jan", cells: Array.from({ length: n }, (_, i) => ({ row: i, col: 0, value: `Item ${i + 1}` })) }];

async function start(row: number, col: number, sheets: unknown, tools = {}) {
  const t = await openWriters(sheets as Sheets, tools);
  t.at(row, col);
  await settle();
  return t;
}

/** Runs `then` once, after the next layout is read and before its cells are. `versions` false: a host that knows none for cells. */
function between(t: Awaited<ReturnType<typeof start>>, then: () => Promise<unknown>, versions = true) {
  const grid = t.shell.host.grid as unknown as { source: () => SheetSource };
  const source = grid.source;
  let done = false;
  grid.source = () => {
    const real = source();
    const layout = async (s: string | null) => {
      const l = await real.layout(s);
      if (!done) (done = true), await then();
      return l;
    };
    return { ...real, layout, tile: (s, r, locale, version) => (versions ? real.tile(s, r, locale, version) : real.tile(s, r, locale)) };
  };
  return () => done;
}

describe("the row a text was typed for is not known any more", () => {
  it.each([2, 41, 45])("%d rows with its own are deleted: nothing is written, the text is offered", async (n) => {
    const t = await start(60, 2, people(150));
    await t.type("note");
    await t.outside((cells) => cells.filter((c) => c.row < 60 || c.row >= 60 + n).map((c) => (c.row >= 60 + n ? { ...c, row: c.row - n } : c)));
    expect(t.bar()).toBe("canvas_kept_lost C61 note");
    t.readBar();
    await t.key("Enter");
    expect([t.writes(), t.bar()]).toEqual([[], "canvas_kept_lost C61 note"]);
  });

  it.each(["its row is deleted", "it and 9 more are deleted", "a row comes in above it"])("the column beside it ends right above it, and %s: nothing is written", async (what) => {
    const cells = people(40)[0].cells;
    const t = await start(20, 3, [{ name: "Jan", cells: [...cells, ...Array.from({ length: 20 }, (_, i) => ({ row: i, col: 2, value: `owner ${i}` }))] }]);
    await t.type("note");
    const by = what.startsWith("a row") ? 1 : what.includes("9") ? -10 : -1;
    await t.outside((all) => all.filter((c) => c.row < 20 || c.row >= 20 - Math.min(by, 0)).map((c) => (c.row >= 20 ? { ...c, row: c.row + by } : c)));
    t.readBar();
    await t.key("Enter");
    expect([t.writes(), t.bar()]).toEqual([[], "canvas_kept_lost D21 note"]);
  });

  it("a form where another field is filled in meanwhile: Enter writes", async () => {
    const t = await start(9, 1, [{ name: "Jan", cells: Array.from({ length: 14 }, (_, i) => ({ row: i * 3, col: 0, value: `Label ${i}` })) }]);
    await t.type("answer");
    await t.set(30, 1, "theirs");
    expect(t.bar()).toBeNull();
    await t.key("Enter");
    expect([t.read(9, 1), t.read(30, 1), t.bar()]).toEqual(["answer", "theirs", null]);
  });

  it("two rows change places and hold nothing in the columns beside the cell: nothing is written beside the other name", async () => {
    const rows = [["Name", "Date", "Owner", "Note", "Phone"], ["Ann", "12-03", "", "", ""], ["Bob", "12-02", "Kim", "", "555"], ["Eve", "12-01", "", "", ""], ["Joe", "12-04", "Lee", "", "556"]];
    const t = await start(1, 3, [{ name: "Jan", cells: rows.flatMap((r, row) => r.map((value, col) => ({ row, col, value })).filter((c) => c.value)) }]);
    await t.type("call Ann");
    await t.outside((cells) => cells.map((c) => ({ ...c, row: [0, 3, 2, 1, 4][c.row] })));
    t.readBar();
    await t.key("Enter");
    expect([t.writes(), t.bar()]).toEqual([[], "canvas_kept_lost D2 call Ann"]);
  });

  it("numbered items are sorted as text: nothing is written beside another one", async () => {
    for (let row = 5; row < 145; row += 20) {
      const t = await start(row, 1, items(150));
      const own = t.read(row, 0);
      await t.type("note");
      await t.outside((cells) => [...cells].sort((a, b) => (String(a.value) < String(b.value) ? -1 : 1)).map((c, i) => ({ ...c, row: i })));
      t.readBar();
      await t.key("Enter");
      for (const w of t.writes()) expect(t.read(Number(/B(\d+)=/.exec(w)![1]) - 1, 0)).toBe(own);
    }
  });
});

const book = () => [
  { name: "Jan", cells: [...["Item", "pen", "cup", "jar", "box", "tin", "end"].map((value, row) => ({ row, col: 0, value })), { row: 0, col: 1, value: "Price" }, { row: 1, col: 1, value: "old" }] },
  { name: "Feb", cells: [...["Item", "pen", "cup", "jar", "box", "tin", "end"].map((value, row) => ({ row, col: 0, value })), { row: 0, col: 1, value: "Price" }] },
];

describe("a cell is open while the other writer writes into its column", () => {
  /** Items with their sums, an empty column, notes, and a total in the last row. */
  const items = () => {
    const rows = [["Item", "Sum", "", ""], ["pen", "1", "", "seen"], ["cup", "2", "", ""], ["jar", "3", "", ""], ["Total", "6", "", ""]];
    return [{ name: "Jan", cells: rows.flatMap((r, row) => r.flatMap((value, col) => (value ? [{ row, col, value }] : []))) }];
  };

  it("the total's note, in the only row below, says nothing; the cell's own shows their value, and Enter writes", async () => {
    const t = await start(3, 3, items());
    await t.type("mine");
    await t.set(4, 3, "elsewhere");
    expect([t.cell(), t.bar()]).toEqual([["D4", "mine"], null]);
    await t.set(3, 3, "theirs");
    expect([t.cell(), t.bar()]).toEqual([["D4", "mine"], "canvas_kept_changed D4 theirs"]);
    t.readBar();
    await t.key("Enter");
    expect([t.read(3, 3), t.read(4, 3), t.bar()]).toEqual(["mine", "elsewhere", null]);
  });

  it("the header is edited while the first row under it is typed: nothing is asked", async () => {
    const t = await start(1, 1, items());
    await t.type("9");
    await t.set(0, 0, "Article");
    expect([t.cell(), t.bar()]).toEqual([["B2", "9"], null]);
    await t.key("Enter");
    expect([t.read(1, 1), t.read(0, 0), t.bar()]).toEqual(["9", "Article", null]);
  });
});

describe("their value is under one of this session's on its way to the file", () => {
  it.each(["opened and typed before the answer", "typed on when the answer comes"])("%s: it is shown before Enter replaces it", async (how) => {
    const t = await start(1, 1, book());
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    await t.set(1, 1, "theirs");
    // The cell still shows "mine".
    t.at(1, 1);
    await t.type("second");
    if (how.startsWith("opened")) await t.key("Enter");
    await go();
    t.at(1, 1);
    for (let i = 0; i < 3 && t.cell()?.[1] === "second"; i++) await t.key("Enter");
    expect([t.read(1, 1), t.writes().length]).toEqual(["theirs", 1]);
    if (!t.shell.editor.editing.value) await t.shell.kept.back(t.shell.editor.kept.value.find((k) => k.value === "second"));
    await settle();
    expect([t.cell(), t.bar()]).toEqual([["B2", "second"], "canvas_kept_changed B2 theirs"]);
    t.readBar();
    await t.key("Enter");
    expect(t.read(1, 1)).toBe("second");
  });

  it.each([true, false])("it is written between the layout and the cells the grid reads after an own write: shown before Enter all the same (cells with their version: %s)", async (versions) => {
    const t = await start(1, 1, book());
    const late = between(t, () => t.write("Jan", [{ row: 2, col: 1, value: "theirs" }]), versions);
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    await t.type("next");
    await go();
    expect([t.cell(), late()]).toEqual([["B3", "next"], true]);
    // The grid shows the other version, then the other writer changes something else.
    await t.set(6, 1, "x");
    expect(t.bar()).toBe("canvas_kept_changed B3 theirs");
    await t.key("Enter");
    expect(t.read(2, 1)).toBe("theirs");
  });

  it("a row comes in between the layout and the cells the grid reads after an own write: the next text is not written beside another name", async () => {
    const sheets = [{ name: "Jan", cells: ["pen", "cup", "jar", "box", "end"].flatMap((v, row) => [{ row, col: 0, value: v }, { row, col: 1, value: `v${row}` }]) }];
    const t = await start(1, 1, sheets);
    between(t, () => {
      sheets[0].cells = sheets[0].cells.map((c) => (c.row >= 1 ? { ...c, row: c.row + 1 } : c));
      return t.write("Jan", []);
    });
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    await t.type("next");
    await go();
    // Its row and the value above it changed in one step: where it is now is not certain.
    expect([t.cell(), t.bar()]).toEqual([["B3", "next"], "canvas_kept_lost B3 next"]);
    t.readBar();
    await t.key("Enter");
    expect([t.read(2, 0), t.read(2, 1), t.read(3, 1)]).toEqual(["cup", "mine", "v2"]);
  });

  it("the file changes at every read: a text typed then is not written, and offered when it is quiet again", async () => {
    const t = await start(1, 1, book());
    const grid = t.shell.host.grid as unknown as { source: () => SheetSource };
    const source = grid.source;
    grid.source = () => ({ ...source(), layout: async (s) => { const l = await source().layout(s); await t.write("Jan", []); return l; } });
    await t.type("before");
    await t.outside((cells) => cells);
    await settle();
    t.readBar();
    await t.key("Enter");
    await t.type("while");
    await t.key("Enter");
    expect(t.read(1, 1)).toBe("old");
    grid.source = source;
    await t.shell.grid.reload();
    await settle();
    expect([t.read(1, 1), t.read(2, 1)]).toEqual(["old", book()[0].cells.find((c) => c.row === 2 && c.col === 1)?.value ?? ""]);
    expect(t.shell.editor.owed().map((k) => k.value).sort()).toEqual(["before", "while"]);
  });

  it.each(["v2", "v3"])("a text is typed on cells of a layout whose other cells are of a newer version: not placed by an older one (%s)", async (typedOn) => {
    const t = await start(0, 0, [{ name: "Jan", cells: Array.from({ length: 400 }, (_, row) => ({ row, col: 0, value: `person ${(row * 7919) % 9973}` })) }]);
    const { grid, sel } = t.shell;
    grid.scrollTo(0, grid.geometry.value!.rows.offset(180));
    grid.flush();
    await settle();
    const port = t.shell.host.grid as unknown as { source: () => SheetSource };
    const source = port.source;
    // Two more versions, each just before the second block on screen is read.
    let left = 2;
    let typed!: () => void;
    const typing = new Promise<void>((done) => (typed = done));
    port.source = () => ({
      ...source(),
      async tile(s, r, locale, version) {
        if (r.row === 200 && r.col === 0 && left > 0) {
          left--;
          await new Promise((done) => setTimeout(done, 5));
          if (typedOn === "v2" && !left) await typing;
          await t.write("Jan", []);
        }
        return source().tile(s, r, locale, version);
      },
    });
    await t.outside((cells) => cells.map((c) => (c.row >= 100 ? { ...c, row: c.row + 1 } : c)));
    await vi.waitFor(() => expect([grid.layout.value?.fileVersion, grid.grounded(203, 0)]).toEqual([typedOn, false]), { interval: 1 });
    sel.select(188, 1);
    t.shell.focusGrid();
    await t.type("note");
    typed();
    await grid.reload();
    await vi.waitFor(() => expect(t.bar()).toBe("canvas_kept_lost B189 note"), { timeout: 3000 });
    expect(t.cell()).toEqual(["B189", "note"]);
    t.readBar();
    await t.key("Enter");
    expect(t.writes()).toEqual([]);
  });

  it("it was not their value but another cell's: nothing is said about this one", async () => {
    const t = await start(1, 1, book());
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    await t.set(5, 1, "theirs");
    t.at(1, 1);
    await t.type("second");
    await go();
    expect([t.cell(), t.shell.editor.editing.value?.theirs]).toEqual([["B2", "second"], undefined]);
  });

  it("another sheet of the same form was shown between: its cells are not compared with this one's", async () => {
    const sheets = book();
    const without = (cells: (typeof sheets)[0]["cells"]) => cells.filter((c) => c.row !== 3).map((c) => (c.row > 3 ? { ...c, row: c.row - 1 } : c));
    const jan = without(sheets[0].cells);
    sheets[1].cells = jan;
    const t = await start(3, 1, sheets);
    await t.type("mine");
    await t.set(3, 1, "theirs");
    await t.leave();
    t.shell.activeSheetIndex.value = 1;
    await settle();
    expect(t.shell.editor.kept.value).toMatchObject([{ value: "mine", lost: false }]);
    // Its row goes on "Jan", which looks as "Feb" does then.
    sheets[0].cells = jan;
    await t.write("Jan", []);
    t.shell.activeSheetIndex.value = 0;
    await settle();
    expect(t.shell.editor.kept.value).toMatchObject([{ value: "mine", lost: true }]);
  });
});

describe("each waiting text is one of its own", () => {
  const kept = (t: Awaited<ReturnType<typeof start>>) => t.shell.editor.kept.value.map((k) => [k.value, k.lost]);
  const owed = (t: Awaited<ReturnType<typeof start>>) => t.shell.editor.owed().map((k) => k.value).sort();

  it("the row of the first of two is deleted: both are kept", async () => {
    const t = await start(1, 1, book());
    const go = t.slow();
    await t.type("first");
    await t.key("Enter");
    await t.type("second");
    await t.key("Enter");
    await t.outside((cells) => cells.filter((c) => c.row !== 1).map((c) => (c.row > 1 ? { ...c, row: c.row - 1 } : c)));
    await go();
    expect(owed(t)).toEqual(["first", "second"]);
  });

  it("a text typed and written at the address a lost one had: that one stays, and F2 there does not bring it", async () => {
    const t = await start(3, 1, book());
    await t.type("precious");
    await t.rows(3);
    await t.leave();
    expect(kept(t)).toEqual([["precious", true]]);
    t.at(3, 1);
    await t.key("F2");
    expect(t.cell()).toEqual(["B4", ""]);
    await t.key("Escape");
    await t.type("7");
    await t.key("Enter");
    expect([t.read(3, 1), t.bar(), owed(t)]).toEqual(["7", "canvas_kept_lost B4 precious", ["precious"]]);
  });

  it("two lost ones of the same address, one discarded: the other stays", async () => {
    const t = await start(3, 1, book());
    for (const text of ["same", "same", "other"]) {
      t.at(3, 1);
      await t.type(text);
      await t.rows(3);
      await t.leave();
    }
    expect([kept(t).length, owed(t)]).toEqual([3, ["other", "same", "same"]]);
    await t.click("discard");
    expect(kept(t)).toHaveLength(2);
  });

  it("a new text in the cell of a waiting one takes its place once it is written, not before", async () => {
    const t = await start(1, 1, book());
    await t.type("mine");
    await t.set(1, 1, "theirs");
    await t.leave();
    t.at(1, 1);
    await t.type("new");
    await t.write("Jan", [{ row: 6, col: 1, value: "elsewhere" }]);
    await t.key("Enter");
    expect(owed(t)).toEqual(["mine", "new"]);
    t.shell.editor.cancel();
    await settle();
    t.shell.editor.kept.value.filter((k) => k.value === "new").forEach((k) => t.shell.editor.discard(k));
    t.at(1, 1);
    await t.type("newer");
    await t.key("Enter");
    expect([t.read(1, 1), owed(t), t.bar()]).toEqual(["newer", [], null]);
  });
});

describe("two texts of one cell", () => {
  async function both() {
    const t = await start(1, 1, book());
    await t.type("first");
    await t.set(1, 1, "theirs");
    await t.leave();
    t.at(1, 1);
    await t.write("Jan", [{ row: 6, col: 1, value: "elsewhere" }]);
    await t.type("second");
    await t.key("Enter");
    const [first, second] = ["first", "second"].map((x) => t.shell.editor.kept.value.find((k) => k.value === x)!);
    return { ...t, first, second };
  }

  it("the first one is written after all: the second still waits", async () => {
    const t = await both();
    await t.shell.kept.back(t.first);
    await settle();
    t.readBar();
    await t.key("Enter");
    expect([t.read(1, 1), t.bar()]).toEqual(["first", "canvas_kept_waiting B2 second"]);
  });

  it("both are on their way and refused: both are kept, and owed", async () => {
    const t = await both();
    const go = t.slow();
    await t.shell.kept.back(t.second);
    await settle();
    t.readBar();
    await t.key("Enter");
    await t.shell.kept.back(t.first);
    await settle();
    t.readBar();
    await t.key("Enter");
    await t.write("Jan", [{ row: 6, col: 1, value: "again" }]);
    await go();
    expect(t.shell.editor.owed().map((k) => k.value).sort()).toEqual(["first", "second"]);
  });
});

describe("typing goes on while a text is refused", () => {
  it.each(["another cell", "the same cell"])("%s was changed: the letters go into the next cells, the text waits", async (which) => {
    const t = await start(1, 1, book());
    await t.write("Jan", [which === "the same cell" ? { row: 1, col: 1, value: "theirs" } : { row: 6, col: 1, value: "x" }]);
    await t.type("mine");
    await t.key("Enter");
    t.readBar();
    for (const text of ["next", "third"]) {
      await t.type(text);
      await t.key("Enter");
    }
    expect([t.read(1, 1), t.read(2, 1), t.read(3, 1)]).toEqual([which === "the same cell" ? "theirs" : "old", "next", "third"]);
    expect([t.cell(), t.bar()]).toEqual([null, "canvas_kept_waiting B2 mine"]);
  });

  it.each([["Enter", 2, 1], ["Tab", 1, 2], ["ArrowDown", 2, 1], ["ArrowRight", 1, 2]] as const)("after %s no cell opens by itself, selection and focus stay", async (key, row, col) => {
    const t = await start(1, 1, book());
    await t.write("Jan", [{ row: 6, col: 1, value: "x" }]);
    await t.type("mine");
    await t.key(key);
    expect([t.cell(), t.shell.sel.active.value, t.bar()]).toEqual([null, { row, col }, "canvas_kept_waiting B2 mine"]);
    expect((document.activeElement as HTMLElement).tagName).toBe("TEXTAREA");
    // Going there with the keys opens it.
    t.at(1, 1);
    await t.key("F2");
    expect(t.cell()).toEqual(["B2", "mine"]);
  });

  it.each([["ArrowUp", 0, 1], ["ArrowLeft", 1, 0], ["Tab", 1, 0]] as const)("%s at the sheet's edge: the text waits all the same, the next letters are a text of their own", async (key, row, col) => {
    const t = await start(row, col, book());
    await t.write("Jan", [{ row: 6, col: 1, value: "x" }]);
    await t.type("mine");
    await t.key(key, { shiftKey: key === "Tab" });
    const at = row ? "A2" : "B1";
    expect([t.cell(), t.shell.sel.active.value, t.bar()]).toEqual([null, { row, col }, `canvas_kept_waiting ${at} mine`]);
    await t.type("next");
    expect(t.cell()).toEqual([at, "next"]);
  });

  it("the selection is still on the cell: the text comes back into it", async () => {
    const t = await start(1, 1, book());
    await t.write("Jan", [{ row: 6, col: 1, value: "x" }]);
    await t.type("mine");
    await t.shell.editor.commit(null);
    await settle();
    expect([t.cell(), t.bar()]).toEqual([["B2", "mine"], "canvas_kept_open B2"]);
  });

  it("the focus went to a control beside the grid: it stays there", async () => {
    const t = await start(1, 1, book());
    await t.write("Jan", [{ row: 6, col: 1, value: "x" }]);
    await t.type("mine");
    const box = document.body.appendChild(document.createElement("input"));
    box.focus();
    await settle();
    expect([t.cell(), t.bar(), document.activeElement]).toEqual([null, "canvas_kept_waiting B2 mine", box]);
    box.remove();
  });
});

describe("what the bar says stays true", () => {
  it("the old value typed again over theirs, and refused: it is kept", async () => {
    const t = await start(1, 1, book());
    await t.type("mine");
    await t.set(1, 1, "theirs");
    await t.leave();
    t.at(1, 1);
    await t.type("old");
    await t.write("Jan", [{ row: 6, col: 1, value: "elsewhere" }]);
    await t.key("Enter");
    expect(t.shell.editor.owed().map((k) => k.value)).toEqual(["mine", "old"]);
  });

  it("a refused Delete drops nothing, one that is written does", async () => {
    const t = await start(1, 1, book());
    await t.type("mine");
    await t.set(1, 1, "theirs");
    await t.leave();
    t.at(1, 1);
    await t.write("Jan", [{ row: 6, col: 1, value: "elsewhere" }]);
    await t.key("Delete");
    expect([t.read(1, 1), t.bar()]).toEqual(["theirs", "canvas_kept_waiting B2 mine"]);
    await t.key("Delete");
    expect([t.read(1, 1), t.bar()]).toEqual(["", null]);
  });

  it("rows move again after the user went to a lost text's cell: Enter does not write it there", async () => {
    const t = await start(3, 1, book());
    await t.type("mine");
    await t.rows(3);
    t.readBar();
    await t.key("Enter");
    await t.click("back");
    expect(t.bar()).toBe("canvas_kept_place B4");
    // Another cell is no news.
    await t.set(6, 1, "x");
    expect(t.bar()).toBe("canvas_kept_place B4");
    await t.rows(3);
    expect(t.bar()).toBe("canvas_kept_lost B4 mine");
    t.readBar();
    await t.key("Enter");
    expect([t.writes(), t.bar()]).toEqual([[], "canvas_kept_lost B4 mine"]);
    // Left again without an answer, its place is as unknown as before.
    await t.click("back");
    await t.leave();
    expect(t.bar()).toBe("canvas_kept_lost B4 mine");
  });

  it("this session pastes over their value: the bar no longer says that the cell holds it", async () => {
    const t = await start(1, 1, book());
    await t.type("mine");
    await t.set(1, 1, "theirs");
    await t.leave();
    const { editor } = t.shell;
    await editor.send(async () => t.write("Jan", [{ row: 1, col: 1, value: "pasted" }]));
    editor.record({ sheet: "Jan", cells: [], changes: [{ firstRow: 1, firstCol: 1, lastRow: 1, lastCol: 1 }] });
    await settle();
    await t.click("back");
    expect([t.cell(), t.bar()]).toEqual([["B2", "mine"], "canvas_kept_open B2"]);
  });

  it.each([["another cell", 6, "x", "canvas_kept_open B2"], ["the first value back", 1, "old", "canvas_kept_changed B2 old"]] as const)("this session pastes into the cell of a waiting text, then they write %s", async (_, row, value, bar) => {
    const t = await start(1, 1, book());
    await t.write("Jan", [{ row: 6, col: 0, value: "far" }]);
    await t.type("mine");
    await t.key("ArrowDown");
    await settle();
    const { editor } = t.shell;
    await editor.send(async () => t.write("Jan", [{ row: 1, col: 1, value: "pasted" }]));
    editor.record({ sheet: "Jan", cells: [], changes: [{ firstRow: 1, firstCol: 1, lastRow: 1, lastCol: 1 }] });
    await settle();
    await t.set(row, 1, value);
    await t.click("back");
    expect(t.bar()).toBe(bar);
  });

  it("another cell changes while a rule checks a text over their value: the Enter counts", async () => {
    let yes!: (ok: boolean) => void;
    const t = await start(1, 1, book(), { validate: () => new Promise<boolean>((r) => (yes = r)) });
    await t.type("mine");
    await t.set(1, 1, "theirs");
    t.readBar();
    await t.key("Enter");
    await t.set(6, 1, "elsewhere");
    yes(true);
    await settle();
    expect([t.cell(), t.read(1, 1), t.bar()]).toEqual([null, "mine", null]);
  });

  it("a text an input rule refused: the bar does not promise that Enter saves it", async () => {
    let no!: (ok: boolean) => void;
    const t = await start(1, 1, book(), { validate: () => new Promise<boolean>((r) => (no = r)) });
    await t.type("bad");
    await t.key("Enter");
    t.shell.editor.leaveCheck();
    no(false);
    await settle();
    expect([t.cell(), t.bar()]).toEqual([["B2", "bad"], null]);
    await t.set(1, 1, "theirs");
    expect(t.bar()).toBe("canvas_kept_changed B2 theirs");
  });

  it("their other formula is named when its cell moved too, one that only follows the move is not", async () => {
    for (const [formula, bar] of [["Z99*2", "canvas_kept_changed C3 =Z99*2"], ["B3*2", "canvas_kept_moved C3"]]) {
      const sheets = book();
      sheets[0].cells.push({ row: 1, col: 2, value: 4, formula: "B2*2" } as never);
      const t = await start(1, 2, sheets);
      await t.type("7");
      await t.outside((cells) => cells.map((c) => ({ ...c, row: c.row + 1, ...("formula" in c ? { formula } : {}) })) as never);
      expect(t.bar()).toBe(bar);
    }
  });
});
