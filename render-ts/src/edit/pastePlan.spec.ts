// Where a paste lands (anchor, Excel's tiling), the cap, and the grid's own copy.
import { describe, expect, it } from "vitest";
import type { CellRef } from "../grid/cellSource.js";
import { DEFAULT_STYLE } from "../grid/cellSource.js";
import { blockFromTsv, type PasteBlock } from "./clipboardParse.js";
import { MAX_PASTE_CELLS, planPaste, recallCopy, rememberCopy, sourceFromCopy, type GridCopy } from "./pastePlan.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });

function ref(row: number, col: number, value: CellRef["cell"]["value"], formula: string | null = null): CellRef {
  return { cell: { row, col, flags: 0, style: 0, value, text: null, formula, color: null, align: "left", fill: null } as CellRef["cell"], style: DEFAULT_STYLE };
}

describe("paste placement", () => {
  const block = blockFromTsv("1\t2", "en")!;

  it("anchors at the selection's top-left, or tiles an exact multiple", () => {
    const one = planPaste({ block }, rect(4, 2), false);
    expect(one).toMatchObject({ kind: "ok", area: rect(4, 2, 4, 3) });
    if (one.kind === "ok") expect(one.cells).toEqual([
      { row: 4, col: 2, value: "1" },
      { row: 4, col: 3, value: "2" },
    ]);
    // 3 rows × 4 columns = 3 × 2 tiles of a 1 × 2 block.
    const tiled = planPaste({ block }, rect(0, 0, 2, 3), false);
    expect(tiled).toMatchObject({ kind: "ok", area: rect(0, 0, 2, 3) });
    if (tiled.kind === "ok") expect(tiled.cells.map((c) => `${c.row},${c.col}=${c.value}`)).toContain("2,3=2");
    // 3 columns is no multiple of 2: pasted once.
    expect(planPaste({ block }, rect(0, 0, 2, 2), false)).toMatchObject({ area: rect(0, 0, 0, 1) });
  });

  it("refuses more than the cap and past the sheet's end", () => {
    const one = blockFromTsv("x", "en")!;
    expect(planPaste({ block: one }, rect(0, 0, 1_048_575, 0), false)).toEqual({ kind: "tooBig", cells: 1_048_576 });
    expect(MAX_PASTE_CELLS).toBe(200_000);
    expect(planPaste({ block }, rect(0, 16_383), false)).toEqual({ kind: "outside" });
  });

  it("tiles merges and drops formats and merges for values only", () => {
    const b: PasteBlock = { rows: 1, cols: 2, cells: [[{ value: "T", style: { bold: true } }, { value: "", style: { bold: true } }]], merges: [rect(0, 0, 0, 1)], styled: true };
    const p = planPaste({ block: b }, rect(0, 0, 1, 1), false);
    expect(p).toMatchObject({ kind: "ok", merges: [rect(0, 0, 0, 1), rect(1, 0, 1, 1)] });
    if (p.kind === "ok") expect(p.cells[0].style).toEqual({ bold: true });
    const v = planPaste({ block: b }, rect(0, 0), true);
    expect(v).toMatchObject({ kind: "ok", merges: [] });
    if (v.kind === "ok") expect(v.cells[0]).toEqual({ row: 0, col: 0, value: "T" });
  });
});

describe("the grid's own copy", () => {
  const copy: GridCopy = {
    text: "10\t25\nTotal\t25",
    projectId: "p1",
    filePath: "desk/a.xlsx",
    sheet: "Bảng 'A'",
    rows: [1, 3],
    firstCol: 1,
    refs: [
      [ref(1, 1, { kind: "number", value: 10 }), ref(1, 2, { kind: "number", value: 25 }, "B2*2.5")],
      [ref(3, 1, { kind: "text", value: "00123" }), null],
    ],
    valuesOnly: false,
  };

  it("is recognised by its text", () => {
    rememberCopy(copy);
    expect(recallCopy("10\t25\r\nTotal\t25\r\n")).toBe(copy);
    expect(recallCopy("other")).toBeNull();
    rememberCopy(null);
    expect(recallCopy(copy.text)).toBeNull();
  });

  it("pastes formulas with their source cells and formats from the same file", () => {
    const p = planPaste(sourceFromCopy(copy, true, false), rect(5, 4), false);
    expect(p.kind).toBe("ok");
    if (p.kind !== "ok") return;
    expect(p.cells).toEqual([
      { row: 5, col: 4, value: "10", raw: 10, styleFrom: "'Bảng ''A'''!B2" },
      { row: 5, col: 5, value: "=B2*2.5", from: [1, 2], styleFrom: "'Bảng ''A'''!C2" },
      { row: 6, col: 4, value: "'00123", styleFrom: "'Bảng ''A'''!B4" },
      { row: 6, col: 5, value: "", styleFrom: "'Bảng ''A'''!C4" },
    ]);
    // Another file: formulas still move, formats do not come along.
    const other = planPaste(sourceFromCopy(copy, false, false), rect(5, 4), false);
    if (other.kind === "ok") expect(other.cells[1]).toEqual({ row: 5, col: 5, value: "=B2*2.5", from: [1, 2] });
  });

  it("pastes values for Paste values and for a Copy values only copy", () => {
    const p = planPaste(sourceFromCopy(copy, true, true), rect(0, 0), true);
    if (p.kind === "ok") expect(p.cells.map((c) => c.value)).toEqual(["10", "25", "'00123", ""]);
    const v = planPaste(sourceFromCopy({ ...copy, valuesOnly: true }, true, false), rect(0, 0), false);
    if (v.kind === "ok") expect(v.cells[1]).toEqual({ row: 0, col: 1, value: "25", raw: 25 });
  });

  it("keeps an error an error, and its text a text", () => {
    const refs = [[ref(1, 1, { kind: "error", value: "#N/A" }), ref(1, 2, { kind: "error", value: "#DIV/0!" }, "1/0"), ref(1, 3, { kind: "text", value: "#N/A" })]];
    const values = (only: boolean) => sourceFromCopy({ ...copy, rows: [1], refs }, true, only).block.cells[0].map((c) => c!.value);
    expect(values(false)).toEqual(["#N/A", "=1/0", "'#N/A"]);
    expect(values(true)).toEqual(["#N/A", "#DIV/0!", "'#N/A"]);
  });

  it("carries each number as the file has it, bit for bit", () => {
    const numbers = [12.345, -999.125, 0.12345, 1 / 3, 0.1 + 0.2, 5e-324, 1.7976931348623157e308, 46000 + 52200 / 86400];
    for (let n = 1; n < 1_000_000; n += 7) numbers.push(n / 1000, -n / 1e5);
    const row = numbers.map((value, i) => ref(1, 1 + i, { kind: "number", value }, i % 3 ? null : "B1*2"));
    for (const valuesOnly of [false, true]) {
      const p = sourceFromCopy({ ...copy, rows: [1], refs: [row] }, true, valuesOnly);
      const sent = JSON.parse(JSON.stringify(p.block.cells[0])) as Array<{ value: string; raw?: number }>;
      const off = sent.findIndex((c, i) => (valuesOnly || i % 3 ? !Object.is(c.raw, numbers[i]) : c.raw !== undefined || c.value !== "=B1*2"));
      expect(off).toBe(-1);
    }
  });
});
