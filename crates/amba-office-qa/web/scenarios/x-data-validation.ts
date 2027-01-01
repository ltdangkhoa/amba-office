/**
 * Data validation set, used and taken away from the toolbar, against the real app, on the synthetic
 * `filter-colors-xlsx` (sheet "Công nợ": B2:B7 = 10, 60, 20, 30, 40, 45). Every check reads the file on disk or
 * the value that the grid has.
 */
import { decodeTile } from "amba-office-render";
import { byTestId, click, frames, press, testId, typeInto, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, dragCells, gridKey, nextVersion, pressControl, typeAtFocus, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Cong-no.xlsx";

const scenario: Scenario = {
  ref: "x-data-validation",
  title: "Data validation",
  async run(h: Harness) {
    const p = await projectWith(h, "Data validation QA", [["filter-colors-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const root = () => viewerRoot() as HTMLElement;
    const part = (id: string) => testId(`canvas-dv-${id}`, root(), 8000);
    const input = async (id: string, text: string) => typeInto((await part(id)) as HTMLInputElement, text);
    let writes = 0;
    const written = async (what: string, act: () => unknown) => {
      const before = version();
      await act();
      await nextVersion(before, what, 20_000);
      writes++;
      await frames(3);
    };
    const gone = () => waitFor(() => !byTestId("canvas-dv-dialog", root()), "the dialog to close", 8000);
    const choose = async (id: string, value: string) => {
      const e = (await part(id)) as HTMLSelectElement;
      e.value = value;
      e.dispatchEvent(new Event("change", { bubbles: true }));
      await frames(2);
    };
    const show = async () => {
      await pressControl("dataValidation");
      await part("kind");
    };
    const ok = (what: string) => written(what, async () => click(await part("ok")));
    const value = async (row: number) => {
      const tile = decodeTile(await host().tile({ projectId: p.project.id, path: FILE, sheet: "Công nợ" }, { row, col: 1, rows: 1, cols: 1 }, "en"));
      return tile.cells.find((c) => c.row === row && c.col === 1)?.text ?? "";
    };
    const type = async (row: number, text: string) => {
      await clickCell(row, 1);
      await typeAtFocus(text);
      await gridKey("Enter");
    };
    const alert = () => waitFor(() => document.querySelector<HTMLElement>('[data-testid="confirm-dialog"]'), "the alert", 8000);
    const answer = async (which: "confirm" | "cancel") => {
      click(await testId(`confirm-dialog-${which}`, document, 3000));
      await waitFor(() => !document.querySelector('[data-testid="confirm-dialog"]'), "the alert to close", 5000);
      await frames(3);
    };
    /** Esc in the cell editor, which an alert leaves open. */
    const leave = async () => {
      press("Escape", {}, await testId("canvas-cell-editor", document, 5000));
      await waitFor(() => !byTestId("canvas-cell-editor"), "the cell editor to close", 5000);
    };
    const xml = async () => (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
    const sound = async (s: StepContext, what: string) => {
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `${what}: the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    };
    let first: Uint8Array;

    await h.step("x-data-validation-1", "Whole numbers between two values", "Open Cong-no.xlsx, select B2:B7, take Data validation in the tab Data: a whole number from 1 to 50, with a message for the cell. B2 shows the message. Type 70: it is refused, Esc leaves 10. Type 25: it is written.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(abs);
      await clickCell(1, 1);
      await dragCells(1, 1, 6, 1);
      await show();
      s.check(((await part("range")) as HTMLInputElement).value === "B2:B7", "the dialog is for B2:B7");
      await choose("kind", "whole");
      await input("a", "1");
      s.check(((await part("ok")) as HTMLButtonElement).disabled, "OK waits for the second value");
      await input("b", "50");
      click((await part("input")).querySelector("summary")!);
      await frames(2);
      await input("prompt-title", "Amount");
      await input("prompt", "From 1 to 50");
      await frames(2);
      await s.shot("dialog");
      await ok("the rule");
      await gone();
      await sound(s, "with the rule");
      s.check(/<dataValidation [^>]*type="whole"[^>]*sqref="B2:B7"/.test(await xml()), "the file has the rule");
      await clickCell(1, 1);
      const note = await testId("canvas-validation-message", root(), 8000);
      s.check(note.textContent === "AmountFrom 1 to 50", `the cell shows "${note.textContent}"`);
      await s.shot("message");
      const before = version();
      await type(1, "70");
      s.check((await alert()).textContent!.includes("does not allow"), "70 is refused");
      await s.shot("refused");
      await answer("confirm");
      await leave();
      await frames(5);
      s.check(version() === before && (await value(1)) === "10", `B2 is still ${await value(1)}`);
      await written("25", () => type(1, "25"));
      s.check((await value(1)) === "25", `B2 is ${await value(1)}`);
    });

    await h.step("x-data-validation-2", "Another rule for some of the cells", "Select B2:B3 and give them the list 5, 10 with a warning. B4:B7 keep the first rule. Type 7 into B2 and cancel; type 10: it is written. B5 still refuses 70.", async (s) => {
      await dragCells(1, 1, 2, 1);
      await show();
      s.check(((await part("a")) as HTMLInputElement).value === "1" && !!byTestId("canvas-dv-all", root()), "the dialog shows the rule that is there, and offers all its cells");
      await choose("kind", "list");
      await input("a", "5, 10");
      click((await part("alert")).querySelector("summary")!);
      await choose("style", "warning");
      await ok("the list");
      await gone();
      await sound(s, "with two rules");
      const x = await xml();
      s.check(x.includes('sqref="B4:B7"') && x.includes('sqref="B2:B3"') && x.includes('"5,10"'), "the file has both rules");
      await type(1, "7");
      await alert();
      await answer("cancel");
      s.check((await value(1)) === "25", "cancelled: B2 is as it was");
      await written("10", () => type(1, "10"));
      await type(4, "70");
      await alert();
      await answer("confirm");
      await leave();
      await frames(3);
      s.check((await value(1)) === "10" && (await value(4)) === "30", "B2 is 10 and B5 is 30");
    });

    await h.step("x-data-validation-3", "A formula, clearing and undo", "Give B7 the formula =B7>B6. 30 is refused, 41 written. Clear the rule of all its cells. Press ⌘Z until the file is as it was.", async (s) => {
      await clickCell(6, 1);
      await show();
      await choose("kind", "custom");
      await input("a", "=B7>B6");
      await ok("the formula");
      await gone();
      await type(6, "30");
      await alert();
      await answer("confirm");
      await leave();
      await frames(3);
      await written("41", () => type(6, "41"));
      await clickCell(3, 1);
      await show();
      click(await part("all"));
      await frames(2);
      s.check(((await part("range")) as HTMLInputElement).value === "B4:B6", `all the cells of the rule are ${((await part("range")) as HTMLInputElement).value}`);
      await written("the clearing", async () => click(await part("clear")));
      await gone();
      s.check(!(await xml()).includes('type="whole"'), "the first rule is gone");
      await sound(s, "cleared");
      for (let i = writes; i > 0; i--) await written(`undo ${i}`, () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "the file is as it was opened");
    });
  },
};

export default scenario;
