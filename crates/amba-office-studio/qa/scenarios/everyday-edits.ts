/** Fill, the cell menu, rows, columns and cells that are inserted and deleted, and the shown sheet. */
import { itemOf, menuItem } from "amba-office-qa/cellMenu";
import { byTestId, click, clickAt, frames, press, sleep, testId, waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith } from "amba-office-qa/files";
import { cellPoint, clickCell, clickColumnHeader, clickRowHeader, dragCells, grid, gridKey, selection, viewerRoot } from "amba-office-qa/grid";
import type { StepContext } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { wordings } from "../host";
import { edits, note, outside, readDisk, shown, showsText, sound, type, unchanged, written } from "../steps";

const FILE = "desk/book.xlsx";
const SHEETS = "desk/sheets.xlsx";

/** The texts of a column on the disk, from its first row. */
type Column = (col: number, rows: number) => Promise<string[]>;

/** Presses the fill handle, drags it to a cell and lets go. `held` runs before that. */
async function dragFill(row: number, col: number, alt: boolean, held: () => Promise<void>) {
  const handle = await testId("canvas-fill-handle", document, 3000);
  const send = (type: string, target: EventTarget, x: number, y: number, buttons: number) =>
    target.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons, pointerId: 1, isPrimary: true, altKey: alt }));
  const r = handle.getBoundingClientRect();
  send("pointerdown", handle, r.left + r.width / 2, r.top + r.height / 2, 1);
  const { x, y } = cellPoint(row, col);
  send("pointermove", window, x, y, 1);
  await frames(2);
  await held();
  send("pointerup", window, x, y, 0);
  await written();
}

/** Undoes `steps` changes, and the file is the one of `before`. */
async function undo(s: StepContext, abs: string, steps: number, before: Uint8Array) {
  for (let i = 0; i < steps; i++) {
    const left = edits().undo - 1;
    await gridKey("z", { meta: true });
    await waitFor(() => edits().undo === left, "the undo to end");
    await written();
  }
  await unchanged(s, abs, before, "after undo the file");
}

