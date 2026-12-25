/** Pastes from another program: past 1,000 cells, as large as the studio takes, and larger. */
import { cellA1, MAX_PASTE_CELLS } from "amba-office-render";
import { waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import { clickCell, grid, gridKey } from "amba-office-qa/grid";
import type { StepContext } from "amba-office-qa/harness";
import type { QaPlace } from "amba-office-qa/host";
import type { Scenario } from "amba-office-qa/scenario";
import { edits, note, readDisk, shown, showsText, sound, unchanged, written } from "../steps";

const SMALL = { rel: "desk/book.xlsx", sheet: "Grid" };
const LARGE = { rel: "big/Rows-200k.xlsx", sheet: "Số liệu" };
/** Where the block goes, from 0: right of what both sheets hold. */
const AT = { row: 1, col: 12 };
const COLS = 10;
const SAVES = 120_000;

/** Tab-separated rows of `cells` cells, a text and nine numbers each. The last row may be short. */
function block(cells: number): string {
  const rows: string[] = [];
  for (let i = 0; i < cells; i += COLS) {
    const row = Array.from({ length: Math.min(COLS, cells - i) }, (_, c) => (c === 0 ? `Mục ${i}` : `${i + c}`));
    rows.push(row.join("\t"));
  }
  return rows.join("\n");
}

/** ⌘V with `text` on the clipboard; the person's own clipboard takes no part. */
function paste(text: string) {
  const data = new DataTransfer();
  data.setData("text/plain", text);
  grid().el.focus({ preventScroll: true });
  grid().el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

/** The cell `i` of the block: its place in the sheet, and what it shows. */
const cellOf = (i: number) => {
  const c = i % COLS;
  return { row: AT.row + Math.floor(i / COLS), col: AT.col + c, text: c === 0 ? `Mục ${i}` : `${i}` };
};

/** Pastes `cells` cells, looks at some of them in the file, and undoes. Both times go to the report. */
async function pasteAndUndo(s: StepContext, p: QaPlace, file: typeof SMALL, cells: number) {
  const before = await fileBytes(p.abs(file.rel));
  const undos = edits().undo;
  await clickCell(AT.row, AT.col);
  const start = performance.now();
  paste(block(cells));
  await waitFor(() => edits().undo === undos + 1, "the paste to be a step to undo", SAVES);
  await written(SAVES);
  const pasted = performance.now();
  await showsText(AT.row, AT.col, "Mục 0");
  const wrong: string[] = [];
  for (const i of [0, 9, 999, 1000, Math.floor(cells / 2), cells - 1].filter((n) => n < cells)) {
    const { row, col, text } = cellOf(i);
    const at = (await readDisk(p, file.rel, file.sheet, { row, col, rows: 1, cols: 1 })).get(cellA1(row, col));
    if (at?.text !== text) wrong.push(`${cellA1(row, col)} holds "${at?.text}", not "${text}"`);
  }
  s.check(wrong.length === 0, `the cells are in the file${wrong.length ? `: ${wrong.join("; ")}` : ""}`);
  await sound(s, p.abs(file.rel));
  const undo = performance.now();
  await gridKey("z", { meta: true });
  await waitFor(() => edits().undo === undos, "the undo to end", SAVES);
  await written(SAVES);
  const undone = performance.now();
  await waitFor(() => shown(AT.row, AT.col) === "", "the block to go");
  s.check(sameBytes(before, await fileBytes(p.abs(file.rel))), "undo gives the file back byte for byte");
  s.note(`${cells} cells: pasted in ${Math.round(pasted - start)} ms, undone in ${Math.round(undone - undo)} ms`);
}

const scenario: Scenario = {
  ref: "large-paste",
  title: "Large pastes",
  async run(h) {
    const p = await projectWith(h, "large-paste", [
      ["grid-xlsx", SMALL.rel],
      ["big-xlsx-10", LARGE.rel, ["paste-5"]],
    ]);
    await openFromTree(SMALL.rel);
    await showsText(0, 0, "R1A");

    await h.step("paste-1", "1,001 cells", "Copy 1,001 cells in another program and paste them at M2: all are saved. Undo gives the file back.", (s) => pasteAndUndo(s, p, SMALL, 1_001));

    await h.step("paste-2", "10,000 and 50,000 cells", "The same with 10,000 and with 50,000 cells.", async (s) => {
      await pasteAndUndo(s, p, SMALL, 10_000);
      await pasteAndUndo(s, p, SMALL, 50_000);
    });

    await h.step("paste-3", "As many as the studio takes", "The same with 200,000 cells.", (s) => pasteAndUndo(s, p, SMALL, MAX_PASTE_CELLS));

    await h.step("paste-4", "More than that", "Paste 200,010 cells: nothing is written, and the notice says how many cells there are and how many are allowed.", async (s) => {
      const before = await fileBytes(p.abs(SMALL.rel));
      const undos = edits().undo;
      const old = note();
      await clickCell(AT.row, AT.col);
      paste(block(MAX_PASTE_CELLS + COLS));
      await waitFor(() => note() !== "" && note() !== old, "the notice", 30_000);
      await written();
      const said = note().replace(/[.,\s\u00a0\u202f]/g, "");
      s.check(said.includes("200010") && said.includes("200000"), `the notice says: ${note()}`);
      s.check(edits().undo === undos && shown(AT.row, AT.col) === "", "nothing was pasted");
      await unchanged(s, p.abs(SMALL.rel), before, "the file");
      await s.shot();
    });

    await h.step("paste-5", "Into a sheet of 200,000 rows", "Open the large file and paste 10,000 cells, then 200,000: the same.", async (s) => {
      await openFromTree(LARGE.rel);
      await waitFor(() => shown(1, 0) !== "", "the large sheet", 60_000);
      await pasteAndUndo(s, p, LARGE, 10_000);
      await pasteAndUndo(s, p, LARGE, MAX_PASTE_CELLS);
    });
  },
};

export default scenario;
