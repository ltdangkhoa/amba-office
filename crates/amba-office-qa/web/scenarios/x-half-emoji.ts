/**
 * Text with half an emoji in a workbook: a cell, a cell with a list rule too long for the page to
 * check, the find box and a sheet name (`sheets-xlsx`, `parity-list-long-xlsx`). A call with such a
 * half is refused as a whole, so before, nothing was saved and trying again did not help. Each text
 * is written without the half; the file is read to see it.
 */
import { byTestId, frames, press, sleep, testId, typeInto, waitFor } from "../dom";
import { answerDialog, waitDialog } from "../dialog";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { a1, clickCell, displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import { HALF, hasHalf, putHalf } from "../halfChar";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Nua chu.xlsx";
const LONG = "desk/Ma hang dai.xlsx";

const root = () => viewerRoot() as HTMLElement;

async function open(rel: string) {
  const shown = document.querySelector('[data-testid="canvas-sheet-viewer"]') ? version() : undefined;
  await openFromTree(rel);
  await testId("canvas-sheet-viewer", document, 20_000);
  await waitFor(() => version() && version() !== shown, `the layout of ${rel}`, 20_000);
  await sleep(300);
}

/** Puts `text` into the cell and presses Enter; resolves once the file has another version. */
async function typeCell(row: number, col: number, text: string) {
  await clickCell(row, col);
  const before = version();
  press("a", {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  putHalf(ed, text);
  await frames(2);
  press("Enter", {}, ed);
  await settle(before, `the text of ${a1(row, col)}`);
}

async function cellIs(s: StepContext, f: SheetFile, row: number, col: number, want: string) {
  const got = ((await displayed(f, row, col, 1, 1)).get(a1(row, col))?.text ?? "").normalize("NFC");
  s.check(got === want, `${a1(row, col)} in the file: "${got}"`);
}

async function verify(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const scenario: Scenario = {
  ref: "x-half-emoji",
  title: "Half an emoji in a workbook: cell, list rule, find box and sheet name",
  async run(h: Harness) {
    const p = await projectWith(h, "Half emoji sheet QA", [
      ["sheets-xlsx", FILE],
      ["parity-list-long-xlsx", LONG],
    ]);
    const sheet: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Sheet1" };

    const opened = await h.step("xh-1", "A cell", "D2 gets \"Báo cáo ½😀 quý 😀\" with half an emoji in the middle: the file has the text without the half, and the whole emoji stay.", async (s) => {
      await open(FILE);
      await typeCell(1, 3, `Báo cáo ${HALF}😀 quý 😀`);
      await cellIs(s, sheet, 1, 3, "Báo cáo 😀 quý 😀");
      await verify(s, p.abs(FILE));
      await s.shot("half-cell");
    });

    await h.step("xh-2", "A cell with a long list rule", "B2 of Input takes only values of a list of 10,500. \"SKU-10400\" with half an emoji in it is asked for without the half: no alert, and the file has SKU-10400.", async (s) => {
      await open(LONG);
      const typed = typeCell(1, 1, `SKU-${HALF}10400`).then(
        () => null,
        (e) => String(e),
      );
      const alert = waitDialog("an alert", 6000).then(
        async (d) => {
          await answerDialog("cancel").catch(() => answerDialog("confirm"));
          return `an alert: ${d.text.trim()}`;
        },
        () => typed,
      );
      const problem = await Promise.race([typed, alert]);
      s.must(problem === null, `the value is taken${problem === null ? "" : ` (${problem})`}`);
      await cellIs(s, { projectId: p.project.id, path: LONG, sheet: "Input" }, 1, 1, "SKU-10400");
    });

    if (!opened) {
      for (const [id, short] of [["xh-3", "The find box"], ["xh-4", "A sheet name"]]) h.skip(id, short, "", "skipped: step xh-1 failed");
      return;
    }

    await h.step("xh-3", "The find box", "⌘F, then \"Doanh thu\" with half an emoji in it: the one cell that has it is found.", async (s) => {
      await open(FILE);
      await clickCell(0, 0);
      await gridKey("f", { meta: true });
      const box = (await testId("canvas-find", root(), 5000)) as HTMLInputElement;
      putHalf(box, `Doanh${HALF} thu`);
      const count = () => byTestId("canvas-find-count", root())?.textContent?.trim() ?? "";
      const found = await waitFor(() => (count().endsWith("/1") ? count() : null), "one match", 8000).catch(() => null);
      s.check(!!found, `the count reads "${count()}"`);
      await s.shot("half-find");
      typeInto(box, "");
      press("Escape", {}, box);
      await frames(2);
    });

    await h.step("xh-4", "A sheet name", "Sheet3 is renamed to \"Kho 😀\" with half an emoji in it: workbook.xml has the name without the half.", async (s) => {
      const t = await waitFor(() => root().querySelector<HTMLElement>('[data-testid="sheet-tab"][data-sheet="Sheet3"]'), "the tab Sheet3", 5000);
      t.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
      const box = (await testId("sheet-rename-input", root(), 5000)) as HTMLInputElement;
      const before = version();
      putHalf(box, `Kho${HALF} 😀`);
      await frames(2);
      press("Enter", {}, box);
      await settle(before, "the new name");
      const names = Array.from(((await zipPart(p.abs(FILE), "xl/workbook.xml")) ?? "").matchAll(/<sheet\b[^>]*\bname="([^"]*)"/g)).map((m) => m[1]);
      s.check(names.join("|") === "Sheet1|Sheet2|Kho 😀", `the sheets of the file: ${names.join(", ")}`);
      const tabs = Array.from(root().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).map((x) => x.dataset.sheet ?? "");
      s.check(tabs.includes("Kho 😀") && !tabs.some(hasHalf), `the tabs: ${tabs.join(", ")}`);
      await verify(s, p.abs(FILE));
      await s.shot("half-name");
    });
  },
};

export default scenario;
