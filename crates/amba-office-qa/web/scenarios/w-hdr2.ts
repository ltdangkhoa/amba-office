/**
 * Headers and footers, on the synthetic `hdr-first-docx` (three pages, a default header holding a 2×2 table
 * "Mã hiệu | Ngày / BM-01 | 20/11", a default footer, no `w:titlePg`): a double click in the header
 * band, the bar's "Trang đầu khác" toggle gives the section an empty first header and footer and turns
 * `w:titlePg` on (the layout then draws them on page 1 only); text typed on page 1 reaches the first
 * header, text typed in the table on page 2 reaches the default one; a row added below and deleted
 * again in the header table, a TSV pasted into a header cell, and ⌘Z walking all of it back byte for
 * byte; the toggle turns off, ⌘Z turns it on again and one more ⌘Z gives the original file byte for byte. Checked in the parts on disk and the Office
 * verifier after each write (run with `--verify-layout`).
 */
import { frames, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipNames, zipPart } from "../files";
import { pressControl, pickControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { clickText, documentXml, notice, placePoint, paraIndex, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Dau trang dau.docx";
const HDR = "word/header1.xml";
const FIRST = "word/header2.xml";
const COVER = "Bìa báo cáo";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const PASTE_HTML = '<meta charset="utf-8"><table><tr><td>Mẫu</td><td>Số</td></tr><tr><td>X-9</td><td>7</td></tr></table>';
const PASTE_TSV = "Mẫu\tSố\nX-9\t7";

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

async function part(abs: string, name: string): Promise<string> {
  const x = await zipPart(abs, name);
  if (x === null) throw new Error(`${name} missing`);
  return x;
}

/** The first table of a part as rows of cell texts. */
async function grid(abs: string, name: string): Promise<string[][]> {
  const doc = new DOMParser().parseFromString(await part(abs, name), "application/xml");
  const tbl = doc.getElementsByTagNameNS(W, "tbl")[0];
  if (!tbl) return [];
  return Array.from(tbl.children)
    .filter((c) => c.localName === "tr")
    .map((tr) => Array.from(tr.children).filter((c) => c.localName === "tc").map((tc) => Array.from(tc.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("").normalize("NFC")));
}

const rows = (g: string[][]) => g.map((r) => r.join("|")).join("/");
const flat = (xml: string) => Array.from(new DOMParser().parseFromString(xml, "application/xml").getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("");
const exists = async (abs: string, name: string) => (await zipNames(abs)).includes(name);
const undo = async () => (await wordKey("z", { meta: true }), wordIdle());
const layout = () => wordView().layout.value!;

/** Scrolls page 2 into view and waits until it is painted (its header table is what the next steps click). */
async function showPage2(): Promise<void> {
  const el = await waitFor(() => wordView().el.querySelector<HTMLElement>('.wpv-page[data-page="1"]'), "page 2 in the view", 8000);
  el.scrollIntoView({ block: "start" });
  await sleep(400);
  await waitFor(() => wordView().textOf(1)?.lines.length, "page 2 painted", 15_000);
}

/** The typing session is gone: the write and its layout are shown, so the next click is not undone by the caret coming back. */
async function settled(): Promise<void> {
  await wordIdle();
  await sleep(1500);
}

/** The paragraph starting with `text`, once the layout (not only its first pages) has it. */
async function para(text: string): Promise<number> {
  await waitFor(() => {
    try {
      paraIndex(text);
      return true;
    } catch {
      return false;
    }
  }, `"${text}" in the layout: ${JSON.stringify(layout().fragments.map((f) => [f.page, f.paragraph >= (layout().storyBase ?? 1e12) ? "s" : "b", f.text.slice(0, 12)]))} pages ${layout().pageCount} ${JSON.stringify(layout().partial ?? null)}`, 15_000);
  return paraIndex(text);
}

/** A double click at page point (x, y) of page 1. */
async function dblclickAt(x: number, y: number): Promise<void> {
  await sleep(550);
  const v = wordView();
  const page = v.el.querySelector<HTMLElement>('.wpv-page[data-page="0"]')!;
  const r = page.getBoundingClientRect();
  const k = v.scale.value;
  page.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, button: 0, clientX: r.left + x * k, clientY: r.top + y * k }));
  await frames(2);
  await sleep(200);
}

/** ⌘V of an HTML table and its text on the viewer's hidden input. */
async function paste(html: string, text: string) {
  const input = await testId("word-type-input", wordView().el, 5000);
  input.focus({ preventScroll: true });
  const data = new DataTransfer();
  data.setData("text/html", html);
  data.setData("text/plain", text);
  input.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  await frames(2);
}

/** The layout paragraph id of the first story paragraph of `partName`. */
function storyParagraph(partName: string): number {
  const l = layout();
  const i = l.stories?.findIndex((s) => s.part === partName && s.index === 0) ?? -1;
  if (i < 0 || l.storyBase === undefined) throw new Error(`${partName} is not in the layout`);
  return l.storyBase + i;
}

const scenario: Scenario = {
  ref: "w-hdr2",
  title: "Word headers: different first page, header table rows and paste",
  async run(h: Harness) {
    let abs = "";
    let hdr0 = "";
    let original: Uint8Array = new Uint8Array();
    let afterTypes: Uint8Array = new Uint8Array();
    let afterAdd: Uint8Array = new Uint8Array();
    let afterDel: Uint8Array = new Uint8Array();
    const on = await h.step("whdr2-1", "Different first page gives page 1 its own header", "A double click in the header band, then the bar's \"Trang đầu khác\": w:titlePg is on, an empty first header and footer exist (parts, relationships, content types, first references), the default header and the body are untouched, and the layout draws the first set on page 1 only.", async (s) => {
      const p = await projectWith(h, "Word Header First QA", [["hdr-first-docx", FILE]]);
      abs = p.abs(FILE);
      original = await fileBytes(abs);
      await openFromTree(FILE);
      await wordReady();
      hdr0 = await part(abs, HDR);
      s.check(layout().pages.length === 3, `the file has 3 pages (${layout().pages.length})`);
      s.check(!/<w:titlePg/.test(await documentXml(abs)), "the fixture has no different first page");
      await dblclickAt(150, 50);
      await waitFor(() => wordView().stories.hfMode.value, "header/footer mode entered", 10_000);
      await pressControl("titlePage");
      await waitFor(() => exists(abs, FIRST), "the first header written", 15_000);
      await wordIdle();
      const doc = await documentXml(abs);
      s.check(/<w:titlePg\/>/.test(doc), "the section has w:titlePg");
      s.check(/<w:headerReference w:type="first"/.test(doc) && /<w:footerReference w:type="first"/.test(doc), "the section has first header and footer references");
      s.check(await exists(abs, "word/footer2.xml"), "word/footer2.xml exists");
      s.check(flat(await part(abs, FIRST)) === "" && flat(await part(abs, "word/footer2.xml")) === "", "the first header and footer are empty");
      s.check((await part(abs, HDR)) === hdr0, "the default header is unchanged");
      s.check(/Target="header2\.xml"/.test(await part(abs, "word/_rels/document.xml.rels")) && /PartName="\/word\/header2\.xml"/.test(await part(abs, "[Content_Types].xml")), "relationship and content type for header2.xml");
      await verified(s, abs);
      await waitFor(() => layout().pages[0]?.hfSlot === 1 && layout().pages[1]?.hfSlot === 0, "the layout with the first-page set on page 1", 12_000);
      s.check(layout().pages[0].titlePage === true, "page 1 reports different first page");
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "titlePage", "the switch is one undo step");
      await s.shot();
    });
    if (!on) {
      for (const [id, short] of [["whdr2-2", "Type on page 1 and page 2"], ["whdr2-3", "Header table rows"], ["whdr2-4", "Paste into a header cell"], ["whdr2-5", "Undo walks back"], ["whdr2-6", "Switch off and undo"]]) h.skip(id, short, "", "skipped: step whdr2-1 failed");
      return;
    }

    await h.step("whdr2-2", "Type on page 1 and on page 2", "Click in page 1's empty first header and type: it reaches header2.xml. Click at the end of \"BM-01\" in the table the other pages show and type: it reaches header1.xml only.", async (s) => {
      await showPage2();
      const bm = await para("BM-01");
      const diag = JSON.stringify({ frags: layout().fragments.filter((f) => f.paragraph === bm).map((f) => [f.page, f.rect, f.cell, f.start, f.end]), visible1: wordView().fragmentsOf(1).map((f) => [f.paragraph - (layout().storyBase ?? 0), f.text.slice(0, 6)]), pt: await placePoint(bm, 5), scale: wordView().scale.value });
      await clickText(bm, 5);
      await typeText("A");
      await wordIdle();
      await waitFor(async () => (await grid(abs, HDR))[1]?.[0] === "BM-01A", `the typed cell text written (diag ${diag}, notice "${notice()}", mode ${wordView().stories.hfMode.value}, session ${JSON.stringify(wordView().typing.session.value)}, page el ${!!wordView().el.querySelector('.wpv-page[data-page="1"]')})`, 12_000);
      s.check(rows(await grid(abs, HDR)) === "Mã hiệu|Ngày/BM-01A|20/11", `header1.xml table: ${rows(await grid(abs, HDR))}`);
      s.check(flat(await part(abs, FIRST)) === "", "the first header is still empty after the cell typing");
      await settled();
      wordView().el.querySelector<HTMLElement>('.wpv-page[data-page="0"]')!.scrollIntoView({ block: "start" });
      await sleep(400);
      const cp = storyParagraph(FIRST);
      const before = JSON.stringify({ frag: layout().fragments.filter((f) => f.paragraph === cp).map((f) => [f.page, f.rect]), vis0: wordView().fragmentsOf(0).map((f) => f.paragraph - (layout().storyBase ?? 0)), pt: await placePoint(cp, 0) });
      await clickText(cp, 0);
      const caretNow = JSON.stringify((wordView() as unknown as { caret: { position: () => unknown } }).caret.position());
      await typeText(COVER);
      await wordIdle();
      await waitFor(async () => flat(await part(abs, FIRST)) === COVER, `the first header written (before ${before}, caret ${caretNow}, notice "${notice()}", session ${JSON.stringify(wordView().typing.session.value)}, ver ${layout().fileVersion})`, 12_000);
      s.check(flat(await part(abs, FIRST)) === COVER, `header2.xml reads "${COVER}"`);
      s.check(rows(await grid(abs, HDR)) === "Mã hiệu|Ngày/BM-01A|20/11", "the default header table keeps its typed cell");
      const l = layout();
      const own = l.stories?.find((x) => x.part === FIRST);
      s.check(!!own, "the layout lists the first header's paragraph");
      await verified(s, abs);
      afterTypes = await fileBytes(abs);
      await s.shot();
    });

    await h.step("whdr2-3", "Add and delete a header table row", "In the header table, a click in \"20/11\" and Row below adds a row (3 rows, header1.xml only); with the caret in the new row, Delete row takes it away again.", async (s) => {
      await settled();
      await showPage2();
      await clickText(await para("20/11"), 5);
      await pickControl("table", "rowBelow");
      await waitFor(async () => (await grid(abs, HDR)).length === 3, "the new row written", 12_000);
      await wordIdle();
      s.check((await grid(abs, HDR)).length === 3 && (await grid(abs, HDR))[2].every((c) => c === ""), "a third, empty row was added");
      s.check(flat(await part(abs, FIRST)) === COVER, "the first header did not change");
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "table", "the row is one undo step");
      await verified(s, abs);
      afterAdd = await fileBytes(abs);
      await waitFor(() => (layout().storyTables?.[0]?.cells.length ?? 0) === 6, "the layout with the 3-row table", 12_000);
      await pickControl("table", "rowDelete");
      await waitFor(async () => (await grid(abs, HDR)).length === 2, "the row deleted", 12_000);
      await wordIdle();
      s.check(rows(await grid(abs, HDR)) === "Mã hiệu|Ngày/BM-01A|20/11", `the table is back to ${rows(await grid(abs, HDR))}`);
      await verified(s, abs);
      afterDel = await fileBytes(abs);
      await s.shot();
    });

    await h.step("whdr2-4", "Paste a range into a header cell", "With the caret in \"Mã hiệu\", paste a 2×2 HTML range: the table's four cells hold it, in header1.xml only, as one undo step.", async (s) => {
      await waitFor(() => (layout().storyTables?.[0]?.cells.length ?? 0) === 4, "the layout with the 2-row table", 12_000);
      await sleep(1500);
      await clickText(await para("Mã hiệu"), 0);
      await paste(PASTE_HTML, PASTE_TSV);
      await waitFor(async () => rows(await grid(abs, HDR)) === "Mẫu|Số/X-9|7", "the pasted range written", 12_000);
      await wordIdle();
      s.check(rows(await grid(abs, HDR)) === "Mẫu|Số/X-9|7", `header1.xml table: ${rows(await grid(abs, HDR))}`);
      s.check(flat(await part(abs, FIRST)) === COVER, "the first header did not change");
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "fillTable", "the paste is one undo step");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("whdr2-5", "Undo walks back byte for byte", "⌘Z three times: the paste, the row deletion and the row insertion are undone, each giving the file as it was after the step before.", async (s) => {
      await undo();
      await waitFor(async () => sameBytes(await fileBytes(abs), afterDel), "the file from before the paste", 15_000);
      s.check(true, "undo of the paste: the file as before it");
      await undo();
      await waitFor(async () => sameBytes(await fileBytes(abs), afterAdd), "the file from before the row deletion", 15_000);
      s.check((await grid(abs, HDR)).length === 3, "undo of the deletion: the row is back");
      await undo();
      await waitFor(async () => sameBytes(await fileBytes(abs), afterTypes), "the file from before the row insertion", 15_000);
      s.check(rows(await grid(abs, HDR)) === "Mã hiệu|Ngày/BM-01A|20/11", "undo of the insertion: two rows again");
      await verified(s, abs);
    });

    await h.step("whdr2-6", "Switch off and undo", "Walk the typing back (⌘Z twice), then the toggle off: w:titlePg is gone (the first parts stay), page 1 shows the default header again; ⌘Z turns it on again, and one more ⌘Z undoes the switch: the file is the original byte for byte.", async (s) => {
      await undo();
      await undo();
      await waitFor(async () => flat(await part(abs, FIRST)) === "", "the typing undone", 15_000);
      await pressControl("titlePage");
      await waitFor(async () => !/<w:titlePg/.test(await documentXml(abs)), "w:titlePg removed", 15_000);
      await wordIdle();
      s.check(await exists(abs, FIRST), "the first header part stays in the file");
      await waitFor(() => layout().pages[0]?.hfSlot === 0, "page 1 on the default set again", 12_000);
      await verified(s, abs);
      await undo();
      await waitFor(async () => /<w:titlePg\/>/.test(await documentXml(abs)), "w:titlePg back after undo", 15_000);
      await waitFor(() => layout().pages[0]?.hfSlot === 1, "page 1 on the first set again", 12_000);
      await verified(s, abs);
      // The switch's own undo, after the typing in its new header and in the default header was
      // undone by writing the text back (other bytes, same content): the original file again.
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "titlePage", "the switch on is the last undo step");
      await undo();
      await waitFor(async () => sameBytes(await fileBytes(abs), original), `the original file, byte for byte (notice "${notice()}")`, 15_000);
      s.check(!/<w:titlePg/.test(await documentXml(abs)) && !(await exists(abs, FIRST)), "undo of the switch: no w:titlePg and no first header part");
      s.check(wordView().editor.undoStack.value.length === 0, "the undo history is walked back to its start");
      await waitFor(() => layout().pages[0]?.hfSlot === 0, "page 1 on the default set", 12_000);
      await verified(s, abs);
    });
  },
};

export default scenario;
