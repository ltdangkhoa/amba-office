import { describe, expect, it } from "vitest";
import type { SlideTextInfo } from "./types";
import { tableCellAt } from "./slideTable";

const E = 12700;
const grid = { cols: [100 * E, 200 * E], rows: [20 * E, 20 * E, 20 * E] };
const frame = { x: 10, y: 10, w: 300, h: 60 };
const line = (r: number, c: number, y: number, h: number): SlideTextInfo => ({ slide: 0, shape: "5", cell: [r, c], paragraph: 0, start: 0, text: "x", rect: { x: 20, y, w: 10, h }, carets: [] });

describe("tableCellAt", () => {
  it("maps a point to the grid's column and the stored row", () => {
    expect(tableCellAt(grid, frame, [], 15, 15)).toEqual([0, 0]);
    expect(tableCellAt(grid, frame, [], 111, 31)).toEqual([1, 1]);
    expect(tableCellAt(grid, frame, [], 309, 69)).toEqual([2, 1]);
  });

  it("a row the text makes taller pushes the rows below down", () => {
    // Row 0 holds three lines of text (to y 72 + the cell's bottom inset).
    const lines = [line(0, 0, 12, 60)];
    expect(tableCellAt(grid, frame, lines, 50, 60)).toEqual([0, 0]);
    expect(tableCellAt(grid, frame, lines, 50, 80)).toEqual([1, 0]);
  });

  it("columns scale with the drawn frame; points off the table name no cell", () => {
    expect(tableCellAt(grid, { ...frame, w: 150 }, [], 70, 15)).toEqual([0, 1]);
    expect(tableCellAt(grid, frame, [], 5, 15)).toBeNull();
    expect(tableCellAt(grid, frame, [], 50, 75)).toBeNull();
    expect(tableCellAt({ cols: [], rows: [] }, frame, [], 50, 15)).toBeNull();
  });
});
