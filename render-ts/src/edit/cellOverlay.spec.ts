// The optimistic overlay: how a typed input shows before its tile arrives, batches over a cell
// source, and when they go (a reload that holds them, a refusal, a clear).
import { describe, expect, it, vi } from "vitest";
import { DEFAULT_STYLE, type CellRef, type CellSource } from "../grid/cellSource.js";
import { staysText } from "./cellInput.js";
import { createCellOverlay, optimisticCell } from "./cellOverlay.js";

function ref(row: number, col: number, text: string, style = DEFAULT_STYLE, styleIndex = 0): CellRef {
  return { cell: { row, col, flags: 0, style: styleIndex, value: { kind: "text", value: text }, text, formula: null, color: null, align: "left", fill: null }, style };
}

/** A cell source over a map of cells. */
function source(cells: CellRef[]): CellSource {
  const at = new Map(cells.map((c) => [`${c.cell.row}:${c.cell.col}`, c]));
  return {
    loaded: () => true,
    cellAt: (r, c) => at.get(`${r}:${c}`) ?? null,
    forRow(row, c0, c1, fn) {
      for (const c of [...at.values()].filter((x) => x.cell.row === row && x.cell.col >= c0 && x.cell.col <= c1).sort((a, b) => a.cell.col - b.cell.col)) fn(c);
    },
  };
}

const row = (s: CellSource, r: number, c0 = 0, c1 = 9) => {
  const out: string[] = [];
  s.forRow(r, c0, c1, (x) => out.push(`${x.cell.col}=${x.cell.text ?? ""}`));
  return out;
};

describe("optimisticCell", () => {
  it("numbers right, TRUE/FALSE centred and upper-cased, text left; the cell keeps its style", () => {
    const bold = { ...DEFAULT_STYLE, bold: true };
    const base = ref(0, 0, "old", bold, 7);
    expect(optimisticCell(base, 0, 0, " 1.5e3 ")).toMatchObject({ cell: { value: { kind: "number", value: 1500 }, align: "right", text: "1.5e3", style: 7 }, style: bold });
    expect(optimisticCell(base, 0, 0, "-.5")!.cell.value).toEqual({ kind: "number", value: -0.5 });
    expect(optimisticCell(base, 0, 0, "true")).toMatchObject({ cell: { value: { kind: "bool", value: true }, align: "center", text: "TRUE" } });
    expect(optimisticCell(base, 0, 0, "False")!.cell.value).toEqual({ kind: "bool", value: false });
    expect(optimisticCell(base, 0, 0, "1,5")).toMatchObject({ cell: { value: { kind: "text", value: "1,5" }, align: "left", text: "1,5" } });
  });

  it("a formula is not known: null; an empty input empties the cell", () => {
    expect(optimisticCell(null, 0, 0, "=A1")).toBeNull();
    expect(optimisticCell(null, 2, 3, "")).toEqual({
      cell: { row: 2, col: 3, flags: 0, style: 0, value: { kind: "empty" }, text: null, formula: null, color: null, align: "left", fill: null },
      style: DEFAULT_STYLE,
      was: null,
    });
  });

  it("a write under way stays a text only in a cell that is one in the file", () => {
    const number = (edit: string): CellRef => {
      const r = ref(0, 0, "12,345");
      return { ...r, cell: { ...r.cell, value: { kind: "number", value: 12.345 }, edit } };
    };
    const after = (base: CellRef | null, ...typed: string[]) => typed.reduce<CellRef | null>((b, t) => optimisticCell(b, 0, 0, t), base);
    // `1,5` typed in an ordinary cell is a number in Vietnamese, though it shows as a text until then.
    expect(staysText(after(null, "1,5"))).toBe(false);
    expect(staysText(after(number("12.3450"), "1,5"))).toBe(false);
    expect(staysText(after(ref(0, 0, "old"), "1,5"))).toBe(false);
    // The digits of a text cell, also after two writes; and a text that looks like a number.
    expect(staysText(after(number("12.345"), "12.346"))).toBe(true);
    expect(staysText(after(number("12.345"), "a", "12.346"))).toBe(true);
    expect(staysText(after(ref(0, 0, "12.345"), "12.346"))).toBe(true);
    // Its own text from the file, as before.
    expect(staysText(ref(0, 0, "old"))).toBe(true);
  });

  it("a line break turns wrapping on (once)", () => {
    const r = optimisticCell(null, 0, 0, "a\nb")!;
    expect(r.style.wrap).toBe(true);
    expect(DEFAULT_STYLE.wrap).toBe(false);
    const wrapped = { ...DEFAULT_STYLE, wrap: true };
    expect(optimisticCell(ref(0, 0, "", wrapped), 0, 0, "a\nb")!.style).toBe(wrapped);
  });
});

