import { invoke } from "@tauri-apps/api/core";
import { openFromTree, projectWith } from "amba-office-qa/files";
import { allowRelaunch } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { stripShows } from "amba-office-qa/slides";
import { bodyParas, clickText, documentXml, paraIndex, paraText, typeText } from "amba-office-qa/word";
import { openText, slideShows, slideText, typeIn } from "../deck";
import { list, sound, theEnd } from "../steps";

const LETTER = "desk/letter.docx";
const TALK = "desk/talk.pptx";
const TITLE = "Slide QA số 1";

const scenario: Scenario = {
  ref: "documents-close",
  title: "The window closes right after keys in a document and in a deck",
  async run(h) {
    if (h.config.phase !== 2) {
      await projectWith(h, "closing", [
        ["edit-docx", LETTER],
        ["deck-pptx", TALK],
      ]);
      await openFromTree(TALK);
      await openFromTree(LETTER);
      const ready = await h.step("closing-1", "Two files are open", "Open a deck and a document, and put the cursor into the first paragraph.", async (s) => {
        await clickText(paraIndex("Đoạn một"), 0);
        s.check(paraText(paraIndex("Đoạn một")).startsWith("Đoạn một"), "the paragraph is as in the file");
      });
      if (!ready) return;
      const typed = await h.step("closing-2", "Keys in both", "Type into the title of the deck, go to the document, type there and close the window, all without a pause.", async () => {
        await openFromTree(TALK);
        await stripShows(6);
        typeIn(await openText(TITLE), `${TITLE} – cuối`);
        await openFromTree(LETTER);
      });
      if (!typed) return;
      await allowRelaunch(h);
      // The keys go out at once: the window closes before the pause that saves them.
      void typeText("Kính gửi. ");
      await invoke("qa_close_window", { relaunch: true });
      await theEnd();
    }

    const p = await projectWith(h, "closing", []);
    await h.step("closing-3", "The document has its keys", "Start the app again: the text typed last is in the file, and the page shows it.", async (s) => {
      const names = (await list(p.abs("desk"))).join();
      s.check(names === "letter.docx,talk.pptx", `the folder holds: ${names}`);
      const [first, second] = bodyParas(await documentXml(p.abs(LETTER))).map((x) => x.text);
      s.check(first === "Kính gửi. Đoạn một của bài kiểm tra.", `the file begins: ${first}`);
      s.check(second === "Đoạn hai nối vào đây.", `and goes on: ${second}`);
      await sound(s, p.abs(LETTER));
      await openFromTree(LETTER);
      s.check(paraText(paraIndex("Kính gửi")) === first, "the page shows it");
      await s.shot();
    });

    await h.step("closing-4", "The deck has its keys", "Open the deck: the title typed before is in the file and on the slide.", async (s) => {
      const text = await slideText(p.abs(TALK));
      s.check(text.includes(`${TITLE} – cuối`), `slide 1 in the file: ${text}`);
      await sound(s, p.abs(TALK));
      await openFromTree(TALK);
      await stripShows(6);
      s.check(slideShows(`${TITLE} – cuối`), "the slide shows it");
    });
  },
};
export default scenario;
