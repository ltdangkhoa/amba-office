import { invoke } from "@tauri-apps/api/core";
import { byTestId, press, waitFor } from "amba-office-qa/dom";
import { fileBytes, fileExists, openFromTree, projectWith } from "amba-office-qa/files";
import type { StepContext } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { wordings } from "../host";
import { backInCell, enter, input, keptBar, line, list, note, onDisk, outside, showsText, sound, type, unchanged, written } from "../steps";

const FILE = "desk/book.xlsx";

const scenario: Scenario = {
  ref: "write-failure",
  title: "A change that cannot be saved",
  async run(h) {
    const p = await projectWith(h, "failure", [
      ["grid-xlsx", FILE],
      ["grid-xlsx", "gone/book.xlsx"],
      ["grid-xlsx", "moved/book.xlsx"],
    ]);
    const revisions = (rel: string) => invoke<string[]>("qa_revisions", { path: p.abs(rel) });

    /** Types while `fail` holds, checks that nothing was written, then lets Enter save it. */
    async function refused(s: StepContext, row: number, text: string, fail: (on: boolean) => Promise<unknown>) {
      const before = await fileBytes(p.abs(FILE));
      const names = (await list(p.abs("desk"))).join();
      const kept = await revisions(FILE);
      s.must(kept.length > 0, `${kept.length} files of undo copies before`);
      await fail(true);
      try {
        await type(row, 0, text);
        await backInCell(s, row, 0, text);
        s.check(note() !== "", `the notice says: ${note()}`);
        const state = byTestId("studio-state")?.textContent ?? "";
        s.check(wordings("not_saved").some((w) => state.includes(w)), `the window says: ${state}`);
        await unchanged(s, p.abs(FILE), before, "the file");
        const now = (await list(p.abs("desk"))).join();
        s.check(now === names, `no temporary file: ${now}`);
        s.check((await revisions(FILE)).join() === kept.join(), "no undo copy is left of it");
        await s.shot("refused");
      } finally {
        await fail(false);
      }
      enter();
      await written();
      await showsText(row, 0, text);
      s.check(!keptBar(), "the bar is gone");
      const at = await onDisk(p, FILE);
      s.check(at(`A${row + 1}`) === text, `A${row + 1} in the file after Enter: ${at(`A${row + 1}`)}`);
      await sound(s, p.abs(FILE));
    }

    await openFromTree(FILE);
    await type(0, 0, "first");

    await h.step("failure-1", "A folder that takes no files", "Type while the folder is protected: a notice, the old file, no temporary file, and the text in the bar under the grid, whose button leads back to its cell. Enter saves it once the folder is free.", (s) =>
      refused(s, 1, "second", (locked) => invoke("qa_lock_folder", { path: p.abs("desk"), locked })),
    );

    await h.step("failure-2", "A file somebody else is working on", "Type while the file is held: the text waits in the bar, whose button leads back to its cell, and Enter saves it once the file is free.", (s) =>
      refused(s, 2, "third", (busy) => invoke("qa_hold", { path: p.abs(FILE), busy })),
    );

    /** Types into a file that is no longer at its name. */
    async function nowhere(s: StepContext, rel: string, leave: () => Promise<unknown>) {
      const folder = p.abs(rel.split("/")[0]!);
      await openFromTree(rel);
      await showsText(0, 0, "R1A");
      await leave();
      const names = (await list(folder)).join();
      const kept = (await revisions(rel)).join();
      await type(0, 0, "nowhere");
      await backInCell(s, 0, 0, "nowhere");
      s.check(note() !== "", `the notice says: ${note()}`);
      await waitFor(() => wordings("file_gone").some((w) => line() === w.replace("{name}", "book.xlsx")), "the line about the missing file");
      s.check(!(await fileExists(p.abs(rel))), "nothing is at the old name");
      const now = (await list(folder)).join();
      s.check(now === names, `the folder holds the same: ${now || "nothing"}`);
      s.check((await revisions(rel)).join() === kept, "no undo copy is left of it");
      await s.shot("gone");
      press("Escape", {}, input()!);
      await waitFor(() => !input() && !keptBar(), "the text to be dropped");
    }

    await h.step("failure-3", "A deleted file", "Delete the open file and type: a notice, the text in the bar, and no new file under its name.", async (s) => {
      await nowhere(s, "gone/book.xlsx", () => outside("remove", p.abs("gone/book.xlsx")));
    });

    await h.step("failure-4", "A renamed file", "Rename the open file and type: a notice, nothing under the old name, and the renamed file stays as it was.", async (s) => {
      const before = await fileBytes(p.abs("moved/book.xlsx"));
      await nowhere(s, "moved/book.xlsx", () => outside("move", p.abs("moved/book.xlsx"), p.abs("moved/renamed.xlsx")));
      await unchanged(s, p.abs("moved/renamed.xlsx"), before, "the renamed file");
    });
  },
};
export default scenario;