describe("cell overlay", () => {
  const base = source([ref(0, 0, "A1"), ref(0, 2, "C1"), ref(0, 4, "E1"), ref(1, 0, "A2")]);

  it("shows the inputs over the source in column order, and repaints", () => {
    const o = createCellOverlay();
    const changed = vi.fn();
    o.add(
      [
        { row: 0, col: 2, value: "x" },
        { row: 0, col: 1, value: "y" },
        { row: 0, col: 6, value: "5" },
        { row: 0, col: 3, value: "=A1" }, // a formula: the tile's value stays
      ],
      (r, c) => base.cellAt(r, c),
      () => 0,
      changed,
    );
    expect(changed).toHaveBeenCalledTimes(1);
    expect(o.size()).toBe(3);
    const s = o.wrap(base);
    expect(s.cellAt(0, 2)!.cell.text).toBe("x");
    expect(s.cellAt(0, 0)!.cell.text).toBe("A1");
    expect(row(s, 0)).toEqual(["0=A1", "1=y", "2=x", "4=E1", "6=5"]);
    expect(row(s, 0, 1, 3)).toEqual(["1=y", "2=x"]);
    expect(row(s, 1)).toEqual(["0=A2"]);
    expect(s.loaded(5, 5)).toBe(true);
  });

  it("a settled batch goes with a load past its sequence or one showing its version; a refused one at once", () => {
    const o = createCellOverlay();
    let seq = 3;
    const changed = vi.fn();
    const a = o.add([{ row: 0, col: 0, value: "a" }], () => null, () => seq, changed);
    const b = o.add([{ row: 1, col: 0, value: "b" }], () => null, () => seq, changed);
    // Not settled: no load drops it.
    expect(o.shown(10, "v9")).toBe(false);
    a.settle("v2");
    expect(o.shown(3, "v1")).toBe(false); // the load that was already running
    expect(o.shown(4, "v1")).toBe(true); // a later load reads the file with the values
    expect(o.wrap(base).cellAt(0, 0)!.cell.text).toBe("A1");
    seq = 9;
    b.settle("v3");
    expect(o.shown(5, "v3")).toBe(true); // the version that holds it
    expect(o.size()).toBe(0);

    const c = o.add([{ row: 0, col: 0, value: "c" }], () => null, () => seq, changed);
    changed.mockClear();
    c.drop();
    expect(changed).toHaveBeenCalledTimes(1);
    expect(o.size()).toBe(0);
    c.drop(); // twice: nothing
    expect(changed).toHaveBeenCalledTimes(1);
  });

  it("a later batch over the same cell wins; dropping the earlier one keeps it", () => {
    const o = createCellOverlay();
    const a = o.add([{ row: 0, col: 0, value: "a" }], () => null, () => 0, () => {});
    o.add([{ row: 0, col: 0, value: "b" }], () => null, () => 0, () => {});
    a.drop();
    expect(o.wrap(base).cellAt(0, 0)!.cell.text).toBe("b");
    o.clear();
    expect(o.size()).toBe(0);
    expect(o.wrap(base).cellAt(0, 0)!.cell.text).toBe("A1");
  });
});
