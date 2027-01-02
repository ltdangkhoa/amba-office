import { byTestId, click, frames, press, testId, waitFor } from "amba-office-qa/dom";
import { fileBytes, projectWith, sameBytes } from "amba-office-qa/files";
import { clickCell, grid } from "amba-office-qa/grid";
import type { Scenario } from "amba-office-qa/scenario";
import { clickText, fileShows, typeText, wordIdle, wordReady } from "amba-office-qa/word";
import { files } from "../../src/host/files";
import { answer, button, tabOf } from "../host";
import { enter, input, line, shown, sound, written } from "../steps";

const inFront = (rel: string) => waitFor(() => tabOf(rel)?.classList.contains("active"), `${rel} in front`);
/** The menu of the button New is open. */
const menu = async () => click(await button("studio-new"));

async function typeCell(row: number, col: number, text: string) {
  await clickCell(row, col);
  press("x", {}, grid().el);
  const cell = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  cell.value = text;
  cell.dispatchEvent(new Event("input", { bubbles: true }));
  await frames(1);
  enter();
  await waitFor(() => !input(), "the cell to close");
  await written();
}

const scenario: Scenario = {
  ref: "new-files",
  title: "Make a new file",
  async run(h) {
    const p = await projectWith(h, "new-files", [["grid-xlsx", "desk/there.xlsx"]]);

    await h.step("new-files-1", "A new spreadsheet", "With no file open, choose New spreadsheet and a place: an empty sheet opens, takes numbers and a formula, and saves them.", async (s) => {
      await s.shot("empty");
      await answer("studio-empty-new-xlsx", ["desk/book.xlsx"]);
      await inFront("desk/book.xlsx");
      await waitFor(() => !!grid().geometry.value && grid().view.value.width > 0, "the sheet");
      await typeCell(0, 0, "20");
      await typeCell(1, 0, "=A1+22");
      await waitFor(() => shown(1, 0) === "42", "the formula to show 42");
      await sound(s, p.abs("desk/book.xlsx"));
      await s.shot("sheet");
    });

    await h.step("new-files-2", "A new document", "Choose New, Document: a page opens that can be typed on.", async (s) => {
      await menu();
      await s.shot("menu");
      await answer("studio-new-docx", ["desk/letter.docx"]);
      await inFront("desk/letter.docx");
      await wordReady();
      await clickText(0, 0);
      await typeText("Hello");
      await wordIdle();
      await fileShows(p.abs("desk/letter.docx"), (paras) => paras[0]?.text === "Hello", "the text in the file");
      await sound(s, p.abs("desk/letter.docx"));
      await s.shot("document");
    });

    await h.step("new-files-3", "A new presentation", "Choose New, Presentation: one title slide opens.", async (s) => {
      await menu();
      await answer("studio-new-pptx", ["desk/talk.pptx"]);
      await inFront("desk/talk.pptx");
      await waitFor(() => byTestId("slides-thumbs")?.dataset.slideCount === "1", "one slide", 30_000);
      await sound(s, p.abs("desk/talk.pptx"));
      await s.shot("deck");
    });

    await h.step("new-files-4", "Cancel, and a name that exists", "Cancel: nothing changes. Choose a file that exists: it is refused and stays as it was.", async (s) => {
      const before = await fileBytes(p.abs("desk/book.xlsx"));
      await menu();
      await answer("studio-new-xlsx", null);
      await button("studio-new");
      await frames(4);
      s.check(files.length === 3 && line() === "", `nothing changed: ${files.length} files, ${line()}`);
      await menu();
      await answer("studio-new-xlsx", ["desk/book.xlsx"]);
      await waitFor(() => line() !== "", "a line that says why");
      s.check(files.length === 3, `${files.length} files are open: ${line()}`);
      s.check(sameBytes(await fileBytes(p.abs("desk/book.xlsx")), before), "the file is as it was");
    });
  },
};

export default scenario;
