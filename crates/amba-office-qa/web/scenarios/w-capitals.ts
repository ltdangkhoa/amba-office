/**
 * A paragraph that is drawn in capitals keeps the letters of the file: typing, Backspace, deleting a
 * selection and ⌘Z work in it at the place of the caret, also after "ß", which is drawn as "SS". Every
 * result is read from the file on disk. `capitals-docx` has the two paragraphs below, each of one run,
 * the first with `w:caps`, the second with `w:smallCaps`.
 */
import { openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { clickText, fileShows, forgetRefusals, paraIndex, refusals, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Chu hoa.docx";
const TEXTS: Array<[id: string, text: string]> = [
  ["caps", "Straße và đường phố"],
  ["small", "Maß của tiếng Việt"],
];

const scenario: Scenario = {
  ref: "w-capitals",
  title: "Word: a paragraph drawn in capitals is edited with its own letters",
  async run(h: Harness) {
    let abs = "";
    const opened = await h.step("caps-0", "Open the document", "The two paragraphs have the letters of the file.", async (s) => {
      abs = (await projectWith(h, "Word Capitals QA", [["capitals-docx", FILE]])).abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      await wordIdle();
      for (const [, text] of TEXTS) s.check(paraIndex(text) >= 0, `"${text}" is found by its own letters`);
      await s.shot();
    });
    if (!opened) return;

    for (const [id, text] of TEXTS) {
      const chars = Array.from(text);
      const withTyped = (at: number, typed: string) => [...chars.slice(0, at), typed, ...chars.slice(at)].join("");
      const inFile = (want: string) => fileShows(abs, (ps) => ps.some((x) => x.text.normalize("NFC") === want.normalize("NFC")), `"${want}" in the file`);
      const behind = chars.indexOf("ß") + 1;

      await h.step(`${id}-type`, "Type at three places", "Letters typed at the start, behind the ß and at the end stand there in the file as they were typed; Backspace takes them out.", async (s) => {
        forgetRefusals();
        for (const at of [0, behind, chars.length]) {
          await wordIdle();
          await clickText(paraIndex(text), at);
          const c = wordView().probe.caret();
          s.check(c?.offset === at, `offset ${at}: the caret is at ${JSON.stringify(c)}`);
          await typeText("ßếơ");
          await inFile(withTyped(at, "ßếơ"));
          if (at === behind) await s.shot();
          for (let k = 0; k < 3; k++) await wordKey("Backspace");
          await inFile(text);
        }
        s.check(!refusals().length, `no refusal (${JSON.stringify(refusals())})`);
      });

      await h.step(`${id}-delete`, "Delete a selection with the ß, then ⌘Z", "The two letters before the ß and the ß go; ⌘Z brings them back.", async (s) => {
        await wordIdle();
        await clickText(paraIndex(text), behind - 3);
        await clickText(paraIndex(text), behind, true);
        await wordKey("Delete");
        await inFile([...chars.slice(0, behind - 3), ...chars.slice(behind)].join(""));
        await wordKey("z", { meta: true });
        await inFile(text);
        await wordIdle();
        s.check(paraIndex(text) >= 0, "the page has the text again");
        await s.shot();
      });
    }
  },
};

export default scenario;
