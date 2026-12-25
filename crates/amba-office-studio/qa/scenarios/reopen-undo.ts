import { press, sleep } from "amba-office-qa/dom";
import { closeFile, fileBytes, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import { grid } from "amba-office-qa/grid";
import type { Scenario } from "amba-office-qa/scenario";
import { edits, onDisk, shown, showsText, type, unchanged, written } from "../steps";

const FILE = "desk/book.xlsx";

/** ⌘Z on the grid, without a pause. */
const undo = () => press("z", { meta: true }, grid().el);

const scenario: Scenario = {
  ref: "reopen-undo",
  title: "Undo, and undo after the file was closed",
  async run(h) {
    const p = await projectWith(h, "reopen", [["grid-xlsx", FILE]]);
    const first = await fileBytes(p.abs(FILE));
    await openFromTree(FILE);

    await h.step("reopen-1", "Two quick undos", "Change two cells and press ⌘Z twice without waiting: both changes are undone.", async (s) => {
      await type(0, 0, "one");
      await type(1, 0, "two");
      s.must(edits().undo === 2, `${edits().undo} steps to undo`);
      undo();
      undo();
      await showsText(0, 0, "R1A");
      await written();
      s.check(shown(1, 0) === "R2A", `A2 shows ${shown(1, 0)}`);
      s.check(edits().undo === 0 && edits().redo === 2, `${edits().undo} steps to undo, ${edits().redo} to do again`);
      await unchanged(s, p.abs(FILE), first, "the file after both");
    });

    await h.step("reopen-2", "No undo after a reopen", "Change a cell, close the file, open it again and press ⌘Z: the change stays, as undo ends with the file.", async (s) => {
      await type(0, 0, "kept");
      const edited = await fileBytes(p.abs(FILE));
      s.must(!sameBytes(edited, first), "the change is in the file");
      await closeFile(FILE);
      await openFromTree(FILE);
      await showsText(0, 0, "kept");
      s.check(edits().undo === 0, `${edits().undo} steps to undo`);
      undo();
      await sleep(500);
      await written();
      await unchanged(s, p.abs(FILE), edited, "the edited file");
      s.check((await onDisk(p, FILE))("A1") === "kept" && shown(0, 0) === "kept", "A1 keeps the change");
    });
  },
};
export default scenario;
