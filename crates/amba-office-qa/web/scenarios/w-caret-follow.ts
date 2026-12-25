/**
 * The caret of a document, with nothing typed, while somebody else changes the file: a paragraph put
 * above it (`edit-docx`), the same in a header (`hdr-txbx-docx`), and its own paragraph removed. The
 * next letter goes into the paragraph the user clicked in, wherever that is by now; where that cannot
 * be told there is no caret, a key writes nothing and says why, and the view has not scrolled.
 *
 * What was written is read from the file on the disk.
 */
import { byTestId, frames, sleep, waitFor } from "../dom";
import { closeAll, fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { host, type QaDocument } from "../host";
import type { Scenario } from "../scenario";
import { bodyParas, clickText, documentXml, layoutVersion, noNotice, notice, paraIndex, paraText, storyOf, typeText, wordIdle, wordReady, wordView } from "../word";
import type { OtherWriter } from "./w-keep-text";

const FILE = "desk/Van ban con tro.docx";
const HEADER_FILE = "desk/Dau trang con tro.docx";
const HEADER_PART = "word/header1.xml";
const P2 = "Đoạn hai nối vào đây.";
const AFTER_BREAK = "Sau ngắt trang là đoạn này.";
const HEADER = "Đầu trang kiểm tra";
const ADDED = "Đoạn của người khác.";
/** Longer than the pause after which typed text is saved. */
const PAUSE_MS = 1500;
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STEPS: Array<[id: string, short: string]> = [
  ["wc-1", "A paragraph is added above the caret"],
  ["wc-2", "The caret is in a header"],
  ["wc-3", "The caret's paragraph is removed"],
];

const nfc = (s: string) => s.normalize("NFC");

/** The text of each paragraph of a part, in document order. */
async function partParas(abs: string, part: string): Promise<string[]> {
  const xml = await zipPart(abs, part);
  if (xml === null) throw new Error(`${part} missing`);
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "p")).map((p) => nfc(Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("")));
}

