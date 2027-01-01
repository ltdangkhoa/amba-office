/**
 * Numbers that are stored as text, against the real app, on the synthetic `number-text-xlsx`: the green
 * corner, "Convert to number" and "Ignore" in the menu of the cells, and their undo.
 */
import { isNumberText } from "amba-office-render";
import { click, frames, testId, waitFor } from "../dom";
import { itemOf, menuItem } from "../cellMenu";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { a1, cellPoint, clickCell, displayed, dragCells, grid, gridKey, nextVersion, version, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const BOOK = "desk/Ma-so.xlsx";

/** The cells of A1:C6 that are marked. */
const told = () =>
  [0, 1, 2, 3, 4, 5]
    .flatMap((row) => [0, 1, 2].filter((col) => { const ref = grid().cellAt?.(row, col); return !!ref && isNumberText(ref.cell); }).map((col) => a1(row, col)))
    .join();

/** Whether the corner of (row, col) is painted green. */
function green(row: number, col: number): boolean {
  const canvas = grid().el.querySelector("canvas")!;
  const [b] = grid().geometry.value!.boxes({ firstRow: row, lastRow: row, firstCol: col, lastCol: col }, grid().view.value);
  const k = canvas.width / grid().view.value.width;
  const [r, g, bl] = canvas.getContext("2d")!.getImageData(Math.floor((b.left + 2) * k), Math.floor((b.top + 2) * k), 1, 1).data;
  return g > r + 40 && g > bl + 40;
}

async function openMenu(row: number, col: number): Promise<void> {
  const { x, y } = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
  await menuItem("copy");
}

/** Runs `act` and waits for the file it writes and the grid that shows it. */
async function written(what: string, act: () => Promise<unknown>): Promise<void> {
  const before = version();
  await act();
  await nextVersion(before, what, 20_000);
  await frames(3);
}

const scenario: Scenario = {
  ref: "x-number-text",
  title: "Numbers stored as text",
  async run(h: Harness) {
    const p = await projectWith(h, "Number text QA", [["number-text-xlsx", BOOK]]);
    const file: SheetFile = { projectId: p.project.id, path: BOOK, sheet: "Mã" };
    const shown = async (cell: string) => (await displayed(file, 0, 0, 6, 3)).get(cell)?.text ?? "";
    const marks = (cells: string) => waitFor(() => told() === cells || null, `the marks of ${cells || "no cell"}`, 10_000);
    let first: Uint8Array;

    await h.step("x-number-text-1", "The green corner", "Open Ma-so.xlsx: A2 (0042) and A3 (15) have a green corner. A4 (x), A5 (the number 7) and C2, which the file ignores, have none. B1, the sum, is 7. The menu of A4 offers nothing for them.", async (s) => {
      await openFromTree(BOOK);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(p.abs(BOOK));
      await clickCell(5, 1);
      await marks("A2,A3");
      await frames(3);
      s.check(green(1, 0) && green(2, 0), "the corners of A2 and A3 are green");
      s.check(!green(3, 0) && !green(4, 0) && !green(1, 2), "those of A4, A5 and C2 are not");
      s.check((await shown("B1")) === "7", "the sum leaves them out");
      await s.shot("marked");
      await clickCell(3, 0);
      await openMenu(3, 0);
      s.check(!itemOf("number-convert") && !itemOf("number-ignore"), "no entry on a plain text");
      await gridKey("Escape");
    });

    await h.step("x-number-text-2", "Convert to number", "Select A1:A5, right-click, Convert to number: A2 is 42 and A3 is 15, A1 and A4 stay texts, the corners are gone and B1 is 64.", async (s) => {
      await dragCells(0, 0, 4, 0);
      await openMenu(2, 0);
      s.check(document.querySelectorAll('[data-item-id="number-convert"]').length === 1, "the menu has the entry once");
      await s.shot("menu");
      await written("the numbers", async () => click(await menuItem("number-convert")));
      await marks("");
      const all = await Promise.all(["A1", "A2", "A3", "A4", "A5", "B1"].map(shown));
      s.check(all.join("|") === "Mã số|42|15|x|7|64", `the cells are ${all.join("|")}`);
      const v = await officeVerify(p.abs(BOOK));
      s.check(v.problems.length === 0, `the file is sound (${v.problems.join("; ")})`);
      await s.shot("converted");
    });

    await h.step("x-number-text-3", "Undo", "Press ⌘Z: the two texts and their corners are back, and the file is byte for byte the one that was opened.", async (s) => {
      await written("undo", () => gridKey("z", { meta: true }));
      await marks("A2,A3");
      s.check((await shown("A2")) === "0042", "A2 is 0042 again");
      s.check(sameBytes(await fileBytes(p.abs(BOOK)), first), "the file is as it was");
    });

    await h.step("x-number-text-4", "Ignore", "On A2 right-click, Ignore number stored as text: its corner is gone, the text stays, and A3 keeps its own. ⌘Z brings it back.", async (s) => {
      await clickCell(1, 0);
      await openMenu(1, 0);
      await written("the cell to be ignored", async () => click(await menuItem("number-ignore")));
      await marks("A3");
      s.check((await shown("A2")) === "0042", "A2 is still 0042");
      s.check((await shown("B1")) === "7", "the sum is as before");
      const v = await officeVerify(p.abs(BOOK));
      s.check(v.problems.length === 0, `the file is sound (${v.problems.join("; ")})`);
      await s.shot("ignored");
      await written("undo", () => gridKey("z", { meta: true }));
      await marks("A2,A3");
    });
  },
};

export default scenario;
