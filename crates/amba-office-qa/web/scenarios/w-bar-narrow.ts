/**
 * The Word format bar at the widths a window leaves it: every control can be pressed with the pointer,
 * in the bar or in its "more" menu, and every popup is on the screen.
 */
import { barReach } from "../barReach";
import { frames, sleep } from "../dom";
import { openFromTree, projectWith } from "../files";
import { bar, pressControl } from "../grid";
import { bodyParas, clickText, documentXml, fileShows, paraIndex, wordIdle, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Bar.docx";
const WIDTHS = [1240, 1000, 880, 755, 600, 420];
/** What a person looks for first of what is inserted. */
const WANTED = ["pageBreak", "insertTable", "pageSetup", "headerFooter"];

const scenario: Scenario = {
  ref: "w-bar-narrow",
  title: "The Word format bar in a narrow window",
  async run(h) {
    const p = await projectWith(h, "Word Bar QA", [["edit-docx", FILE]]);
    const abs = p.abs(FILE);
    await openFromTree(FILE);
    await wordReady();
    const el = wordView().el;
    const widen = async (px: number) => {
      el.style.width = px ? `${px}px` : "";
      await sleep(150);
      await frames(3);
    };
    let all: string[] = [];
    for (const px of WIDTHS.filter((w) => w <= el.clientWidth)) {
      await h.step(`wbn-${px}`, `${px} px`, `With the editor ${px} px wide, move the pointer to every control of the bar and of its "more" menu: each is on top, and its popup too.`, async (s) => {
        await widen(px);
        await clickText(paraIndex("Đoạn hai"), 3);
        const r = await barReach(bar());
        s.check(r.lost.length === 0, `out of reach: ${r.lost.join(", ") || "none"}`);
        const seen = [...r.inline, ...r.folded];
        if (!all.length) all = seen;
        s.check(all.every((id) => seen.includes(id)) && seen.length === all.length, `${r.inline.length} in the bar and ${r.folded.length} in the menu, ${all.length} in all`);
        for (const id of WANTED) s.check(seen.includes(id), `${id} is there`);
        await s.shot();
      });
    }
    await h.step("wbn-break", "Page break at 755 px", "With the editor 755 px wide, insert a page break from the bar: the file has it.", async (s) => {
      await widen(755);
      const breaks = async () => (await documentXml(abs)).match(/<w:br w:type="page"|<w:pageBreakBefore/g)?.length ?? 0;
      const before = await breaks();
      await clickText(paraIndex("Đoạn hai"), 0);
      await pressControl("pageBreak");
      await wordIdle();
      s.check((await breaks()) === before + 1, `${before} before, ${await breaks()} now`);
      await fileShows(abs, (ps) => ps.some((x) => x.text.startsWith("Đoạn hai")), "the text is still there");
      s.check(bodyParas(await documentXml(abs)).length > 0, "the file can be read");
    });
    await widen(0);
  },
};
export default scenario;
