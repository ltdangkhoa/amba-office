/**
 * An open cell when its tab is closed, without Enter, on a synthetic workbook:
 *
 * - the tab is closed right after typing, and again while a slow write of the cell before is on its
 *   way; the file opened again at once shows every text;
 * - Escape before closing drops the text.
 */
import { press, sleep, testId, waitFor } from "../dom";
import { closeFile, openFromTree, projectWith } from "../files";
import { a1, clickCell, displayed, grid, version, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/BCTC.xlsx";
const SHEET = "CĐKT";
const COL_F = 5;

async function open() {
  await openFromTree(FILE);
  await testId("canvas-sheet-viewer", document, 20_000);
  await waitFor(() => version(), "the sheet layout", 20_000);
  await sleep(300);
}

/** Types `text` into a cell and leaves the editor open. */
async function typeOpen(row: number, text: string): Promise<HTMLTextAreaElement> {
  await clickCell(row, COL_F);
  press(text.charAt(0), {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(50);
  return ed;
}

/** Holds the next cell write for `ms` before it reaches the host; `sent` tells when it was asked for. */
function slowNextWrite(ms: number) {
  const orig = window.fetch;
  const hold = { sent: false, off: () => void (window.fetch = orig) };
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (!hold.sent && /edit_cells(?:[/?#]|$)/.test(url)) {
      hold.sent = true;
      await sleep(ms);
    }
    return orig.call(window, input, init);
  };
  return hold;
}

/** `lostNotice`: what the app says on the screen about a text that was not saved. */
export const sheetClose = (lostNotice: () => Element | null): Scenario => ({
  ref: "x-sheet-close",
  title: "An open cell is written when its tab closes",
  async run(h: Harness) {
    const p = await projectWith(h, "Sheet close QA", [["bctc-xlsx", FILE]]);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    /** What the file has in F of `row`. */
    const has = async (row: number) => (await displayed(f, row, COL_F, 1, 1)).get(a1(row, COL_F))?.text ?? "";

    const ok = await h.step("xc-close", "Close the tab with an open cell", "F2 is typed without Enter and the tab is closed: the file opened again shows the text, and no notice says it was lost.", async (s) => {
      await open();
      await typeOpen(1, "gõ dở");
      await closeFile(FILE);
      await open();
      s.check((await has(1)) === "gõ dở", `F2 in the file: "${await has(1)}"`);
      const shown = await waitFor(() => grid().cellAt?.(1, COL_F)?.cell.text, "F2 in the grid", 8000);
      s.check(shown === "gõ dở", `F2 in the grid: "${shown}"`);
      s.check(!lostNotice(), "no notice of text that was not saved");
    });
    if (!ok) {
      for (const id of ["xc-slow", "xc-escape"]) h.skip(id, id, "", "skipped: xc-close failed");
      return;
    }

    await h.step("xc-slow", "Close the tab during a slow write", "F3 is committed and its write is slow; F4 is typed without Enter and the tab is closed: both are in the file opened again at once.", async (s) => {
      const hold = slowNextWrite(1500);
      try {
        press("Enter", {}, await typeOpen(2, "một"));
        await waitFor(() => hold.sent, "the slow write asked for", 5000);
        await typeOpen(3, "hai");
        await closeFile(FILE);
        await open();
        const got = [await has(2), await has(3)];
        s.check(got.join() === "một,hai", `F3 and F4 in the file: ${JSON.stringify(got)}`);
        s.check(!lostNotice(), "no notice of text that was not saved");
      } finally {
        hold.off();
      }
    });

    await h.step("xc-escape", "Escape, then close", "F5 is typed and given up with Escape: the file opened again has nothing there.", async (s) => {
      press("Escape", {}, await typeOpen(4, "bỏ"));
      await closeFile(FILE);
      await open();
      s.check((await has(4)) === "", `F5 in the file: "${await has(4)}"`);
    });
  },
});
