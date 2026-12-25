import { byTestId, click, testId, waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import type { Scenario } from "amba-office-qa/scenario";
import { bodyParas, clickText, documentXml, fileShows, paraIndex, paraText, runs, typeText, wordIdle, wordKey, wordView } from "amba-office-qa/word";
import { files } from "../../src/host/files";
import { answer, tabOf, wordings } from "../host";
import { line, list, sound, unchanged } from "../steps";

const FILE = "desk/letter.docx";
const COPY = "desk/letter copy.docx";
const [ONE, TWO, THREE] = ["Đoạn một của bài kiểm tra.", "Đoạn hai nối vào đây.", "Đoạn ba có chữ đậm."];
const TYPED = "Đoạn mới một của bài kiểm tra.";
const LAST = "Một dòng thêm vào.";

const state = () => byTestId("studio-state")?.textContent?.trim() ?? "";

const scenario: Scenario = {
  ref: "word-everyday",
  title: "A person writes in a text document",
  async run(h) {
    const p = await projectWith(h, "word", [["edit-docx", FILE]]);
    const abs = p.abs(FILE);
    const original = await fileBytes(abs);
    const texts = async (of = abs) => bodyParas(await documentXml(of)).map((x) => x.text);
    /** The file has these paragraphs first. */
    const has = (start: string[], what: string) => fileShows(abs, (ps) => start.every((text, i) => ps[i]?.text === text), what);

    const ok = await h.step("word-1", "Open", "Click Open and choose a .docx: its pages show, and the file stays as it was.", async (s) => {
      await openFromTree(FILE);
      s.check(paraText(paraIndex("Đoạn một")) === ONE, "the first paragraph is on the page");
      s.check(!!byTestId("office-format-bar", wordView().el), "the format bar is there");
      s.check(wordings("saved").some((w) => state().startsWith(w)), `the window says: ${state()}`);
      s.check(line() === "", `no notice${line()}`);
      await unchanged(s, abs, original, "the file");
      await s.shot();
    });
    if (!ok) return;

    await h.step("word-2", "Type", "Type a word into the first paragraph: it is on the page and, without a save command, in the file. The rest is as it was.", async (s) => {
      await clickText(paraIndex(ONE), 5);
      await typeText("mới ");
      await has([TYPED, TWO, THREE], "the word in the file");
      await wordIdle();
      s.check(paraText(paraIndex("Đoạn mới")) === TYPED, "the page shows it");
      await sound(s, abs);
    });

    await h.step("word-3", "Format", "Select the second word of the next paragraph and press ⌘B: only that word is bold in the file.", async (s) => {
      const at = paraIndex(TWO);
      await clickText(at, 5);
      await clickText(at, 8, true);
      s.must(!!wordView().selection.range.value, "the word is selected");
      await wordKey("b", { meta: true });
      const { paras } = await fileShows(abs, (ps) => runs(ps[1].el, "b").some((r) => r.on), "bold in the file");
      const bold = runs(paras[1].el, "b").filter((r) => r.on).map((r) => r.text).join("");
      s.check(bold === "hai", `bold in the file: "${bold}"`);
      s.check(paras[1].text === TWO, `the text is the same: "${paras[1].text}"`);
      await wordIdle();
      await sound(s, abs);
      await s.shot();
    });

    await h.step("word-4", "A new paragraph", "Press Enter at the end of the third paragraph and type: the file has a paragraph more.", async (s) => {
      await clickText(paraIndex(THREE), THREE.length);
      await wordKey("Enter");
      await typeText(LAST);
      await has([TYPED, TWO, THREE, LAST], "the new paragraph in the file");
      await wordIdle();
      await sound(s, abs);
    });

    await h.step("word-5", "Undo and redo", "Press ⌘Z until nothing is left to undo: the file has its first bytes again. ⇧⌘Z as often brings every change back.", async (s) => {
      const after = await texts();
      const { undoStack, redoStack } = wordView().editor;
      const steps = undoStack.value.length;
      s.must(steps > 0, `${steps} steps to undo`);
      for (let left = steps; left > 0; left--) {
        await wordKey("z", { meta: true });
        await waitFor(() => undoStack.value.length < left, "a step to be undone", 15_000);
        await wordIdle();
      }
      await unchanged(s, abs, original, "the file");
      const redo = redoStack.value.length;
      for (let left = redo; left > 0; left--) {
        await wordKey("z", { meta: true, shift: true });
        await waitFor(() => redoStack.value.length < left, "a step to be redone", 15_000);
        await wordIdle();
      }
      const now = await texts();
      s.check(now.join("\n") === after.join("\n"), `${redo} steps later the file reads: ${now.join(" | ")}`);
      s.check(runs(bodyParas(await documentXml(abs))[1].el, "b").some((r) => r.on && r.text === "hai"), "the bold word is bold again");
      await sound(s, abs);
    });

    await h.step("word-6", "Save a copy", "Type and click Save a copy at once: the copy has the last keys too, and opens beside the file.", async (s) => {
      await clickText(paraIndex("Đoạn mới"), 0);
      await typeText("A");
      await answer("studio-save-copy", [COPY]);
      await waitFor(() => tabOf(COPY)?.classList.contains("active"), "the copy in front");
      s.check(wordings("copy_saved").some((w) => line() === w.replace("{name}", "letter copy.docx")), `the line says: ${line()}`);
      s.check((await texts(p.abs(COPY)))[0] === `A${TYPED}`, "the copy has the last keys");
      s.check(sameBytes(await fileBytes(p.abs(COPY)), await fileBytes(abs)), "the copy is byte-identical");
      await sound(s, p.abs(COPY));
      click(await testId("studio-file-close", tabOf(COPY)!));
      await waitFor(() => !tabOf(COPY), "the copy to close");
    });

    await h.step("word-7", "Close with keys that are not saved yet", "Type and close the file at once: it closes, and the file has the last keys.", async (s) => {
      await clickText(paraIndex(`A${TYPED}`), 0);
      // The keys go out at once: the file closes before the pause that saves them.
      void typeText("BC");
      click(await testId("studio-file-close", tabOf(FILE)!));
      await waitFor(() => files.length === 0, "the file to close", 30_000);
      const first = (await texts())[0];
      s.check(first === `BCA${TYPED}`, `the file begins: ${first}`);
      s.check(line() === "", `no notice${line()}`);
      await sound(s, abs);
    });

    await h.step("word-8", "Open again", "Open the file again: the page shows what the file has, and opening writes nothing.", async (s) => {
      const before = await fileBytes(abs);
      await openFromTree(FILE);
      const [one, two, three, four] = await texts();
      s.check([one, two, three, four].join() === [`BCA${TYPED}`, TWO, THREE, LAST].join(), `the file reads: ${[one, two, three, four].join(" | ")}`);
      for (const text of [one, two, three, four]) s.check(paraText(paraIndex(text)) === text, `the page shows "${text}"`);
      await unchanged(s, abs, before, "the file");
      s.note(`names in the folder: ${(await list(p.abs("desk"))).join(", ")}`);
      await s.shot();
    });
  },
};
export default scenario;
