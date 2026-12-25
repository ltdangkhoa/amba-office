/**
 * The person inserts a new footnote or endnote at the caret, through the real
 * entry paths: a right click on the text and the "Insert footnote" row, and ⌥⌘D for an endnote.
 * `edit-docx` has no notes part, so the first insert creates `word/footnotes.xml` (with its
 * relationship and content type); the caret goes into the new note and typed text lands there.
 * ⌘Z takes the typing and then the whole insert back. On `word-notes-docx`, which has footnote 1,
 * a new note gets the next free id. The file passes the Office verifier after every write; after
 * it is closed and opened again the page draws the reference's label and the note's text. Run
 * with `--verify-layout` so every incremental layout is checked against a full one.
 */
import { click, frames, sleep, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { clickText, documentXml, forgetRefusals, paragraphs, paraIndex, paraText, placePoint, refusals, storyOf, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Chen chu thich.docx";
const NOTES = "desk/Co san chu thich.docx";
const PNG = "desk/wide.png";
const P1 = "Đoạn một của bài kiểm tra.";
const P2 = "Đoạn hai nối vào đây.";
const FOOT_TEXT = "Chú thích mới";
const END_TEXT = "Ghi chú cuối";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

const cps = (s: string) => Array.from(s);
const NFC = (s: string) => s.normalize("NFC");

/** The texts of a part's paragraphs, trimmed (a note starts with a space after its mark) and joined by `|` (NFC; separators read as empty and are left out). */
async function partText(abs: string, part: string): Promise<string | null> {
  const xml = await zipPart(abs, part);
  if (xml === null) return null;
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "p"))
    .map((p) => Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("").normalize("NFC"))
    .map((t) => t.trim())
    .filter((t) => t)
    .join("|");
}

/** The layout's note paragraphs of `kind` with their texts. */
function notesOf(kind: "footnote" | "endnote"): Array<{ id: string; text: string }> {
  if (!wordView().layout.value) return [];
  const out: Array<{ id: string; text: string }> = [];
  for (const [i, text] of paragraphs()) {
    const s = storyOf(i);
    if (s?.kind === kind) out.push({ id: s.note ?? "", text: NFC(text) });
  }
  return out;
}

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

/** A right click at a place of the text, then a click on menu row `id`. */
async function menuPick(paragraph: number, offset: number, id: string): Promise<void> {
  const p = await placePoint(paragraph, offset);
  const page = wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
  page.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  await waitFor(() => document.querySelector('[role="menu"]'), "the right-click menu", 5000);
  await frames(3);
  click(await menuItem(id));
  await frames(3);
}

