/**
 * A workbook that is set to manual calculation, against the real app, on a synthetic stock book
 * (`linked-manual-xlsx`): an edit leaves the sums of the other formulas and the footer says so; a typed
 * formula has its value; F9 and the button calculate the rest, and the sentence goes; ⌘Z takes back the
 * calculation, then the typed value.
 */
import { byTestId, click, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import { a1, clickCell, displayed, gridKey, nextVersion, typeAtFocus, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";
import { onTop } from "../xls";

const BOOK = "desk/Kho-tinh-tay.xlsx";
const WRITE_BUDGET_MS = 5_000;
const waits = () => byTestId("canvas-values-wait", viewerRoot());

async function typeOver(s: StepContext, row: number, col: number, text: string): Promise<void> {
  await clickCell(row, col);
  const before = version();
  await typeAtFocus(text);
  const t0 = performance.now();
  press("Enter", {}, byTestId("canvas-cell-editor")!);
  await nextVersion(before, `${text} to be written in ${a1(row, col)}`, 60_000);
  const ms = Math.round(performance.now() - t0);
  s.check(ms <= WRITE_BUDGET_MS, `${a1(row, col)} was written in ${ms} ms, within ${WRITE_BUDGET_MS} ms`);
}

async function showSheet(name: string): Promise<void> {
  const tab = onTop("[data-testid='sheet-tab']").find((t) => t.dataset.sheet === name);
  if (!tab) throw new Error(`no tab ${name}`);
  click(tab);
  await waitFor(() => onTop("[data-testid='sheet-tab']").find((t) => t.dataset.sheet === name)?.getAttribute("aria-selected") === "true", `the sheet ${name}`, 10_000);
  await sleep(300);
}

const scenario: Scenario = {
  ref: "x-calc-manual",
  title: "Manual calculation: formulas keep their values until F9",
  async run(h: Harness) {
    const p = await projectWith(h, "Calc manual QA", [["linked-manual-xlsx", BOOK]]);
    const on = (sheet: string): SheetFile => ({ projectId: p.project.id, path: BOOK, sheet });
    const text = async (sheet: string, row: number, col: number) => (await displayed(on(sheet), row, col, 1, 1)).get(a1(row, col))?.text ?? "";
    const number = async (sheet: string, row: number, col: number) => Number((await text(sheet, row, col)).replace(/[^0-9-]/g, ""));
    const said = (on: boolean) => waitFor(() => !!waits() === on || null, on ? "the sentence in the footer" : "the sentence to go", 20_000);
    let first: Uint8Array;
    let [sum, was, value] = [0, 0, 0];

    await h.step("x-calc-manual-1", "An edit leaves the other formulas", "Open Kho-tinh-tay.xlsx: nothing is said. Type 1000 over B2 in Nhập: D2 and the sums in Tồn stay, and the footer says that some values are not calculated yet. Type =B2*2 in F2: 2000 at once.", async (s) => {
      await openFromTree(BOOK);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      await showSheet("Nhập");
      s.check(!waits(), "nothing is said about a file whose values are right");
      first = await fileBytes(p.abs(BOOK));
      [sum, was, value] = [await number("Tồn", 1, 1), await number("Nhập", 1, 1), await number("Nhập", 1, 3)];
      await typeOver(s, 1, 1, "1000");
      await said(true);
      s.note(waits()!.textContent!.trim());
      s.check((await number("Nhập", 1, 3)) === value, `D2 is still ${value}`);
      s.check((await number("Tồn", 1, 1)) === sum, `Tồn!B2 is still ${sum}`);
      await typeOver(s, 1, 5, "=B2*2");
      s.check((await number("Nhập", 1, 5)) === 2000, "the typed formula has its value");
      s.check(!!waits(), "the sentence stays");
      await s.shot("waits");
    });

    await h.step("x-calc-manual-2", "F9 calculates the rest", "Press F9: D2 is 1,000,000, Tồn!B2 has the new sum, the sentence goes. Type 5 over B2 and press F9 at once: the same with 5.", async (s) => {
      let v = version();
      await gridKey("F9");
      await nextVersion(v, "the calculation", 60_000);
      await said(false);
      s.check((await number("Nhập", 1, 3)) === 1_000_000, "D2 is 1000 × 1,000");
      s.check((await number("Tồn", 1, 1)) === sum - was + 1000, `Tồn!B2 is ${sum - was + 1000}`);
      await s.shot("calculated");
      await clickCell(1, 1);
      v = version();
      await typeAtFocus("5");
      press("Enter", {}, byTestId("canvas-cell-editor")!);
      await gridKey("F9");
      await nextVersion(v, "5 to be written", 60_000);
      await waitFor(async () => (await number("Tồn", 1, 1)) === sum - was + 5 || null, "the sum with 5, for F9 pressed before the text was saved", 20_000);
      await said(false);
    });

    await h.step("x-calc-manual-3", "The button, and undo", "Type 7 over B2 and press the button in the footer: the sum has 7. ⌘Z: the sum of before the button, and the footer says that values wait. ⌘Z again: B2 is 5 and nothing waits. ⇧⌘Z twice: 7 and its sum.", async (s) => {
      await typeOver(s, 1, 1, "7");
      await said(true);
      let v = version();
      click(await testId("canvas-calculate", viewerRoot(), 5000));
      await nextVersion(v, "the calculation", 60_000);
      await said(false);
      s.check((await number("Tồn", 1, 1)) === sum - was + 7, `Tồn!B2 is ${sum - was + 7}`);
      const key = async (shift: boolean, what: string) => {
        v = version();
        await gridKey("z", { meta: true, shift });
        await nextVersion(v, what, 60_000);
      };
      await key(false, "the undo of the calculation");
      await said(true);
      s.check((await number("Nhập", 1, 1)) === 7 && (await number("Tồn", 1, 1)) === sum - was + 5, "B2 is still 7, Tồn!B2 the sum of before");
      await key(false, "the undo of the text");
      await said(false);
      s.check((await number("Nhập", 1, 1)) === 5 && (await number("Tồn", 1, 1)) === sum - was + 5, "B2 is 5 and the sum fits");
      await key(true, "the text again");
      await key(true, "the calculation again");
      await said(false);
      s.check((await number("Nhập", 1, 1)) === 7 && (await number("Tồn", 1, 1)) === sum - was + 7, "7 and its sum");
      s.check(!sameBytes(await fileBytes(p.abs(BOOK)), first), "the file has the edit");
    });
  },
};

export default scenario;
