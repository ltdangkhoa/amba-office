import { sleep } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith } from "amba-office-qa/files";
import { gridKey } from "amba-office-qa/grid";
import type { Scenario } from "amba-office-qa/scenario";
import { wordings } from "../host";
import { edits, line, onDisk, outside, shown, showsText, sound, type, unchanged, written } from "../steps";

const FILE = "desk/book.xlsx";
const OTHER = "desk/other.xlsx";

const scenario: Scenario = {
  ref: "outside-change",
  title: "Another program changes the open file",
  async run(h) {
    const p = await projectWith(h, "outside", [
      ["grid-xlsx", FILE],
      ["grid-xlsx", OTHER],
    ]);
    await openFromTree(OTHER);
    await type(0, 0, "outside");
    const theirs = await fileBytes(p.abs(OTHER));
    await openFromTree(FILE);

    await h.step("outside-1", "New values without opening it again", "Another program rewrites the open file: within 3 seconds the grid shows its values and the line says so.", async (s) => {
      await type(0, 1, "mine");
      await showsText(0, 1, "mine");
      s.must(edits().undo === 1, "an own edit is there to undo");
      const t0 = performance.now();
      await outside("copy", p.abs(OTHER), p.abs(FILE));
      await showsText(0, 0, "outside", 6000);
      const ms = Math.round(performance.now() - t0);
      s.check(ms <= 3000, `the new value is shown after ${ms} ms`);
      s.note(`shown after ${ms} ms`);
      await showsText(0, 1, "R1B");
      s.check(wordings("file_changed").some((w) => line() === w.replace("{name}", "book.xlsx")), `the line says: ${line()}`);
      await unchanged(s, p.abs(FILE), theirs, "the other program's file");
    });

    await h.step("outside-2", "Undo leaves it alone", "Press ⌘Z: the older own edit is not undone over the other program's change.", async (s) => {
      s.check(edits().undo === 0, `${edits().undo} steps to undo`);
      await gridKey("z", { meta: true });
      await sleep(500);
      await written();
      await unchanged(s, p.abs(FILE), theirs, "the other program's file");
      s.check(shown(0, 0) === "outside", `A1 shows ${shown(0, 0)}`);
    });

    await h.step("outside-3", "The next edit keeps it", "Type into another cell: both the edit and the other program's value are in the file.", async (s) => {
      await type(0, 2, "next");
      const at = await onDisk(p, FILE);
      s.check(at("A1") === "outside", `A1 in the file: ${at("A1")}`);
      s.check(at("C1") === "next", `C1 in the file: ${at("C1")}`);
      await sound(s, p.abs(FILE));
    });
  },
};
export default scenario;
