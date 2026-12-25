/**
 * New tables in the Word page view, on the synthetic `edit-docx`: the "Chèn bảng" picker of
 * the format bar inserts a 3×4 table at the caret (rows, cells and `w:tblGrid` in the saved XML,
 * the caret in the first cell, typing lands there), ⌘Z takes the typing and then the table
 * back (the original bytes), and ⌘V of a spreadsheet range (Excel-style HTML table plus its TSV
 * text, put on the viewer's hidden input as the native `paste` event) inserts a table with the
 * cell texts, a bold cell, a fill and a merged cell. A paste inside a table cell and a plain
 * line stay text. Checked in `word/document.xml` on disk and the Office verifier after each write.
 */
import { click, frames, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { clickText, documentXml, fileShows, notice, paraIndex, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Bang.docx";
const P1 = "Đoạn một của bài kiểm tra";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const undo = async () => (await wordKey("z", { meta: true }), wordIdle());

interface Tbl {
  grid: number;
  rows: Element[][];
}
/** The body's top-level tables with their grid columns and cells. */
function tables(xml: string): Tbl[] {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const body = doc.getElementsByTagNameNS(W, "body")[0];
  return Array.from(body.children)
    .filter((e) => e.localName === "tbl")
    .map((t) => ({
      grid: Array.from(t.children).find((c) => c.localName === "tblGrid")?.children.length ?? 0,
      rows: Array.from(t.children)
        .filter((c) => c.localName === "tr")
        .map((tr) => Array.from(tr.children).filter((c) => c.localName === "tc")),
    }));
}
const textOf = (tc: Element) => Array.from(tc.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("");

/** ⌘V with an HTML table and its text on the viewer's hidden input. */
async function paste(html: string | null, text: string) {
  const input = await testId("word-type-input", wordView().el, 5000);
  input.focus({ preventScroll: true });
  const data = new DataTransfer();
  if (html) data.setData("text/html", html);
  data.setData("text/plain", text);
  input.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  await frames(2);
}

const RANGE_HTML =
  '<meta charset="utf-8"><table><colgroup><col style="width:64px"><col style="width:128px"><col style="width:64px"></colgroup>' +
  '<tr><td colspan="2" style="font-weight:700;background-color:#FFFF00">Tổng kết</td><td style="text-align:right">Số</td></tr>' +
  "<tr><td>Cam</td><td>Quýt</td><td>12</td></tr></table>";
const RANGE_TSV = "Tổng kết\t\tSố\nCam\tQuýt\t12";

const scenario: Scenario = {
  ref: "w3-table-insert",
  title: "Word tables: insert from the bar, paste a spreadsheet range",
  async run(h: Harness) {
    let abs = "";
    let original: Uint8Array = new Uint8Array();
    const opened = await h.step("w3t-1", "Chèn bảng puts a 3×4 table at the caret", "Click at the end of the first paragraph (the file already has one 2×2 table further down), open the table picker of the bar and pick 3 × 4: the file gets a second w:tbl with 3 rows of 4 cells and a 4-column grid, the paragraph is kept before it, and typing goes into its first cell.", async (s) => {
      const p = await projectWith(h, "Word Table Insert QA", [["edit-docx", FILE]]);
      abs = p.abs(FILE);
      original = await fileBytes(abs);
      await openFromTree(FILE);
      await wordReady();
      await clickText(paraIndex(P1), Array.from(P1).length);
      await pressControl("insertTable");
      await testId("fb-grid", document, 5000);
      await s.shot("picker");
      click(await testId("fb-grid-3x4", document, 3000));
      const { xml } = await fileShows(abs, (_, x) => tables(x).length === 2, "the table written", 12_000);
      await wordIdle();
      const t = tables(xml);
      s.check(t.length === 2, `the fixture's table and the new one (${t.length})`);
      s.check(t[0]?.rows.length === 3 && t[0].rows.every((r) => r.length === 4), `3 rows of 4 cells (${t[0]?.rows.map((r) => r.length).join(",")})`);
      s.check(t[0]?.grid === 4, `a 4-column tblGrid (${t[0]?.grid})`);
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "newTable", "the insert is one undo step");
      await verified(s, abs);
      await waitFor(() => (wordView().layout.value?.tables?.length ?? 0) === 2, "the layout with the table", 10_000);
      await typeText("Cam");
      await wordIdle();
      const typed = await fileShows(abs, (_, x) => tables(x)[0]?.rows[0]?.[0] && textOf(tables(x)[0].rows[0][0]) === "Cam", "the text typed into the first cell", 12_000);
      s.check(textOf(tables(typed.xml)[0].rows[0][0]) === "Cam", "the caret was in the first cell: it holds the typed text");
      await verified(s, abs);
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of [["w3t-2", "Undo removes the typing and the table"], ["w3t-3", "Pasting a range makes a table"], ["w3t-4", "Paste in a cell and plain text stay text"]]) h.skip(id, short, "", "skipped: step w3t-1 failed");
      return;
    }

    await h.step("w3t-2", "Undo removes the typing, then the table", "⌘Z twice: the typed text goes, then the table; the file is byte for byte the original.", async (s) => {
      const kinds = () => wordView().editor.undoStack.value.map((x) => x.kind).join(",");
      const before = kinds();
      await undo();
      const mid = kinds();
      await undo();
      s.check(true, `undo stack ${before} -> ${mid} -> ${kinds()}; notice: ${notice()}`);
      await waitFor(async () => sameBytes(await fileBytes(abs), original), "the original bytes back", 15_000);
      await wordIdle();
      await waitFor(() => (wordView().layout.value?.tables?.length ?? 0) === 1, "the layout without the new table", 10_000);
      s.check(sameBytes(await fileBytes(abs), original), "the file is byte for byte the original");
      s.check(tables(await documentXml(abs)).length === 1, "only the fixture's own table is left");
      await verified(s, abs);
    });

    await h.step("w3t-3", "Pasting a range makes a table", "⌘V with a 2×3 spreadsheet range (HTML table with a bold, filled, merged header cell, and TSV): the file gets a table with the cell texts, bold, the fill, a gridSpan of 2 and three grid columns in the source proportions; ⌘Z removes it.", async (s) => {
      await clickText(paraIndex(P1), Array.from(P1).length);
      await paste(RANGE_HTML, RANGE_TSV);
      const { xml } = await fileShows(abs, (_, x) => tables(x).length === 2, "the pasted table written", 12_000);
      await wordIdle();
      const t = tables(xml)[0];
      s.check(!!t && t.rows.length === 2, `2 rows (${t?.rows.length})`);
      s.check(t?.rows[0].length === 2 && t.rows[1].length === 3, `row 1 has 2 cells (one merged), row 2 has 3 (${t?.rows.map((r) => r.length).join(",")})`);
      s.check(t?.grid === 3, `a 3-column grid (${t?.grid})`);
      s.check(textOf(t.rows[0][0]) === "Tổng kết" && textOf(t.rows[1][1]) === "Quýt" && textOf(t.rows[1][2]) === "12", "the cell texts are in place");
      s.check(t.rows[0][0].getElementsByTagNameNS(W, "gridSpan")[0]?.getAttributeNS(W, "val") === "2", "the merged cell spans 2 columns");
      s.check(t.rows[0][0].getElementsByTagNameNS(W, "b").length > 0, "the header text is bold");
      s.check(/w:fill="FFFF00"/.test(new XMLSerializer().serializeToString(t.rows[0][0])), "the header cell has the yellow fill");
      s.check(t.rows[0][1].getElementsByTagNameNS(W, "jc")[0]?.getAttributeNS(W, "val") === "right", "the right-aligned cell keeps its alignment");
      const widths = Array.from((xml.split("</w:tblGrid>")[0] ?? "").matchAll(/<w:gridCol w:w="(\d+)"/g)).map((m) => Number(m[1]));
      s.check(widths.length === 3 && Math.abs(widths[1] - 2 * widths[0]) <= 4, `the columns are in the source proportions 1:2:1 (${widths.join(", ")})`);
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "newTable", "the paste is one undo step");
      await verified(s, abs);
      await s.shot();
      await undo();
      await waitFor(async () => sameBytes(await fileBytes(abs), original), "the original bytes back", 12_000);
      s.check(tables(await documentXml(abs)).length === 1, "⌘Z removes the pasted table");
    });

    await h.step("w3t-4", "Paste in a cell and plain text stay text", "A plain line pasted at the caret is typed as text (no table); with a table in the file, the same range pasted inside one of its cells fills that table (see w3-table-paste) and never nests a table.", async (s) => {
      await clickText(paraIndex(P1), Array.from(P1).length);
      await paste(null, "chữ thường");
      await fileShows(abs, (ps) => ps.some((p) => p.text.includes("chữ thường")), "the plain text typed", 12_000);
      s.check(tables(await documentXml(abs)).length === 1, "a plain line makes no table");
      await wordIdle();
      await paste(RANGE_HTML, RANGE_TSV);
      await fileShows(abs, (_, x) => tables(x).length === 2, "the table written", 12_000);
      await wordIdle();
      await waitFor(() => (wordView().layout.value?.tables?.length ?? 0) === 2, "the layout with the table", 10_000);
      await clickText(paraIndex("Ô một"), 0);
      await paste(RANGE_HTML, RANGE_TSV);
      await sleep(1500);
      await wordIdle();
      const xml = await documentXml(abs);
      s.check((xml.match(/<w:tbl>/g) ?? []).length === 2 && !/<w:tc>(?:(?!<\/w:tc>).)*<w:tbl>/s.test(xml), "no new table appeared and none sits inside a cell");
      await verified(s, abs);
    });
  },
};

export default scenario;
