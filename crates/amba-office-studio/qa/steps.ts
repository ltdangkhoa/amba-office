/** What the studio's own scenarios have in common. Most of their workbooks have the sheet "Grid". */
import { invoke } from "@tauri-apps/api/core";
import { byTestId, click, frames, press, sleep, testId, waitFor } from "amba-office-qa/dom";
import { fileBytes, officeVerify, sameBytes } from "amba-office-qa/files";
import { a1, cellPoint, clickCell, displayed, grid } from "amba-office-qa/grid";
import type { StepContext } from "amba-office-qa/harness";
import type { QaPlace } from "amba-office-qa/host";
import { notice as gridNotice } from "amba-office-qa/xls";

const SHEET = "Grid";

interface Edits {
  undo: number;
  redo: number;
  saving: boolean;
  commits: number;
}
/** The undo steps and the writes of the grid in front. */
export const edits = () => (grid() as unknown as { edits(): Edits }).edits();

/** The writes that were asked for have ended, well or not. */
export async function written(timeout = 15_000) {
  await sleep(50);
  await waitFor(() => !edits().saving && edits().commits === 0, "the write to end", timeout);
  await frames(2);
}

export const input = () => byTestId("canvas-cell-editor") as HTMLTextAreaElement | null;

/** Types into a cell and leaves it open. Every cell these scenarios use shows a text before. */
export async function typeOpen(row: number, col: number, text: string) {
  await waitFor(() => !!grid().geometry.value && shown(row, col) !== "", `${a1(row, col)} to be shown`);
  await clickCell(row, col);
  press("x", {}, grid().el);
  const cell = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  cell.value = text;
  cell.dispatchEvent(new Event("input", { bubbles: true }));
  await frames(1);
}

export const enter = () => press("Enter", {}, input()!);

/** Types into a cell, presses Enter and waits for the end of the write, whatever it is. */
export async function type(row: number, col: number, text: string) {
  await typeOpen(row, col, text);
  enter();
  await written();
}

/** What the grid shows in a cell. */
export const shown = (row: number, col: number) => grid().cellAt?.(row, col)?.cell.text ?? "";

export const showsText = (row: number, col: number, text: string, timeout = 5000) => waitFor(() => shown(row, col) === text, `${a1(row, col)} to show ${text}`, timeout);

let copies = 0;
/** Cells of the file as it is on the disk, with their formulas: a copy of it is read, which nothing has open. */
export async function readDisk(p: QaPlace, rel: string, sheet: string, area: { row: number; col: number; rows: number; cols: number }) {
  const copy = `${rel.split("/")[0]}/read-${++copies}.xlsx`;
  await outside("copy", p.abs(rel), p.abs(copy));
  const cells = await displayed({ projectId: "", path: copy, sheet }, area.row, area.col, area.rows, area.cols);
  await outside("remove", p.abs(copy));
  return cells;
}

/** The texts of A1:C3 of the sheet "Grid" on the disk. */
export async function onDisk(p: QaPlace, rel: string): Promise<(cell: string) => string> {
  const cells = await readDisk(p, rel, SHEET, { row: 0, col: 0, rows: 3, cols: 3 });
  return (cell) => cells.get(cell)?.text ?? "";
}

/** Another program changes a file. */
export const outside = (what: "copy" | "move" | "remove", from: string, to?: string) => invoke("qa_outside", { what, from, to });

/** Another program writes a document: the engine's `ops` on what is on the disk. */
export async function writeOps(abs: string, ops: unknown[]) {
  const next = `${abs}.next`;
  await invoke("qa_word_ops", { from: abs, to: next, ops });
  await outside("move", next, abs);
}

export const list = (folder: string) => invoke<string[]>("qa_list", { path: folder });

/** The file has exactly these bytes. */
export async function unchanged(s: StepContext, abs: string, before: Uint8Array, what: string) {
  s.check(sameBytes(await fileBytes(abs), before), `${what} has the same bytes as before`);
}

export async function sound(s: StepContext, abs: string) {
  const { problems } = await officeVerify(abs);
  s.check(problems.length === 0, `the file is sound${problems.length ? `: ${problems.join("; ")}` : ""}`);
}

/** The line under the tabs. */
export const line = () => byTestId("studio-notice")?.querySelector("span")?.textContent ?? "";
/** The notice over the grid. */
export const note = () => gridNotice()?.textContent?.trim() ?? "";

/** The bar under the grid with a text that is not saved. */
export const keptBar = () => byTestId("canvas-kept");

/**
 * The text of a save that failed waits in the bar, which names its cell: Enter had moved on, so no
 * cell opens by itself and the selection stays below. The bar's button opens the cell with the text.
 */
export async function backInCell(s: StepContext, row: number, col: number, text: string) {
  const bar = await waitFor(keptBar, "the bar with the text", 5000);
  const says = byTestId("canvas-kept-text")?.textContent ?? "";
  s.check(says.includes(a1(row, col)) && says.includes(text), `the bar says: ${says}`);
  s.check(!input() && bar.dataset.open === "false", "no cell opened by itself");
  const at = grid().active.value;
  s.check(at.row === row + 1 && at.col === col, `${a1(at.row, at.col)} is selected`);
  click(await testId("canvas-kept-back", bar, 5000));
  const cell = await waitFor(input, "the text to come back", 5000);
  s.check(cell.value === text, `the open cell holds "${cell.value}"`);
  const { x, y } = cellPoint(row, col);
  const r = cell.getBoundingClientRect();
  s.check(r.left <= x && x <= r.right && r.top <= y && y <= r.bottom, `it is open at ${a1(row, col)}`);
}

/** The app ends now. Goes on only when it did not. */
export async function theEnd(): Promise<never> {
  await sleep(30_000);
  throw new Error("the app is still running");
}
