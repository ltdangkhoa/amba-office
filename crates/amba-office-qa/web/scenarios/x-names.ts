/**
 * Defined names made in the name box and the name manager, used in a formula, changed and deleted, against the real
 * app, on the synthetic `filter-colors-xlsx` (sheet "Công nợ": B2:B7 = 10, 60, 20, 30, 40, 45, in all 205). Every check
 * reads the file on disk, or the value and the selection that the grid has.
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
  ref: "x-names",
  title: "Defined names",
  async run(h: Harness) {
    const p = await projectWith(h, "Defined names QA", [["filter-colors-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const root = () => viewerRoot() as HTMLElement;
    const part = (id: string) => testId(`canvas-nm-${id}`, root(), 8000);
    const row = (name: string) => waitFor(() => root().querySelector<HTMLElement>(`[data-testid="canvas-nm-item"][data-name="${name}"]`), `the name ${name}`, 8000);
    const of = async (name: string, what: string) => click((await row(name)).querySelector(`[data-testid="canvas-nm-${what}"]`)!);
    let writes = 0;
    const written = async (what: string, act: () => unknown) => {
      const before = version();
      await act();
      await nextVersion(before, what, 20_000);
      writes++;
      await frames(3);
    };
    const shown = () => byTestId("formula-name-box", root())?.textContent?.trim();
    const box = async (text: string) => {
      click(await testId("formula-name-box", root(), 5000));
      const input = (await testId("formula-name-input", root(), 5000)) as HTMLInputElement;
      typeInto(input, text);
      await frames(2);
      return input;
    };
    const value = async (r: number, col: number) => {
      const tile = decodeTile(await host().tile({ projectId: p.project.id, path: FILE, sheet: "Công nợ" }, { row: r, col, rows: 1, cols: 1 }, "en"));
      return tile.cells.find((c) => c.row === r && c.col === col)?.text ?? "";
    };
    const book = async () => (await zipPart(abs, "xl/workbook.xml")) ?? "";
    const sheet = async () => (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
    const sound = async (s: StepContext, what: string) => {
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `${what}: the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    };
    let first: Uint8Array;

    await h.step("x-names-1", "The name box gives a name and goes to it", "Open Cong-no.xlsx, select B2:B7, press the name box, type Doanh_thu and Enter. Press E10, then type doanh_thu in the name box: B2:B7 is selected. Type B3:C4: that is selected.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(abs);
      await clickCell(1, 1);
      await dragCells(1, 1, 6, 1);
      await written("the name", async () => press("Enter", {}, await box("Doanh_thu")));
      s.check(/<definedName name="Doanh_thu">'Công nợ'!\$B\$2:\$B\$7<\/definedName>/.test(await book()), "the file has the name for B2:B7");
      await waitFor(() => shown() === "Doanh_thu", "the name in the name box", 8000);
      await clickCell(9, 4);
      s.check(shown() === "E10", `another cell shows its address: ${shown()}`);
      click(await testId("formula-name-box", root(), 5000));
      const option = await testId("formula-name-option", root(), 5000);
      const at = option.getBoundingClientRect();
      s.check(document.elementFromPoint(at.left + 8, at.top + at.height / 2) === option, "the list of names is over the cells");
      await s.shot("list");
      press("Escape", {}, await testId("formula-name-input", root(), 5000));
      await frames(2);
      press("Enter", {}, await box("doanh_thu"));
      await waitFor(() => shown() === "Doanh_thu", "B2:B7 selected", 8000);
      const bad = await box("a b");
      press("Enter", {}, bad);
      await frames(2);
      s.check(bad.classList.contains("bad"), "what is no name and no cell stays, marked");
      typeInto(bad, "B3:C4");
      press("Enter", {}, bad);
      await waitFor(() => shown() === "B3", "B3:C4 selected", 8000);
      await sound(s, "with the name");
    });

    await h.step("x-names-2", "A formula uses the name and follows its new name", "In E2 type =SUM(Doanh, take the name from the list with Tab, close the bracket and press Enter: 205. Press Names in the tab Data, change Doanh_thu into Tong_no: the formula follows, E2 stays 205. Add He_so for 2 and type =E2*He_so into E3: 410.", async (s) => {
      await clickCell(1, 4);
      const field = await typeAtFocus("=SUM(Doanh");
      await testId("formula-fn-item", document, 5000);
      await frames(5);
      await s.shot("hint");
      press("Tab", {}, field);
      await waitFor(() => field.value === "=SUM(Doanh_thu", "the name in the formula", 5000);
      await frames(2);
      field.setRangeText(")", field.value.length, field.value.length, "end");
      field.dispatchEvent(new InputEvent("input", { bubbles: true, data: ")", inputType: "insertText" }));
      await frames(2);
      await written("the sum", () => press("Enter", {}, field));
      s.check((await value(1, 4)) === "205", `E2 is ${await value(1, 4)}`);
      await pressControl("names");
      await of("Doanh_thu", "edit");
      typeInto((await part("name")) as HTMLInputElement, "Tong_no");
      await frames(2);
      await s.shot("form");
      await written("the new name", async () => click(await part("ok")));
      await row("Tong_no");
      s.check((await sheet()).includes("SUM(Tong_no)") && !(await book()).includes("Doanh_thu"), "the formula in the file has the new name");
      s.check((await value(1, 4)) === "205", "E2 is still 205");
      click(await part("new"));
      typeInto((await part("name")) as HTMLInputElement, "He_so");
      typeInto((await part("refers")) as HTMLInputElement, "2");
      await frames(2);
      await written("the number", async () => click(await part("ok")));
      await row("He_so");
      await frames(2);
      await s.shot("names");
      await of("Tong_no", "go");
      await waitFor(() => shown() === "Tong_no" && !byTestId("canvas-nm-dialog", root()), "the cells of the name", 8000);
      await clickCell(2, 4);
      const next = await typeAtFocus("=E2*He_so");
      await frames(3);
      await written("the product", () => press("Enter", {}, next));
      s.check((await value(2, 4)) === "410", `E3 is ${await value(2, 4)}`);
      await sound(s, "with two names");
    });

    await h.step("x-names-3", "A name is changed, deleted, and all is undone", "Press Names, change He_so to 3: E3 becomes 615. Delete He_so. Press ⌘Z until the file is as it was.", async (s) => {
      await pressControl("names");
      await of("He_so", "edit");
      typeInto((await part("refers")) as HTMLInputElement, "3");
      await frames(2);
      await written("the new number", async () => click(await part("ok")));
      s.check((await value(2, 4)) === "615", `E3 is ${await value(2, 4)}`);
      await row("He_so");
      await written("the deletion", () => of("He_so", "delete"));
      await waitFor(() => !root().querySelector('[data-name="He_so"]'), "the name to go", 8000);
      s.check(!(await book()).includes("He_so"), "the name is gone from the file");
      await sound(s, "without the name");
      click(await part("close"));
      await frames(2);
      for (let i = writes; i > 0; i--) await written(`undo ${i}`, () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "the file is as it was opened");
    });
  },
};

export default scenario;
