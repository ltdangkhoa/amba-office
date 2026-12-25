import { describe, expect, it } from "vitest";
import { neighbourCell, type Cell } from "./slideCellNav";

// A 3×3 table where cell (0,0) spans two rows and two columns: (0,1), (1,0) and (1,1) are
// covered and the layout gives no text for them.
const merged: Cell[] = [[0, 0], [0, 2], [1, 2], [2, 0], [2, 1], [2, 2]];

describe("neighbourCell (P-GAPS)", () => {
  it("Tab order is left to right, then the next row; a merged cell is visited once", () => {
    const order: Cell[] = [[0, 0]];
    for (let c = neighbourCell(merged, [0, 0], "next"); c; c = neighbourCell(merged, c, "next")) order.push(c);
    expect(order).toEqual([[0, 0], [0, 2], [1, 2], [2, 0], [2, 1], [2, 2]]);
    expect(neighbourCell(merged, [2, 2], "next")).toBeNull();
    expect(neighbourCell(merged, [0, 2], "prev")).toEqual([0, 0]);
    expect(neighbourCell(merged, [0, 0], "prev")).toBeNull();
  });

  it("↑/↓ skip covered cells and land on the merge that spans the column", () => {
    expect(neighbourCell(merged, [0, 0], "down")).toEqual([2, 0]);
    expect(neighbourCell(merged, [2, 1], "up")).toEqual([0, 0]);
    expect(neighbourCell(merged, [2, 2], "up")).toEqual([1, 2]);
    expect(neighbourCell(merged, [0, 2], "up")).toBeNull();
    expect(neighbourCell(merged, [2, 0], "down")).toBeNull();
  });
});