export const wordCaretFollow = (other: OtherWriter): Scenario => ({
  ref: "w-caret-follow",
  title: "The caret stays in its paragraph when somebody else wrote the document",
  async run(h: Harness) {
    h.stepDeadlineMs = 90_000;
    const p = await projectWith(h, "Word caret follow QA", [["edit-docx", FILE, ["wc-1", "wc-3"]], ["hdr-txbx-docx", HEADER_FILE, ["wc-2"]]]);
    const doc = (path: string): QaDocument => ({ projectId: p.project.id, path });
    const caret = () => wordView().probe.caret();
    const caretBar = () => wordView().el.querySelector('[data-caret="true"]');
    const pages = () => byTestId("word-pages-body", wordView().el)!;

    /** The one open document: every open one keeps a view of its own. */
    async function open(path: string) {
      await closeAll();
      await openFromTree(path);
      await wordReady();
      await waitFor(() => wordView().layout.value?.pageCount === 2, "both pages of the document", 20_000);
    }
    const caretIs = (paragraph: number, offset: number) => waitFor(() => caret()?.paragraph === paragraph && caret()?.offset === offset, `the caret at ${paragraph}:${offset}`, 10_000);

    /** Runs `change` on the shown version; resolves once the page shows what it wrote. */
    async function theirs(change: (base: string) => Promise<unknown>) {
      const base = layoutVersion();
      await change(base);
      await waitFor(() => layoutVersion() !== base, "the other writer's version on the page", 20_000);
    }
    async function verify(s: StepContext, abs: string) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    await h.step(...STEPS[0], "The caret stands in the second paragraph while somebody else puts a paragraph above it. One letter is typed: in the file it is in the second paragraph's text, and the new paragraph is as they wrote it.", async (s) => {
      await open(FILE);
      const i = paraIndex(P2);
      await clickText(i, 4);
      await caretIs(i, 4);
      const abs = p.abs(FILE);
      const before = bodyParas(await documentXml(abs)).map((x) => x.text);
      await theirs((base) => other.insertBefore(doc(FILE), i, paraText(i), ADDED, base));
      await caretIs(i + 1, 4);
      s.check(paraText(i + 1) === P2, `the caret is in "${paraText(i + 1)}"`);
      await s.shot("caret-moved");
      await typeText("X");
      const mine = nfc("ĐoạnX hai nối vào đây.");
      const now = await waitFor(async () => {
        const texts = bodyParas(await documentXml(abs)).map((x) => x.text);
        return texts.some((t) => t.includes("X")) ? texts : null;
      }, "the letter in the file", 10_000);
      const want = before.flatMap((t) => (t === nfc(P2) ? [nfc(ADDED), mine] : [t]));
      s.check(now.join("|") === want.join("|"), `the file: ${now.join(" | ")}`);
      await wordIdle();
      s.check(!byTestId("word-held", wordView().el), "nothing is left to save");
      await verify(s, abs);
    });

    await h.step(...STEPS[1], "The caret stands in the header while somebody else puts a line above it there. One letter is typed: in the header's part it is in the old line, and the body is as it was.", async (s) => {
      await open(HEADER_FILE);
      const abs = p.abs(HEADER_FILE);
      const i = paraIndex(HEADER);
      // A double click in the band opens the headers for typing.
      await sleep(550);
      const v = wordView();
      const f = v.layout.value!.fragments.find((x) => x.paragraph === i && x.page === 0);
      if (!f) throw new Error("the header is not drawn on page 1");
      const page = v.el.querySelector<HTMLElement>('.wpv-page[data-page="0"]')!;
      const r = page.getBoundingClientRect();
      const k = v.scale.value;
      page.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, button: 0, clientX: r.left + (f.rect.x + 10) * k, clientY: r.top + (f.rect.y + f.rect.h / 2) * k }));
      await waitFor(() => wordView().stories.hfMode.value, "the headers open for typing", 5000);
      await clickText(i, 3);
      await caretIs(i, 3);
      const body = await documentXml(abs);
      await theirs((base) => other.insertBefore(doc(HEADER_FILE), storyOf(i)!.index, HEADER, ADDED, base, HEADER_PART));
      await waitFor(() => caret()?.offset === 3 && paraText(caret()!.paragraph) === HEADER, "the caret in its own line", 10_000);
      s.check(storyOf(caret()!.paragraph)?.part === HEADER_PART, "the caret is in the header");
      await typeText("X");
      const now = await waitFor(async () => {
        const texts = await partParas(abs, HEADER_PART);
        return texts.some((t) => t.includes("X")) ? texts : null;
      }, "the letter in the header's part", 10_000);
      s.check(now.join("|") === nfc(`${ADDED}|ĐầuX trang kiểm tra`), `the header: ${now.join(" | ")}`);
      await wordIdle();
      s.check((await documentXml(abs)) === body, "the body is as it was");
      await verify(s, abs);
    });

    await h.step(...STEPS[2], "The caret stands on the second page and somebody else removes its paragraph: there is no caret, the view has not scrolled, a letter writes nothing and a notice says to click first.", async (s) => {
      await open(FILE);
      const abs = p.abs(FILE);
      pages().scrollTop = Math.max(0, wordView().tops.value[1] - 40);
      await frames(4);
      const i = paraIndex(AFTER_BREAK);
      await clickText(i, 3);
      await caretIs(i, 3);
      const top = pages().scrollTop;
      s.check(top > 0, `the view is scrolled (${Math.round(top)})`);
      const next = paraText(i + 1);
      await theirs((base) => other.remove(doc(FILE), i, paraText(i), next, base));
      await wordIdle();
      await frames(4);
      s.check(!caret() && !wordView().selection.range.value && !caretBar(), "there is no caret and no selection");
      s.check(pages().scrollTop === top, `the view stands where it was (${Math.round(pages().scrollTop)})`);
      await noNotice();
      const before = await fileBytes(abs);
      await typeText("X");
      const said = await waitFor(notice, "a notice about the letter", 5000);
      s.check(host().texts("word_edit_refused_caret").some((t) => said.includes(t)), `the notice: "${said}"`);
      await s.shot("no-caret");
      await sleep(PAUSE_MS);
      s.check(sameBytes(await fileBytes(abs), before), "nothing is written");
      s.check(!byTestId("word-held", wordView().el), "no text waits to be saved");
      s.check(pages().scrollTop === top, `the letter has not scrolled the view (${Math.round(pages().scrollTop)})`);
      const texts = bodyParas(await documentXml(abs)).map((x) => x.text);
      s.check(!texts.includes(nfc(AFTER_BREAK)) && texts.includes(nfc(next)), `the file is as the other writer left it: ${texts.join(" | ")}`);
    });
  },
});
