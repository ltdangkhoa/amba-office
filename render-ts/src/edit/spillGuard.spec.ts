// Spill guard, headless: which spill covers a cell, the anchor, the outline and the dimmed anchor
// formula, Delete refused on part of a spill, and the ranges read per file version (kept for a new
// version of the same sheet, dropped for another sheet, newest answer only, a failed read).
import { describe, expect, it, vi } from "vitest";
import type { SpreadsheetSpillRange } from "./editTransport.js";
import { createSpillGuard, isSpillAnchor, partOfSpill, spillAt, spillBoxes, spilledFormulaAt, type SpillKey, type SpillRect } from "./spillGuard.js";

const col: SpreadsheetSpillRange = { firstRow: 1, firstCol: 4, lastRow: 3, lastCol: 4, formula: "SEQUENCE(3)" };
const block: SpreadsheetSpillRange = { firstRow: 0, firstCol: 6, lastRow: 1, lastCol: 7, formula: "SORT(A1:B2)" };
const at = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol): SpillRect => ({ firstRow, firstCol, lastRow, lastCol });
const geo = {
  boxes: vi.fn((r: SpillRect) => [{ left: r.firstCol * 10, top: r.firstRow * 10, width: (r.lastCol - r.firstCol + 1) * 10, height: (r.lastRow - r.firstRow + 1) * 10 }]),
};
const view = {} as never;

describe("spillAt", () => {
  it("finds the spill covering a cell, anchor and spilled cells alike", () => {
    expect(spillAt([col, block], 1, 4)).toBe(col);
    expect(spillAt([col, block], 3, 4)).toBe(col);
    expect(spillAt([col, block], 1, 7)).toBe(block);
    expect(spillAt([col, block], 4, 4)).toBeNull();
    expect(spillAt([col, block], 2, 5)).toBeNull();
    expect(spillAt([], 1, 4)).toBeNull();
  });

  it("tells the anchor from the cells it spilled into", () => {
    expect(isSpillAnchor(col, 1, 4)).toBe(true);
    expect(isSpillAnchor(col, 2, 4)).toBe(false);
  });
});

describe("outline and formula", () => {
  it("outlines the whole range, and nothing without a spill or a geometry", () => {
    expect(spillBoxes(geo, view, col)).toEqual([{ left: 40, top: 10, width: 10, height: 30 }]);
    expect(spillBoxes(geo, view, null)).toEqual([]);
    expect(spillBoxes(null, view, col)).toEqual([]);
  });

  it("shows the anchor's formula for a spilled cell, not for the anchor", () => {
    expect(spilledFormulaAt(col, { row: 1, col: 4 })).toBeNull();
    expect(spilledFormulaAt(col, { row: 3, col: 4 })).toBe("=SEQUENCE(3)");
    expect(spilledFormulaAt(null, { row: 3, col: 4 })).toBeNull();
  });
});

describe("partOfSpill", () => {
  it("finds a selection of spilled cells without the anchor", () => {
    expect(partOfSpill([col, block], at(2, 4))).toBe(col);
    expect(partOfSpill([col, block], at(2, 4, 3, 4))).toBe(col);
    expect(partOfSpill([col, block], at(1, 7))).toBe(block);
  });

  it("lets the anchor, a whole spill and cells outside it through", () => {
    expect(partOfSpill([col], at(1, 4))).toBeNull();
    expect(partOfSpill([col], at(1, 4, 3, 4))).toBeNull();
    expect(partOfSpill([col], at(2, 4, 4, 4))).toBeNull();
    expect(partOfSpill([col], at(5, 4))).toBeNull();
    expect(partOfSpill([], at(2, 4))).toBeNull();
  });
});

function setup(o: { ranges?: SpreadsheetSpillRange[]; selection?: SpillRect; selections?: SpillRect[]; editable?: boolean; readable?: boolean; sheet?: string } = {}) {
  const readSpills = vi.fn(async (_sheet: string) => o.ranges ?? [col]);
  const refuse = vi.fn();
  let sheet = o.sheet ?? "Grid";
  const guard = createSpillGuard({
    transport: { readSpills },
    readable: () => o.readable ?? true,
    sheetName: () => sheet,
    clear: { selection: () => o.selection ?? at(3, 4), selections: o.selections && (() => o.selections!), editable: () => o.editable ?? true, refuse },
  });
  return { guard, readSpills, refuse, setSheet: (s: string) => (sheet = s) };
}

const key = (k = "Delete", mods: Partial<SpillKey> = {}) => {
  const e = { key: k, ctrlKey: false, metaKey: false, altKey: false, prevented: false, preventDefault() {}, ...mods };
  e.preventDefault = () => void (e.prevented = true);
  return e;
};

