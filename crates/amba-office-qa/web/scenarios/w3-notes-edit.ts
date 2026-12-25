/**
 * Footnote and endnote text is edited where the page draws it. The synthetic
 * `word-notes-docx` has footnote 1 at the bottom of
 * page 1 and endnote i after the text. A real click on the drawn note text puts the caret in the
 * note; typing, Enter and the Backspace join, ⌘B and ⌘Z write `word/footnotes.xml` (or
 * `endnotes.xml`) and nothing else; Backspace onto the note's own mark is refused with the note
 * message. After every step the file passes the Office verifier; run with `--verify-layout` so
 * every incremental layout is checked against a full one.
 */
import { sleep, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { documentXml, forgetRefusals, paragraphs, paraText, placePoint, refusals, storyOf, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Chu thich sua.docx";
const FOOT = "1 Chú thích cuối trang.";
const END = "i Chú thích cuối bài.";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

const cps = (s: string) => Array.from(s);
const NFC = (s: string) => s.normalize("NFC");

/** The layout paragraph (a note's story paragraph) whose text starts with `start`. */
function find(start: string): number | null {
  if (!wordView().layout.value) return null;
  for (const [i, text] of paragraphs()) if (NFC(text).startsWith(NFC(start))) return i;
  return null;
}

const at = (text: string, i: number) => NFC(paraText(i)) === NFC(text);

/** The texts of a part's non-empty paragraphs, joined by `|` (NFC). */
async function partText(abs: string, part: string): Promise<string> {
  const xml = await zipPart(abs, part);
  if (xml === null) throw new Error(`${part} missing`);
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "p"))
    .map((p) => Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("").normalize("NFC"))
    .filter((t) => t)
    .join("|");
}

/** A real click on the drawn note text: pointer events at the place before `offset` (scrolled into view). */
async function clickNote(paragraph: number, offset: number, shift = false): Promise<void> {
  await sleep(550);
  const v = wordView();
  const p0 = await placePoint(paragraph, offset);
  const page = v.el.querySelector<HTMLElement>(`.wpv-page[data-page="${p0.page}"]`)!;
  page.scrollIntoView({ block: "center" });
  await sleep(350);
  const p = await placePoint(paragraph, offset);
  const init = { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true, shiftKey: shift };
  page.dispatchEvent(new PointerEvent("pointerdown", init));
  window.dispatchEvent(new PointerEvent("pointerup", { ...init, buttons: 0 }));
  await sleep(150);
}

