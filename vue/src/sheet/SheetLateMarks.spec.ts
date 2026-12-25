// The marks of old values come a moment after the sheet: its cells are loaded once more, and nothing
// the user does meanwhile is lost, moved or put back.
import { describe, expect, it } from "vitest";
import { watch } from "vue";
import { openWriters, settle, stubPage } from "./sheetWriters.testkit";

stubPage();
const book = () => [
  { name: "Jan", cells: Array.from({ length: 300 }, (_, row) => [{ row, col: 0, value: `item ${row}` }, { row, col: 1, value: "old" }]).flat() },
  { name: "Feb", cells: [{ row: 0, col: 0, value: "f" }] },
];
type Page = Awaited<ReturnType<typeof openWriters>>;
const start = async (row = 1, col = 1) => {
  const t = await openWriters(book() as never);
  t.at(row, col);
  await settle();
  return t;
};
const shown = (t: Page, row = 1, col = 1) => t.shell.grid.cellAt(row, col)?.cell.text;
const selected = (t: Page) => JSON.stringify([t.shell.sel.active.value, t.shell.sel.ranges.value]);
/** Every text the cell shows from now on, as often as the grid may paint (never in the middle of a step). */
const history = (t: Page) => {
  const seen = new Set([shown(t)]);
  watch(t.shell.grid.dataVersion, () => void seen.add(shown(t)));
  return () => [...seen.add(shown(t))];
};
const tiles = (t: Page) => t.calls.filter((c) => c.startsWith("tile")).length;
const layouts = (t: Page) => t.calls.filter((c) => c.startsWith("layout")).length;

describe("the marks come while the sheet is used", () => {
  it("a cell is typed in: the text, the selection and the place stay, and Enter writes it", async () => {
    const t = await start(150, 1);
    await t.type("mi");
    const before = [selected(t), t.shell.grid.view.value.scrollTop, layouts(t)];
    const asked = tiles(t);
    t.marks(0);
    // Typed on while the cells are loaded.
    t.letters("ne");
    await settle();
    expect(tiles(t)).toBeGreaterThan(asked);
    expect([t.cell(), t.bar()]).toEqual([["B151", "mine"], null]);
    expect([selected(t), t.shell.grid.view.value.scrollTop, layouts(t)]).toEqual(before);
    await t.key("Enter");
    expect([t.read(150, 1), t.writes().length, t.bar()]).toEqual(["mine", 1, null]);
  });

  it("those of a sheet that is not shown do nothing", async () => {
    const t = await start();
    const calls = t.calls.length;
    t.marks(1);
    await settle();
    expect(t.calls.length).toBe(calls);
  });

  it.each(["before the write", "with the answer of the write", "after the new cells"])("a cell was edited, and the marks of the version before it come %s: the new value stays, and so does the next cell that is open", async (when) => {
    const t = await start();
    const go = t.slow();
    await t.type("new");
    await t.key("Enter");
    await t.type("next");
    const place = selected(t);
    const seen = history(t);
    if (when === "before the write") (t.marks(0, "v1"), await settle());
    const answer = go();
    if (when.startsWith("with")) t.marks(0, "v1");
    await answer;
    t.marks(0, "v1");
    await settle();
    // Then those of the new version.
    t.marks(0);
    await settle();
    expect(seen()).toEqual(["new"]);
    expect([t.cell(), t.bar(), selected(t)]).toEqual([["B3", "next"], null, place]);
    await t.key("Enter");
    expect([t.read(1, 1), t.read(2, 1), t.writes().length]).toEqual(["new", "next", 2]);
  });

  it("the cells for the marks are still being loaded when a write is done: the old value does not come back", async () => {
    const t = await start();
    const { grid } = t.shell.host;
    const source = grid.source;
    const gate = () => {
      let open!: () => void;
      return { shut: new Promise<void>((r) => (open = r)), open: () => open() };
    };
    const [cells, layout] = [gate(), gate()];
    grid.source = () => {
      const real = source()!;
      return {
        ...real,
        // Those of the version they were asked for.
        tile: async (...a: Parameters<typeof real.tile>) => {
          const answer = await real.tile(...a);
          if (a[3] === "v1") await cells.shut;
          return answer;
        },
        layout: async (s: string | null) => (await layout.shut, real.layout(s)),
      };
    };
    t.marks(0);
    await settle();
    await t.type("new");
    await t.key("Enter");
    expect(t.writes().length).toBe(1);
    const seen = history(t);
    const asked = tiles(t);
    cells.open();
    await settle();
    layout.open();
    await settle();
    expect(tiles(t)).toBeGreaterThan(asked);
    expect(seen()).toEqual(["new"]);
  });
});
