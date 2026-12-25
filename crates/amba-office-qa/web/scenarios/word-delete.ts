/**
 * Word deletion completeness: Delete at a paragraph's end, Backspace after a
 * page-break-only paragraph, a selection across paragraphs (one undo step, ⌘Z restores the
 * bytes) and a range into a table cell (refused), on the synthetic `edit-docx`.
 *
 * Driven from the file tree with pointer clicks at characters of the painted pages and keys on
 * the viewer's input; checked in `word/document.xml` of the file on disk and by the Office
 * verifier.
 */
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { sleep, waitFor } from "../dom";
import { bodyParas, clickText, documentXml, fileShows, noNotice, notice, paraIndex, paraText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Xoa.docx";
const P1 = "Đoạn một của bài kiểm tra.";
const P2 = "Đoạn hai nối vào đây.";
const P5 = "Sau ngắt trang là đoạn này.";
const P6 = "Đoạn sáu trước bảng.";
const CELL = "Ô một";

const len = (s: string) => Array.from(s).length;
const PAGE_BREAK = /<w:br [^>]*w:type="page"/;

const PARTS = ["[Content_Types].xml", "_rels/.rels", "word/_rels/document.xml.rels", "word/styles.xml", "word/document.xml"];
async function readParts(abs: string): Promise<Array<string | null>> {
  return Promise.all(PARTS.map((p) => zipPart(abs, p)));
}
async function partsDiffer(abs: string, before: Array<string | null>): Promise<string[]> {
  const now = await readParts(abs);
  return PARTS.filter((_, i) => now[i] !== before[i]);
}

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const scenario: Scenario = {
  ref: "word-delete",
  title: "Word deletion",
  async run(h: Harness) {
    let abs = "";
    const opened = await h.step("word-delete-1", "Delete at a paragraph's end joins the next", "Delete at a paragraph's end joins the next paragraph (file paragraph count −1, text joined).", async (s) => {
      const p = await projectWith(h, "Word Xoa QA", [["edit-docx", FILE]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      const before = bodyParas(await documentXml(abs)).length;
      const i = paraIndex(P1);
      await clickText(i, len(P1));
      await wordKey("Delete");
      const { paras } = await fileShows(abs, (ps) => ps.length === before - 1, "the join written to the file");
      s.check(paras.length === before - 1, `the file has ${paras.length} body paragraphs (was ${before})`);
      s.check(paras[0].text === P1 + P2, `the first paragraph is the two joined: "${paras[0].text}"`);
      await wordIdle();
      s.check(paraText(i).normalize("NFC") === P1 + P2, "the page shows the joined paragraph");
      await verified(s, abs);
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of [["word-delete-2", "Backspace after a page break"], ["word-delete-3", "Range delete, one undo step"], ["word-delete-4", "Range into a table cell refused"]]) h.skip(id, short, "", "skipped: step word-delete-1 failed");
      return;
    }

    await h.step("word-delete-2", "Backspace after a page-break-only paragraph removes the break", "Backspace after a page-break-only paragraph removes the break.", async (s) => {
      const xml0 = await documentXml(abs);
      s.must(PAGE_BREAK.test(xml0), "the file has its page break before");
      const pages0 = wordView().layout.value?.pageCount ?? 0;
      const before = bodyParas(xml0).length;
      await clickText(paraIndex(P5), 0);
      await wordKey("Backspace");
      const { paras, xml } = await fileShows(abs, (_ps, x) => !PAGE_BREAK.test(x), "the page break removed in the file");
      s.check(!PAGE_BREAK.test(xml), "no w:br page break left in document.xml");
      s.check(paras.length === before - 1, `the break-only paragraph went with it (${paras.length} paragraphs, was ${before})`);
      s.check(paras.some((p) => p.text === P5), "the paragraph after the break is kept");
      await wordIdle();
      const pages = await waitFor(() => (wordView().layout.value?.pageCount ?? 0) < pages0 && wordView().layout.value!.pageCount, "the view laid out without the break", 10_000).catch(() => wordView().layout.value?.pageCount ?? 0);
      s.check(pages < pages0, `the view lost the page (${pages} pages, was ${pages0})`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step("word-delete-3", "Range delete is one undo step; ⌘Z restores the bytes", "A multi-paragraph selection plus Delete removes the range as one undo step; ⌘Z restores the bytes.", async (s) => {
      await wordIdle();
      const bytes0 = await fileBytes(abs);
      const xml0 = await documentXml(abs);
      const parts0 = await readParts(abs);
      const before = bodyParas(xml0).length;
      const steps0 = wordView().editor.undoStack.value.length;
      const a = paraIndex(P5);
      const b = paraIndex(P6);
      await clickText(a, 4);
      await clickText(b, 5, true);
      s.must(!!wordView().selection.range.value, "a selection across the two paragraphs");
      await wordKey("Delete");
      const joined = Array.from(P5).slice(0, 4).join("") + Array.from(P6).slice(5).join("");
      const { paras } = await fileShows(abs, (ps) => ps.length === before - 1, "the range removed in the file");
      s.check(paras.some((p) => p.text === joined), `the two ends joined: "${joined}"`);
      await wordIdle();
      const added = wordView().editor.undoStack.value.slice(steps0).map((x) => x.kind);
      s.check(added.length === 1 && added[0] === "range", `one undo step for the deletion (${JSON.stringify(added)})`);
      await verified(s, abs);
      await s.shot("deleted");

      await wordKey("z", { meta: true });
      await waitFor(async () => sameBytes(await fileBytes(abs), bytes0), "⌘Z to restore the file's bytes", 10_000).catch(() => null);
      const back = await fileBytes(abs);
      const same = sameBytes(back, bytes0);
      const xmlBack = await documentXml(abs);
      s.check(same, `⌘Z restored the file byte for byte${same ? "" : ` (document.xml ${xmlBack === xml0 ? "identical" : "differs"}; ${back.length} vs ${bytes0.length} bytes)`}`);
      if (!same) {
        const diff = Array.from(back).flatMap((b, k) => (b !== bytes0[k] ? [k] : []));
        s.note(`parts that differ after ⌘Z: ${(await partsDiffer(abs, parts0)).join(", ") || "none (only the zip container differs)"}; ${diff.length} bytes differ at offsets ${diff.slice(0, 12).join(",")}`);
      }
      s.check(bodyParas(xmlBack).some((p) => p.text === P5) && bodyParas(xmlBack).some((p) => p.text === P6), "both paragraphs are back");
      await s.shot("undone");
    });

    await h.step("word-delete-4", "A range into a table cell is refused; file unchanged", "A range into a table cell is refused and the file is unchanged.", async (s) => {
      await wordIdle();
      const bytes0 = await fileBytes(abs);
      await clickText(paraIndex(P6), 3);
      await clickText(paraIndex(CELL), 2, true);
      s.must(!!wordView().selection.range.value, "a selection from the paragraph into the first cell");
      await noNotice();
      await wordKey("Delete");
      const shown = await waitFor(() => notice() || null, "a refusal notice", 5000).catch(() => "");
      s.check(!!shown, `the view says it is refused: "${shown}"`);
      await s.shot();
      await sleep(1500);
      await wordIdle();
      s.check(sameBytes(await fileBytes(abs), bytes0), "the file is unchanged");
    });
  },
};

export default scenario;
