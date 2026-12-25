/**
 * Long lists of a validated cell, in a small file and in one of 200,000 rows: how long the list
 * takes to open and a typed value to be checked, also right after a save, and a window that is
 * closed while the studio asks about a value.
 */
import { invoke } from "@tauri-apps/api/core";
import { answerDialog, shownDialog, waitDialog } from "amba-office-qa/dialog";
import { frames, press, sleep, waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith } from "amba-office-qa/files";
import { clickCell, grid, viewerRoot } from "amba-office-qa/grid";
import type { StepContext } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { enter, input, shown, showsText, sound, unchanged, written } from "../steps";

const SMALL = "desk/ListLong.xlsx";
const LARGE = "big/Lists-200k.xlsx";
const OPENS = 7;

const root = () => viewerRoot() as HTMLElement;
const part = (id: string) => root().querySelector<HTMLElement>(`[data-testid="canvas-validation-${id}"]`);
const drawn = () => root().querySelectorAll('[data-testid="canvas-validation-item"]').length;
const median = (all: number[]) => [...all].sort((a, b) => a - b)[Math.floor(all.length / 2)];

/** Opens the list of a cell some times: the median time until it is painted, in ms. */
async function opens(s: StepContext, row: number, col: number, what: string) {
  await clickCell(row, col);
  await waitFor(() => part("btn"), "the button of the cell", 60_000);
  const took: number[] = [];
  let rows = 0;
  for (let i = 0; i < OPENS; i++) {
    const start = performance.now();
    press("ArrowDown", { alt: true }, grid().el);
    // The list is an element after one frame and on the screen after the next.
    await frames(2);
    took.push(performance.now() - start);
    s.must(!!part("list"), "the list is open two frames after the key");
    rows = drawn();
    press("Escape", {}, grid().el);
    await waitFor(() => !part("list"), "the list to close");
  }
  s.check(rows > 0 && rows < 40, `${rows} rows are drawn`);
  s.note(`${what}: opened and painted in ${median(took).toFixed(1)} ms (median of ${OPENS}, two frames at least; longest ${Math.max(...took).toFixed(1)} ms)`);
}

/** Types into a cell that may be empty, and leaves it open. */
async function typeOver(row: number, col: number, text: string) {
  await clickCell(row, col);
  press(text[0], {}, grid().el);
  const cell = await waitFor(input, "the open cell");
  cell.value = text;
  cell.dispatchEvent(new Event("input", { bubbles: true }));
  await frames(1);
}

/** Types a value that is in no list and answers the alert; the time from Enter to the alert, in ms. */
async function refused(s: StepContext, row: number, col: number) {
  await typeOver(row, col, "NO-SUCH-CODE");
  const start = performance.now();
  enter();
  const alert = await waitDialog("the alert", 60_000);
  const took = performance.now() - start;
  s.check(alert.kind === "alert" && alert.text.includes("Not a code"), `the alert says: "${alert.text.trim()}"`);
  await answerDialog("confirm");
  s.check(input()?.value === "NO-SUCH-CODE", "OK goes back to the text");
  press("Escape", {}, input()!);
  await waitFor(() => !input(), "the cell to close");
  return took;
}

/** The check of a value in a file at rest, and as soon as a save has ended. */
async function checks(s: StepContext, col: number, listed: string, abs: string) {
  const rest = await refused(s, 1, col);
  await typeOver(1, col, listed);
  const start = performance.now();
  enter();
  await waitFor(() => !input(), "the cell to close", 60_000);
  await written(120_000);
  const saved = performance.now() - start;
  const after = await refused(s, 1, col);
  s.check(shown(1, col) === listed, `the cell keeps "${shown(1, col)}"`);
  await sound(s, abs);
  s.note(`Enter to the alert: ${rest.toFixed(0)} ms at rest, ${after.toFixed(0)} ms right after a save (which took ${saved.toFixed(0)} ms)`);
}

const scenario: Scenario = {
  ref: "long-lists",
  title: "Long lists of a validated cell",
  async run(h) {
    const p = await projectWith(h, "long-lists", [
      ["parity-list-long-xlsx", SMALL],
      ["big-lists-xlsx", LARGE, ["lists-4", "lists-5"]],
    ]);
    await openFromTree(SMALL);

    await h.step("lists-1", "10,500 values in a small file", "Open the list of B2, which offers 10,000 of them, several times: only the rows in view are drawn.", (s) => opens(s, 1, 1, "10,500 codes, 10,000 offered"));

    await h.step("lists-2", "Checks in a small file", "Type a value that is not in the list, before and right after a save: the alert comes both times.", (s) => checks(s, 1, "SKU-10400", p.abs(SMALL)));

    await h.step("lists-3", "The window closes during a question", "Type a value the warning rule of C2 asks about, and close the window while the question is open: it stays. No goes back to the text, and nothing was written.", async (s) => {
      const before = await fileBytes(p.abs(SMALL));
      await typeOver(1, 2, "NO-SUCH-CODE");
      enter();
      await waitDialog("the question");
      await invoke("qa_close_window", { relaunch: false });
      // Longer than the app waits for a page that says nothing.
      await sleep(5000);
      s.check(!!shownDialog(), "the window and the question are still there");
      await s.shot();
      await answerDialog("no");
      s.check(input()?.value === "NO-SUCH-CODE", `No goes back to "${input()?.value}"`);
      await unchanged(s, p.abs(SMALL), before, "the file");
      press("Escape", {}, input()!);
      await waitFor(() => !input(), "the cell to close");
    });

    await h.step("lists-4", "Lists in a file of 200,000 rows", "Open the large file, then the lists of K2 (1,000 values) and J2 (10,500 values).", async (s) => {
      await openFromTree(LARGE);
      await waitFor(() => shown(1, 0) !== "", "the large sheet", 60_000);
      s.note(`the file has ${((await fileBytes(p.abs(LARGE))).length / 1e6).toFixed(1)} MB`);
      await opens(s, 1, 10, "1,000 values");
      await opens(s, 1, 9, "10,500 values, 10,000 offered");
    });

    await h.step("lists-5", "Checks in the large file", "The checks of step 2 in J2.", async (s) => {
      await showsText(0, 1, "Mã KH");
      await checks(s, 9, "KH-00007", p.abs(LARGE));
    });
  },
};
export default scenario;
