/**
 * "Vùng tràn: viền xanh, hàm lồng, Sheet2!A1#": the selected spill is outlined in the
 * grid, the formula bar shows the anchor formula dimmed for a spilled cell, array functions work
 * as arguments of scalar functions, and `Sheet2!A1#` reads a spill of another sheet. Against the
 * real app on the synthetic `spill2-xlsx` (sheet "Grid" A1:C20, sheet "Sheet2" with A1:A4
 * spilled from `=SEQUENCE(4)`). Values are read from the grid's own cells; the outline from its
 * overlay (`canvas-spill-range`, `data-range` = first row, first col, last row, last col).
 */
import { byTestId, press, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { a1, cellPoint, clickCell, grid, settle, version, viewerRoot } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const XLSX = "desk/Spill2.xlsx";
const COL_E = 4;
const COL_G = 6;

/** Types `text` into a cell through the editor and presses Enter. */
async function typeInto(row: number, col: number, text: string) {
  await clickCell(row, col);
  const prev = version();
  press(text.charAt(0), {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(100);
  press("Enter", {}, ed);
  await settle(prev, `typing into ${a1(row, col)}`);
  await waitFor(() => !byTestId("canvas-cell-editor"), "the editor to close", 5000).catch(() => {});
}

const shown = (row: number, col: number): string | null => grid().cellAt?.(row, col)?.cell.text ?? null;

async function shows(row: number, col: number, want: string): Promise<string | null> {
  await waitFor(() => (shown(row, col) || null) === want, `${a1(row, col)} to show "${want}"`, 8000).catch(() => {});
  return shown(row, col) || null;
}

const outline = () => viewerRoot().querySelector<HTMLElement>('[data-testid="canvas-spill-range"]');
const bar = () => document.querySelector<HTMLTextAreaElement>('[data-testid="formula-input"]');

/** Waits for the outline to be there (or gone) after a selection. */
const outlined = (want: boolean) => waitFor(() => (!!outline() === want ? true : null), want ? "the spill outline" : "the outline to go", 5000).then(() => true, () => false);

const scenario: Scenario = {
  ref: "x-spill-2",
  title: "Vùng tràn: viền xanh, hàm lồng, Sheet2!A1#",
  async run(h: Harness) {
    const p = await projectWith(h, "Spill 2 QA", [["spill2-xlsx", XLSX]]);
    void p;

    const border = await h.step(
      "sp2-1",
      "Chọn ô trong vùng tràn: viền xanh quanh cả vùng",
      "Mở file Spill2.xlsx, chọn ô E2, gõ =SEQUENCE(3) và Enter. Chọn E3 (ô tràn): có viền xanh mỏng quanh E2:E4 và thanh công thức hiện =SEQUENCE(3) màu nhạt. Chọn E2: vẫn có viền, thanh công thức không nhạt. Chọn A1: hết viền.",
      async (s) => {
        await openFromTree(XLSX);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        await typeInto(1, COL_E, "=SEQUENCE(3)");
        await shows(3, COL_E, "3");
        await clickCell(2, COL_E);
        s.check(await outlined(true), "E3 (spilled) shows the outline");
        const o = outline();
        s.check(o?.dataset.range === "1,4,3,4", `the outline covers ${o?.dataset.range}`);
        if (o) {
          const r = o.getBoundingClientRect();
          const top = cellPoint(1, COL_E);
          const bottom = cellPoint(3, COL_E);
          s.check(r.top < top.y && r.bottom > bottom.y, `the outline spans E2:E4 (${Math.round(r.top)}-${Math.round(r.bottom)} vs ${Math.round(top.y)}-${Math.round(bottom.y)})`);
        }
        const shownBar = await waitFor(() => (bar()?.value === "=SEQUENCE(3)" ? bar() : null), "the anchor formula in the bar", 5000).catch(() => null);
        s.check(!!shownBar, `the bar shows "${bar()?.value}"`);
        s.check(bar()?.dataset.dimmed === "1", "the bar's formula is dimmed for a spilled cell");
        await s.shot("spilled-cell");
        await clickCell(1, COL_E);
        s.check(await outlined(true), "E2 (anchor) shows the outline too");
        await waitFor(() => (bar()?.dataset.dimmed === undefined ? true : null), "the bar not dimmed", 5000).catch(() => {});
        s.check(bar()?.dataset.dimmed === undefined, "the anchor's own formula is not dimmed");
        await clickCell(0, 0);
        s.check(await outlined(false), "A1 (outside) has no outline");
      },
    );
    if (!border) {
      for (const [id, short] of [
        ["sp2-2", "=SUM(SEQUENCE(3)) hiện 6"],
        ["sp2-3", "Sheet2!A1# đọc vùng tràn của sheet khác"],
      ]) {
        h.skip(id, short, "", "skipped: sp2-1 failed");
      }
      return;
    }

    await h.step(
      "sp2-2",
      "=SUM(SEQUENCE(3)) hiện 6",
      "Chọn ô G2, gõ =SUM(SEQUENCE(3)) và Enter: ô hiện 6. G3 gõ =COUNTA(UNIQUE(A1:A3)) hiện 3; G4 gõ =INDEX(SORT(A1:A3,1,-1),1) hiện R3A.",
      async (s) => {
        await typeInto(1, COL_G, "=SUM(SEQUENCE(3))");
        s.check((await shows(1, COL_G, "6")) === "6", `G2 shows "${shown(1, COL_G)}"`);
        await typeInto(2, COL_G, "=COUNTA(UNIQUE(A1:A3))");
        s.check((await shows(2, COL_G, "3")) === "3", `G3 shows "${shown(2, COL_G)}"`);
        await typeInto(3, COL_G, "=INDEX(SORT(A1:A3,1,-1),1)");
        s.check((await shows(3, COL_G, "R3A")) === "R3A", `G4 shows "${shown(3, COL_G)}"`);
        await s.shot();
      },
    );

    await h.step(
      "sp2-3",
      "Sheet2!A1# đọc vùng tràn của sheet khác",
      "Sheet2 có A1 =SEQUENCE(4) đã tràn A1:A4. Ở sheet Grid, ô G6 gõ =SUM(Sheet2!A1#) hiện 10 và G7 gõ =ROWS(Sheet2!A1#) hiện 4.",
      async (s) => {
        await typeInto(5, COL_G, "=SUM(Sheet2!A1#)");
        s.check((await shows(5, COL_G, "10")) === "10", `G6 shows "${shown(5, COL_G)}"`);
        await typeInto(6, COL_G, "=ROWS(Sheet2!A1#)");
        s.check((await shows(6, COL_G, "4")) === "4", `G7 shows "${shown(6, COL_G)}"`);
        await s.shot();
      },
    );
  },
};

export default scenario;
