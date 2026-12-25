/** Sorting and filtering: undone to the same bytes, never over another program's change, and not lost by closing. */
import { menuItem } from "amba-office-qa/cellMenu";
import { click, frames, testId, waitFor } from "amba-office-qa/dom";
import { closeFile, fileBytes, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import { cellPoint, clickCell, grid, gridKey, pickControl, pressControl, version, viewerRoot } from "amba-office-qa/grid";
import type { StepContext } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { sheetT } from "../../src/i18n";
import { edits, list, note, outside, shown, showsText, sound, type, unchanged, written } from "../steps";

const FILE = "desk/book.xlsx";
const STALE = "desk/stale.xlsx";
const OTHER = "desk/other.xlsx";
/** A long sheet: its write takes longer than the click that closes its tab. */
const LONG = "desk/long.xlsx";

const part = (id: string) => testId(id, viewerRoot() ?? document, 5000);

async function menuOn(row: number, col: number, id: string) {
  await clickCell(row, col);
  const { x, y } = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
  click(await menuItem(id));
}

/** Sorts by column B, largest first, with the dialog. The first row is not a header. */
async function sortWithDialog(s: StepContext) {
  await menuOn(2, 1, "sort-custom");
  const order = (await part("canvas-sort-order")) as HTMLSelectElement;
  order.selectedIndex = 1;
  order.dispatchEvent(new Event("change", { bubbles: true }));
  const header = (await part("canvas-sort-header")) as HTMLInputElement;
  if (header.checked) click(header);
  await frames(2);
  await s.shot("dialog");
  click(await part("canvas-sort-ok"));
}

/** Opens the list of column A. */
async function openList() {
  const button = await waitFor(() => viewerRoot()?.querySelector<HTMLElement>('[data-testid="canvas-filter-btn"][data-col="0"]'), "the filter button of column A", 8000);
  click(button);
  return part("canvas-filter-popover");
}

/** Hides the rows with "R2A". */
async function hideOne() {
  const box = await openList();
  const item = await waitFor(() => [...box.querySelectorAll<HTMLElement>('[data-testid="canvas-filter-item"]')].find((e) => e.textContent?.trim() === "R2A"), "R2A in the list", 8000);
  click(item);
  await frames(2);
  click(await part("canvas-filter-ok"));
}

/**
 * Every kind of write of this scenario, in an order in which each one can follow the last. The
 * columns hold their rows in the same order, so a sort must turn round what the one before it did.
 */
const WRITES: [what: string, act: (s: StepContext) => Promise<unknown>][] = [
  ["a sort with the bar", async () => (await clickCell(2, 0), pickControl("sort", "asc"))],
  ["a sort with the dialog", sortWithDialog],
  ["a sort with the menu", () => menuOn(2, 2, "sort-asc")],
  ["the filter turned on", async () => (await clickCell(2, 0), pressControl("filter"))],
  ["a hidden value", hideOne],
  ["a sort of the filter's rows", async () => (await openList(), click(await part("canvas-filter-sort-desc")))],
  ["a cleared column", async () => (await openList(), click(await part("canvas-filter-clear")))],
  ["the filter turned off", () => menuOn(2, 0, "filter-toggle")],
];

const scenario: Scenario = {
  ref: "sort-filter",
  title: "Sorting and filtering, undone, refused and saved while the file closes",
  async run(h) {
    const p = await projectWith(h, "sort-filter", [
      ["grid-xlsx", FILE],
      ["grid-xlsx", STALE],
      ["grid-xlsx", OTHER],
      ["perf-long-xlsx", LONG],
    ]);

    await h.step("sort-filter-1", "Every change is one step back", "Sort with the bar, the dialog and the menu; turn the filter on, hide a value, sort in its list, clear it, turn it off: each is one step. Then undo them all: after each ⌘Z the file has the bytes it had before that change.", async (s) => {
      const abs = p.abs(FILE);
      await openFromTree(FILE);
      await showsText(0, 0, "R1A");
      const states = [await fileBytes(abs)];
      for (const [i, [what, act]] of WRITES.entries()) {
        await act(s);
        await waitFor(() => edits().undo === i + 1, `${what} to be one step`);
        await written();
        states.push(await fileBytes(abs));
        s.check(!sameBytes(states[i + 1], states[i]), `${what} is in the file`);
        await sound(s, abs);
        if (what === "a hidden value") await s.shot("hidden");
      }
      for (let i = WRITES.length - 1; i >= 0; i--) {
        await gridKey("z", { meta: true });
        await waitFor(() => edits().undo === i, "the undo to end");
        await written();
        await unchanged(s, abs, states[i], `without ${WRITES[i][0]} the file`);
      }
      await showsText(0, 0, "R1A");
    });

    await h.step("sort-filter-2", "Not over another program's change", "Another program rewrites the file; sort at once: nothing is written and a notice says why. The grid then shows the new values, and the same sort is written.", async (s) => {
      const abs = p.abs(STALE);
      await openFromTree(OTHER);
      await type(0, 0, "outside");
      const theirs = await fileBytes(p.abs(OTHER));
      await openFromTree(STALE);
      await showsText(0, 0, "R1A");
      await clickCell(2, 0);
      const old = version();
      await outside("copy", p.abs(OTHER), abs);
      s.must(version() === old, "the page still has the old version");
      await pickControl("sort", "desc");
      await waitFor(() => note() !== "", "a notice", 5000);
      s.note(`the notice says: ${note()}`);
      await written();
      await unchanged(s, abs, theirs, "the other program's file");
      s.check(edits().undo === 0, `${edits().undo} steps to undo`);
      await showsText(0, 0, "outside");
      await clickCell(2, 0);
      await pickControl("sort", "desc");
      await waitFor(() => edits().undo === 1, "the sort to be a step");
      await written();
      s.check(!sameBytes(await fileBytes(abs), theirs), "the sort is in the file");
      await sound(s, abs);
    });

    await h.step("sort-filter-3", "A tab closed at once keeps the sort", "Sort a long sheet by its first column, largest first, and close its tab as soon as the sort is chosen. Open the file again: 19999 is in A2.", async (s) => {
      const abs = p.abs(LONG);
      await openFromTree(LONG);
      await showsText(1, 0, "1", 30_000);
      await clickCell(1, 0);
      await pickControl("sort", "desc");
      s.note(`the sort was ${edits().undo ? "written" : "still on its way"} when the tab was closed`);
      await closeFile(LONG);
      await sound(s, abs);
      const names = (await list(p.abs("desk"))).join();
      s.check(names === "book.xlsx,long.xlsx,other.xlsx,stale.xlsx", `the folder holds: ${names}`);
      await openFromTree(LONG);
      await showsText(1, 0, "19999", 30_000);
      s.check(shown(0, 0) === "Cột 1", `the header is ${shown(0, 0)}`);
    });

    await h.step("sort-filter-4", "The same sort twice", "Sort by column A, largest first, twice. The second time a notice says that the rows are already in this order: the file keeps its bytes and there is no step more. One ⌘Z takes back the first sort.", async (s) => {
      const abs = p.abs(FILE);
      await openFromTree(FILE);
      await showsText(0, 0, "R1A");
      const before = await fileBytes(abs);
      const steps = edits().undo;
      const sort = async () => (await clickCell(2, 0), pickControl("sort", "desc"));
      await sort();
      await waitFor(() => edits().undo === steps + 1, "the sort to be a step");
      await written();
      const sorted = await fileBytes(abs);
      s.check(!sameBytes(sorted, before), "the first sort is in the file");
      const first = version();
      await sort();
      await waitFor(() => note() === sheetT("canvas_sort_in_order"), "the notice", 5000);
      await s.shot("in-order");
      await written();
      s.check(version() === first, "the version is the one of the first sort");
      s.check(edits().undo === steps + 1, `${edits().undo - steps} step to undo`);
      await unchanged(s, abs, sorted, "the file");
      await gridKey("z", { meta: true });
      await waitFor(() => edits().undo === steps, "the undo to end");
      await written();
      await unchanged(s, abs, before, "without the sort the file");
    });
  },
};
export default scenario;
