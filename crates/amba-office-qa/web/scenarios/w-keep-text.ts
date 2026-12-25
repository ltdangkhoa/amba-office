/**
 * Text typed in a document while somebody else writes the file (`edit-docx`: three paragraphs, a
 * page break, two more, a table). The second writer goes past the editor, right as the text is
 * typed, so that the text's own save meets a file that is no longer the one it was typed on. The
 * text stays and says why; only a click writes it, and only into its own unchanged paragraph;
 * otherwise it is there to be copied. A file that is only held for a moment gets the text by
 * itself. A closed file offers the text.
 *
 * After every step the file is read from the disk: nothing is written that was not asked for.
 */
import { byTestId, click, sleep, waitFor } from "../dom";
import { closeFile, fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness, StepContext } from "../harness";
import { host, type QaDocument } from "../host";
import type { Scenario } from "../scenario";
import { bodyParas, clickText, documentXml, fileShows, layoutVersion, paraIndex, paraText, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";

const FILE = "desk/Van ban giu chu.docx";
const P1 = "Đoạn một của bài kiểm tra.";
const P2 = "Đoạn hai nối vào đây.";
const P3 = "Đoạn ba có chữ đậm.";
/** Longer than the pause after which typed text is saved. */
const PAUSE_MS = 1500;
/** Longer than the pause of a write that found the file busy. */
const FREE_MS = 15_000;
const STEPS: Array<[id: string, short: string]> = [
  ["wk-1", "The file is held for a moment"],
  ["wk-2", "Somebody else changes another paragraph"],
  ["wk-3", "Somebody else changes the same paragraph"],
  ["wk-4", "Somebody else removes the paragraph"],
  ["wk-5", "Several lines typed before the refusal"],
  ["wk-6", "Close with a text that is not saved"],
];

/** A writer other than the editor on screen. `paragraph` is the body paragraph, read as `expected`,
 * and `base` the version it changes; each rejects when nothing was written. */
export interface OtherWriter {
  setText(f: QaDocument, paragraph: number, expected: string, text: string, base: string): Promise<unknown>;
  /** Removes `paragraph`; `next` is the text of the one after it. */
  remove(f: QaDocument, paragraph: number, expected: string, next: string, base: string): Promise<unknown>;
  /** Puts a paragraph `added` before `paragraph`; `part` is its header's or footer's part (body: none). */
  insertBefore(f: QaDocument, paragraph: number, expected: string, added: string, base: string, part?: string): Promise<unknown>;
  /** What the app shows about text a closed file did not get; null when it shows nothing. */
  keptNotice(): HTMLElement | null;
}

const nfc = (s: string | null | undefined) => (s ?? "").normalize("NFC");

export const wordKeepText = (other: OtherWriter): Scenario => ({
  ref: "w-keep-text",
  title: "Text typed in a document stays when somebody else wrote the file",
  async run(h: Harness) {
    h.stepDeadlineMs = 90_000;
    const p = await projectWith(h, "Word keep text QA", [["edit-docx", FILE]]);
    const abs = p.abs(FILE);
    const file: QaDocument = { projectId: p.project.id, path: FILE };
    const bar = () => byTestId("word-held", wordView().el);
    const kept = () => nfc(byTestId("word-held-text", wordView().el)?.textContent);
    const why = () => nfc(byTestId("word-held-why", wordView().el)?.textContent);
    const texts = async () => bodyParas(await documentXml(abs)).map((x) => x.text);
    const barState = (state: string) => waitFor(() => bar()?.dataset.state === state, `the bar saying "${state}"`, 10_000);

    /** Types with `keys` before `offset` of the paragraph starting `start`, while `change` writes to the file. */
    async function typeDuring(start: string, offset: number, keys: () => Promise<void>, change: (base: string) => Promise<unknown>): Promise<void> {
      await wordIdle();
      await clickText(paraIndex(start), offset);
      const theirs = change(layoutVersion());
      await keys();
      await theirs;
      await waitFor(bar, "the bar of a text that is not saved", 10_000);
    }
    const setText = (start: string, text: string) => {
      const i = paraIndex(start);
      const was = paraText(i);
      return (base: string) => other.setText(file, i, was, text, base);
    };

    /** A pause writes nothing, and the text is still there. */
    async function stays(s: StepContext, mine: string) {
      const before = await fileBytes(abs);
      await sleep(PAUSE_MS);
      s.check(kept() === nfc(mine), `the bar holds "${mine}" ("${kept()}")`);
      s.check(sameBytes(await fileBytes(abs), before), "nothing is written by itself");
    }

    async function save() {
      const b = await waitFor(() => {
        const el = byTestId("word-held-save", wordView().el) as HTMLButtonElement | null;
        return el && !el.disabled ? el : null;
      }, "the save button", 10_000);
      click(b);
      await waitFor(() => !bar(), "the bar to go", 15_000);
      await wordIdle();
    }
    async function discard() {
      click(byTestId("word-held-discard", wordView().el)!);
      await waitFor(() => !bar(), "the bar to go", 5000);
    }

    async function verify(s: StepContext) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }
    const skipFrom = (n: number, failed: string) => STEPS.slice(n).forEach(([id, short]) => h.skip(id, short, "", `skipped: step ${failed} failed`));

    let ok = await h.step(...STEPS[0], "The file is held by another writer right as a letter is typed: the letter stays on the page, nothing is written. Once the file is free it is written by itself.", async (s) => {
      await openFromTree(FILE);
      await wordReady();
      await clickText(paraIndex(P1), 4);
      const before = await fileBytes(abs);
      const held = host().hold(file, true);
      try {
        await typeText("A");
        await held;
        await sleep(PAUSE_MS);
        s.check(sameBytes(await fileBytes(abs), before), "nothing is written while the file is held");
        s.check(!!wordView().typing.session.value, "the text is still open on the page");
        await s.shot("keep-text-busy");
      } finally {
        await host().hold(file, false);
      }
      await fileShows(abs, (paras) => paras.some((x) => x.text === nfc("ĐoạnA một của bài kiểm tra.")), "the letter in the file", FREE_MS);
      s.check(!bar(), "no bar: there was nothing to ask");
      await verify(s);
    });
    if (!ok) return skipFrom(1, "wk-1");

    ok = await h.step(...STEPS[1], "Text is typed in the first paragraph while somebody else changes the third: the text stays and a bar says it is not saved. Keys go on into it, a pause writes nothing. \"Save\" writes it, and the other change is still there.", async (s) => {
      await typeDuring("ĐoạnA một", 5, () => typeText("B"), setText(P3, "Dòng của người khác."));
      await barState("same");
      await typeText("C");
      await stays(s, "ĐoạnABC một của bài kiểm tra.");
      const held = await texts();
      s.check(held.includes(nfc("Dòng của người khác.")) && !held.some((t) => t.includes("ABC")), `the file before saving: ${held.join(" | ")}`);
      await s.shot("keep-text-bar");
      await save();
      const now = await texts();
      s.check(now.includes(nfc("ĐoạnABC một của bài kiểm tra.")) && now.includes(nfc("Dòng của người khác.")), `the file after saving: ${now.join(" | ")}`);
      await verify(s);
    });
    if (!ok) return skipFrom(2, "wk-2");

    ok = await h.step(...STEPS[2], "Text is typed in a paragraph that somebody else changes at the same time: the bar shows their text, there is a button to copy mine and none to save it. Discard keeps theirs.", async (s) => {
      await typeDuring(P2, 4, () => typeText("X"), setText(P2, "Bản của người khác."));
      await barState("changed");
      s.check(why().includes(nfc("Bản của người khác.")), `the bar shows their text: ${why()}`);
      await stays(s, "ĐoạnX hai nối vào đây.");
      s.check(!!byTestId("word-held-copy", wordView().el) && !byTestId("word-held-save", wordView().el), "copy is there, save is not");
      await s.shot("keep-text-changed");
      const before = await fileBytes(abs);
      await discard();
      await sleep(PAUSE_MS);
      s.check(sameBytes(await fileBytes(abs), before), "the file is as the other writer left it");
      s.check(paraIndex("Bản của người khác.") > 0, "the page shows their text");
    });
    if (!ok) return skipFrom(3, "wk-3");

    ok = await h.step(...STEPS[3], "Text is typed in a paragraph that somebody else removes: the bar keeps the text to be copied, and the file does not get it.", async (s) => {
      const i = paraIndex("Bản của người khác.");
      const [was, next] = [paraText(i), paraText(i + 1)];
      await typeDuring("Bản của người khác.", 3, () => typeText("Y"), (base) => other.remove(file, i, was, next, base));
      await barState("gone");
      await stays(s, "BảnY của người khác.");
      s.check(!byTestId("word-held-save", wordView().el), "there is no button to save it");
      s.check(!(await texts()).some((t) => t.includes(nfc("Bản"))), "the paragraph is gone from the file");
      await s.shot("keep-text-gone");
      await discard();
    });
    if (!ok) return skipFrom(4, "wk-4");

    ok = await h.step(...STEPS[4], "Text, Enter and more text are typed while somebody else changes another paragraph: all of it is kept as one text, and \"Save\" writes both paragraphs as one undo step.", async (s) => {
      const keys = async () => {
        await typeText("1");
        await wordKey("Enter");
        await typeText("2");
      };
      await typeDuring("ĐoạnABC", 7, keys, setText("Dòng của người khác.", "Dòng sửa lần hai."));
      await barState("same");
      await stays(s, "ĐoạnABC1\n2 một của bài kiểm tra.");
      const steps = wordView().editor.undoStack.value.length;
      await save();
      const now = await texts();
      const at = now.indexOf(nfc("ĐoạnABC1"));
      s.check(at >= 0 && now[at + 1] === nfc("2 một của bài kiểm tra."), `the file after saving: ${now.join(" | ")}`);
      s.check(now.includes(nfc("Dòng sửa lần hai.")), "the other change is still there");
      s.check(wordView().editor.undoStack.value.length === steps + 1, "one undo step");
      await verify(s);
    });
    if (!ok) return skipFrom(5, "wk-5");

    await h.step(...STEPS[5], "The file is closed while a text is not saved: it is not written, and a notice of the app offers it.", async (s) => {
      s.check(!other.keptNotice(), "no such notice before");
      await typeDuring("ĐoạnABC1", 8, () => typeText("Đ"), setText("Dòng sửa lần hai.", "Dòng sau cùng."));
      await barState("same");
      const before = await fileBytes(abs);
      await closeFile(FILE);
      const notice = await waitFor(other.keptNotice, "the notice with the text", 10_000);
      s.check(nfc(notice.textContent).includes(nfc("ĐoạnABC1Đ")), `the notice: ${notice.textContent}`);
      s.check(sameBytes(await fileBytes(abs), before), "the file is as the other writer left it");
      await s.shot("keep-text-closed");
    });
  },
});
