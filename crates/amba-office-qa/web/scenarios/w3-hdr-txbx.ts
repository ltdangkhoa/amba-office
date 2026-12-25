/**
 * Typing in headers, footers and text boxes of the Word page view, on the synthetic
 * `hdr-txbx-docx` (a header, a footer, a text box beside the second paragraph, two pages): a
 * double click in the header band enters header/footer mode (the body dims), typing there reaches
 * `word/header1.xml` and every page that uses it; the footer likewise; a click inside the text box
 * and typing reach its `w:txbxContent`; ⌘Z puts the header back; the body still takes typing.
 * Checked in the parts of the file on disk, the Office verifier after each write, and the layout
 * read back after the file was closed and opened again from the tree.
 */
import { byTestId, frames, sleep, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { bodyParas, clickText, documentXml, fileShows, paraIndex, paraText, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Hop chu.docx";
const PNG = "desk/pic.png";
const HEADER = "Đầu trang kiểm tra";
const FOOTER = "Chân trang kiểm tra";
const BOX = "Chữ trong hộp";
const P1 = "Đoạn thân bài thứ nhất.";
const HEADER_ADD = " - sửa";
const FOOTER_ADD = " - hết";
const BOX_ADD = " mới";
const BODY_ADD = " thêm";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

/** The text of a part's paragraphs, joined by `|` (NFC), in document order. */
async function partText(abs: string, part: string): Promise<string> {
  const xml = await zipPart(abs, part);
  if (xml === null) throw new Error(`${part} missing`);
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "p"))
    .map((p) => Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("").normalize("NFC"))
    .join("|");
}

/** The text of the first text box of the document. */
async function boxText(abs: string): Promise<string> {
  const doc = new DOMParser().parseFromString(await documentXml(abs), "application/xml");
  const box = doc.getElementsByTagNameNS(W, "txbxContent")[0];
  return Array.from(box?.getElementsByTagNameNS(W, "t") ?? []).map((t) => t.textContent ?? "").join("").normalize("NFC");
}

const dimmed = () => !!byTestId("word-hf-dim", wordView().el);
const inMode = () => wordView().stories.hfMode.value;

/** A double click in the painted header or footer text that starts with `text` (page 1). */
async function dblclickBand(text: string): Promise<void> {
  await sleep(550);
  const v = wordView();
  const id = paraIndex(text);
  const f = v.layout.value!.fragments.find((x) => x.paragraph === id && x.page === 0);
  if (!f) throw new Error(`no fragment of "${text}" on page 1`);
  const page = v.el.querySelector<HTMLElement>('.wpv-page[data-page="0"]')!;
  const r = page.getBoundingClientRect();
  const s = v.scale.value;
  page.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, button: 0, clientX: r.left + (f.rect.x + 10) * s, clientY: r.top + (f.rect.y + f.rect.h / 2) * s }));
  await frames(2);
  await sleep(200);
}

/** The painted text of page `page` (all its lines). */
const pageLines = (page: number) => (wordView().textOf(page)?.lines ?? []).map((l) => l.chars.map((c) => c.ch).join("")).join("\n");

const end = (text: string) => Array.from(text).length;

