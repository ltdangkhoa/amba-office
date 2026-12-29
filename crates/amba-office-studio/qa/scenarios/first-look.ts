import { byTestId, click, frames, sleep, testId, waitFor } from "amba-office-qa/dom";
import { fileBytes, projectWith, sameBytes } from "amba-office-qa/files";
import type { Scenario } from "amba-office-qa/scenario";
import { inView, stripShows } from "amba-office-qa/slides";
import { clickText, documentXml, bodyParas, fileShows, paraIndex, typeText, wordView } from "amba-office-qa/word";
import { files } from "../../src/host/files";
import { openText, slideText, typeIn } from "../deck";
import { answer, studioHost as studio, tabOf, wordings } from "../host";
import { line, outside, sound, unchanged } from "../steps";

const PAUSE_MS = 1500;
const TITLE = "Slide QA số 1";

const scenario: Scenario = {
  ref: "first-look",
  title: "What a person meets first: an empty window, files that do not open, a file somebody else writes",
  async run(h) {
    const p = await projectWith(h, "first", [
      ["edit-docx", "desk/letter.docx"],
      ["deck-pptx", "desk/talk.pptx"],
    ]);
    const says = (key: Parameters<typeof wordings>[0], name = "") => wordings(key).some((w) => line().includes(name) && line().includes(w));

    await h.step("first-1", "The empty window", "Start the studio with no file: one line says what to do, with a button that opens the same dialog as the bar. Nothing else can be pressed by mistake.", async (s) => {
      const empty = await waitFor(() => document.querySelector<HTMLElement>(".empty"), "the empty window");
      s.check(wordings("empty_line").some((w) => empty.textContent?.includes(w)), `it says: ${empty.textContent?.trim()}`);
      for (const w of wordings("empty_tip")) s.check(w.includes(".docx") && w.includes(".pptx") && w.includes(".xlsx"), `the tip names the files: ${w}`);
      s.check(!!empty.querySelector("button.primary:not(:disabled)"), "the button can be pressed");
      s.check(!!(byTestId("studio-save-copy") as HTMLButtonElement | null)?.disabled, "there is nothing to save a copy of");
      s.check(!byTestId("studio-state") && !byTestId("studio-notice"), "nothing is said about a file");
      await s.shot();
    });

    await h.step("first-2", "A file of another type", "Choose a .txt and a .pages with a document: both are refused by name with the reason, the document opens.", async (s) => {
      await outside("copy", p.abs("desk/letter.docx"), p.abs("desk/notes.txt"));
      await outside("copy", p.abs("desk/letter.docx"), p.abs("desk/old.pages"));
      await answer("studio-open", ["desk/notes.txt", "desk/old.pages", "desk/letter.docx"]);
      await waitFor(() => tabOf("desk/letter.docx")?.classList.contains("active"), "the document in front", 30_000);
      s.check(files.length === 1, `${files.length} file is open`);
      for (const name of ["notes.txt", "old.pages"]) s.check(says("error_unsupported_format", name), `the line names ${name} with the reason: ${line()}`);
      await s.shot();
    });

    await h.step("first-3", "A file that is not what its name says", "Open a deck named .docx and a document named .pptx: each says that it is damaged or not what its name says, no page or slide shows, and the files stay as they were.", async (s) => {
      await outside("copy", p.abs("desk/talk.pptx"), p.abs("desk/deck.docx"));
      await outside("copy", p.abs("desk/letter.docx"), p.abs("desk/page.pptx"));
      for (const rel of ["desk/deck.docx", "desk/page.pptx"]) {
        const before = await fileBytes(p.abs(rel));
        await studio.openFile(rel);
        const why = studio.openError()?.textContent?.trim() ?? "";
        s.check(wordings("error_unreadable").includes(why), `${rel} says: ${why || "nothing"}`);
        s.check(!byTestId("studio-state"), "the bar does not call it saved");
        s.check(!!(byTestId("studio-save-copy") as HTMLButtonElement | null)?.disabled, "no copy of it is offered");
        await s.shot(rel.split(".")[1]);
        await unchanged(s, p.abs(rel), before, rel);
        click(await testId("studio-file-close", tabOf(rel)!));
        await waitFor(() => !tabOf(rel), `${rel} to close`);
      }
    });

    await h.step("first-4", "Somebody else writes the document", "While another program holds the document, type into it: nothing is written, the keys stay on the page and the window says why. Once the file is free, the text gets into it.", async (s) => {
      const file = { projectId: "", path: "desk/letter.docx" };
      const abs = p.abs(file.path);
      await clickText(paraIndex("Đoạn một"), 4);
      const before = await fileBytes(abs);
      const held = studio.hold(file, true);
      try {
        await typeText("A");
        await held;
        await sleep(PAUSE_MS);
        await unchanged(s, abs, before, "the held file");
        s.check(!!wordView().typing.session.value, "the text is still open on the page");
        s.note(`the page says: ${wordView().el.querySelector(".wpv-edit")?.textContent?.trim() || "nothing"}; ${byTestId("word-edit-notice", wordView().el)?.textContent?.trim() || "no notice"}`);
        await s.shot("word");
      } finally {
        await studio.hold(file, false);
      }
      await fileShows(abs, (ps) => ps[0]?.text === "ĐoạnA một của bài kiểm tra.", "the letter in the file", 30_000);
      await sound(s, abs);
      s.check(bodyParas(await documentXml(abs))[1]?.text === "Đoạn hai nối vào đây.", "the next paragraph is as it was");
    });

    await h.step("first-5", "Somebody else writes the deck", "The same with a title: nothing is written while the deck is held, the typed title is not lost, and it gets into the file afterwards.", async (s) => {
      const file = { projectId: "", path: "desk/talk.pptx" };
      const abs = p.abs(file.path);
      await studio.openFile(file.path);
      await stripShows(6);
      const box = await openText(TITLE);
      const before = await fileBytes(abs);
      const held = studio.hold(file, true);
      const kept = () => inView("slides-held");
      try {
        typeIn(box, `${TITLE} A`);
        await held;
        await sleep(PAUSE_MS);
        await unchanged(s, abs, before, "the held file");
        const shown = [(inView("slide-typing-input") as HTMLTextAreaElement | null)?.value, kept()?.textContent].some((text) => text?.includes(`${TITLE} A`));
        s.check(shown, "the typed title is still on the screen");
        s.check(!!(kept() ?? inView("slides-edit-notice") ?? inView("slides-readonly")), "the window says that the file is held");
        s.note(`it says: ${[kept(), inView("slides-edit-notice"), inView("slides-readonly")].map((e) => e?.textContent?.trim()).filter(Boolean).join(" | ")}`);
        await s.shot("deck");
      } finally {
        await studio.hold(file, false);
      }
      const end = performance.now() + 30_000;
      while (sameBytes(await fileBytes(abs), before) && performance.now() < end) {
        const save = inView("slides-held-save") as HTMLButtonElement | null;
        if (save && !save.disabled) {
          s.note("the title waited for its Save button");
          click(save);
        }
        await sleep(500);
      }
      const text = await slideText(abs);
      s.check(text.includes(`${TITLE} A`), `slide 1 in the file: ${text}`);
      await sound(s, abs);
      await frames(2);
    });
  },
};
export default scenario;
