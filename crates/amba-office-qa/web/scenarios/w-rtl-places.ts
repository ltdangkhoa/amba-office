/**
 * Text written right to left: a caret can stand at every offset of it, by a click and by the
 * arrow keys, and typing, Backspace and a selection work there. The text is typed by the
 * scenario itself into the synthetic `edit-docx`; every result is read from the file on disk.
 */
import { openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { clickText, documentXml, bodyParas, fileShows, forgetRefusals, paraIndex, paraText, placePoint, refusals, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Phai sang trai.docx";
const P1 = "Đoạn một của bài kiểm tra.";
const TEXTS: Array<[string, string]> = [
  ["he", "שלום"],
  ["mix", "Tên שלום עולם sau"],
  ["ar", "السلام عليكم"],
];

const scenario: Scenario = {
  ref: "w-rtl-places",
  title: "Word: right-to-left text is edited at every place",
  async run(h: Harness) {
    let abs = "";
    const opened = await h.step("rtl-0", "Open and type the texts", "Three paragraphs with Hebrew and Arabic text are typed after the first one.", async (s) => {
      const p = await projectWith(h, "Word RTL QA", [["edit-docx", FILE]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      await clickText(paraIndex(P1), Array.from(P1).length);
      for (const [, text] of TEXTS) {
        await wordKey("Enter");
        await wordIdle();
        await typeText(text);
        await wordIdle();
        await fileShows(abs, (ps) => ps.some((x) => x.text === text), `"${text}" written to the file`);
      }
      await s.shot();
    });
    if (!opened) return;

    for (const [id, text] of TEXTS) {
      const chars = Array.from(text);
      const index = () => paraIndex(text);
      const inFile = (want: string) => fileShows(abs, (ps) => ps.some((x) => x.text === want), `"${want}" in the file`);
      const caretAt = (offset: number) => {
        const c = wordView().probe.caret();
        return !!c && c.paragraph === index() && c.offset === offset;
      };

      await h.step(`rtl-${id}-click`, "Click, type and delete at every place", `A click at each offset 0 to ${chars.length} of the text puts the caret there; a typed letter stands there in the file, and Backspace takes it out again.`, async (s) => {
        forgetRefusals();
        const xs: number[] = [];
        for (let at = 0; at <= chars.length; at++) {
          await wordIdle();
          const i = index();
          xs.push(Math.round((await placePoint(i, at)).x));
          await clickText(i, at);
          s.check(caretAt(at), `offset ${at}: the caret is at ${JSON.stringify(wordView().probe.caret())}`);
          await typeText("x");
          const typed = [...chars.slice(0, at), "x", ...chars.slice(at)].join("");
          const ok = await inFile(typed).then(() => true, () => false);
          s.check(ok, `offset ${at}: "x" stands there in the file`);
          if (!ok) {
            const now = bodyParas(await documentXml(abs)).map((x) => x.text);
            throw new Error(`the file has ${JSON.stringify(now)}`);
          }
          await wordKey("Backspace");
          await inFile(text);
        }
        s.check(!refusals().length, `no refusal (${JSON.stringify(refusals())})`);
        s.note(`x of the offsets: ${xs.join(", ")}`);
        await s.shot();
      });

      await h.step(`rtl-${id}-keys`, "The arrow keys stop at every place", "From the start, each → goes one character on; each ← goes back.", async (s) => {
        await wordIdle();
        await clickText(index(), 0);
        for (let at = 1; at <= chars.length; at++) {
          await wordKey("ArrowRight");
          s.check(caretAt(at), `→ ${at}: ${JSON.stringify(wordView().probe.caret())}`);
        }
        for (let at = chars.length - 1; at >= 0; at--) {
          await wordKey("ArrowLeft");
          s.check(caretAt(at), `← ${at}: ${JSON.stringify(wordView().probe.caret())}`);
        }
      });

      await h.step(`rtl-${id}-range`, "A selection inside is deleted, ⌘Z brings it back", "The characters 1 to 3 are selected, deleted and restored.", async (s) => {
        await wordIdle();
        const i = index();
        await clickText(i, 1);
        await clickText(i, 3, true);
        await wordKey("Delete");
        await inFile([...chars.slice(0, 1), ...chars.slice(3)].join(""));
        await wordKey("z", { meta: true });
        await inFile(text);
        await wordIdle();
        s.check(paraText(index()).normalize("NFC") === text.normalize("NFC"), "the page shows the text again");
      });
    }
  },
};

export default scenario;
