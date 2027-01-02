/**
 * Rules with formulas over ranges: a conditional format that finds the values that occur twice, one for what is over the
 * average, a data validation that refuses a second one, a list that another cell chooses, and a limit on another sheet. Against the real app, on the synthetic
 * `filter-colors-xlsx` (sheet "Công nợ": B2:B7 = 10, 60, 20, 30, 40, 45; the cells B2 and B4 are yellow, and a rule makes
 * what is over 50 yellow). Every check reads the tile that the grid paints or the file on disk.
 */
import { decodeTile } from "amba-office-render";
import { byTestId, click, clickAt, frames, press, testId, typeInto, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { clickCell, dragCells, gridKey, nextVersion, pickControl, pressControl, typeAtFocus, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Cong-no.xlsx";
const YELLOW = "FFFF00";
const RED = "FFC7CE";

const scenario: Scenario = {
  ref: "x-rule-formulas",
  title: "Rules with formulas over ranges",
  async run(h: Harness) {
    const p = await projectWith(h, "Rule formulas QA", [["filter-colors-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const root = () => viewerRoot() as HTMLElement;
    const input = async (id: string, text: string) => typeInto((await testId(id, root(), 8000)) as HTMLInputElement, text);
    let writes = 0;
    const written = async (what: string, act: () => unknown) => {
      const before = version();
      await act();
      await nextVersion(before, what, 20_000);
      writes++;
      await frames(3);
    };
    const gone = (id: string) => waitFor(() => !byTestId(id, root()), `${id} to close`, 8000);
    const type = async (row: number, text: string, col = 1) => {
      await clickCell(row, col);
      await typeAtFocus(text);
      await gridKey("Enter");
    };
    /** The fills of B2 to B7. */
    const sees = async (s: StepContext, want: string, what: string) => {
      const tile = decodeTile(await host().tile({ projectId: p.project.id, path: FILE, sheet: "Công nợ" }, { row: 1, col: 1, rows: 6, cols: 1 }, "en"));
      const fills = [1, 2, 3, 4, 5, 6].map((row) => {
        const c = tile.cells.find((x) => x.row === row && x.col === 1);
        const fill = c ? tile.styles[c.style]?.fill : null;
        return fill ? (fill >>> 8).toString(16).padStart(6, "0").toUpperCase() : "-";
      });
      s.check(fills.join(" ") === want, `${what}: B2 to B7 are ${fills.join(" ")}`);
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `${what}: the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    };
    const addRule = async (formula: string) => {
      await clickCell(1, 1);
      await dragCells(1, 1, 6, 1);
      await pickControl("condFormat", "form:formula");
      await input("canvas-cf-formula", formula);
      await frames(2);
      await written(formula, async () => click(await testId("canvas-cf-ok", root(), 8000)));
      await gone("canvas-cf-dialog");
    };
    let first: Uint8Array;

    await h.step("x-rule-formulas-1", "Values that occur twice", "Open Cong-no.xlsx, give B2:B7 the rule =COUNTIF($B$2:$B$7,$B2)>1: nothing occurs twice. Type 30 into B7: B5 and B7 turn red at once.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(abs);
      await addRule("=COUNTIF($B$2:$B$7,$B2)>1");
      await sees(s, `${YELLOW} ${YELLOW} ${YELLOW} - - -`, "with the rule");
      await written("30", () => type(6, "30"));
      await sees(s, `${YELLOW} ${YELLOW} ${YELLOW} ${RED} - ${RED}`, "30 twice");
      await frames(10);
      await s.shot("twice");
    });

    await h.step("x-rule-formulas-2", "Over the average", "Add =$B2>AVERAGE($B$2:$B$7): B3 and B6 are over 31.7 and turn red. Type 200 into B2: it alone is over the average.", async (s) => {
      await addRule("=$B2>AVERAGE($B$2:$B$7)");
      await sees(s, `${YELLOW} ${RED} ${YELLOW} ${RED} ${RED} ${RED}`, "over the average");
      await written("200", () => type(1, "200"));
      await sees(s, `${RED} ${YELLOW} ${YELLOW} ${RED} - ${RED}`, "200 is over it");
    });

    await h.step("x-rule-formulas-3", "No value a second time", "Give B2:B7 the data validation =COUNTIF($B$2:$B$7,B2)=1. 60 in B4 is refused, 61 is written.", async (s) => {
      await dragCells(1, 1, 6, 1);
      await pressControl("dataValidation");
      const kind = (await testId("canvas-dv-kind", root(), 8000)) as HTMLSelectElement;
      kind.value = "custom";
      kind.dispatchEvent(new Event("change", { bubbles: true }));
      await frames(2);
      await input("canvas-dv-a", "=COUNTIF($B$2:$B$7,B2)=1");
      await written("the validation", async () => click(await testId("canvas-dv-ok", root(), 8000)));
      await gone("canvas-dv-dialog");
      const before = version();
      await type(3, "60");
      await waitFor(() => document.querySelector('[data-testid="confirm-dialog"]'), "the alert", 8000);
      await s.shot("refused");
      click(await testId("confirm-dialog-confirm", document, 3000));
      await waitFor(() => !document.querySelector('[data-testid="confirm-dialog"]'), "the alert to close", 5000);
      press("Escape", {}, await testId("canvas-cell-editor", document, 5000));
      await waitFor(() => !byTestId("canvas-cell-editor"), "the cell editor to close", 5000);
      s.check(version() === before, "60 is not written");
      await written("61", () => type(3, "61"));
    });

    await h.step("x-rule-formulas-4", "A list by another cell", "Type B2:B3 in D2 and give E2 the list =INDIRECT($D2): ▾ offers the two values. Type B5:B6 in D2: it offers those. Press ⌘Z until the file is as it was.", async (s) => {
      const button = () => root().querySelector<HTMLElement>('[data-testid="canvas-validation-btn"]');
      const offers = async () => {
        await clickCell(1, 4);
        const r = (await waitFor(button, "the ▾ button of E2", 8000)).getBoundingClientRect();
        clickAt(r.left + r.width / 2, r.top + r.height / 2);
        await testId("canvas-validation-list", root(), 8000);
        const texts = [...root().querySelectorAll<HTMLElement>('[data-testid="canvas-validation-item"]')].map((e) => e.textContent?.trim());
        await frames(2);
        await s.shot("list");
        await gridKey("Escape");
        await waitFor(() => !byTestId("canvas-validation-list", root()), "the list to close", 5000);
        return texts.join(" ");
      };
      await written("B2:B3", () => type(1, "B2:B3", 3));
      await clickCell(1, 4);
      await pressControl("dataValidation");
      const kind = (await testId("canvas-dv-kind", root(), 8000)) as HTMLSelectElement;
      kind.value = "list";
      kind.dispatchEvent(new Event("change", { bubbles: true }));
      await frames(2);
      await input("canvas-dv-a", "=INDIRECT($D2)");
      await written("the list", async () => click(await testId("canvas-dv-ok", root(), 8000)));
      await gone("canvas-dv-dialog");
      const before2 = await offers();
      s.check(before2 === "200 60", `the list is ${before2}`);
      await written("B5:B6", () => type(1, "B5:B6", 3));
      const then = await offers();
      s.check(then === "30 40", `the list is ${then}`);
      for (let i = writes; i > 0; i--) await written(`undo ${i}`, () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "the file is as it was opened");
    });

    await h.step("x-rule-formulas-5", "A limit on another sheet", "Add a sheet and type 35 in its A1. Give B2:B7 of Công nợ a rule that reads it: what is over 35 turns red. Type 42 there and go back: 40 is not red any more.", async (s) => {
      const tabs = () => [...root().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')];
      const names = () => tabs().map((t) => t.dataset.sheet ?? "");
      const go = async (name: string) => {
        click(tabs().find((t) => t.dataset.sheet === name) as HTMLElement);
        await frames(10);
      };
      const before = names();
      await written("the sheet", async () => click(await testId("sheet-add", root(), 8000)));
      const other = (await waitFor(() => names().find((n) => !before.includes(n)), "the new tab", 8000)) as string;
      await go(other);
      await written("35", () => type(0, "35", 0));
      await go("Công nợ");
      await addRule(`=$B2>'${other}'!$A$1`);
      await sees(s, `${YELLOW} ${RED} ${YELLOW} - ${RED} ${RED}`, "over 35");
      await frames(10);
      await s.shot("over-35");
      await go(other);
      await written("42", () => type(0, "42", 0));
      await go("Công nợ");
      await sees(s, `${YELLOW} ${RED} ${YELLOW} - - ${RED}`, "over 42");
      await frames(20);
      await s.shot("over-42");
    });
  },
};

export default scenario;
