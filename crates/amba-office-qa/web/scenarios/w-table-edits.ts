/**
 * Word table edits and the page break from the page view, on the synthetic `table-docx`
 * (a paragraph, a 3x3 table "R1C1".."R3C3", a paragraph for the break, a last one): Insert row
 * below, merge two cells, shade a cell (the bar's "Table" menu and shading control), a page
 * break in a paragraph. After each: the Office verifier passes and the layout re-read from the
 * file shows the change; ⌘Z four times gives the original bytes back.
 */
import { byTestId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { control, pickControl, pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { clickText, documentXml, noNotice, paraIndex, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Bang.docx";
const BREAK_PARA = "Đoạn để ngắt trang ở đây.";

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

async function written(abs: string, before: Uint8Array, what: string) {
  await waitFor(async () => !sameBytes(await fileBytes(abs), before), what, 10_000);
  await wordIdle();
}

/** The table's shape as the engine reads it back from the file (the page layout is re-laid out from disk). */
async function tableRows(): Promise<number> {
  const rows = await waitFor(() => {
    const t = wordView().layout.value?.tables?.[0];
    return t ? Math.max(...t.cells.map((c) => c.row)) + 1 : null;
  }, "the layout's table", 10_000);
  return rows;
}

const count = (xml: string, re: RegExp) => (xml.match(re) ?? []).length;

const scenario: Scenario = {
  ref: "w-table-edits",
  title: "Word table edits and page break",
  async run(h: Harness) {
    let abs = "";
    let original: Uint8Array | null = null;
    const opened = await h.step("w3db-1", "The table menu is on only in a table", "The Table control is there and enabled with the caret in the table, and gone with its tab outside it.", async (s) => {
      const p = await projectWith(h, "Word Table QA", [["table-docx", FILE]]);
      abs = p.abs(FILE);
      original = await fileBytes(abs);
      await openFromTree(FILE);
      await wordReady();
      s.check((wordView().layout.value?.tables?.length ?? 0) === 1, "the layout has one table");
      await clickText(paraIndex("Đoạn đầu"), 3);
      const off = await waitFor(() => !byTestId("tool-tab-table") && !byTestId("fb-table"), "no Table tab outside the table", 3000);
      await clickText(paraIndex("R2C2"), 1);
      const table = await control("table");
      await waitFor(() => !table.hasAttribute("disabled"), "the Table control enabled in the cell", 5000);
      s.check(!!off, "outside the table there is no Table control");
      s.check((await control("pageBreak")).hasAttribute("disabled"), "inside the table the Page break control is disabled");
      await s.shot();
    });
    if (!opened || !original) {
      for (const [id, short] of [["w3db-2", "Insert row below"], ["w3db-3", "Merge two cells"], ["w3db-4", "Shade a cell"], ["w3db-5", "Page break"], ["w3db-6", "⌘Z restores the bytes"], ["w3db-7", "Delete a row in a merged cell"], ["w3db-8", "Delete a column in a merged cell"]]) h.skip(id, short, "", "skipped: step w3db-1 failed");
      return;
    }

    await h.step("w3db-2", "Insert row below", "Table > Insert row below adds a fourth row; the file reopens with it.", async (s) => {
      const before = await fileBytes(abs);
      await clickText(paraIndex("R2C1"), 1);
      await pickControl("table", "rowBelow");
      await written(abs, before, "the row written");
      const xml = await documentXml(abs);
      s.check(count(xml, /<w:tr[ >]/g) === 4, `four rows in the file (${count(xml, /<w:tr[ >]/g)})`);
      s.check((await tableRows()) === 4, "the layout read back from the file has four rows");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3db-3", "Merge two cells", "Selecting R1C1 to R1C2 and Table > Merge cells gives one cell with gridSpan 2.", async (s) => {
      const before = await fileBytes(abs);
      await clickText(paraIndex("R1C1"), 1);
      await clickText(paraIndex("R1C2"), 1, true);
      s.must(!!wordView().selection.range.value, "R1C1 to R1C2 selected");
      await pickControl("table", "merge");
      await written(abs, before, "the merge written");
      const xml = await documentXml(abs);
      s.check(count(xml, /<w:gridSpan w:val="2"\/>/g) === 1, `one cell with gridSpan 2 (${count(xml, /<w:gridSpan w:val="2"\/>/g)})`);
      s.check(count(xml, /<w:tr[ >]/g) === 4, "still four rows");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3db-4", "Shade a cell", "The shading control sets a fill on the cell at the caret.", async (s) => {
      const before = await fileBytes(abs);
      await clickText(paraIndex("R3C3"), 1);
      await pickControl("tableShade", "FFC000", true);
      await written(abs, before, "the shading written");
      const xml = await documentXml(abs);
      s.check(count(xml, /w:fill="FFC000"/g) === 1, `one cell filled FFC000 (${count(xml, /w:fill="FFC000"/g)})`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3db-5", "Page break in a paragraph", "A page break at the caret outside the table splits the paragraph around a break paragraph.", async (s) => {
      const before = await fileBytes(abs);
      const pagesBefore = wordView().layout.value?.pageCount ?? 0;
      await clickText(paraIndex(BREAK_PARA), 4);
      await noNotice().catch(() => undefined);
      await pressControl("pageBreak");
      await written(abs, before, "the page break written");
      const xml = await documentXml(abs);
      s.check(count(xml, /<w:br w:type="page"\/>/g) === 1, `one page break in the file (${count(xml, /<w:br w:type="page"\/>/g)})`);
      await waitFor(() => (wordView().layout.value?.pageCount ?? 0) > pagesBefore, "a new page after the break", 10_000).catch(() => s.note("page count did not grow"));
      s.check((wordView().layout.value?.pageCount ?? 0) > pagesBefore, `the document has more pages (${pagesBefore} to ${wordView().layout.value?.pageCount})`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3db-6", "⌘Z restores the bytes", "Four ⌘Z bring back the original file byte for byte.", async (s) => {
      await wordIdle();
      const steps = wordView().editor.undoStack.value.filter((x) => x.kind === "table" || x.kind === "pageBreak").length;
      s.check(steps === 4, `four steps to undo (${steps})`);
      for (let k = 0; k < steps; k++) {
        const before = await fileBytes(abs);
        await wordKey("z", { meta: true });
        await written(abs, before, `⌘Z ${k + 1}`).catch(() => s.note(`⌘Z ${k + 1} wrote nothing`));
      }
      const back = await fileBytes(abs);
      s.check(sameBytes(back, original!), `the file is byte for byte the original (${back.length} vs ${original!.length} bytes)`);
      await s.shot();
    });

    // A merged cell loses only the caret's row or column (Word), on the restored original table.
    await h.step("w3db-7", "Delete a row in a merged cell", "R1C3 to R3C3 merged, the caret in it: Table > Delete row removes one row and the merge is one row shorter.", async (s) => {
      const before = await fileBytes(abs);
      await clickText(paraIndex("R1C3"), 1);
      await clickText(paraIndex("R3C3"), 1, true);
      await pickControl("table", "merge");
      await written(abs, before, "the merge written");
      const merged = await fileBytes(abs);
      await clickText(paraIndex("R1C3"), 1);
      await pickControl("table", "rowDelete");
      await written(abs, merged, "the row deleted");
      const xml = await documentXml(abs);
      s.check(count(xml, /<w:tr[ >]/g) === 2, `two rows left (${count(xml, /<w:tr[ >]/g)})`);
      s.check(count(xml, /<w:vMerge w:val="restart"\/>/g) === 1 && count(xml, /<w:vMerge\/>/g) === 1, "the merge is two rows");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3db-8", "Delete a column in a merged cell", "R2C1 to R2C2 merged, the caret in it: Table > Delete column removes one column and the merge is one column narrower.", async (s) => {
      const before = await fileBytes(abs);
      await clickText(paraIndex("R2C1"), 1);
      await clickText(paraIndex("R2C2"), 1, true);
      await pickControl("table", "merge");
      await written(abs, before, "the merge written");
      const merged = await fileBytes(abs);
      await clickText(paraIndex("R2C1"), 1);
      await pickControl("table", "colDelete");
      await written(abs, merged, "the column deleted");
      const xml = await documentXml(abs);
      s.check(count(xml, /<w:gridCol /g) === 2, `two grid columns left (${count(xml, /<w:gridCol /g)})`);
      s.check(count(xml, /<w:gridSpan /g) === 0, "no merged span is left");
      await verified(s, abs);
      await s.shot();
    });
  },
};

export default scenario;
