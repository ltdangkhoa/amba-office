/**
 * A spreadsheet range pasted where text or a table already is, on the synthetic `table-docx`
 * (a paragraph, a 3×3 table "R1C1".."R3C3", two paragraphs). ⌘V of an Excel-style HTML table
 * (put on the viewer's hidden input as the native `paste` event) with the caret in cell B2 fills
 * the table from there (text and bold, one row added at the bottom, the other cells untouched,
 * one undo step); with a word selected in the first paragraph it removes the word and puts a
 * table in its place in one write; one ⌘Z gives the word back, a second one the original bytes.
 * Checked in `word/document.xml` on disk and the Office verifier after each write.
 */
import { frames, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness, StepContext } from "../harness";
import { clickText, documentXml, fileShows, paraIndex, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Bang.docx";
const P1 = "Đoạn đầu trước bảng.";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const undo = async () => (await wordKey("z", { meta: true }), wordIdle());

/** The body's top-level tables as rows of cell elements. */
function tables(xml: string): Element[][][] {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const body = doc.getElementsByTagNameNS(W, "body")[0];
  return Array.from(body.children)
    .filter((e) => e.localName === "tbl")
    .map((t) =>
      Array.from(t.children)
        .filter((c) => c.localName === "tr")
        .map((tr) => Array.from(tr.children).filter((c) => c.localName === "tc")),
    );
}
const textOf = (tc: Element | undefined) => (tc ? Array.from(tc.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("") : "");
const grid = (t: Element[][] | undefined) => (t ?? []).map((r) => r.map(textOf));

/** ⌘V with an HTML table and its text on the viewer's hidden input. */
async function paste(html: string, text: string) {
  const input = await testId("word-type-input", wordView().el, 5000);
  input.focus({ preventScroll: true });
  const data = new DataTransfer();
  data.setData("text/html", html);
  data.setData("text/plain", text);
  input.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  await frames(2);
}

// 2 columns, 3 rows; the first cell is bold.
const FILL_HTML = '<meta charset="utf-8"><table><tr><td style="font-weight:700">Tên</td><td>Số</td></tr><tr><td>Cam</td><td>12</td></tr><tr><td>Quýt</td><td>7</td></tr></table>';
const FILL_TSV = "Tên\tSố\nCam\t12\nQuýt\t7";
const SMALL_HTML = '<meta charset="utf-8"><table><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></table>';
const SMALL_TSV = "1\t2\n3\t4";

const scenario: Scenario = {
  ref: "w3-table-paste",
  title: "Word tables: paste a range into a table cell and over a selection",
  async run(h: Harness) {
    let abs = "";
    let original: Uint8Array = new Uint8Array();
    let afterFill: Uint8Array = new Uint8Array();
    const filled = await h.step("w3tp-1", "A range pasted in cell B2 fills the table", "Click in cell B2 (R2C2) of the 3×3 table and paste a 2-column, 3-row range (bold first cell): the cells from B2 hold the range, a fourth row is added at the bottom, the other cells and the bold are kept or set as in the source, and it is one undo step.", async (s) => {
      const p = await projectWith(h, "Word Table Paste QA", [["table-docx", FILE]]);
      abs = p.abs(FILE);
      original = await fileBytes(abs);
      await openFromTree(FILE);
      await wordReady();
      await clickText(paraIndex("R2C2"), 0);
      await paste(FILL_HTML, FILL_TSV);
      const { xml } = await fileShows(abs, (_, x) => (tables(x)[0]?.length ?? 0) === 4, "the filled table written", 12_000);
      await wordIdle();
      const ts = tables(xml);
      s.check(ts.length === 1, `still one table (${ts.length})`);
      s.check(ts[0].length === 4 && ts[0].every((r) => r.length === 3), `4 rows of 3 cells: one row added (${ts[0].map((r) => r.length).join(",")})`);
      const g = grid(ts[0]);
      s.check(g[0].join("|") === "R1C1|R1C2|R1C3", `row 1 is untouched (${g[0].join("|")})`);
      s.check(g[1].join("|") === "R2C1|Tên|Số", `B2 and C2 hold the first source row (${g[1].join("|")})`);
      s.check(g[2].join("|") === "R3C1|Cam|12", `row 3 holds the second one (${g[2].join("|")})`);
      s.check(g[3].join("|") === "|Quýt|7", `the new row holds the third one (${g[3].join("|")})`);
      s.check(ts[0][1][1].getElementsByTagNameNS(W, "b").length > 0 && ts[0][1][2].getElementsByTagNameNS(W, "b").length === 0, "the bold of the source cell is kept, the next cell is plain");
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "fillTable", "the paste is one undo step");
      await verified(s, abs);
      afterFill = await fileBytes(abs);
      await s.shot();
    });
    if (!filled) {
      for (const [id, short] of [["w3tp-2", "A range pasted over a word replaces it"], ["w3tp-3", "One undo restores the word"], ["w3tp-4", "Undo restores the original table"]]) h.skip(id, short, "", "skipped: step w3tp-1 failed");
      return;
    }

    await h.step("w3tp-2", "A range pasted over a selected word replaces the word", "Select the word \"đầu\" of the first paragraph and paste a 2×2 range: the word is gone, the paragraph is split around a new table, in one write.", async (s) => {
      await waitFor(() => (wordView().layout.value?.tables?.[0] ? Math.max(...wordView().layout.value!.tables![0].cells.map((c) => c.row)) + 1 : 0) === 4, "the layout with the filled table", 10_000);
      const para = paraIndex(P1);
      await clickText(para, 5);
      await clickText(para, 8, true);
      s.must(!!wordView().selection.range.value, "the word is selected");
      await paste(SMALL_HTML, SMALL_TSV);
      const { xml } = await fileShows(abs, (_, x) => tables(x).length === 2, "the table written over the word", 12_000);
      await wordIdle();
      const ts = tables(xml);
      s.check(grid(ts[0]).map((r) => r.join("|")).join("/") === "1|2/3|4", `the new table is first, with the pasted cells (${grid(ts[0]).map((r) => r.join("|")).join("/")})`);
      s.check(grid(ts[1])[1]?.join("|") === "R2C1|Tên|Số", "the filled table follows, unchanged");
      s.check(!xml.includes("đầu"), "the selected word is gone from the file");
      s.check(xml.includes("Đoạn ") && xml.includes(" trước bảng."), "the text around the word is kept");
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "newTable", "the replace is one undo step");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3tp-3", "One undo restores the word", "⌘Z once: the table is gone and the paragraph is whole again, byte for byte as before the paste.", async (s) => {
      await undo();
      await waitFor(async () => sameBytes(await fileBytes(abs), afterFill), "the bytes from before the paste back", 15_000);
      await wordIdle();
      const xml = await documentXml(abs);
      s.check(xml.includes("đầu"), "the word is back");
      s.check(tables(xml).length === 1, "only the filled table is left");
      s.check(sameBytes(await fileBytes(abs), afterFill), "one ⌘Z gives the file as it was before the paste");
      await verified(s, abs);
    });

    await h.step("w3tp-4", "Undo restores the original table", "⌘Z again: the filled cells and the added row are gone; the file is byte for byte the original.", async (s) => {
      await undo();
      await waitFor(async () => sameBytes(await fileBytes(abs), original), "the original bytes back", 15_000);
      await wordIdle();
      s.check(sameBytes(await fileBytes(abs), original), "the file is byte for byte the original");
      s.check((tables(await documentXml(abs))[0]?.length ?? 0) === 3, "the table has its 3 rows again");
    });
  },
};

export default scenario;
