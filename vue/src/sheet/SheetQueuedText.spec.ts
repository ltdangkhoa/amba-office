// Texts that wait for the write before them are shown in their cells, over the real editor and grid.
import { describe, expect, it, vi } from "vitest";
import type { FakeSheet } from "../../../render-ts/src/grid/canvasTestKit.testkit";
import { openWriters, settle, stubPage } from "./sheetWriters.testkit";

stubPage();

const book = (): FakeSheet[] => [
  { name: "Jan", cells: Array.from({ length: 9 }, (_, row) => [{ row, col: 0, value: `name ${row}` }, { row, col: 1, value: `old ${row}` }]).flat() },
  { name: "Feb", cells: [{ row: 2, col: 1, value: "feb" }] },
];

/** The first text is on its way, the others wait. */
async function start(...texts: string[]) {
  const sheets = book();
  const t = await openWriters(sheets);
  const land = t.slow();
  t.at(1, 1);
  for (const text of texts) {
    await t.type(text);
    await t.key("Enter");
  }
  const shows = (row: number, col = 1) => t.shell.grid.cellAt(row, col)?.cell.text ?? "";
  return { ...t, sheets, land, shows };
}

describe("texts behind a write", () => {
  it("are in their cells at once and stay there until the file has them", async () => {
    const t = await start("a", "b", "c");
    expect([1, 2, 3, 4].map((r) => t.shows(r))).toEqual(["a", "b", "c", "old 4"]);
    expect(t.writes()).toHaveLength(1);
    await t.land();
    expect([1, 2, 3, 4].map((r) => t.shows(r))).toEqual(["a", "b", "c", "old 4"]);
    expect([1, 2, 3].map((r) => t.read(r, 1))).toEqual(["a", "b", "c"]);
  });

  it("a formula shows the old value, as it does while it is written; an emptied cell is empty", async () => {
    const t = await start("=1+1", "=2+2");
    expect([t.shows(1), t.shows(2)]).toEqual(["old 1", "old 2"]);
    await t.key("Delete");
    expect(t.shows(3)).toBe("");
    await t.land();
  });

  it("refused: the cells show the file again, and the texts are kept", async () => {
    const t = await start("a", "b", "c");
    await t.write("Feb", [{ row: 0, col: 0, value: "x" }]);
    await t.land();
    expect([1, 2, 3].map((r) => t.shows(r))).toEqual(["old 1", "old 2", "old 3"]);
    expect(t.shell.editor.owed().map((o) => o.value).sort()).toEqual(["a", "b", "c"]);
  });

  it("another writer moves the rows: never on the row that came to its place", async () => {
    const t = await start("a", "b");
    await t.rows(2);
    const rows = Array.from({ length: 10 }, (_, r) => [t.shows(r, 0), t.shows(r)]).filter(([, v]) => v === "b");
    expect(rows.every(([name]) => name === "name 2")).toBe(true);
    expect(t.shows(2)).not.toBe("b");
    await t.land();
    expect(t.shows(2)).not.toBe("b");
  });

  it("the one being written, too: not beside another name when the rows move before the answer", async () => {
    for (const by of [1, 2]) {
      const t = await start("a");
      expect(t.shows(1)).toBe("a");
      await t.rows(1, by);
      const beside = Array.from({ length: 12 }, (_, r) => (t.shows(r) === "a" ? t.shows(r, 0) : null)).filter((x) => x !== null);
      expect(beside.every((name) => name === "name 1")).toBe(true);
      expect([t.shows(1, 0), t.shows(1)]).toEqual(["", ""]);
      await t.land();
      expect([t.shows(1 + by, 0), t.shows(1 + by), t.shows(1)]).toEqual(["name 1", "old 1", ""]);
    }
  });

  it("the one being written is there again when its sheet is shown again", async () => {
    const t = await start("a");
    t.shell.activeSheetIndex.value = 1;
    await settle();
    expect(t.shows(1)).toBe("");
    t.shell.activeSheetIndex.value = 0;
    await settle();
    expect(t.shows(1)).toBe("a");
    await t.land();
    expect([t.shows(1), t.read(1, 1)]).toEqual(["a", "a"]);
  });

  it("another sheet does not show them, and they are back with their own", async () => {
    const t = await start("a", "b");
    t.shell.activeSheetIndex.value = 1;
    await settle();
    expect(t.shows(2)).toBe("feb");
    t.shell.activeSheetIndex.value = 0;
    await settle();
    expect([t.shows(0, 0), t.shows(2)]).toEqual(["name 0", "b"]);
    await t.land();
    expect(t.read(2, 1)).toBe("b");
  });
});

describe("scrolling", () => {
  it("costs nothing while no text waits: the grid has nothing to look up", async () => {
    const t = await openWriters(book());
    const painted = vi.spyOn(t.shell.grid, "preview");
    t.at(1, 1);
    await t.type("a");
    await t.key("Enter");
    const once = painted.mock.calls.length;
    await t.type("b");
    await t.key("Enter");
    // One for each write, as ever, and none by the queue.
    expect([once, painted.mock.calls.length]).toEqual([1, 2]);
  });
});
