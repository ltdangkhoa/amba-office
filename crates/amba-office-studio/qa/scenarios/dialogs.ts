import { frames, waitFor } from "amba-office-qa/dom";
import { fileBytes, projectWith, sameBytes } from "amba-office-qa/files";
import type { Scenario } from "amba-office-qa/scenario";
import { files } from "../../src/host/files";
import { answer, button, tabOf, wordings } from "../host";
import { line, showsText, sound, type, unchanged } from "../steps";

const inFront = (rel: string) => waitFor(() => tabOf(rel)?.classList.contains("active"), `${rel} in front`);

const scenario: Scenario = {
  ref: "dialogs",
  title: "Open and Save a copy",
  async run(h) {
    const p = await projectWith(h, "dialogs", [
      ["grid-xlsx", "desk/a.xlsx"],
      ["grid-xlsx", "desk/b.xlsx"],
      ["grid-xlsx", "desk/c.xlsx"],
    ]);

    await h.step("dialogs-1", "Open one file", "Click Open and choose a file: it opens in a tab and shows its cells.", async () => {
      await answer("studio-open", ["desk/a.xlsx"]);
      await inFront("desk/a.xlsx");
      await showsText(0, 0, "R1A");
    });

    await h.step("dialogs-2", "Open two files at once", "Choose two files in one dialog: both get a tab.", async (s) => {
      await answer("studio-open", ["desk/b.xlsx", "desk/c.xlsx"]);
      await inFront("desk/c.xlsx");
      s.check(!!tabOf("desk/b.xlsx"), "the other file has a tab too");
      s.check(files.length === 3, `${files.length} files are open`);
      await showsText(0, 0, "R1A");
    });

    await h.step("dialogs-3", "Cancel", "Cancel Open and Save a copy: nothing changes and nothing is said.", async (s) => {
      const before = files.map((f) => f.id).join();
      for (const id of ["studio-open", "studio-save-copy"] as const) {
        await answer(id, null);
        await button(id);
        await frames(4);
        s.check(files.map((f) => f.id).join() === before, `${id}: the same files are open`);
        s.check(!!tabOf("desk/c.xlsx")?.classList.contains("active"), `${id}: the same file is in front`);
        s.check(line() === "", `${id}: the line says nothing${line()}`);
      }
    });

    await h.step("dialogs-4", "Save a copy", "Edit a file and save a copy: the copy has the same bytes and opens, the file itself stays as it was.", async (s) => {
      await type(0, 0, "edited");
      const source = await fileBytes(p.abs("desk/c.xlsx"));
      await answer("studio-save-copy", ["desk/copy.xlsx"]);
      await inFront("desk/copy.xlsx");
      await showsText(0, 0, "edited");
      s.check(sameBytes(await fileBytes(p.abs("desk/copy.xlsx")), source), "the copy is byte-identical");
      await unchanged(s, p.abs("desk/c.xlsx"), source, "the file");
      s.check(wordings("copy_saved").some((w) => line() === w.replace("{name}", "copy.xlsx")), `the line says: ${line()}`);
      await sound(s, p.abs("desk/copy.xlsx"));
    });

    await h.step("dialogs-5", "A name that exists", "Save a copy over another file: it is refused, and that file stays as it was.", async (s) => {
      const other = await fileBytes(p.abs("desk/b.xlsx"));
      const source = await fileBytes(p.abs("desk/copy.xlsx"));
      s.must(!sameBytes(other, source), "the two files differ");
      const open = files.length;
      await answer("studio-save-copy", ["desk/b.xlsx"]);
      await waitFor(() => wordings("error_exists").includes(line()), "the refusal");
      await unchanged(s, p.abs("desk/b.xlsx"), other, "the other file");
      await unchanged(s, p.abs("desk/copy.xlsx"), source, "the file");
      s.check(files.length === open, "no tab was added");
    });
  },
};
export default scenario;