const scenario: Scenario = {
  ref: "w3-hdr-txbx",
  title: "Word headers, footers and text boxes",
  async run(h: Harness) {
    let abs = "";
    let docBefore = "";
    const opened = await h.step("w3h-1", "Type in the header", "A double click in the header band dims the body; text typed at the end of the header is written to word/header1.xml (and nowhere else), shows on both pages, and is still there after the file is closed and opened again.", async (s) => {
      const p = await projectWith(h, "Word Header Box QA", [["hdr-txbx-docx", FILE], ["pic-png", PNG]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      docBefore = (await zipPart(abs, "word/document.xml")) ?? "";
      s.check(wordView().layout.value?.pageCount === 2, "the fixture has two pages");
      await dblclickBand(HEADER);
      s.check(inMode() && dimmed(), "the double click entered header/footer mode and the body is dimmed");
      await clickText(paraIndex(HEADER), end(HEADER));
      await typeText(HEADER_ADD);
      await wordIdle();
      await waitFor(async () => (await partText(abs, "word/header1.xml")).includes(HEADER_ADD.trim()), "the header written", 12_000);
      s.check((await partText(abs, "word/header1.xml")) === `${HEADER}${HEADER_ADD}`, `header1.xml reads "${HEADER}${HEADER_ADD}"`);
      s.check((await zipPart(abs, "word/document.xml")) === docBefore, "document.xml is byte for byte as it was");
      s.check((await partText(abs, "word/footer1.xml")) === FOOTER, "the footer is untouched");
      await verified(s, abs);
      await wordKey("Escape");
      s.check(!inMode() && !dimmed(), "Esc leaves header/footer mode");
      // Away to the image and back: the viewer lays the saved file out again.
      await openFromTree(PNG);
      await sleep(600);
      await openFromTree(FILE);
      await wordReady();
      await waitFor(() => paraText(paraIndex(HEADER)) === `${HEADER}${HEADER_ADD}`, "the reopened layout with the typed header", 15_000);
      await waitFor(() => wordView().textOf(1)?.lines.length, "page 2 painted", 15_000);
      s.check(pageLines(0).includes(HEADER_ADD.trim()), "page 1 draws the typed header");
      s.check(pageLines(1).includes(HEADER_ADD.trim()), "page 2 draws it too (one header, both pages)");
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of [["w3h-2", "Type in the footer"], ["w3h-3", "Type in a text box"], ["w3h-4", "Undo restores the header"], ["w3h-5", "Body typing still works"]]) h.skip(id, short, "", "skipped: step w3h-1 failed");
      return;
    }

    await h.step("w3h-2", "Type in the footer", "A double click in the footer band, typing at its end: word/footer1.xml has it, the header keeps the first step's text.", async (s) => {
      await dblclickBand(FOOTER);
      s.check(inMode() && dimmed(), "the footer is in header/footer mode too");
      await clickText(paraIndex(FOOTER), end(FOOTER));
      await typeText(FOOTER_ADD);
      await wordIdle();
      await waitFor(async () => (await partText(abs, "word/footer1.xml")).includes(FOOTER_ADD.trim()), "the footer written", 12_000);
      s.check((await partText(abs, "word/footer1.xml")) === `${FOOTER}${FOOTER_ADD}`, `footer1.xml reads "${FOOTER}${FOOTER_ADD}"`);
      s.check((await partText(abs, "word/header1.xml")) === `${HEADER}${HEADER_ADD}`, "the header is as the first step left it");
      await verified(s, abs);
      await s.shot();
      await wordKey("Escape");
    });

    await h.step("w3h-3", "Type in a text box", "A click inside the text box puts the caret there (no mode); typed text is written inside its w:txbxContent, the file reopened shows it, and the paragraph that holds the box is unchanged.", async (s) => {
      const hostBefore = bodyParas(await documentXml(abs))[1]?.text.replace(BOX, "") ?? "";
      s.check(!inMode(), "no header/footer mode for a text box");
      await clickText(paraIndex(BOX), end(BOX));
      await typeText(BOX_ADD);
      await wordIdle();
      await waitFor(async () => (await boxText(abs)).includes(BOX_ADD.trim()), "the text box written", 12_000);
      s.check((await boxText(abs)) === `${BOX}${BOX_ADD}`, `the text box reads "${BOX}${BOX_ADD}"`);
      const hostAfter = bodyParas(await documentXml(abs))[1]?.text.replace(`${BOX}${BOX_ADD}`, "") ?? "";
      s.check(hostAfter === hostBefore, "the body paragraph around the box is unchanged");
      await verified(s, abs);
      await openFromTree(PNG);
      await sleep(600);
      await openFromTree(FILE);
      await wordReady();
      await waitFor(() => paraText(paraIndex(BOX)) === `${BOX}${BOX_ADD}`, "the reopened layout with the typed box text", 15_000);
      s.check(pageLines(0).includes(BOX_ADD.trim()), "the reopened page draws the typed box text");
      await s.shot();
    });

    await h.step("w3h-4", "Undo restores the header", "Typing in the header and then ⌘Z writes the header back as it was; the footer and the box keep their text.", async (s) => {
      const before = await partText(abs, "word/header1.xml");
      await dblclickBand(HEADER);
      await clickText(paraIndex(HEADER), end(`${HEADER}${HEADER_ADD}`));
      await typeText(" ZZ");
      await wordIdle();
      await waitFor(async () => (await partText(abs, "word/header1.xml")).endsWith("ZZ"), "the extra text written", 12_000);
      await wordKey("z", { meta: true });
      await wordIdle();
      await waitFor(async () => (await partText(abs, "word/header1.xml")) === before, "the header written back", 12_000);
      s.check((await partText(abs, "word/header1.xml")) === before, `header1.xml is "${before}" again`);
      s.check((await partText(abs, "word/footer1.xml")) === `${FOOTER}${FOOTER_ADD}`, "the footer keeps its text");
      s.check((await boxText(abs)) === `${BOX}${BOX_ADD}`, "the text box keeps its text");
      await verified(s, abs);
      await wordKey("Escape");
    });

    await h.step("w3h-5", "Body typing still works", "After leaving header/footer mode a click in the first paragraph and typed text reach document.xml as before, and the header is not touched.", async (s) => {
      s.check(!inMode(), "header/footer mode is off");
      const header = await partText(abs, "word/header1.xml");
      await clickText(paraIndex(P1), end(P1));
      await typeText(BODY_ADD);
      await wordIdle();
      const { paras } = await fileShows(abs, (ps) => !!ps.find((p) => p.text.startsWith(P1))?.text.includes(BODY_ADD.trim()), "the body text written", 12_000);
      s.check(paras[0].text === `${P1}${BODY_ADD}`, `the first paragraph reads "${P1}${BODY_ADD}"`);
      s.check((await partText(abs, "word/header1.xml")) === header, "the header was not touched by body typing");
      await verified(s, abs);
      await s.shot();
    });
  },
};

export default scenario;
