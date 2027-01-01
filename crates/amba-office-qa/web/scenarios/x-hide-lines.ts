/**
 * Hide and show rows and columns, against the real app, on the synthetic `hide-lines-xlsx`: from the
 * menu of the headers and with Ctrl+9 and Ctrl+0. What comes back has the size it had, a visible sum
 * follows the rows, the first rows of a sheet can be shown again, and undo leaves the file as it was.
 */
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { clickCell, clickColumnHeader, clickRowHeader, displayed, dragCells, grid, gridKey, nextVersion, rowHeaderPoint, version, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";
import { notice, onTop } from "../xls";

const BOOK = "desk/An-hien.xlsx";
const sizes = (axis: "rows" | "cols", from: number, count: number) => Array.from({ length: count }, (_, i) => Math.round(grid().geometry.value![axis].size(from + i)));

/** Right-clicks the header of row `row` and runs the entry `id`. */
async function fromMenu(row: number, id: string): Promise<void> {
  const { x, y } = rowHeaderPoint(row);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
  click(await menuItem(id));
}

/** Runs `act` and waits for the file it writes and the grid that shows it. */
async function written(what: string, act: () => Promise<unknown>): Promise<void> {
  const before = version();
  await act();
  await nextVersion(before, what, 20_000);
  await frames(3);
}

async function showSheet(name: string): Promise<void> {
  const tab = () => onTop("[data-testid='sheet-tab']").find((t) => t.dataset.sheet === name);
  click(tab()!);
  await waitFor(() => tab()?.getAttribute("aria-selected") === "true", `the sheet ${name}`, 10_000);
  await sleep(300);
}

async function ctrl(key: string, shift = false): Promise<void> {
  grid().el.focus({ preventScroll: true });
  press(key, { ctrl: true, shift }, grid().el);
}

const scenario: Scenario = {
  ref: "x-hide-lines",
  title: "Hide and show rows and columns",
  async run(h: Harness) {
    const p = await projectWith(h, "Hide lines QA", [["hide-lines-xlsx", BOOK]]);
    const file: SheetFile = { projectId: p.project.id, path: BOOK, sheet: "Bảng" };
    const sum = async () => (await displayed(file, 0, 3, 1, 1)).get("D1")?.text ?? "";
    const shows = (ok: () => boolean, what: string) => waitFor(() => ok() || null, what, 10_000);
    let first: Uint8Array;
    let [rows, cols]: number[][] = [[], []];

    await h.step("x-hide-lines-1", "Hide rows from the menu", "Open An-hien.xlsx. Select the rows 4 to 6 by their headers, right-click, Hide: they are gone and D1, the visible sum of B, is 54.", async (s) => {
      await openFromTree(BOOK);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(p.abs(BOOK));
      [rows, cols] = [sizes("rows", 0, 12), sizes("cols", 0, 5)];
      s.check((await sum()) === "66", "D1 is 66");
      await clickRowHeader(3);
      await clickRowHeader(5, true);
      await written("the rows to be hidden", () => fromMenu(4, "hide-lines"));
      await shows(() => sizes("rows", 3, 3).every((x) => x === 0), "rows 4 to 6 to go");
      s.check(sizes("rows", 2, 1)[0] === rows[2] && sizes("rows", 6, 1)[0] === rows[6], "the rows beside them keep their height");
      s.check((await sum()) === "54", `D1 is 54 without 3, 4 and 5 (${await sum()})`);
      await s.shot("rows hidden");
    });

    await h.step("x-hide-lines-2", "Show them again", "Select the rows 3 to 7, right-click, Unhide rows: each has the height it had, and D1 is 66.", async (s) => {
      await clickRowHeader(2);
      await clickRowHeader(6, true);
      await written("the rows to be shown", () => fromMenu(2, "show-rows"));
      await shows(() => sizes("rows", 0, 12).join() === rows.join(), `the heights ${rows.join()}`);
      s.check(rows[4] > rows[3], "row 5 is the higher one");
      s.check((await sum()) === "66", "D1 is 66");
    });

    await h.step("x-hide-lines-3", "The keys", "Select B2:B3 and press Ctrl+0: column B is gone. Select A to C and press Ctrl+Shift+0: it is back with its width. On A8 press Ctrl+9: row 8 is gone and D1 is 59. The zoom stays.", async (s) => {
      const zoom = grid().zoom?.value;
      await dragCells(1, 1, 2, 1);
      await written("the column to be hidden", () => ctrl("0"));
      await shows(() => sizes("cols", 1, 1)[0] === 0, "column B to go");
      s.check((await sum()) === "66", "a hidden column leaves the sum");
      await s.shot("column hidden");
      await clickColumnHeader(0);
      await clickColumnHeader(2, true);
      await written("the column to be shown", () => ctrl("0", true));
      await shows(() => sizes("cols", 0, 5).join() === cols.join(), `the widths ${cols.join()}`);
      await clickCell(7, 0);
      await written("the row to be hidden", () => ctrl("9"));
      await shows(() => sizes("rows", 7, 1)[0] === 0, "row 8 to go");
      s.check((await sum()) === "59", `D1 is 59 without 7 (${await sum()})`);
      s.check(grid().zoom?.value === zoom, "the zoom is as before");
      const v = await officeVerify(p.abs(BOOK));
      s.check(v.problems.length === 0, `the file is sound (${v.problems.join("; ")})`);
    });

    await h.step("x-hide-lines-4", "Undo", "Press ⌘Z five times: every row and column is there, and the file is byte for byte the one that was opened. ⇧⌘Z: rows 4 to 6 are gone again.", async (s) => {
      for (let i = 0; i < 5; i++) await written(`undo ${i + 1}`, () => gridKey("z", { meta: true }));
      await shows(() => sizes("rows", 0, 12).join() === rows.join() && sizes("cols", 0, 5).join() === cols.join(), "the sizes of before");
      s.check(sameBytes(await fileBytes(p.abs(BOOK)), first), "the file is as it was");
      await written("redo", () => gridKey("z", { meta: true, shift: true }));
      await shows(() => sizes("rows", 3, 3).every((x) => x === 0), "rows 4 to 6 to go again");
    });

    await h.step("x-hide-lines-5", "The first rows of a sheet", "On Đầu ẩn the rows 1 and 2 are hidden. Right-click the header of row 3, Unhide rows: both are there.", async (s) => {
      await showSheet("Đầu ẩn");
      await shows(() => sizes("rows", 0, 3).join().startsWith("0,0,"), "the two hidden rows");
      await clickRowHeader(2);
      await written("the rows to be shown", () => fromMenu(2, "show-rows"));
      await shows(() => sizes("rows", 0, 2).every((x) => x > 0), "the rows 1 and 2");
      s.check(sizes("rows", 0, 3).every((x, _, all) => x === all[2]), "they are as high as row 3");
      await s.shot("first rows");
    });

    await h.step("x-hide-lines-6", "Rows that a filter hides", "On Lọc the filter hides the rows 3 and 5, and row 8 is hidden by hand. Select the rows 2 to 6, Unhide rows: a notice says that the filter hides them, nothing is written. Select the rows 2 to 9, Unhide rows: row 8 is there, 3 and 5 are not.", async (s) => {
      await showSheet("Lọc");
      const gone = () => sizes("rows", 0, 9).flatMap((x, i) => (x ? [] : [i + 1])).join();
      await shows(() => gone() === "3,5,8", "the rows 3, 5 and 8 to be hidden");
      const before = version();
      await clickRowHeader(1);
      await clickRowHeader(5, true);
      await fromMenu(1, "show-rows");
      await waitFor(() => host().texts("canvas_unhide_filtered").includes(notice()?.textContent?.trim() ?? "") || null, "the notice about the filter", 10_000);
      s.check(version() === before && gone() === "3,5,8", "nothing was written");
      await s.shot("filtered");
      await clickRowHeader(1);
      await clickRowHeader(8, true);
      await written("row 8 to be shown", () => fromMenu(1, "show-rows"));
      await shows(() => gone() === "3,5", "row 8, and not the filtered ones");
    });
  },
};

export default scenario;
