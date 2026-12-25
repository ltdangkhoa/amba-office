// Where a cell went between two versions of a sheet, and whether something else is written in it.
import { describe, expect, it } from "vitest";
import type { CellRef, CellSource } from "../grid/cellSource.js";
import { cellPlace } from "./cellPlace.js";

type Grid = (string | null)[][];
/** Cells of rows of texts; `=f|result` is a formula with its result. */
function sheet(rows: Grid, loaded: (r: number, c: number) => boolean = () => true): CellSource {
  const at = (row: number, col: number): CellRef | null => {
    const t = rows[row]?.[col];
    if (!t || !loaded(row, col)) return null;
    const [f, result] = t.startsWith("=") ? t.slice(1).split("|") : [null, t];
    return { cell: { row, col, formula: f, value: { kind: "text", value: result ?? "" }, text: result }, style: {} } as unknown as CellRef;
  };
  return {
    loaded,
    cellAt: at,
    forRow(row, c0, c1, fn) {
      for (let c = c0; c <= c1; c++) {
        const ref = at(row, c);
        if (ref) fn(ref);
      }
    },
  };
}
const table: Grid = [
  ["Item", "Price", "Sum"],
  ["pen", "1", "=B2*2|2"],
  ["cup", "2", "=B3*2|4"],
  ["", "", ""],
  ["jar", "3", "=B5*2|6"],
];
const copy = () => table.map((r) => [...r]);
const place = (next: Grid, row: number, col: number, old: Grid = table) => {
  const p = cellPlace(sheet(old), sheet(next), row, col);
  return p && [p.row, p.col, p.was === p.now];
};

