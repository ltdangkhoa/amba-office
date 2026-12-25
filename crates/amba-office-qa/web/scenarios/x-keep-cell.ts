/**
 * A cell's text whose save meets a file that somebody else has just changed (`bctc-xlsx`, sheet
 * `CĐKT`, the empty column F). The second writer goes past the editor while the cell's own write is
 * on its way. After Enter the user has gone on, so the text waits in the bar under the grid and no cell
 * opens by itself; the bar leads back to it; only Enter writes it; a value the other side put there is
 * shown first; a closed file offers the text.
 *
 * After every step the cells are read from the file: nothing is written that was not asked for.
 */
import { byTestId, click, frames, press, sleep, testId, waitFor } from "../dom";
import { closeFile, officeVerify, openFromTree, projectWith } from "../files";
import { a1, clickCell, displayed, grid, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/BCTC giu chu.xlsx";
const SHEET = "CĐKT";
const F = 5;
const STEPS: Array<[id: string, short: string]> = [
  ["xk-1", "Somebody else changes another cell"],
  ["xk-2", "Somebody else changes the same cell"],
  ["xk-3", "Another cell is selected before the save ends"],
  ["xk-4", "Discard keeps the other value"],
  ["xk-6", "Somebody else changes the cell that is being typed in"],
  ["xk-5", "Close with a text that is not saved"],
];

/** A writer other than the editor on screen. */
export interface OtherCellWriter {
  /** Holds the editor's next cell write until `write` has run. `sent`: it was asked for. */
  beforeNext(write: () => Promise<unknown>): { sent: () => boolean; off: () => void };
  /** Writes one cell (0-based) on the version `base`; rejects when nothing was written. */
  setCell(f: SheetFile, row: number, col: number, value: string, base: string): Promise<unknown>;
  /** What the app shows about text a closed file did not get; null when it shows nothing. */
  keptNotice(): HTMLElement | null;
}

export const sheetKeepCell = (other: OtherCellWriter): Scenario => ({
  ref: "x-keep-cell",
  title: "A cell's text stays when somebody else changed the file",
  async run(h: Harness) {
    const p = await projectWith(h, "Sheet keep cell QA", [["bctc-xlsx", FILE]]);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const inFile = async (row: number) => ((await displayed(f, row, F, 1, 1)).get(a1(row, F))?.text ?? "").normalize("NFC");
    const bar = () => byTestId("canvas-kept", viewerRoot() as HTMLElement);
    const barText = () => (bar()?.textContent ?? "").normalize("NFC");
    const editor = () => byTestId("canvas-cell-editor", viewerRoot() as HTMLElement) as HTMLTextAreaElement | null;
    const action = (id: string) => byTestId(`canvas-kept-${id}`, viewerRoot() as HTMLElement)!;

    /** Types `mine` in F of `row` and presses Enter; `theirs` is in F of `at` before that is written. */
    async function typeDuring(row: number, mine: string, at: number, theirs: string, meanwhile?: () => Promise<void>) {
      const base = version()!;
      let go!: () => void;
      const ready = new Promise<void>((r) => (go = r));
      const held = other.beforeNext(async () => {
        await ready;
        await other.setCell(f, at, F, theirs, base);
      });
      try {
        await clickCell(row, F);
        press(mine.charAt(0), {}, grid().el);
        const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
        ed.value = mine;
        ed.dispatchEvent(new Event("input", { bubbles: true }));
        await frames(2);
        press("Enter", {}, ed);
        await waitFor(held.sent, "the cell's write", 5000);
        await meanwhile?.();
        go();
        await settle(base, "the other writer's change");
        await waitFor(bar, "the bar under the grid", 10_000);
      } finally {
        go();
        held.off();
      }
    }

    /** The text waits: nothing opened by itself, and the selection is where Enter put it. */
    function waits(s: StepContext, row: number, mine: string) {
      s.check(!editor() && bar()?.dataset.open === "false", "no cell opened by itself");
      s.check(grid().active.value.row === row + 1 && grid().active.value.col === F, `${a1(row + 1, F)} is selected`);
      s.check(barText().includes(a1(row, F)) && barText().includes(mine), `the bar: ${barText()}`);
    }

    async function back(s: StepContext, mine: string) {
      click(action("back"));
      await waitFor(() => editor()?.value === mine, `"${mine}" back in its cell`, 5000);
      s.check(bar()?.dataset.open === "true", "the bar says that it is not saved");
    }

    async function enter() {
      const prev = version();
      press("Enter", {}, editor()!);
      await settle(prev, "Enter to write the text");
      await waitFor(() => !bar(), "the bar to go", 5000);
    }

    const skipFrom = (n: number, failed: string) => STEPS.slice(n).forEach(([id, short]) => h.skip(id, short, "", `skipped: step ${failed} failed`));

    let ok = await h.step(...STEPS[0], "F2 is typed while somebody else writes F3: the text waits in the bar under the grid, which names F2, and F3 stays selected. The bar's button leads back, Enter writes the text, and F3 is still theirs.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(version, "the sheet layout", 20_000);
      await sleep(300);
      await typeDuring(1, "của tôi", 2, "người khác");
      waits(s, 1, "của tôi");
      await back(s, "của tôi");
      s.check((await inFile(1)) === "", "F2 in the file is still empty");
      await s.shot("keep-cell-bar");
      await enter();
      const [two, three] = [await inFile(1), await inFile(2)];
      s.check(two === "của tôi" && three === "người khác", `F2 "${two}", F3 "${three}"`);
      const v = await officeVerify(p.abs(FILE));
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    });
    if (!ok) return skipFrom(1, "xk-1");

    ok = await h.step(...STEPS[1], "F4 is typed while somebody else writes F4: the text waits in the bar. Back in its cell, the bar shows their value before anything replaces it. Only Enter does.", async (s) => {
      await typeDuring(3, "bản của tôi", 3, "bản của họ");
      waits(s, 3, "bản của tôi");
      await back(s, "bản của tôi");
      await waitFor(() => barText().includes("bản của họ"), "their value in the bar", 5000);
      s.check((await inFile(3)) === "bản của họ", "the file still has their value");
      await s.shot("keep-cell-changed");
      // Enter counts once their value could be read.
      await sleep(1000);
      await enter();
      s.check((await inFile(3)) === "bản của tôi", `F4 after Enter: "${await inFile(3)}"`);
    });
    if (!ok) return skipFrom(2, "xk-2");

    ok = await h.step(...STEPS[2], "F5 is typed and A2 is pressed before the save ends: the selection stays on A2, the bar names F5 with the text, and nothing is written. The bar's button leads back.", async (s) => {
      await typeDuring(4, "gõ rồi đi", 4, "họ sửa", () => clickCell(1, 0));
      s.check(!editor(), "no cell is open");
      s.check(grid().active.value.row === 1 && grid().active.value.col === 0, "A2 is still selected");
      s.check(barText().includes("F5") && barText().includes("gõ rồi đi"), `the bar: ${barText()}`);
      await sleep(1000);
      s.check((await inFile(4)) === "họ sửa", "the file still has their value");
      await s.shot("keep-cell-waiting");
      await back(s, "gõ rồi đi");
      s.check(grid().active.value.row === 4 && grid().active.value.col === F, "F5 is selected");
      // A press on another cell writes nothing either.
      await clickCell(1, 0);
      await sleep(1000);
      s.check(!editor() && barText().includes("gõ rồi đi"), `the text waits again: ${barText()}`);
      s.check((await inFile(4)) === "họ sửa", "the file still has their value after the press");
    });
    if (!ok) return skipFrom(3, "xk-3");

    ok = await h.step(...STEPS[3], "The waiting text is discarded: the bar goes and the file is not written.", async (s) => {
      const before = version();
      click(action("discard"));
      await waitFor(() => !bar(), "the bar to go", 5000);
      await sleep(500);
      s.check(version() === before && (await inFile(4)) === "họ sửa", "the file is as the other writer left it");
    });
    if (!ok) return skipFrom(4, "xk-4");

    ok = await h.step(...STEPS[4], "F7 is typed and left open while somebody else writes F8, then F7: the first change shows nothing, the second shows their value in the bar. Enter then writes the typed text.", async (s) => {
      await clickCell(6, F);
      press("g", {}, grid().el);
      const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      ed.value = "gõ tiếp";
      ed.dispatchEvent(new Event("input", { bubbles: true }));
      const write = async (row: number, text: string) => {
        const base = version()!;
        await other.setCell(f, row, F, text, base);
        await settle(base, `the other writer's ${text}`);
      };
      await write(7, "ô khác");
      s.check(!bar(), `no bar for another cell (${barText()})`);
      await write(6, "họ gõ");
      await waitFor(() => barText().includes("họ gõ"), "their value in the bar", 5000);
      s.check(editor()?.value === "gõ tiếp", "the typed text is still in the cell");
      await s.shot("keep-cell-typing");
      await sleep(1000);
      await enter();
      const [seven, eight] = [await inFile(6), await inFile(7)];
      s.check(seven === "gõ tiếp" && eight === "ô khác", `F7 "${seven}", F8 "${eight}"`);
    });
    if (!ok) return skipFrom(5, "xk-6");

    await h.step(...STEPS[5], "The file is closed while a text is not saved: it is not written, and a notice of the app offers it.", async (s) => {
      s.check(!other.keptNotice(), "no such notice before");
      await typeDuring(5, "chữ lúc đóng", 5, "bản sau cùng");
      waits(s, 5, "chữ lúc đóng");
      await closeFile(FILE);
      const notice = await waitFor(other.keptNotice, "the notice with the text", 10_000);
      s.check((notice.textContent ?? "").normalize("NFC").includes("chữ lúc đóng"), `the notice: ${notice.textContent}`);
      s.check((await inFile(5)) === "bản sau cùng", `F6 in the file: "${await inFile(5)}"`);
      await s.shot("keep-cell-closed");
    });
  },
});