const scenario: Scenario = {
  ref: "everyday-edits",
  title: "Fill, the cell menu, rows and columns, sheets, clearing",
  async run(h) {
    const p = await projectWith(h, "everyday", [["grid-xlsx", FILE], ["sheets-xlsx", SHEETS]]);
    const abs = p.abs(FILE);
    const column: Column = async (col, rows) => {
      const cells = await readDisk(p, FILE, "Grid", { row: 0, col, rows, cols: 1 });
      return Array.from({ length: rows }, (_, r) => cells.get(`${String.fromCharCode(65 + col)}${r + 1}`)?.text ?? "");
    };
    await openFromTree(FILE);
    await showsText(0, 0, "R1A");

    await h.step("everyday-1", "Fill a series", "Type 1 and 2 into B1 and B2, select both and drag the handle to B6: 3 to 6 follow, and the tip says 6 before you let go. With ⌥ held, 1 and 2 are repeated. A double-click fills down to the end of the column beside it.", async (s) => {
      const before = await fileBytes(abs);
      await type(0, 1, "1");
      await type(1, 1, "2");
      const tip = () => byTestId("canvas-fill-tip")?.textContent ?? "";
      const fill = async (alt: boolean, said: string, wanted: string) => {
        await dragCells(0, 1, 1, 1);
        await dragFill(5, 1, alt, async () => {
          await waitFor(() => tip().startsWith(said), `the tip to say ${said}`, 5000);
          if (alt) await s.shot("tip");
        });
        s.check(!byTestId("canvas-fill-tip"), "the tip is gone");
        s.check(selection().lastRow === 5, "the filled cells are selected");
        const got = (await column(1, 7)).join();
        s.check(got === wanted, `B1:B7 in the file: ${got}`);
      };
      await fill(false, "6", "1,2,3,4,5,6,R7B");
      await gridKey("z", { meta: true });
      await written();
      await fill(true, "2", "1,2,1,2,1,2,R7B");
      await gridKey("z", { meta: true });
      await written();
      await dragCells(0, 1, 1, 1);
      await sleep(300);
      (await testId("canvas-fill-handle")).dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, detail: 2 }));
      await waitFor(() => edits().undo === 3, "the fill to be a step to undo");
      await written();
      s.check((await column(1, 21)).slice(-3).join() === "19,20,", "it ends in B20, as column A does");
      await sound(s, abs);
      await undo(s, abs, 3, before);
    });

    await h.step("everyday-2", "Fill a formula, undo and redo", "Type =LEN(A1) into C1 and fill it to C4: every row counts its own cell. Undo, then redo.", async (s) => {
      const before = await fileBytes(abs);
      await type(0, 2, "=LEN(A1)&A1");
      await clickCell(0, 2);
      await dragFill(3, 2, false, async () => {});
      const filled = async () => s.check((await column(2, 5)).join() === "3R1A,3R2A,3R3A,3R4A,R5C", `C1:C5: ${(await column(2, 5)).join()}`);
      await filled();
      await gridKey("z", { meta: true });
      await written();
      s.check((await column(2, 2)).join() === "3R1A,R2C", "undo gives C2 back");
      await gridKey("z", { meta: true, shift: true });
      await written();
      await filled();
      await undo(s, abs, 2, before);
    });

    const menu = () => byTestId("context-menu");
    /** Right-clicks a cell. */
    const rightClick = async (row: number, col: number) => {
      const { x, y } = cellPoint(row, col);
      grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
      await waitFor(menu, "the menu", 3000);
      await frames(2);
    };

    await h.step("everyday-3", "The cell menu", "Right-click B2: Cut, Copy, Paste and the submenus Insert and Delete are there. Esc closes the submenu, then the menu, as a click beside it does, and the grid has the keys again.", async (s) => {
      const before = await fileBytes(abs);
      await clickCell(1, 1);
      await rightClick(1, 1);
      const top = [...menu()!.querySelectorAll<HTMLElement>("[data-item-id]")].map((i) => i.dataset.itemId);
      s.check(["cut", "copy", "copy-values", "paste"].every((id) => top.includes(id)), `the menu has ${top.join(", ")}`);
      await menuItem("insert-rows-above");
      await menuItem("delete-cells");
      await s.shot();
      press("Escape");
      await waitFor(() => !itemOf("delete-cells"), "Esc to close the submenu", 3000);
      press("Escape");
      await waitFor(() => !menu(), "Esc to close the menu", 3000);
      await rightClick(1, 1);
      await clickCell(4, 2);
      s.check(!menu() && selection().firstRow === 4, "a click on another cell closes it and selects that cell");
      await rightClick(4, 2);
      press("Escape");
      await waitFor(() => !menu(), "Esc to close it again", 3000);
      s.check(grid().el.contains(document.activeElement), "the grid has the keys again");
      await unchanged(s, abs, before, "the file");
    });

    await h.step("everyday-4", "Rows, columns and cells", 'Type =B3&"!" into C5. Insert a row above row 2 from the menu, and a column with its header selected and ⌘⇧=: the formula follows. Press ⌘- on one cell and choose to move the cells up. Delete the row the formula names: it says #REF!. Undo gives the file back.', async (s) => {
      const before = await fileBytes(abs);
      const cells = async () => {
        const got = await readDisk(p, FILE, "Grid", { row: 0, col: 0, rows: 7, cols: 5 });
        return (at: string) => [got.get(at)?.text ?? "", got.get(at)?.formula ?? ""] as const;
      };
      const done = async (steps: number, what: string) => {
        await waitFor(() => edits().undo === steps, what);
        await written();
        return cells();
      };
      await type(4, 2, '=B3&"!"');
      await clickCell(1, 1);
      await rightClick(1, 1);
      click(await menuItem("insert-rows-above"));
      let at = await done(2, "the new row");
      s.check(!at("B2")[0] && at("B3")[0] === "R2B" && at("C6").join() === 'R3B!,B4&"!"', `after the row: B3 ${at("B3")[0]}, C6 ${at("C6").join(" =")}`);
      await clickColumnHeader(0);
      press("=", { meta: true, shift: true });
      at = await done(3, "the new column");
      s.check(!at("A1")[0] && at("B1")[0] === "R1A" && at("D6").join() === 'R3B!,C4&"!"', `after the column: B1 ${at("B1")[0]}, D6 ${at("D6").join(" =")}`);
      await clickCell(1, 2);
      await gridKey("-", { meta: true });
      const dialog = await testId("canvas-structure-dialog", document, 3000);
      await s.shot("dialog");
      click(await testId("canvas-structure-shift-up", dialog));
      await frames(2);
      click(await testId("canvas-structure-ok", dialog));
      at = await done(4, "the cells to move up");
      s.check(at("C2")[0] === "R2B" && !at("B2")[0] && at("D6").join() === 'R3B!,C3&"!"', `after the cell: C2 ${at("C2")[0]}, D6 ${at("D6").join(" =")}`);
      await clickRowHeader(2);
      await gridKey("-", { meta: true });
      at = await done(5, "the row to go");
      s.check(at("D5")[0] === "#REF!", `D5 shows ${at("D5")[0]}`);
      await sound(s, abs);
      await undo(s, abs, 5, before);
    });

    await h.step("everyday-5", "Clear several cells", "Select A1:B2 and press Delete: all four are empty, and one undo brings them back. Do the same with Clear contents in the menu, and with A1:A2 and C4 selected with ⌘. Type =SEQUENCE(3) into C20 and press Delete on B21:C21: a part of the results cannot be cleared, and the file stays.", async (s) => {
      const before = await fileBytes(abs);
      const texts = async () => {
        const got = await readDisk(p, FILE, "Grid", { row: 0, col: 0, rows: 22, cols: 3 });
        return (...at: string[]) => at.map((cell) => got.get(cell)?.text ?? "").join();
      };
      const cleared = async (what: string) => {
        await waitFor(() => edits().undo === 1, what);
        await written();
        return texts();
      };
      await dragCells(0, 0, 1, 1);
      // As a person's keys: to whatever has the focus.
      press("Delete");
      let at = await cleared("Delete to be one step");
      s.check(at("A1", "B1", "A2", "B2", "C1", "A3") === ",,,,R1C,R3A", `after Delete: ${at("A1", "B1", "A2", "B2", "C1", "A3")}`);
      await sound(s, abs);
      await undo(s, abs, 1, before);
      await dragCells(0, 0, 1, 1);
      await rightClick(0, 0);
      click(await menuItem("clear-contents"));
      at = await cleared("the menu to clear in one step");
      s.check(at("A1", "B1", "A2", "B2", "C1", "A3") === ",,,,R1C,R3A", `after the menu: ${at("A1", "B1", "A2", "B2", "C1", "A3")}`);
      await undo(s, abs, 1, before);
      await dragCells(0, 0, 1, 0);
      const { x, y } = cellPoint(3, 2);
      clickAt(x, y, { meta: true }, grid().el);
      await frames(2);
      await gridKey("Delete");
      at = await cleared("Delete on two ranges to be one step");
      s.check(at("A1", "A2", "C4", "B1", "A4") === ",,,R1B,R4A", `after two ranges: ${at("A1", "A2", "C4", "B1", "A4")}`);
      await undo(s, abs, 1, before);
      await type(19, 2, "=SEQUENCE(3)");
      const spilled = await fileBytes(abs);
      at = await texts();
      s.check(at("C20", "C21", "C22") === "1,2,3", `C20:C22 hold ${at("C20", "C21", "C22")}`);
      await dragCells(20, 1, 20, 2);
      await gridKey("Delete");
      await waitFor(() => wordings("error_spill_part").some((text) => note().includes(text)), "the reason", 5000);
      await s.shot("refused");
      await unchanged(s, abs, spilled, "after the refused Delete the file");
      await undo(s, abs, 1, before);
    });

    await h.step("everyday-6", "The shown sheet stays when the file changes outside", "Open sheets.xlsx and move Sheet3 to the front with its menu, then show Sheet2. Another program puts the first file back, in which Sheet2 has another place: Sheet2 is still shown.", async (s) => {
      const path = p.abs(SHEETS);
      const before = await fileBytes(path);
      await outside("copy", path, p.abs("desk/kept.xlsx"));
      await openFromTree(SHEETS);
      const tabs = () => Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]'));
      const order = () => tabs().map((tab) => tab.dataset.sheet).join();
      const active = () => tabs().find((tab) => tab.classList.contains("active"))?.dataset.sheet;
      await waitFor(() => order() === "Sheet1,Sheet2,Sheet3", "the tabs");
      for (const wanted of ["Sheet1,Sheet3,Sheet2", "Sheet3,Sheet1,Sheet2"]) {
        tabs().find((tab) => tab.dataset.sheet === "Sheet3")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, button: 2, buttons: 2 }));
        click(await menuItem("sheet-move-left"));
        await waitFor(() => order() === wanted, `the tabs to be ${wanted}`);
        await written();
      }
      click(tabs()[2]);
      await waitFor(() => active() === "Sheet2", "Sheet2 to be shown");
      await outside("copy", p.abs("desk/kept.xlsx"), path);
      await waitFor(() => order() === "Sheet1,Sheet2,Sheet3", "the tabs of the file on the disk", 15_000);
      await sleep(500);
      s.check(active() === "Sheet2", `the shown sheet is ${active()}`);
      s.check(shown(0, 1) !== "Doanh thu", "the grid does not show the cells of Sheet1");
      await unchanged(s, path, before, "the file");
    });
  },
};
export default scenario;
