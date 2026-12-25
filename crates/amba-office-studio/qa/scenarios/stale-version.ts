import { sleep } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith } from "amba-office-qa/files";
import { version } from "amba-office-qa/grid";
import type { Scenario } from "amba-office-qa/scenario";
import { backInCell, enter, input, keptBar, note, onDisk, outside, shown, showsText, sound, type, typeOpen, unchanged, written } from "../steps";

const FILE = "desk/book.xlsx";
const OTHER = "desk/other.xlsx";

const scenario: Scenario = {
  ref: "stale-version",
  title: "An edit made on an older version of the file",
  async run(h) {
    const p = await projectWith(h, "stale", [
      ["grid-xlsx", FILE],
      ["grid-xlsx", OTHER],
    ]);
    await openFromTree(OTHER);
    await type(0, 0, "outside");
    const theirs = await fileBytes(p.abs(OTHER));
    await openFromTree(FILE);
    await showsText(0, 0, "R1A");

    await h.step("stale-1", "The edit is refused", "Another program rewrites the file while a cell is open; press Enter at once: nothing is written, and the text waits in the bar under the grid, whose button leads back to its cell.", async (s) => {
      await typeOpen(1, 1, "mine");
      const old = version();
      await outside("copy", p.abs(OTHER), p.abs(FILE));
      s.must(version() === old && !!input(), "the page still has the old version");
      enter();
      await written();
      await backInCell(s, 1, 1, "mine");
      s.check(note() !== "", `the notice says: ${note()}`);
      await unchanged(s, p.abs(FILE), theirs, "the other program's file");
    });

    await h.step("stale-2", "The grid reads the file again", "The grid shows the other program's value, and the text is still in its cell.", async (s) => {
      await showsText(0, 0, "outside");
      s.check(input()?.value === "mine", "the text is still in its cell");
    });

    await h.step("stale-3", "The same edit lands", "Read what the bar says and press Enter again: the text is saved, and the other program's value is kept.", async (s) => {
      // The bar asks whether B2 is still the cell; an Enter in the first 700 ms does not count as an answer.
      await sleep(900);
      enter();
      await written();
      await showsText(1, 1, "mine");
      const at = await onDisk(p, FILE);
      s.check(at("B2") === "mine", `B2 in the file: ${at("B2")}`);
      s.check(at("A1") === "outside" && shown(0, 0) === "outside", `A1 in the file: ${at("A1")}`);
      s.check(!input() && !keptBar(), "no cell is open, and the bar is gone");
      await sound(s, p.abs(FILE));
    });
  },
};
export default scenario;
