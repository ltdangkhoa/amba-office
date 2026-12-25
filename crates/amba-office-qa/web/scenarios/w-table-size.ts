/**
 * Word table sizing from the page view, on the synthetic `hunt-table-docx` (table A: 4x4
 * with a shaded top row; table B: 40 rows of two 4000-twip columns, across two pages): drag a
 * column border (resize cursor, guide, width in the file and on the page), set a row height
 * (exact, 2 cm), repeat the top row of the long table (drawn again on the second page), and
 * delete a table (the caret lands in the next paragraph). After each: the Office verifier passes;
 * one ⌘Z gives the file back byte for byte. In a plan with a landscape page (`word-edit-ke-hoach-nhieu-muc`), fitted
 * to the view and so shown small, a click at the start of a cell, within reach of the column border, puts the caret
 * there and not a letter in place of the word marked before.
 */
import { byTestId, frames, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { pickControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { clickText, documentXml, fileShows, paragraphs, paraIndex, placePoint, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import { reveal } from "../wordHunt";
import type { Scenario } from "../scenario";

const FILE = "desk/Bang.docx";
const PLAN = "desk/KeHoach.docx";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const FIRST_ROW = "Hàng 01";
const LAST_ROW = "Hàng 40";

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

async function written(abs: string, before: Uint8Array, what: string) {
  await waitFor(async () => !sameBytes(await fileBytes(abs), before), what, 10_000);
  await wordIdle();
}

/** ⌘Z until the file is `original` again (at most `max` times); the bytes are then compared. */
async function undoTo(s: StepContext, abs: string, original: Uint8Array, max = 1) {
  for (let k = 0; k < max && !sameBytes(await fileBytes(abs), original); k++) {
    const before = await fileBytes(abs);
    await wordKey("z", { meta: true });
    await written(abs, before, `⌘Z ${k + 1}`).catch(() => s.note(`⌘Z ${k + 1} wrote nothing`));
  }
  const back = await fileBytes(abs);
  s.check(sameBytes(back, original), `⌘Z restores the file byte for byte (${back.length} vs ${original.length} bytes)`);
}

/** The tables of the file as DOM elements. */
async function tablesOf(abs: string): Promise<Element[]> {
  const doc = new DOMParser().parseFromString(await documentXml(abs), "application/xml");
  return [...doc.getElementsByTagNameNS(W, "tbl")];
}
const kids = (e: Element, name: string) => [...e.children].filter((c) => c.localName === name);
const rowsOf = (t: Element) => kids(t, "tr");
const attr = (e: Element | undefined | null, name: string) => e?.getAttributeNS(W, name) ?? null;

/** The cell box of body paragraph `para` on its page (page points), the page and the viewer's scale. */
async function cellBox(para: number) {
  await reveal(para);
  const { page } = await placePoint(para, 0);
  const v = wordView();
  const f = await waitFor(() => v.fragmentsOf(page).find((x) => x.paragraph === para && x.cell), `the cell of paragraph ${para} on page ${page + 1}`, 10_000);
  const el = v.el.querySelector<HTMLElement>(`.wpv-page[data-page="${page}"]`)!;
  return { box: f.cell!, page, el, scale: v.scale.value };
}

const scenario: Scenario = {
  ref: "w-table-size",
  title: "Word table width, row height, header row and delete",
  async run(h: Harness) {
    let abs = "";
    let plan = "";
    let original: Uint8Array | null = null;
    const opened = await h.step("wts-1", "Open a document with a long table", "The synthetic file has a short table and a 40-row table that starts on one page and ends on the next.", async (s) => {
      const p = await projectWith(h, "Word Table Size QA", [["hunt-table-docx", FILE], ["word-edit-ke-hoach-nhieu-muc", PLAN, ["wts-6"]]]);
      abs = p.abs(FILE);
      plan = p.abs(PLAN);
      original = await fileBytes(abs);
      await openFromTree(FILE);
      await wordReady();
      const l = wordView().layout.value;
      s.check((l?.tables?.length ?? 0) === 2, "the layout has two tables");
      s.check(JSON.stringify(l?.tables?.[1]?.grid) === "[4000,4000]", `the long table's grid is 4000 + 4000 twips (${JSON.stringify(l?.tables?.[1]?.grid)})`);
      const first = (await cellBox(paraIndex(FIRST_ROW))).page;
      const last = (await cellBox(paraIndex(LAST_ROW))).page;
      s.check(last > first, `the long table runs from page ${first + 1} to page ${last + 1}`);
      await s.shot();
    });
    if (!opened || !original) {
      for (const [id, short] of [["wts-2", "Drag a column border"], ["wts-3", "Set a row height"], ["wts-4", "Repeat the header row"], ["wts-5", "Delete the table"], ["wts-6", "Click beside a column border on a small page"]]) h.skip(id, short, "", "skipped: step wts-1 failed");
      return;
    }

    await h.step("wts-2", "Drag a column border", "A press on the border right of 'Hàng 05' (resize cursor, guide) and a drag of 40 px widens the first column in the file and on the page; ⌘Z undoes it.", async (s) => {
      const before = await fileBytes(abs);
      const para = paraIndex("Hàng 05");
      const a = await cellBox(para);
      const x = a.el.getBoundingClientRect().left + (a.box.x + a.box.w) * a.scale;
      const y = a.el.getBoundingClientRect().top + (a.box.y + a.box.h / 2) * a.scale;
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, pointerId: 1, pointerType: "mouse", isPrimary: true };
      a.el.dispatchEvent(new PointerEvent("pointermove", init));
      s.check(a.el.style.cursor === "col-resize", `the pointer on the border shows the resize cursor (${a.el.style.cursor || "default"})`);
      const press = new PointerEvent("pointerdown", { ...init, button: 0, buttons: 1 });
      a.el.dispatchEvent(press);
      window.dispatchEvent(new PointerEvent("pointermove", { ...init, clientX: x + 20, buttons: 1 }));
      await frames(2);
      s.check(!!byTestId("word-col-guide"), "a guide line follows the pointer while dragging");
      window.dispatchEvent(new PointerEvent("pointerup", { ...init, clientX: x + 40, buttons: 0 }));
      await written(abs, before, "the new width written");
      const grown = 4000 + Math.round((40 / a.scale) * 20);
      const t = (await tablesOf(abs))[1];
      const col0 = Number(attr(kids(kids(t, "tblGrid")[0], "gridCol")[0], "w"));
      s.check(Math.abs(col0 - grown) <= 2, `the first grid column is ${col0} twips (expected ${grown})`);
      const cellWidths = rowsOf(t).map((r) => Number(attr(kids(kids(kids(r, "tc")[0], "tcPr")[0], "tcW")[0], "w")));
      s.check(cellWidths.every((w) => w === col0), `every cell of the first column has the width ${col0} (${[...new Set(cellWidths)].join(", ")})`);
      s.check(Number(attr(kids(kids(t, "tblPr")[0], "tblW")[0], "w")) === col0 + 4000, "the table width follows the grid");
      const b = await cellBox(para);
      const gain = b.box.w - a.box.w;
      s.check(Math.abs(gain - 40 / a.scale) <= 3, `the cell is ${gain.toFixed(1)} pt wider on the page (expected ${(40 / a.scale).toFixed(1)})`);
      await verified(s, abs);
      await s.shot();
      await undoTo(s, abs, before);
    });

    await h.step("wts-3", "Set a row height", "Table > Chiều cao hàng with Chính xác 2 cm on the row of 'Hàng 03' writes trHeight exact 1134 and the row is 2 cm high on the page; ⌘Z undoes it.", async (s) => {
      const before = await fileBytes(abs);
      const para = paraIndex("Hàng 03");
      const a = await cellBox(para);
      await clickText(para, 1);
      await pickControl("table", "rowHeight");
      const dlg = await testId("word-table-size", document, 5000);
      const rule = byTestId("word-table-size-rule") as HTMLSelectElement;
      rule.value = "exact";
      rule.dispatchEvent(new Event("change", { bubbles: true }));
      await frames(2);
      const val = (await testId("word-table-size-value", dlg, 3000)) as HTMLInputElement;
      val.value = "2";
      val.dispatchEvent(new Event("input", { bubbles: true }));
      await frames(2);
      byTestId("word-table-size-apply")!.click();
      await written(abs, before, "the row height written");
      const t = (await tablesOf(abs))[1];
      const heights = rowsOf(t).flatMap((r) => kids(r, "trPr").flatMap((p) => kids(p, "trHeight")));
      s.check(heights.length === 1 && attr(heights[0], "val") === "1134" && attr(heights[0], "hRule") === "exact", `one row has trHeight 1134 exact (${heights.map((e) => `${attr(e, "val")} ${attr(e, "hRule")}`).join("; ") || "none"})`);
      s.check(attr(kids(rowsOf(t)[2], "trPr")[0]?.firstElementChild, "val") === "1134", "it is the third row");
      await waitFor(async () => (await cellBox(para)).box.h > a.box.h + 10, "the row taller on the page", 10_000);
      const b = await cellBox(para);
      s.check(Math.abs(b.box.h - 56.7) <= 4, `the cell is ${b.box.h.toFixed(1)} pt high on the page (2 cm is 56.7)`);
      await verified(s, abs);
      await s.shot();
      await undoTo(s, abs, before);
    });

    await h.step("wts-4", "Repeat the header row on page 2", "With the caret in 'Hàng 01', Table > Lặp hàng tiêu đề marks the row tblHeader and the first row is drawn again at the top of the table's next page; ⌘Z undoes it.", async (s) => {
      const before = await fileBytes(abs);
      const v = wordView();
      const first = paraIndex(FIRST_ROW);
      const last = paraIndex(LAST_ROW);
      const lastPage = (await cellBox(last)).page;
      const on = (page: number) => !!v.textOf(page)?.lines.some((l) => l.text.includes(FIRST_ROW));
      s.check(!on(lastPage), `before: 'Hàng 01' is not on page ${lastPage + 1}`);
      await clickText(first, 1);
      await pickControl("table", "headerRow");
      await written(abs, before, "the header row written");
      const t = (await tablesOf(abs))[1];
      const marked = rowsOf(t).map((r) => kids(r, "trPr").some((p) => kids(p, "tblHeader").length > 0));
      s.check(marked.filter(Boolean).length === 1 && marked[0], "only the first row is marked tblHeader");
      s.check(wordView().layout.value?.tables?.[1]?.headerRows === 1, "the layout read from the file has one header row");
      await reveal(last);
      await waitFor(() => on(lastPage), `'Hàng 01' drawn again on page ${lastPage + 1}`, 10_000).catch(() => undefined);
      s.check(on(lastPage), `after: 'Hàng 01' is drawn at the top of page ${lastPage + 1}`);
      await verified(s, abs);
      await s.shot();
      await undoTo(s, abs, before);
    });

    await h.step("wts-5", "Delete the table", "With the caret in table A, Table > Xóa bảng removes it and the caret lands in the next paragraph ('Giữa hai bảng.'); ⌘Z takes it back.", async (s) => {
      const before = await fileBytes(abs);
      await reveal(0);
      await clickText(paraIndex("Bút bi"), 1);
      await pickControl("table", "tableDelete");
      await written(abs, before, "the table removed");
      const xml = await documentXml(abs);
      s.check((await tablesOf(abs)).length === 1, "one table is left in the file");
      s.check(!xml.includes("Bút bi") && xml.includes("Giữa hai bảng."), "table A's text is gone and the paragraph after it stays");
      await typeText("X");
      await fileShows(abs, (paras) => paras.some((p) => p.text === "XGiữa hai bảng."), "the typed letter in the paragraph after the table");
      s.note("the caret was in the next paragraph: the typed letter went to its start");
      await verified(s, abs);
      await s.shot();
      await sleep(300);
      await undoTo(s, abs, before, 3);
    });

    await h.step("wts-6", "Click beside a column border on a small page", "A plan with a landscape page is opened: fitted to the view it is shown so small that a cell's text begins less than 4 px from the border before it. A word is marked in a cell and the start of the next cell's text is clicked; a typed letter goes into the clicked cell and the marked word stays. The same for every cell from the second column on; ⌘Z after each.", async (s) => {
      const abs = plan;
      await openFromTree(PLAN);
      await wordReady();
      const before = await fileBytes(abs);
      const v = wordView();
      s.note(`the page is shown at ${Math.round(v.scale.value * 75)} %`);
      const cells = (v.layout.value?.tables?.[0]?.cells ?? []).filter((c) => c.col > 0);
      s.check(cells.length === 5, `the table has 5 cells from the second column on (${cells.length})`);
      const ids = [...paragraphs().keys()].sort((a, b) => a - b);
      const texts = () => [...paragraphs()].sort((a, b) => a[0] - b[0]).map(([, text]) => text);
      const orig = texts();
      for (const { first } of cells) {
        const at = ids.indexOf(first);
        // The word is marked in the last paragraph before it that has text (a cell merged downwards has none).
        const prev = [...ids.slice(0, at)].reverse().find((id) => paragraphs().get(id)) ?? -1;
        const [left, own] = [paragraphs().get(prev) ?? "", paragraphs().get(first) ?? ""];
        const word = Array.from(left.split(" ")[0]).length;
        const { box, el, scale } = await cellBox(first);
        const gap = (await placePoint(first, 0)).x - el.getBoundingClientRect().left - box.x * scale;
        await clickText(prev, 0);
        await clickText(prev, word, true);
        const marked = !!v.selection.range.value;
        await clickText(first, 0);
        await typeText("x");
        await written(abs, before, `the letter in "${own}" written`).catch(() => undefined);
        const want = orig.map((text, i) => (i === at ? `x${own}` : text));
        await waitFor(() => texts().join("\n") === want.join("\n"), "the letter on the page", 5000).catch(() => undefined);
        const now = texts();
        const other = now.findIndex((text, i) => text !== want[i]);
        s.check(marked && gap < 4 && other < 0, `"${left}" marked, "${own}" clicked ${gap.toFixed(1)} px from the border: ${other < 0 ? `"${now[at]}"` : `paragraph ${other} is "${now[other]}", expected "${want[other]}"`}${marked ? "" : "; no word was marked"}`);
        await undoTo(s, abs, before, 3);
      }
      await verified(s, abs);
      await s.shot();
    });
  },
};

export default scenario;
