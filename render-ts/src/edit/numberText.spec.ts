import { describe, expect, it } from "vitest";
import { createEditHistory } from "./editHistory.js";
import { CELL_NUMBER_TEXT, isNumberText, type TileCell } from "../grid/tileCodec.js";
import { createNumberText, holdsNumberText, type NumberTextOptions } from "./numberText.js";

type Cell = Pick<TileCell, "value" | "flags">;
const text = (value: string, flags = 0): Cell => ({ value: { kind: "text", value }, flags });
const NUMBER = text("007", CELL_NUMBER_TEXT);
const at = (row: number, col: number, lastRow = row, lastCol = col) => ({ firstRow: row, lastRow, firstCol: col, lastCol });

function setup(over: Partial<NumberTextOptions> = {}) {
  let version = 1;
  const calls: unknown[][] = [];
  const write = (...call: unknown[]) => {
    calls.push(call);
    version++;
    return { fileVersion: `v${version}`, revisionId: `r${version - 1}`, recalculated: 0 };
  };
  const transport = {
    writeCells: () => Promise.reject(new Error("not used")),
    numberText: async (...call: unknown[]) => write(...call),
    revertOwnerEdit: async (id: string, base: string) => write("undo", id, base),
  } as unknown as NumberTextOptions["transport"] & Parameters<typeof createEditHistory>[0]["transport"];
  const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "Data", reload: () => {}, notify: () => {} });
  const g = { ranges: [at(0, 0, 3, 0)], editable: true, readOnly: false, mark: "1" };
  const notices: string[] = [];
  const numbers = createNumberText({
    transport,
    writer: history,
    sheetName: () => "Data",
    fileMark: () => g.mark,
    ranges: () => g.ranges,
    cellAt: (row, col) => (row === 2 && col === 0 ? NUMBER : text("x")),
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    editing: () => false,
    saving: () => history.state().saving,
    notify: (k) => notices.push(k),
    ...over,
  });
  return { numbers, history, calls, g, notices };
}

describe("numbers stored as text", () => {
  it("are told by the flag of a text cell only", () => {
    expect(isNumberText(NUMBER)).toBe(true);
    expect(isNumberText(text("x"))).toBe(false);
    expect(isNumberText({ value: { kind: "bool", value: true }, flags: CELL_NUMBER_TEXT })).toBe(false);
  });

  it("are looked for in the first cells of a selection, loaded or not", () => {
    const only = (row: number) => (r: number) => (r === row ? NUMBER : null);
    expect(holdsNumberText([at(5, 5), at(0, 0, 9, 0)], only(9))).toBe(true);
    expect(holdsNumberText([at(0, 0, 1_048_575, 0)], only(1_999))).toBe(true);
    expect(holdsNumberText([at(0, 0, 1_048_575, 0)], only(2_000))).toBe(false);
  });
});

describe("createNumberText", () => {
  it("offers both for a selection that holds one, and nothing for any other", () => {
    const { numbers, g } = setup();
    expect(numbers.menu().map((e) => e.id)).toEqual(["number-convert", "number-ignore"]);
    g.ranges = [at(0, 0)];
    expect(numbers.menu()).toEqual([]);
    g.ranges = [at(2, 0)];
    g.editable = false;
    expect(numbers.menu()).toEqual([]);
    expect(setup({ canIgnore: () => false }).numbers.menu().map((e) => e.id)).toEqual(["number-convert"]);
  });

  it("writes the selection as one undo step; undo reverts it, redo writes again", async () => {
    const { numbers, history, calls, g } = setup();
    expect(await numbers.run("convert")).toBe(true);
    const areas = g.ranges;
    g.ranges = [at(8, 8)];
    await history.undo();
    await history.redo();
    expect(calls).toEqual([
      ["Data", areas, "convert", "v1"],
      ["undo", "r1", "v2"],
      ["Data", areas, "convert", "v3"],
    ]);
  });

  it("says so when the file is busy or became another one", async () => {
    const { numbers, calls, g, notices } = setup();
    const place = numbers.here();
    g.mark = "2";
    expect(await numbers.run("ignore", g.ranges, place)).toBe(false);
    g.readOnly = true;
    expect(await numbers.run("ignore", g.ranges, numbers.here())).toBe(false);
    expect(notices).toEqual(["canvas_edit_conflict", "canvas_edit_busy_notice"]);
    expect(calls).toEqual([]);
  });
});
