/**
 * A cell that other sheets read, against the real app, on a synthetic stock book (`linked-xlsx`:
 * receipts, a sheet that sums them per code and asks for the day, a sheet of prices): the other
 * sheet shows the new sums, also when it was open before the edit; a cell nobody reads leaves them;
 * ⌘Z brings the file back.
 */
import { byTestId, click, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import { a1, clickCell, displayed, gridKey, nextVersion, typeAtFocus, version, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";
import { onTop } from "../xls";

const BOOK = "desk/Kho-lien-ket.xlsx";
const WRITE_BUDGET_MS = 5_000;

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
  ref: "x-edit-linked",
  title: "Typing in a cell that other sheets read: they show the new values",
  async run(h: Harness) {
    const p = await projectWith(h, "Edit linked QA", [["linked-xlsx", BOOK]]);
    const on = (sheet: string): SheetFile => ({ projectId: p.project.id, path: BOOK, sheet });
    const text = async (sheet: string, row: number, col: number) => (await displayed(on(sheet), row, col, 1, 1)).get(a1(row, col))?.text ?? "";
    const number = async (sheet: string, row: number, col: number) => Number((await text(sheet, row, col)).replace(/[^0-9-]/g, ""));

    await h.step("x-edit-linked-1", "Edit a quantity another sheet sums", "Open Kho-lien-ket.xlsx, look at Tồn, go back to Nhập. Type 1000 over B2: D2 is 1,000 times the price, and Tồn shows the new sums of MH-001 (B2, C2) and the old ones of MH-002.", async (s) => {
      await openFromTree(BOOK);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      await showSheet("Tồn");
      const [sum, money, other] = [await number("Tồn", 1, 1), await number("Tồn", 1, 2), await number("Tồn", 2, 1)];
      const was = await number("Nhập", 1, 1);
      const first = await fileBytes(p.abs(BOOK));
      await showSheet("Nhập");
      await typeOver(s, 1, 1, "1000");
      s.check((await number("Nhập", 1, 3)) === 1_000_000, "D2 is 1000 × 1,000");
      await showSheet("Tồn");
      await s.shot("sums");
      s.check((await number("Tồn", 1, 1)) === sum - was + 1000, `Tồn!B2 went from ${sum} to ${sum - was + 1000}`);
      s.check((await number("Tồn", 1, 2)) === money + (1000 - was) * 1000, "Tồn!C2 follows the value");
      s.check((await number("Tồn", 2, 1)) === other, "Tồn!B3 is what it was");
      const day = await text("Tồn", 0, 5);
      s.check(day !== "" && day !== "46000", `the day of the edit is shown (${day}), not the one in the file`);

      await showSheet("Nhập");
      await typeOver(s, 1, 2, "ghi chú");
      s.check((await number("Tồn", 1, 1)) === sum - was + 1000, "a note nobody reads leaves the sums");
      await typeOver(s, 1, 0, "MH-002");
      s.check((await number("Tồn", 1, 1)) === sum - was, "another code: MH-001 loses the receipt");
      s.check((await number("Tồn", 2, 1)) === other + 1000, "and MH-002 has it");

      for (let i = 0; i < 3; i++) {
        const v = version();
        await gridKey("z", { meta: true });
        await nextVersion(v, "an undo", 60_000);
      }
      s.check(sameBytes(await fileBytes(p.abs(BOOK)), first), "⌘Z three times: the first bytes again");
      s.check((await number("Tồn", 1, 1)) === sum, "and the first sum");
    });
  },
};

export default scenario;
