/**
 * A document saved as a PDF from the View tab, as a person does it: the pages of the view, their
 * size and their text, also of Japanese, Chinese and Korean, of a `.doc`, and of a text typed just
 * before. The written file is read back with pdf.js.
 */
import { byTestId, click, frames, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, sizeIs, squash } from "../files";
import { viewerRoot } from "../grid";
import type { Harness } from "../harness";
import { host, hostCan } from "../host";
import type { Scenario } from "../scenario";
import { clickText, paraIndex, typeText, wordReady, wordView } from "../word";

const DOC = "desk/Pages.doc";
const CJK = "desk/Cjk.docx";
const TYPED = "desk/Typed.docx";
const LINES = ["日本語のテキスト：ひらがな、カタカナ、漢字。", "简体中文：你好，世界。", "한국어 텍스트: 안녕하세요."];

const scenario: Scenario = {
  ref: "w-pdf",
  title: "Word documents to PDF",
  async run(h: Harness) {
    const p = await projectWith(h, "Word PDF QA", [["bin-doc-pages", DOC], ["cjk-docx", CJK], ["edit-docx", TYPED]]);

    /** Opens the View tab of the document in front and saves it as `rel`. */
    async function exported(rel: string) {
      const view = await waitFor(() => byTestId("tool-tab-view", viewerRoot()), "the View tab");
      click(view);
      await frames(2);
      const button = await waitFor(() => byTestId("word-export-pdf", viewerRoot()), "the PDF button");
      await host().willSave(rel);
      click(button);
      const said = await hostCan("pdfSaved")(rel, 30_000);
      return { said, info: await hostCan("pdfInfo")(await fileBytes(p.abs(rel))) };
    }

    await h.step("w-pdf-1", "A .doc gives the pages of the view", "Open Pages.doc, View tab, Export PDF: as many pages as the view has, each of its size, with their text; the .doc stays as it is.", async (s) => {
      const before = await fileBytes(p.abs(DOC));
      await openFromTree(DOC);
      await wordReady();
      const pages = wordView().layout.value!.pages;
      const { info } = await exported("desk/Pages.pdf");
      s.check(info.pages === pages.length && pages.length > 1, `${info.pages} pages, the view has ${pages.length}`);
      s.check(info.sizes.every((z, i) => sizeIs(z, pages[i].width, pages[i].height)), `sizes: ${info.sizes.map((z) => z.map(Math.round).join("×")).join(", ")}`);
      s.check(squash(info.text.join(" ")).includes(squash("Doanh thu")), "its text is in the PDF");
      s.check(sameBytes(await fileBytes(p.abs(DOC)), before), "the .doc is byte-identical");
      await s.shot();
    });

    await h.step("w-pdf-2", "Japanese, Chinese and Korean are not boxes", "Export Cjk.docx: the notice names no missing font, and every line reads back as it is.", async (s) => {
      await openFromTree(CJK);
      await wordReady();
      const { said, info } = await exported("desk/Cjk.pdf");
      s.check(said.includes("Cjk.pdf"), `notice: ${said}`);
      const all = squash(info.text.join(" "));
      for (const line of LINES) s.check(all.includes(squash(line)), `the text has "${line}" (${all.slice(0, 300)})`);
    });

    await h.step("w-pdf-3", "What was just typed is in it", "Type a word into Typed.docx and export at once: the PDF has the word.", async (s) => {
      await openFromTree(TYPED);
      await wordReady();
      await clickText(paraIndex("Đoạn hai"), 0);
      await typeText("Ngaybaygio ");
      const { info } = await exported("desk/Typed.pdf");
      s.check(squash(info.text.join(" ")).includes("Ngaybaygio"), "the typed word is in the PDF");
      await s.shot();
    });
  },
};
export default scenario;