describe("cellPlace", () => {
  it("nothing or another cell changed: the same place, the same content", () => {
    expect(place(copy(), 1, 1)).toEqual([1, 1, true]);
    const n = copy();
    n[4][1] = "9";
    n[1][0] = "pencil";
    expect(place(n, 1, 1)).toEqual([1, 1, true]);
    expect([place(copy(), 3, 1), place(copy(), 7, 1)]).toEqual([[3, 1, true], [7, 1, true]]);
  });

  it("the cell itself: another value, emptied, or only another result", () => {
    const other = (row: number, col: number, value: string) => {
      const n = copy();
      n[row][col] = value;
      return place(n, row, col);
    };
    expect([other(1, 1, "9"), other(2, 1, ""), other(1, 2, "=B2*2|18")]).toEqual([[1, 1, false], [2, 1, false], [1, 2, true]]);
  });

  it("rows inserted or deleted above: the cell moved, also one with a formula", () => {
    const old: Grid = [["Item", "Price", "Sum"], ["pen", "1", "=B2*2|2"], ["cup", "2", "=B3*2|4"], ["jar", "3", "=B4*2|6"], ["box", "4", "=B5*2|8"]];
    const more = [old[0], ["new", "7", "=B2*2|14"], ["pen", "1", "=B3*2|2"], ["cup", "2", "=B4*2|4"], ["jar", "3", "=B5*2|6"], ["box", "4", "=B6*2|8"]];
    expect([place(more, 2, 1, old), place(more, 3, 2, old)]).toEqual([[3, 1, true], [4, 2, true]]);
    const less = [old[0], ["cup", "2", "=B2*2|4"], ["jar", "3", "=B3*2|6"], ["box", "4", "=B4*2|8"]];
    expect(place(less, 3, 1, old)).toEqual([2, 1, true]);
    // Right beside its own row: the row above it is another one now.
    expect([place(more, 1, 1, old), place(less, 2, 1, old)]).toEqual([null, null]);
  });

  it("columns inserted beside a title of one cell", () => {
    const old: Grid = [["Budget"], [], ["Item", "Price", "Sum", "Who"], ["pen", "1", "2", "x"], ["cup", "2", "4", "y"]];
    const next = old.map((r) => (r.length > 1 ? [r[0], "", ...r.slice(1)] : r));
    expect([place(next, 3, 2, old), place(next, 3, 1, old)]).toEqual([[3, 3, true], null]);
  });

  it("not known: its row is gone, or rows came right above or below an empty one", () => {
    const gone = [...copy().slice(0, 2), ["", "", ""], ["jar", "3", "=B4*2|6"]];
    expect(place(gone, 2, 1)).toBeNull();
    const beside = [...copy().slice(0, 4), ["", "", ""], ["jar", "3", "=B6*2|6"]];
    expect(place(beside, 3, 1)).toBeNull();
  });

  it("not known: cells not read in both versions", () => {
    const p = (a: CellSource | null, b: CellSource | null) => cellPlace(a, b, 1, 1);
    expect([p(null, sheet(table)), p(sheet(table), null), p(sheet(table), sheet(table, () => false))]).toEqual([null, null, null]);
  });

  it("a list of one column, and an empty sheet", () => {
    const old: Grid = [["a"], ["b"], ["c"], ["d"]];
    expect(place([["a"], ["x"], ["b"], ["c"], ["d"]], 2, 0, old)).toEqual([3, 0, true]);
    expect(place([["a"], ["b"], ["z"], ["d"]], 2, 0, old)).toEqual([2, 0, false]);
    expect(place([], 2, 0, [])).toEqual([2, 0, true]);
  });

  /** `n` rows with a name each, all different, and an empty column for notes. */
  const people = (n: number): Grid => Array.from({ length: n }, (_, i) => [`person ${(i * 7919) % 997}`, `v${i}`, ""]);

  it("its own row is among many that were deleted: rows farther away do not decide", () => {
    const old = people(150);
    for (const n of [1, 2, 10, 30, 41, 45, 90]) expect([n, place([...old.slice(0, 60), ...old.slice(60 + n)], 60, 2, old)]).toEqual([n, null]);
    // The rows right beside it are there: also a long way off its row is known.
    expect(place([...old.slice(0, 5), ...old.slice(35)], 60, 2, old)).toEqual([30, 2, true]);
  });

  it("a sorted list: never beside another row", () => {
    const lists: Grid[] = [people(150), Array.from({ length: 150 }, (_, i) => [`Item ${i + 1}`, "", ""])];
    for (const old of lists) {
      const next = [...old].sort((a, b) => (a[0]! < b[0]! ? -1 : 1));
      for (let row = 1; row < 149; row++) {
        const p = place(next, row, 2, old);
        if (p) expect(next[p[0] as number]).toBe(old[row]);
      }
    }
  });

  it("rows beside it that are empty or repeated tell nothing; its own row does, when nothing else moved", () => {
    const old: Grid = [["Name", ""], ["yes", ""], ["Ann", ""], ["yes", ""], ["no", ""], ["", ""], ["Bob", ""], ["", ""], ["end", ""]];
    const next = old.map((r) => [...r]);
    next[8][0] = "fin";
    // The last filled row may have been edited: nothing below Bob stands for sure.
    expect([place(next, 2, 1, old), place(next, 6, 1, old)]).toEqual([[2, 1, true], null]);
    // Rows that read like another one, or hold nothing, are never known this way.
    const votes: Grid = [["Vote", ""], ["yes", ""], ["yes", ""], ["", ""], ["", ""], ["", ""], ["no", ""], ["Sum", ""], ["end", ""]];
    const edited = votes.map((r) => [...r]);
    edited[8][0] = "fin";
    expect([place(edited, 2, 1, votes), place(edited, 4, 1, votes)]).toEqual([null, null]);
  });

  /** A form: a label in every third row, and the field beside it. */
  const form = (): Grid => Array.from({ length: 30 }, (_, i) => [i % 3 ? "" : `Label ${i}`, "", ""]);

  it("a form: another field was filled in, nothing moved", () => {
    const next = form();
    next[21][1] = "theirs";
    next[24][2] = "more";
    expect([place(next, 9, 1, form()), place(next, 0, 1, form()), place(next, 27, 1, form())]).toEqual([[9, 1, true], [0, 1, true], [27, 1, true]]);
  });

  it("a form whose rows did move: not by its own row", () => {
    const old = form();
    const blank = ["", "", ""];
    const cases: Grid[] = [
      // Its label is gone, elsewhere, or was edited.
      [...old.slice(0, 9), ...old.slice(10)],
      [...old.slice(0, 9), blank, ...old.slice(9)],
      old.map((r, i) => (i === 9 ? ["Other", "", ""] : r)),
      // It is there, but another row came or went on one side.
      [...old.slice(0, 5), blank, ...old.slice(6, 10), ...old.slice(11)],
      // Its label stands there twice.
      old.map((r, i) => (i === 13 ? old[9] : r)),
      // Nothing above, or below, says that it stood.
      old.map((r, i) => (i < 9 && r[0] ? [`${r[0]}!`, "", ""] : r)),
      old.map((r, i) => (i > 9 && r[0] ? [`${r[0]}!`, "", ""] : r)),
    ];
    expect(cases.map((next) => place(next, 9, 1, old))).toEqual(cases.map(() => null));
  });

  it("somebody else writes into the same column, in the only row below: nothing moved", () => {
    const old: Grid = [["Item", "Sum", "", ""], ["pen", "1", "", "seen"], ["cup", "2", "", ""], ["jar", "3", "", ""], ["Total", "6", "", ""]];
    const write = (from: Grid, ...cells: [row: number, value: string][]) => {
      const next = from.map((r) => [...r]);
      for (const [row, value] of cells) {
        while (next.length <= row) next.push(["", "", "", ""]);
        next[row][3] = value;
      }
      return next;
    };
    expect([place(write(old, [4, "theirs"]), 3, 3, old), place(write(old, [4, "theirs"], [3, "too"]), 3, 3, old)]).toEqual([[3, 3, true], [3, 3, false]]);
    // The total had a note: another one is written there.
    const noted = write(old, [4, "a"]);
    expect(place(write(noted, [4, "b"]), 3, 3, noted)).toEqual([3, 3, true]);
    // Cells were put in or taken out of that column alone: the notes went to another row.
    const listed = write(old, [2, "x"], [3, "y"], [4, "z"]);
    const equal = write(old, [2, "x"], [3, "y"], [4, "y"]);
    expect([
      place(write(listed, [2, "new"], [3, "x"], [4, "y"], [5, "z"]), 3, 3, listed),
      place(write(listed, [3, ""], [4, "y"], [5, "z"]), 3, 3, listed),
      place(write(listed, [2, "y"], [3, "z"], [4, ""]), 3, 3, listed),
      place(write(listed, [3, "z"], [4, ""]), 3, 3, listed),
      place(write(listed, [3, "new"], [4, "y"], [5, "other"]), 3, 3, listed),
      place(write(equal, [2, "y"], [4, ""]), 3, 3, equal),
      place(write(old, [4, "a"], [5, "b"]).map((r, i) => (i === 4 ? ["", "", "", "a"] : r)), 3, 3, old),
    ]).toEqual(Array(7).fill(null));
    // An empty one before an equal note: the row below reads as before, and the cell is seen to be emptied.
    expect(place(write(equal, [3, ""], [4, "y"], [5, "y"]), 3, 3, equal)).toEqual([3, 3, false]);
    // The only row below reads like another one beside the column, before or now.
    const twice = old.map((r) => (r[0] === "Total" ? ["cup", "2", "", ""] : r));
    expect([place(write(twice, [4, "theirs"]), 3, 3, twice), place(write(twice, [4, "theirs"]), 3, 3, old)]).toEqual([null, null]);
  });

  it("the only row above, or the only one below, was edited beside the column: nothing moved", () => {
    const old: Grid = [["Item", "Price", "Note"], ["pen", "1", "x"], ["cup", "2", "y"], ["Total", "3", "z"]];
    const edit = (from: Grid, ...cells: [row: number, col: number, value: string][]) => {
      const next = from.map((r) => [...r]);
      for (const [row, col, value] of cells) next[row][col] = value;
      return next;
    };
    expect([place(edit(old, [0, 0, "Article"]), 1, 1, old), place(edit(old, [0, 2, "Remark"]), 1, 1, old), place(edit(old, [0, 0, "Article"], [1, 1, "9"]), 1, 1, old)]).toEqual([[1, 1, true], [1, 1, true], [1, 1, false]]);
    expect([place(edit(old, [3, 0, "Sum"]), 2, 1, old), place(edit(old, [3, 2, "w"]), 2, 1, old)]).toEqual([[2, 1, true], [2, 1, true]]);
    // Empty rows between them say nothing against it.
    const spaced = [old[0], ["", "", ""], ...old.slice(1)];
    expect(place(edit(spaced, [0, 0, "Article"]), 2, 1, spaced)).toEqual([2, 1, true]);
  });

  it("not known: the only row above has nothing left of it, or something moved", () => {
    const old: Grid = [["Item", "Price", "Note"], ["pen", "1", "x"], ["cup", "2", "y"], ["Total", "3", "z"]];
    const [head, pen, cup, total] = old;
    const cases: [next: Grid, row: number][] = [
      // Another header, or one whose cell above the typed one is another, too.
      [[["Article", "Cost", "Remark"], pen, cup, total], 1],
      [[["Article", "Cost", "Note"], pen, cup, total], 1],
      // Its cells went one to the side, or changed places.
      [[["", "Price", "Item"], pen, cup, total], 1],
      [[["Note", "Price", "Item"], pen, cup, total], 1],
      // A row came above it, went, or the row under it is another one.
      [[["Article", "Price", "Note"], ["new", "", ""], pen, cup, total], 1],
      [[["Article", "Price", "Note"], cup, total], 1],
      [[["Article", "Price", "Note"], pen, total], 2],
      // Cells of the typed column alone went down.
      [[["Article", "Price", "Note"], ["pen", "new", "x"], ["cup", "1", "y"], ["Total", "2", "z"]], 1],
      // Both sides were edited: nothing stands for sure.
      [[["Article", "Price", "Note"], pen, ["Sum", "2", "y"]], 1],
    ];
    expect(cases.map(([next, row]) => place(next, row, 1, old))).toEqual(cases.map(() => null));
    // With only an empty cell above the typed one, the title has nothing in common with the new one.
    const titled: Grid = [["Title", ""], ["pen", "1"], ["cup", "2"], ["jar", "3"]];
    expect(place([["Other", ""], ...titled.slice(1)], 1, 1, titled)).toBeNull();
    expect([place([["Article", "Price", "Note"], pen], 1, 1, [head, pen])]).toEqual([null]);
  });

  it("not known: its row changed places with one that holds the same in the column", () => {
    const old: Grid = [["w", "z"], ["pen", "10"], ["x", "y"], ["cup", "10"], ["pen", "3"], ["x", "z"], ["cup", "4"]];
    const next = old.map((r) => [...r]);
    [next[1], next[3]] = [next[3], next[1]];
    expect([place(next, 1, 1, old), place(next, 3, 1, old)]).toEqual([null, null]);
    // Its label was only edited, or is copied elsewhere while the row keeps it.
    const edited = old.map((r) => [...r]);
    edited[1][0] = "pencil";
    const copied = old.map((r) => [...r]);
    copied[3][0] = "pen";
    expect([place(edited, 1, 1, old), place(copied, 1, 1, old)]).toEqual([[1, 1, true], [1, 1, true]]);
  });

  it("not known: its row may have changed places with one too far away to be seen", () => {
    const old: Grid = Array.from({ length: 150 }, (_, i) => [`Name ${(i * 7919) % 997}`, i % 2 ? "open" : "paid", `code ${i}`, ""]);
    const swap = (from: Grid, a: number, b: number) => from.map((_, i) => from[i === a ? b : i === b ? a : i]);
    for (const to of [23, 59, 60, 61, 80, 149]) expect(place(swap(old, 20, to), 20, 3, old)).toBeNull();
    // Both are paid: that says nothing about which row it is.
    expect([place(swap(old, 20, 80), 20, 3, old), place(swap(old, 20, 81), 20, 3, old)]).toEqual([null, null]);
    // A row with nothing beside the cell went away, or was filled in.
    const gap = old.map((r, i) => (i === 20 ? ["", "", "", ""] : r));
    expect([place(swap(gap, 20, 23), 20, 3, gap), place(swap(gap, 20, 80), 20, 3, gap), place(old, 20, 3, gap)]).toEqual([null, null, null]);
    // It was edited and kept its code, or its name.
    const edit = (...cells: [col: number, value: string][]) => old.map((r, i) => (i === 20 ? r.map((v, c) => cells.find(([at]) => at === c)?.[1] ?? v) : r));
    expect([place(edit([0, "New"]), 20, 3, old), place(edit([1, "late"], [2, "code x"]), 20, 3, old)]).toEqual([[20, 3, true], [20, 3, true]]);
    expect(place(edit([0, "New"], [2, "code x"]), 20, 3, old)).toBeNull();
    // A list seen from end to end: no other row has what this one had.
    const short = old.slice(0, 30);
    expect(place(edit([0, "New"], [2, "code x"]).slice(0, 30), 20, 3, short)).toEqual([20, 3, true]);
  });

  it("the last row of a list: known while it is the last one", () => {
    const old: Grid = [["Item", "", ""], ["pen", "x", ""], ["cup", "", ""], ["jar", "", ""]];
    const next = old.map((r) => [...r]);
    next[2][0] = "mug";
    expect(place(next, 3, 2, old)).toEqual([3, 2, true]);
    expect(place([...next, ["new", "", ""]], 3, 2, old)).toBeNull();
  });

  it("the column beside it ends right above it: that does not say where its row is", () => {
    /** Names, and an owner down to row 20; the note is typed in the row under it. */
    const old: Grid = Array.from({ length: 40 }, (_, i) => [`Name ${(i * 7919) % 997}`, `amount ${i}`, i < 20 ? `owner ${i}` : "", ""]);
    const cases: Grid[] = [
      [...old.slice(0, 20), ...old.slice(21)],
      [...old.slice(0, 20), ...old.slice(30)],
      [...old.slice(0, 20), ["", "", "", ""], ...old.slice(20)],
    ];
    // A row right above the last one, whose cell to the left is empty.
    const last: Grid = [["a", "1", ""], ["b", "2", ""], ["c", "", ""]];
    expect([...cases.map((next) => place(next, 20, 3, old)), place([last[0], last[1], ["new", "", ""], last[2]], 2, 2, last)]).toEqual([null, null, null, null]);
    // The row that comes in its place reads the same.
    const twice = old.map((r, i) => (i === 20 || i === 21 ? ["same", "", "", ""] : r));
    expect(place([...twice.slice(0, 20), ...twice.slice(21)], 20, 3, twice)).toBeNull();
    // Its row and the column of the names stand; only another cell was edited.
    const edited = old.map((r) => [...r]);
    edited[33][0] = "Name x";
    expect(place(edited, 20, 3, old)).toEqual([20, 3, true]);
    // A column came in at the same time as its row went.
    const both = cases[0].map((r) => [r[0], "", ...r.slice(1)]);
    expect(place(both, 20, 3, old)).toBeNull();
  });

  it("its row or column changed places with one that holds nothing beside the cell", () => {
    const old: Grid = [["Name", "Date", "Owner", "Note", "Phone"], ["Ann", "3", "", "", ""], ["Bob", "2", "Kim", "", "555"], ["Eve", "1", "", "", ""], ["Joe", "4", "Lee", "", "556"]];
    const rows = [0, 3, 2, 1, 4].map((r) => old[r]);
    expect(place(rows, 1, 3, old)).toBeNull();
    // The same turned by a quarter, also when the cell itself was written in that moment.
    const turned = (g: Grid) => g[0].map((_, c) => g.map((r) => r[c]));
    expect(place(turned(rows), 3, 1, turned(old))).toBeNull();
    const edited = turned(rows).map((r) => [...r]);
    edited[3][1] = "theirs";
    expect(place(edited, 3, 1, turned(old))).toBeNull();
  });

  it("the rows beside it end left of it: they do not say where its column is", () => {
    /** Two titles over the columns, the second with a cell that is edited too; the rows hold only a name and a sum. */
    const old: Grid = [["Name", "Sum", "", "Mon", "Tue"], ["Ann", "1", "", "", ""], ["Bob", "2", "", "", ""], ["Eve", "3", "", "", ""], ["Kim", "4", "", "", ""]];
    const wide = old.map((r) => [...r.slice(0, 3), "", ...r.slice(3)]);
    wide[0][4] = "Monday";
    wide[0][5] = "Tuesday";
    expect(place(wide, 2, 3, old)).toBeNull();
    const less = old.map((r) => [...r.slice(0, 3), ...r.slice(4)]);
    less[0][3] = "Tuesday";
    expect(place(less, 2, 3, old)).toBeNull();
    // Its column went and an empty one came in its place, before one that stands.
    const full = old.map((r, i) => [r[0], r[1], ["Note", "x", "", "", ""][i], ...r.slice(3)]);
    expect(place(full.map((r) => [r[0], r[1], "", ...r.slice(3)]), 2, 2, full)).toBeNull();
    // One title still stands.
    const more: Grid = [...old, ["end", "", "", "", "z"]];
    const one = more.map((r) => [...r]);
    one[0][4] = "Tuesday";
    expect(place(one, 2, 3, more)).toEqual([2, 3, true]);
  });

  it("another row came between the two it was between", () => {
    const old: Grid = [["a", "1"], ["b", "2"], ["c", "3"], ["d", "4"], ["e", "5"]];
    const swapped = [old[0], old[3], old[2], old[1], old[4]];
    expect([place(swapped, 1, 2, old), place([old[0], ["new", "9"], old[2], old[1], old[4]], 1, 2, old)]).toEqual([null, null]);
    // Moved, and edited in the same moment: it could be another row as well.
    expect(place([["x"], old[0], ["b", "9"], ...old.slice(2)], 1, 2, old)).toBeNull();
  });

  it("the row right beside it was edited: the columns beside it tell", () => {
    const old: Grid = [["Item", "", "Price", "Who"], ["pen", "", "1", "x"], ["cup", "", "2", "y"], ["jar", "", "3", "z"]];
    const next = old.map((r) => [...r]);
    next[3][3] = "new";
    expect(place(next, 2, 1, old)).toEqual([2, 1, true]);
  });

  it("the row after a list's last one, and the last one, while the list is edited or grows", () => {
    const old: Grid = [["Item", "Price"], ["pen", "1"], ["cup", "2"], ["jar", "3"]];
    const edited = old.map((r) => [...r]);
    edited[1][1] = "9";
    expect([place(edited, 4, 0, old), place(edited, 3, 1, old)]).toEqual([[4, 0, true], [3, 1, true]]);
    const longer = [...old, ["new", "4"]];
    expect([place(longer, 4, 0, old), place(longer, 3, 1, old)]).toEqual([null, null]);
    expect(place([old[0], ["new", "7"], ...old.slice(1)], 4, 0, old)).toEqual([5, 0, true]);
  });

  it("a formula that only follows moved rows is the same one", () => {
    const old: Grid = [["Name", "=SUM(B3:B5)|6"], ["", "x"], ["a", "1"], ["b", "2"], ["c", "3"], ["d", "4"]];
    // A row came into its range, below it: the range grew by itself.
    const grown = [["Name", "=SUM(B3:B6)|9"], old[1], old[2], ["new", "3"], ...old.slice(3)];
    const at = (next: Grid) => cellPlace(sheet(old), sheet(next), 0, 1);
    // The rows right beside it are the sheet's edge and an unchanged one.
    expect(at(grown)).toMatchObject({ row: 0, was: "=SUM(B3:B5)", now: "=SUM(B3:B5)" });
    // Nothing moved: somebody wrote another range.
    expect(at([["Name", "=SUM(B3:B6)|10"], ...old.slice(1)])).toMatchObject({ row: 0, now: "=SUM(B3:B6)" });
  });

  it("a cell of a spill holds a result, until its formula no longer spills", () => {
    const old: Grid = [["=SEQ(4)|1"], ["2"], ["3"], ["4"], ["end"]];
    const anchor = (row: number) => (row > 0 && row < 4 ? { row: 0, col: 0 } : null);
    const p = (next: Grid) => {
      const x = cellPlace(sheet(old), sheet(next), 2, 0, anchor);
      return x && x.was === x.now;
    };
    expect([p([["=SEQ(4)|5"], ["6"], ["7"], ["8"], ["end"]]), p([["9"], ["2"], ["typed"], ["4"], ["end"]])]).toEqual([true, false]);
  });
});