describe("createSpillGuard", () => {
  it("reads the shown sheet's ranges and finds the spill of the active cell", async () => {
    const { guard, readSpills } = setup();
    await guard.load(false);
    expect(readSpills).toHaveBeenCalledWith("Grid");
    expect(guard.state().ranges).toEqual([col]);
    expect(guard.at({ row: 2, col: 4 })).toBe(col);
    expect(guard.at({ row: 8, col: 8 })).toBeNull();
  });

  it("reads nothing without a file, a version or a sheet", async () => {
    const a = setup({ readable: false });
    await a.guard.load(false);
    const b = setup({ sheet: "" });
    await b.guard.load(false);
    expect(a.readSpills).not.toHaveBeenCalled();
    expect(b.readSpills).not.toHaveBeenCalled();
  });

  it("keeps the ranges while a new version of the same sheet is read, drops them for another sheet", async () => {
    const { guard, readSpills, setSheet } = setup();
    await guard.load(false);
    let release!: (r: SpreadsheetSpillRange[]) => void;
    readSpills.mockImplementationOnce(() => new Promise((r) => (release = r)));
    const reading = guard.load(true);
    expect(guard.state().ranges).toEqual([col]);
    release([]);
    await reading;
    expect(guard.state().ranges).toEqual([]);
    await guard.load(false);
    setSheet("Other");
    readSpills.mockImplementationOnce(() => new Promise(() => {}));
    void guard.load(false);
    expect(guard.state().ranges).toEqual([]);
  });

  it("drops an older answer that comes later, and a failed read leaves no outline", async () => {
    const { guard, readSpills } = setup();
    let first!: (r: SpreadsheetSpillRange[]) => void;
    readSpills.mockImplementationOnce(() => new Promise((r) => (first = r)));
    const a = guard.load(false);
    readSpills.mockResolvedValueOnce([block]);
    await guard.load(true);
    first([col]);
    await a;
    expect(guard.state().ranges).toEqual([block]);
    readSpills.mockRejectedValueOnce(new Error("no host"));
    await guard.load(false);
    expect(guard.state().ranges).toEqual([]);
  });

  it("takes only an array from the host", async () => {
    const { guard, readSpills } = setup();
    readSpills.mockResolvedValueOnce(null as never);
    await guard.load(false);
    expect(guard.state().ranges).toEqual([]);
  });

  it("announces every change", async () => {
    const { guard } = setup();
    const seen = vi.fn();
    const off = guard.onChange(seen);
    await guard.load(false);
    expect(seen).toHaveBeenLastCalledWith({ ranges: [col] });
    off();
    await guard.load(false);
    expect(seen).toHaveBeenCalledTimes(1);
  });
});

describe("Delete on a spilled cell", () => {
  it("is refused with a notice, as Excel refuses changing part of an array", async () => {
    const { guard, refuse } = setup({ selection: at(3, 4) });
    await guard.load(false);
    const e = key();
    expect(guard.handleKey(e)).toBe(true);
    expect(e.prevented).toBe(true);
    expect(refuse).toHaveBeenCalledTimes(1);
  });

  it("refuses when any of several ranges is part of a spill", async () => {
    const first = setup({ selection: at(8, 0), selections: [at(2, 4, 3, 4), at(8, 0)] });
    await first.guard.load(false);
    const e = key();
    expect(first.guard.handleKey(e)).toBe(true);
    expect(e.prevented).toBe(true);
    expect(first.refuse).toHaveBeenCalledTimes(1);
    const none = setup({ selection: at(8, 0), selections: [at(1, 4, 3, 4), at(8, 0)] });
    await none.guard.load(false);
    expect(none.guard.handleKey(key())).toBe(false);
    expect(none.refuse).not.toHaveBeenCalled();
  });

  it("leaves the anchor, other keys, modified keys and a read-only grid to the usual handlers", async () => {
    const anchor = setup({ selection: at(1, 4) });
    const ro = setup({ selection: at(3, 4), editable: false });
    await anchor.guard.load(false);
    await ro.guard.load(false);
    expect(anchor.guard.handleKey(key())).toBe(false);
    expect(ro.guard.handleKey(key())).toBe(false);
    expect(anchor.guard.handleKey(key("Backspace"))).toBe(false);
    const spilled = setup({ selection: at(3, 4) });
    await spilled.guard.load(false);
    expect(spilled.guard.handleKey(key("Delete", { metaKey: true }))).toBe(false);
    expect(spilled.guard.handleKey(key("Delete", { ctrlKey: true }))).toBe(false);
    expect(spilled.guard.handleKey(key("Delete", { altKey: true }))).toBe(false);
    expect(anchor.refuse).not.toHaveBeenCalled();
    expect(ro.refuse).not.toHaveBeenCalled();
    expect(spilled.refuse).not.toHaveBeenCalled();
  });

  it("does nothing before the ranges are read, or without a clear option", async () => {
    const { guard, refuse } = setup();
    expect(guard.handleKey(key())).toBe(false);
    const bare = createSpillGuard({ transport: { readSpills: async () => [col] }, readable: () => true, sheetName: () => "Grid" });
    await bare.load(false);
    expect(bare.handleKey(key())).toBe(false);
    expect(refuse).not.toHaveBeenCalled();
  });
});
