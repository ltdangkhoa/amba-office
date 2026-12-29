/**
 * Typing over a cell, against the real app, on synthetic books:
 * - the old text of the cell being typed in is not painted: where it ran over the cells beside it,
 *   they look as they do when it is not there (`bctc-xlsx`);
 * - a sheet of styled blanks to XEY (`filter-blanks-wide`: its XML is past the 256 MB an edit
 *   reads whole) is edited like any other: a number, a text and a blank cell are written within a
 *   time budget, the formats out to the last column stay, and ⌘Z brings the file back.
 */
import { byTestId, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { a1, clickCell, displayed, engineFormat, grid, gridKey, nextVersion, typeAtFocus, version, zoomOf, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const SMALL = "desk/BCTC.xlsx";
const SHEET = "CĐKT";
const WIDE = "desk/Kho-rong.xlsx";
const WIDE_SHEET = "Kho";
/** Most a write of the wide sheet may take until the grid shows it. */
const WRITE_BUDGET_MS = 12_000;
const LONG = "a long text that runs over the empty cells beside it";

/** The pixels the grid shows in cells (row, c0)…(row, c1), without their edges. */
function pixels(row: number, c0: number, c1: number): Uint8ClampedArray {
  const g = grid();
  const canvas = g.el.querySelector("canvas") ?? g.el.parentElement!.querySelector("canvas")!;
  const [b] = g.geometry.value!.boxes({ firstRow: row, lastRow: row, firstCol: c0, lastCol: c1 }, g.view.value);
  const k = (window.devicePixelRatio || 1) * zoomOf(g);
  return canvas.getContext("2d")!.getImageData(Math.round((b.left + 3) * k), Math.round((b.top + 3) * k), Math.round((b.width - 6) * k), Math.round((b.height - 6) * k)).data;
}

const same = (a: Uint8ClampedArray, b: Uint8ClampedArray) => a.length === b.length && a.every((x, i) => x === b[i]);

/** Types over a cell and leaves it with Enter; how long until the grid is on the written file. */
async function typeOver(s: StepContext, row: number, col: number, text: string): Promise<number> {
  await clickCell(row, col);
  const before = version();
  await typeAtFocus(text);
  const t0 = performance.now();
  press("Enter", {}, byTestId("canvas-cell-editor")!);
  await nextVersion(before, `${text} to be written in ${a1(row, col)}`, 120_000);
  const ms = Math.round(performance.now() - t0);
  s.note(`${a1(row, col)} was written in ${ms} ms`);
  return ms;
}

const scenario: Scenario = {
  ref: "x-edit-wide",
  title: "Typing over a cell: the old text is gone at once; a sheet formatted out to XEY is written",
  async run(h: Harness) {
    const p = await projectWith(h, "Edit wide QA", [
      ["bctc-xlsx", SMALL],
      ["filter-blanks-wide", WIDE],
    ]);

    const on = (path: string, sheet: string): SheetFile => ({ projectId: p.project.id, path, sheet });

    await h.step("x-edit-wide-1", "Type over a long text", "Write a long text in F3, so that it runs over G3 and H3. Type a short one over it: while typing, G3 and H3 are empty. Esc shows the long text again. With Enter it is gone at once.", async (s) => {
      await openFromTree(SMALL);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await sleep(300);
      const empty = pixels(2, 6, 7);
      await typeOver(s, 2, 5, LONG);
      await clickCell(5, 1);
      await sleep(300);
      const full = pixels(2, 6, 7);
      s.must(!same(empty, full), "the long text runs over G3 and H3");
      await clickCell(2, 5);
      const ed = await typeAtFocus("x");
      await frames(3);
      s.check(ed.value === "x", "the editor holds the new text only");
      s.check(same(pixels(2, 6, 7), empty), "nothing of the old text shows beside the editor");
      await s.shot("typing-over");
      press("Escape", {}, ed);
      await clickCell(5, 1);
      await sleep(200);
      s.check(same(pixels(2, 6, 7), full), "after Esc the long text is there again");
      s.check((await displayed(on(SMALL, SHEET), 2, 5, 1, 1)).get("F3")?.text === LONG, "the file still holds it");
      await clickCell(2, 5);
      const before = version();
      press("Enter", {}, await typeAtFocus("x"));
      await clickCell(5, 1);
      await frames(3);
      s.check(same(pixels(2, 6, 7), empty), `the old text is gone right after Enter${version() === before ? ", before the file is written" : ""}`);
      await nextVersion(before, "x to be written in F3", 20_000).catch(() => version());
    });

    await h.step("x-edit-wide-2", "Edit a sheet whose XML is past 256 MB", `Open Kho-rong.xlsx (900 rows formatted out to XEY). Type over B4, C4 and A5: each is written within ${WRITE_BUDGET_MS / 1000} s, the sheet keeps its formats. ⌘Z three times gives the file its first bytes.`, async (s) => {
      await openFromTree(WIDE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 120_000);
      await sleep(500);
      const first = await fileBytes(p.abs(WIDE));
      const cells: [number, number, string][] = [[3, 1, "1234"], [3, 2, "chữ mới"], [4, 0, "MH-X"]];
      for (const [row, col, text] of cells) {
        const ms = await typeOver(s, row, col, text);
        s.check(ms <= WRITE_BUDGET_MS, `${a1(row, col)} in ${ms} ms, within ${WRITE_BUDGET_MS} ms`);
      }
      await sleep(300);
      await s.shot("written");
      const xml = (await zipPart(p.abs(WIDE), "xl/sharedStrings.xml")) ?? "";
      s.check(xml.includes("chữ mới") && xml.includes("MH-X"), "the texts are in the file");
      const shown = await displayed(on(WIDE, WIDE_SHEET), 3, 0, 2, 3);
      s.check(["B4", "C4", "A5"].map((a) => shown.get(a)?.text).join("|") === "1234|chữ mới|MH-X", "the grid's texts are the typed ones");
      const formats = await Promise.all([[3, 60], [3, 16_378], [899, 16_378]].map(([row, col]) => engineFormat(on(WIDE, WIDE_SHEET), row, col)));
      s.check(formats.every((f) => f.italic), "blank cells of an edited row and of others keep their format, out to XEY");
      for (let i = 0; i < cells.length; i++) {
        const v = version();
        await gridKey("z", { meta: true });
        await nextVersion(v, "an undo", 120_000);
      }
      s.check(sameBytes(await fileBytes(p.abs(WIDE)), first), "⌘Z three times: the first bytes again");
    });
  },
};

export default scenario;
