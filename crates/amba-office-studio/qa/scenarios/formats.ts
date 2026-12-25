/** Formats, sizes and frozen panes: undone to the same bytes, and never over another program's change. */
import { menuItem } from "amba-office-qa/cellMenu";
import { click, drag, frames, waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import { bar, cellPoint, clickCell, clickColumnHeader, clickRowHeader, colEdgeX, control, dragCells, engineFormat, grid, gridKey, headerY, pickControl, pressControl, rowHeaderPoint, version, zoomOf, type SheetFile } from "amba-office-qa/grid";
import type { Scenario } from "amba-office-qa/scenario";
import { edits, note, outside, shown, showsText, sound, type, unchanged, written } from "../steps";

const FILE = "desk/book.xlsx";
const STALE = "desk/stale.xlsx";
const OTHER = "desk/other.xlsx";

async function menuOn(row: number, col: number, id: string) {
  await clickCell(row, col);
  const { x, y } = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
  click(await menuItem(id));
}

/** Drags the right edge of a column by `dx` points. */
const dragColumn = (col: number, dx: number) => drag(grid().el, colEdgeX(col), headerY(), colEdgeX(col) + dx, headerY(), 4);

/** Where the lower edge of a row is in its header. */
function rowEdge(row: number) {
  const { el, geometry, view } = grid();
  return { x: rowHeaderPoint(row).x, y: el.getBoundingClientRect().top + el.clientTop + (geometry.value!.rowY(row + 1, view.value) - 1) * zoomOf() };
}

async function dragRow(row: number, dy: number) {
  const { x, y } = rowEdge(row);
  await drag(grid().el, x, y, x, y + dy, 4);
}

function doubleClick(x: number, y: number) {
  grid().el.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, detail: 2 }));
}

/** Types a font size into its box and confirms it. */
async function typeSize(size: string) {
  const box = (await control("size")) as HTMLInputElement;
  box.focus();
  box.value = size;
  box.dispatchEvent(new Event("input", { bubbles: true }));
  box.dispatchEvent(new Event("change", { bubbles: true }));
}

/** Every kind of write of this scenario, as a person makes it. */
const WRITES: [what: string, act: () => Promise<unknown> | void][] = [
  ["bold", async () => (await clickCell(1, 1), gridKey("b", { meta: true }))],
  ["a fill", async () => (await dragCells(0, 0, 2, 1), pickControl("fill", "FFFF00", true))],
  ["a font size", async () => (await clickCell(1, 0), typeSize("18"))],
  ["borders", async () => (await dragCells(0, 0, 3, 2), pickControl("borders", "outside"))],
  ["a number format", async () => (await clickCell(2, 1), pickControl("number", "percent"))],
  ["a cell style", async () => (await clickCell(3, 1), pickControl("cellStyle", "Good"))],
  ["merged cells", async () => (await dragCells(0, 0, 1, 1), pressControl("merge"))],
  ["bold for a whole column", async () => (await clickColumnHeader(2), gridKey("b", { meta: true }))],
  ["italic for a whole row", async () => (await clickRowHeader(4), gridKey("i", { meta: true }))],
  ["a wider column", () => dragColumn(1, 60)],
  ["a higher row", () => dragRow(2, 30)],
  ["a fitted column", () => doubleClick(colEdgeX(1), headerY())],
  ["a hidden column", () => dragColumn(1, -(grid().geometry.value!.cols.size(1) + 8) * zoomOf())],
  ["frozen panes", () => menuOn(2, 1, "freeze-at")],
];

const scenario: Scenario = {
  ref: "formats",
  title: "Formats, sizes and frozen panes, undone and refused",
  async run(h) {
    const p = await projectWith(h, "formats", [
      ["grid-xlsx", FILE],
      ["grid-xlsx", STALE],
      ["grid-xlsx", OTHER],
    ]);

    await h.step("formats-1", "Every change is one step back", "Make each change of the format bar, drag a width and a height, fit and hide a column, freeze: each is one step, and one ⌘Z gives the file back byte for byte. Then make them all and undo them all.", async (s) => {
      const abs = p.abs(FILE);
      await openFromTree(FILE);
      await showsText(0, 0, "R1A");
      const before = await fileBytes(abs);
      const back = async (left: number) => {
        await gridKey("z", { meta: true });
        await waitFor(() => edits().undo === left, "the undo to end");
        await written();
      };
      const make = async (what: string, act: () => Promise<unknown> | void, steps: number) => {
        const old = await fileBytes(abs);
        await act();
        await waitFor(() => edits().undo === steps, `${what} to be one step`);
        await written();
        s.check(!sameBytes(await fileBytes(abs), old), `${what} is in the file`);
      };
      for (const [what, act] of WRITES) {
        await make(what, act, 1);
        await back(0);
        await unchanged(s, abs, before, `after ${what} and undo the file`);
      }
      const all = WRITES.filter(([what]) => what !== "a hidden column" && what !== "merged cells");
      for (const [i, [what, act]] of all.entries()) await make(what, act, i + 1);
      await sound(s, abs);
      await s.shot("all");
      for (let left = all.length - 1; left >= 0; left--) await back(left);
      await unchanged(s, abs, before, "after all undos the file");
    });

    await h.step("formats-2", "Not over another program's change", "Another program rewrites the file; press ⌘B at once: nothing is written and a notice says why. The grid then shows the new values, and the same key makes the cell bold.", async (s) => {
      const abs = p.abs(STALE);
      await openFromTree(OTHER);
      await type(0, 0, "outside");
      const theirs = await fileBytes(p.abs(OTHER));
      await openFromTree(STALE);
      await showsText(0, 0, "R1A");
      await clickCell(1, 1);
      await waitFor(() => bar().getAttribute("aria-disabled") === "false", "the format bar");
      const old = version();
      await outside("copy", p.abs(OTHER), abs);
      s.must(version() === old, "the page still has the old version");
      await gridKey("b", { meta: true });
      await waitFor(() => note() !== "", "a notice", 5000);
      s.note(`the notice says: ${note()}`);
      await written();
      await unchanged(s, abs, theirs, "the other program's file");
      s.check(edits().undo === 0, `${edits().undo} steps to undo`);
      await showsText(0, 0, "outside");
      await frames(2);
      await gridKey("b", { meta: true });
      await waitFor(() => edits().undo === 1, "the format to be a step");
      await written();
      const file: SheetFile = { projectId: "", path: STALE, sheet: "Grid" };
      s.check((await engineFormat(file, 1, 1)).bold, "B2 is bold in the file");
      s.check(shown(0, 0) === "outside", `A1 shows ${shown(0, 0)}`);
      await sound(s, abs);
    });
  },
};
export default scenario;