/** Runs `act` and waits until `want` holds for the layout, or a notice is shown: "done", the notice's key, or "nothing". */
async function attempt(want: () => boolean, act: () => Promise<void>): Promise<string> {
  forgetRefusals();
  await act();
  await wordIdle(15_000);
  return waitFor(() => (want() ? "done" : refusals().find((e) => e.key)?.key ?? null), "the edit in the layout", 5000).catch(() => "nothing");
}

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const scenario: Scenario = {
  ref: "w3-notes-edit",
  title: "Word: edit footnote and endnote text on the page",
  async run(h: Harness) {
    h.stepDeadlineMs = 180_000;
    let abs = "";
    let body = "";
    const opened = await h.step("wne-0", "Open the notes file", "The footnote and endnote texts are listed as note paragraphs the caret can reach, with their labels.", async (s) => {
      const p = await projectWith(h, "Word Notes Edit QA", [["word-notes-docx", FILE]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      const f = find(FOOT);
      s.must(f !== null, `the footnote reads "${FOOT}"`);
      s.check(storyOf(f!)?.kind === "footnote", "it is a footnote paragraph");
      const e = find(END);
      s.check(e !== null && storyOf(e)?.kind === "endnote", `the endnote reads "${END}"`);
      body = await documentXml(abs);
      await verified(s, abs);
      await s.shot();
    });
    if (!opened) return;

    await h.step("wne-1", "Type in the footnote", "A click at the end of the drawn footnote text and typed text go into word/footnotes.xml; Backspace takes it back; document.xml is untouched.", async (s) => {
      const i = find(FOOT)!;
      const typed = `${FOOT.slice(0, -1)} mới.`;
      const r = await attempt(() => at(typed, i), async () => {
        await clickNote(i, cps(FOOT).length - 1);
        await typeText(" mới");
      });
      s.check(r === "done", `typing reads "${typed}" (${r})`);
      const written = await waitFor(async () => ((await partText(abs, "word/footnotes.xml")) === typed.slice(1) ? true : null), "footnotes.xml written", 12_000).catch(() => false);
      s.check(written === true, `footnotes.xml reads "${typed.slice(1)}"`);
      s.check((await documentXml(abs)) === body, "document.xml is untouched");
      for (let k = 0; k < 4; k++) await wordKey("Backspace");
      const b = await attempt(() => at(FOOT, i), async () => {});
      s.check(b === "done", `Backspace takes it back (${b})`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step("wne-2", "Enter and join inside the footnote", "Enter in the footnote splits it into two paragraphs of the note; Backspace at the second's start joins them again.", async (s) => {
      const i = find(FOOT)!;
      const cut = cps("1 Chú thích").length;
      const first = cps(FOOT).slice(0, cut).join("");
      const second = cps(FOOT).slice(cut).join("");
      const e = await attempt(() => at(first, i) && at(second, i + 1), async () => {
        await clickNote(i, cut);
        await wordKey("Enter");
      });
      s.check(e === "done", `Enter gives "${first}" | "${second}" (${e})`);
      if (e === "done") {
        const parts = await partText(abs, "word/footnotes.xml");
        s.check(parts === `${first.slice(1)}|${second}`, `footnotes.xml holds two paragraphs ("${parts}")`);
        const j = await attempt(() => at(FOOT, i), () => wordKey("Backspace"));
        s.check(j === "done", `Backspace joins them again (${j})`);
      }
      s.check((await documentXml(abs)) === body, "document.xml is untouched");
      await verified(s, abs);
    });

    await h.step("wne-3", "Backspace onto the note's mark", "Backspace right after the footnote's own number is refused with the note message; the text does not change.", async (s) => {
      const i = find(FOOT)!;
      const r = await attempt(() => !at(FOOT, i), async () => {
        await clickNote(i, 1);
        await wordKey("Backspace");
      });
      s.check(r === "word_edit_refused_note", `Backspace after the mark is refused as a note (${r})`);
      s.check(at(FOOT, i), "the footnote is unchanged");
      await verified(s, abs);
    });

    await h.step("wne-4", "Bold and undo in the footnote", "⌘B with the caret inside a word of the footnote makes that word bold in footnotes.xml; ⌘Z writes it back.", async (s) => {
      const i = find(FOOT)!;
      const before = (await zipPart(abs, "word/footnotes.xml")) ?? "";
      await clickNote(i, 4);
      await wordKey("b", { meta: true });
      const bold = await waitFor(async () => (/<w:b\/>|<w:b /.test((await zipPart(abs, "word/footnotes.xml")) ?? "") ? true : null), "the bold written", 12_000).catch(() => false);
      s.check(bold === true, "footnotes.xml has a bold run");
      await wordIdle();
      await verified(s, abs);
      await wordKey("z", { meta: true });
      await wordIdle();
      const back = await waitFor(async () => ((await zipPart(abs, "word/footnotes.xml")) === before ? true : null), "the footnote written back", 12_000).catch(() => false);
      s.check(back === true, "⌘Z writes footnotes.xml back as it was");
      s.check((await documentXml(abs)) === body, "document.xml is untouched");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("wne-5", "Type in the endnote", "A click in the endnote text drawn after the body and typed text go into word/endnotes.xml.", async (s) => {
      const i = find(END)!;
      const typed = `${END.slice(0, -1)} thêm.`;
      const r = await attempt(() => at(typed, i), async () => {
        await clickNote(i, cps(END).length - 1);
        await typeText(" thêm");
      });
      s.check(r === "done", `typing reads "${typed}" (${r})`);
      const written = await waitFor(async () => ((await partText(abs, "word/endnotes.xml")) === typed.slice(1) ? true : null), "endnotes.xml written", 12_000).catch(() => false);
      s.check(written === true, `endnotes.xml reads "${typed.slice(1)}"`);
      s.check((await partText(abs, "word/footnotes.xml")) === FOOT.slice(1), "the footnote keeps its text");
      await verified(s, abs);
      await s.shot();
    });
  },
};

export default scenario;