const scenario: Scenario = {
  ref: "w-note-insert",
  title: "Word: insert a footnote or endnote at the caret",
  async run(h: Harness) {
    h.stepDeadlineMs = 180_000;
    let abs = "";
    let absNotes = "";
    const opened = await h.step("wni-0", "Open a file without notes", "edit-docx opens; it has no word/footnotes.xml or word/endnotes.xml.", async (s) => {
      const p = await projectWith(h, "Word Note Insert QA", [["edit-docx", FILE], ["word-notes-docx", NOTES], ["pic-png-wide", PNG]]);
      abs = p.abs(FILE);
      absNotes = p.abs(NOTES);
      await openFromTree(FILE);
      await wordReady();
      s.must(paraText(paraIndex(P1)) === P1, `the first paragraph reads "${P1}"`);
      s.check((await zipPart(abs, "word/footnotes.xml")) === null, "no footnotes part");
      s.check((await zipPart(abs, "word/endnotes.xml")) === null, "no endnotes part");
      await verified(s, abs);
    });
    if (!opened) return;

    const foot = await h.step("wni-1", "Insert footnote from the right-click menu and type it", "A click before the first paragraph's full stop, a right click and \"Insert footnote\" write the reference there and footnote 1 in a new word/footnotes.xml (relationship and content type added); the caret goes into the note and typed text is written there.", async (s) => {
      const i = paraIndex(P1);
      const at = cps(P1).length - 1;
      await clickText(i, at);
      forgetRefusals();
      await menuPick(i, at, "insert-footnote");
      const made = await waitFor(async () => ((await zipPart(abs, "word/footnotes.xml")) !== null ? true : null), "word/footnotes.xml written", 15_000).catch(() => false);
      s.must(made === true, `word/footnotes.xml is created${refusals().length ? ` (notice ${refusals()[0].key})` : ""}`);
      const doc = await documentXml(abs);
      s.check(/<w:footnoteReference w:id="1"\/>/.test(doc), "document.xml has the reference to footnote 1");
      s.check(/relationships\/footnotes" Target="footnotes\.xml"/.test((await zipPart(abs, "word/_rels/document.xml.rels")) ?? ""), "the main part relates to footnotes.xml");
      s.check(/PartName="\/word\/footnotes\.xml"[^>]*footnotes\+xml/.test((await zipPart(abs, "[Content_Types].xml")) ?? ""), "[Content_Types].xml has the footnotes override");
      await waitFor(() => (notesOf("footnote").some((n) => n.id === "1") ? true : null), "the new footnote laid out", 15_000);
      s.check(NFC(paraText(i)) === NFC(`${P1.slice(0, -1)}1.`), `the paragraph reads its label: "${paraText(i)}"`);
      await sleep(300);
      await typeText(FOOT_TEXT);
      await wordIdle();
      const typed = await waitFor(async () => ((await partText(abs, "word/footnotes.xml")) === FOOT_TEXT ? true : null), "the typed note written", 12_000).catch(() => false);
      s.check(typed === true, `footnotes.xml reads "${FOOT_TEXT}" (${await partText(abs, "word/footnotes.xml")})`);
      // The page lays the written file out again after the write.
      await waitFor(() => (notesOf("footnote").find((x) => x.id === "1")?.text === NFC(`1 ${FOOT_TEXT}`) ? true : null), "the typed note drawn", 15_000).catch(() => {});
      const n = notesOf("footnote").find((x) => x.id === "1");
      s.check(n?.text === NFC(`1 ${FOOT_TEXT}`), `the page draws the note "1 ${FOOT_TEXT}" (${n?.text})`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step("wni-2", "⌥⌘D inserts an endnote; ⌘Z takes it back", "A click at the end of the second paragraph and ⌥⌘D write endnote 1 in a new word/endnotes.xml; typed text goes into it; ⌘Z takes the typing back, a second ⌘Z the whole insert (the file is as before, the footnote kept).", async (s) => {
      await wordIdle();
      const i = paraIndex(P2);
      const before = await documentXml(abs);
      await clickText(i, cps(P2).length);
      await sleep(300);
      await wordKey("d", { meta: true, alt: true });
      const made = await waitFor(async () => ((await zipPart(abs, "word/endnotes.xml")) !== null ? true : null), "word/endnotes.xml written", 15_000).catch(() => false);
      s.must(made === true, "word/endnotes.xml is created");
      s.check(/<w:endnoteReference w:id="1"\/>/.test(await documentXml(abs)), "document.xml has the reference to endnote 1");
      await waitFor(() => (notesOf("endnote").length ? true : null), "the endnote laid out", 15_000);
      await sleep(300);
      await typeText(END_TEXT);
      await wordIdle();
      const typed = await waitFor(async () => ((await partText(abs, "word/endnotes.xml")) === END_TEXT ? true : null), "the typed endnote written", 12_000).catch(() => false);
      s.check(typed === true, `endnotes.xml reads "${END_TEXT}"`);
      await verified(s, abs);
      await wordKey("z", { meta: true });
      await wordIdle();
      await waitFor(async () => ((await partText(abs, "word/endnotes.xml")) === "" ? true : null), "the typing undone", 12_000).catch(() => {});
      await wordKey("z", { meta: true });
      await wordIdle();
      const gone = await waitFor(async () => ((await zipPart(abs, "word/endnotes.xml")) === null ? true : null), "the endnote undone", 12_000).catch(() => false);
      s.check(gone === true, "two ⌘Z remove the endnote and its part");
      s.check((await documentXml(abs)) === before, "document.xml is as before the endnote");
      s.check((await partText(abs, "word/footnotes.xml")) === FOOT_TEXT, "the footnote is kept");
      await verified(s, abs);
    });

    // Reopened before the second Word file is opened (the QA hook reads the last mounted Word view).
    if (foot) {
      await h.step("wni-4", "Reopen", "After the file is closed and opened again from the tree, the first paragraph draws the label 1 and the footnote reads \"1 Chú thích mới\".", async (s) => {
        // Away to an image and back: the viewer lays the saved file out again.
        await openFromTree(PNG);
        await sleep(600);
        await openFromTree(FILE);
        await wordReady();
        await waitFor(() => (notesOf("footnote").some((n) => n.id === "1") ? true : null), "the reopened layout with the footnote", 15_000);
        s.check(NFC(paraText(paraIndex(P1.slice(0, 10)))) === NFC(`${P1.slice(0, -1)}1.`), "the first paragraph draws the reference label");
        s.check(notesOf("footnote").find((n) => n.id === "1")?.text === NFC(`1 ${FOOT_TEXT}`), "the footnote text is drawn");
        s.check(!notesOf("endnote").length, "no endnote (it was undone)");
        await verified(s, abs);
        await s.shot();
      });
    }

    await h.step("wni-3", "A file with notes: the next free id", "In word-notes-docx (footnote 1 exists) the menu inserts footnote 2 at the end of its first body paragraph; the old note keeps its text.", async (s) => {
      await openFromTree(NOTES);
      await wordReady();
      let first = -1;
      for (const [k, text] of paragraphs()) {
        if (!storyOf(k) && text.trim()) {
          first = k;
          break;
        }
      }
      s.must(first >= 0, "a body paragraph with text");
      const old = await partText(absNotes, "word/footnotes.xml");
      const len = cps(paraText(first)).length;
      await clickText(first, len);
      await menuPick(first, len, "insert-footnote");
      const made = await waitFor(async () => (/<w:footnote w:id="2">/.test((await zipPart(absNotes, "word/footnotes.xml")) ?? "") ? true : null), "footnote 2 written", 15_000).catch(() => false);
      s.check(made === true, "footnotes.xml gains footnote 2");
      s.check(/<w:footnoteReference w:id="2"\/>/.test(await documentXml(absNotes)), "document.xml references footnote 2");
      await waitFor(() => (notesOf("footnote").some((n) => n.id === "2") ? true : null), "footnote 2 laid out", 15_000);
      s.check((await partText(absNotes, "word/footnotes.xml"))?.startsWith(old ?? "-") === true, "the existing footnote keeps its text");
      await verified(s, absNotes);
      await s.shot();
    });

  },
};

export default scenario;
