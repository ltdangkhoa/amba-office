/**
 * Fast scrolling while the file changes under the grid (a long synthetic sheet, 20,000 rows). The
 * cells are asked for with the version of the layout: the grid must never stay blank, never show a
 * notice, and end on what the file has.
 */
import { byTestId, frames, press, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { a1, clickCell, displayed, grid, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";
import type { OtherCellWriter } from "./x-keep-cell";

const FILE = "perf/Long changed.xlsx";
const STOPS = 24;
/** A cell on screen has its content within this, however often the file changes. */
const CELLS_MS = 5000;
/** The label column: the other writer and the typed value go there. */
const THEIR_COL = 1;

/** `language`: the one the grid shows numbers in. */
export const sheetScrollChanged = (other: Pick<OtherCellWriter, "setCell">, notice: () => HTMLElement | null, language: () => string): Scenario => ({
  ref: "x-scroll-changed",
  title: "Fast scrolling while the file changes",
  async run(h: Harness) {
    const p = await projectWith(h, "Sheet scroll changed QA", [["perf-long-xlsx", FILE]]);
    await openFromTree(FILE);
    await waitFor(() => grid().geometry.value && grid().cellAt?.(1, 0), "the first rows", 60_000);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Dữ liệu" };
    const last = grid().geometry.value!.lastRow;
    const go = async (row: number) => {
      grid().scrollTo!(0, grid().geometry.value!.rows.offset(row));
      await frames(2);
    };
    const stop = (i: number) => (i * 1913) % (last - 60);
    const seen = (row: number) => grid().cellAt?.(row, 0)?.cell.text ?? null;

    /** Scrolls through the sheet; answers the longest wait for the cells on screen. */
    async function scroll(s: StepContext) {
      let longest = 0;
      for (let i = 1; i <= STOPS; i++) {
        const t0 = performance.now();
        await go(stop(i));
        await waitFor(() => seen(stop(i) + 1), `cells at row ${stop(i) + 2}`, CELLS_MS);
        longest = Math.max(longest, performance.now() - t0);
      }
      s.note(`longest wait for cells: ${longest.toFixed(0)} ms`);
      s.check(!notice() && !byTestId("canvas-kept", viewerRoot() as HTMLElement), "no notice and no bar");
    }

    const shown = (row: number, col: number) => grid().cellAt?.(row, col)?.cell.text ?? "";

    /** The rows on screen read as the file has them; `theirs`: what the other writer put into one of them. */
    async function same(s: StepContext, row: number, theirs?: string) {
      await go(row);
      await waitFor(() => seen(row + 1), "the cells on screen", CELLS_MS);
      const file = await displayed(f, row + 2, 0, 10, 4, language());
      const wrong = [...file.values()].filter((c) => shown(c.row, c.col) !== c.text);
      s.check(file.size === 40 && !wrong.length, `${file.size} cells as in the file${wrong.length ? `, not ${wrong.map((c) => `${a1(c.row, c.col)} "${shown(c.row, c.col)}" for "${c.text}"`).join(", ")}` : ""}`);
      const at = a1(row + 2, THEIR_COL);
      if (theirs !== undefined) s.check(file.get(at)?.text === theirs, `${at}, which was changed, is among them: "${file.get(at)?.text}"`);
    }

    await h.step("sc-1", "Another writer changes the file all the time", "The sheet is scrolled while the file is written again and again. Cells are there at every stop, without a notice; when it is quiet, they are those of the file. Then one cell that is on screen is changed: its new text shows.", async (s) => {
      let on = true;
      let base = version()!;
      let writes = 0;
      const theirs = new Map<number, string>();
      const writer = (async () => {
        while (on) {
          const i = (writes % STOPS) + 1;
          const r = (await other.setCell(f, stop(i) + 2, THEIR_COL, `theirs ${writes}`, base)) as { fileVersion: string };
          theirs.set(i, `theirs ${writes}`);
          base = r.fileVersion;
          writes++;
          await sleep(100);
        }
      })();
      try {
        await scroll(s);
      } finally {
        on = false;
        await writer;
      }
      s.note(`${writes} writes of the other writer`);
      s.check(writes > 1, "the file changed meanwhile");
      await waitFor(() => version() === base, "the last version on screen", 30_000);
      await sleep(500);
      for (const i of [1, 2, 3]) await same(s, stop(i), theirs.get(i));
      // A cell whose old text was on screen: cells kept from that version would be found here.
      const old = shown(stop(3) + 2, THEIR_COL);
      await other.setCell(f, stop(3) + 2, THEIR_COL, "theirs at last", base);
      await settle(base, "the last change");
      s.check(old !== "" && old !== "theirs at last", `${a1(stop(3) + 2, THEIR_COL)} showed "${old}" before`);
      await same(s, stop(3), "theirs at last");
      await s.shot("scroll-changed");
    });

    await h.step("sc-2", "The own save runs while the sheet is scrolled", "A value is typed and entered, and the sheet scrolled at once. Cells are there at every stop, and the value is in the file.", async (s) => {
      await go(0);
      await clickCell(3, THEIR_COL);
      const before = version();
      press("4", {}, grid().el);
      const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      press("Enter", {}, ed);
      await scroll(s);
      await waitFor(() => version() !== before, "the written version on screen", 30_000);
      const cell = (await displayed(f, 3, THEIR_COL, 1, 1)).get(a1(3, THEIR_COL))?.text ?? "";
      s.check(cell.startsWith("4"), `${a1(3, THEIR_COL)} in the file: "${cell}"`);
      await same(s, stop(4));
    });
  },
});
