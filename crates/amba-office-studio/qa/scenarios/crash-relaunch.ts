import { invoke } from "@tauri-apps/api/core";
import { fileBytes, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import { gridKey } from "amba-office-qa/grid";
import { allowRelaunch } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { edits, enter, list, onDisk, outside, shown, showsText, sound, theEnd, type, typeOpen, unchanged, written } from "../steps";

const FILE = "desk/book.xlsx";
/** The file as it was right before the crash. */
const BEFORE = "before/book.xlsx";

const scenario: Scenario = {
  ref: "crash-relaunch",
  title: "The app ends in the middle of a save",
  async run(h) {
    if (h.config.phase !== 2) {
      const p = await projectWith(h, "crash", [
        ["grid-xlsx", FILE],
        ["grid-xlsx", BEFORE],
      ]);
      await openFromTree(FILE);
      const ok = await h.step("crash-1", "A change is saved", "Type into A1: the value is in the file.", async (s) => {
        await type(0, 0, "saved");
        s.check((await onDisk(p, FILE))("A1") === "saved", "A1 is in the file");
        await outside("copy", p.abs(FILE), p.abs(BEFORE));
      });
      if (!ok) return;
      await typeOpen(1, 0, "lost");
      await allowRelaunch(h);
      await invoke("qa_crash_next_write");
      enter();
      await theEnd();
    }

    const p = await projectWith(h, "crash", []);
    const before = await fileBytes(p.abs(BEFORE));

    await h.step("crash-2", "The file is whole", "The app ended after the undo copy was kept and before the file was replaced. Start it again: the file is the old one, sound, and opens.", async (s) => {
      s.note(`the folder after the crash: ${(await list(p.abs("desk"))).join(", ")}`);
      await unchanged(s, p.abs(FILE), before, "the file");
      await sound(s, p.abs(FILE));
      await openFromTree(FILE);
      await showsText(0, 0, "saved");
      s.check(shown(1, 0) === "R2A", `A2 shows ${shown(1, 0)}`);
    });

    await h.step("crash-3", "The next change and undo", "With a temporary file left over in the folder, type into A2 and undo it: both work, and the left-over is no trouble.", async (s) => {
      if (!(await list(p.abs("desk"))).some((name) => name.endsWith(".tmp"))) {
        s.note("the crash left no temporary file; one is put there");
        await outside("copy", p.abs(BEFORE), p.abs("desk/.book.xlsx.amba-00000000-0000-4000-8000-000000000000.tmp"));
      }
      await type(1, 0, "again");
      await showsText(1, 0, "again");
      s.must(!sameBytes(await fileBytes(p.abs(FILE)), before), "the file has changed");
      s.check((await onDisk(p, FILE))("A2") === "again", "A2 is in the file");
      await sound(s, p.abs(FILE));
      s.check(edits().undo === 1, `${edits().undo} step to undo`);
      await gridKey("z", { meta: true });
      await showsText(1, 0, "R2A");
      await written();
      await unchanged(s, p.abs(FILE), before, "the file after undo");
      s.note(`the folder at the end: ${(await list(p.abs("desk"))).join(", ")}`);
    });
  },
};
export default scenario;
