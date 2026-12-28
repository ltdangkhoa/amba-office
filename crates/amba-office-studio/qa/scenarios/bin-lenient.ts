/** A .doc and a .ppt whose folder inside the file is out of order, as Word and PowerPoint write them, open and show their text. */
import { waitFor } from "amba-office-qa/dom";
import { openFromTree, projectWith } from "amba-office-qa/files";
import { host } from "amba-office-qa/host";
import { stripShows } from "amba-office-qa/slides";
import { wordReady, wordView } from "amba-office-qa/word";
import type { Scenario } from "amba-office-qa/scenario";

const DOC = "desk/Report.doc";
const PPT = "desk/Plan.ppt";

const scenario: Scenario = {
  ref: "bin-lenient",
  title: "A .doc and a .ppt with an out-of-order directory",
  async run(h) {
    const p = await projectWith(h, "Bin Lenient QA", [["bin-doc-lenient", DOC], ["bin-ppt-lenient", PPT]]);
    await h.step("bin-lenient-1", "The .doc shows its text", "Open Report.doc: its page has both paragraphs.", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      const lines = await waitFor(() => wordView().textOf(0)?.lines.map((l) => l.text), "the text of the page");
      for (const text of ["Executive Financial Overview 2026", "Operating margins expanded by 4.2% YoY."]) s.check(lines.some((l) => l.includes(text)), `"${text}" in: ${lines.join(" | ")}`);
      await s.shot();
    });
    await h.step("bin-lenient-2", "The .ppt shows its slide", "Open Plan.ppt: its slide has both lines.", async (s) => {
      await openFromTree(PPT);
      await stripShows(1, 20_000);
      const { texts } = await host().slideLayout!({ projectId: p.project.id, path: PPT });
      const said = texts.map((t) => t.text).join(" | ");
      for (const text of ["Quarterly Plan 2026", "Revenue grows by twelve percent"]) s.check(said.includes(text), `"${text}" in: ${said}`);
      await s.shot();
    });
  },
};
export default scenario;
