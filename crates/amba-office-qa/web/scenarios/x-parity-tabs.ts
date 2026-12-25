/**
 * A sheet tab click while a cell is being edited, against the real app
 * on the synthetic `sheets-xlsx` of `x2d-sheets` (Sheet1 A1:A3 = 10, 20, 30; Sheet2 formulas and
 * values; Sheet3).
 *
 * A value (or a formula not at a place where a reference goes) is committed into
 * its own cell and the clicked sheet stays shown; a formula waiting for a reference keeps the
 * edit, takes the range picked on the other sheet and returns home on Enter. Every check reads
 * the file on disk (the host's tile and the worksheet XML); each step undoes its write with ⌘Z.
 */
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, displayed, dragCells, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Sheets.xlsx";
const SHEET1_XML = "xl/worksheets/sheet1.xml";

function bar(): HTMLElement {
  const b = viewerRoot().querySelector<HTMLElement>('[data-testid="sheet-tabbar"]');
  if (!b) throw new Error("the sheet tab bar is not shown");
  return b;
}
const tabs = () => Array.from(bar().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]'));
const tabOf = (name: string) => tabs().find((t) => t.dataset.sheet === name) ?? null;
const activeTab = () => tabs().find((t) => t.classList.contains("active"))?.dataset.sheet ?? null;
const editorEl = () => document.querySelector<HTMLTextAreaElement>('[data-testid="canvas-cell-editor"]');

/** Clicks the tab of `name` as a person does. */
function clickTab(name: string) {
  const t = tabOf(name);
  if (!t) throw new Error(`no tab ${name}`);
  click(t);
}

/** Shows `name` from its tab and waits until the grid shows it. */
async function toSheet(name: string) {
  if (activeTab() !== name) clickTab(name);
  await waitFor(() => activeTab() === name && (grid().sheet?.() ?? name) === name, `${name} shown`, 6000);
  await frames(3);
}

/** Starts typing in the selected cell and leaves `text` in the cell editor (no Enter). */
async function typeOpen(text: string): Promise<HTMLTextAreaElement> {
  press(text[0], {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.setSelectionRange(text.length, text.length);
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await frames(2);
  return ed;
}

/** The formula of `ref` in Sheet1's XML on disk (unescaped), or null. */
async function formulaOf(abs: string, ref: string): Promise<string | null> {
  const xml = (await zipPart(abs, SHEET1_XML)) ?? "";
  const m = new RegExp(`<c r="${ref}"[^>]*>(?:(?!</c>).)*?<f>([^<]*)</f>`).exec(xml);
  return m ? m[1].replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">") : null;
}

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** ⌘Z once on the grid and checks the file is byte-identical to `before`. */
async function undoTo(s: StepContext, abs: string, before: Uint8Array, what: string) {
  const prev = version();
  await gridKey("z", { meta: true });
  await settle(prev, `⌘Z ${what}`);
  await sleep(200);
  s.check(sameBytes(await fileBytes(abs), before), `one ⌘Z restores the bytes (${what})`);
}

const scenario: Scenario = {
  ref: "x-parity-tabs",
  title: "Sheet tab click during an edit",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity tabs QA", [["sheets-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const sheet1: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Sheet1" };
    const original = await fileBytes(abs);

    const opened = await h.step("x-parity-tabs-1", "Value edit + tab click: commits, stays on the clicked tab", "On Sheet1 type 123 in B2 (do not press Enter), click the Sheet2 tab. Sheet2 stays shown with A1 selected; back on Sheet1, B2 reads 123. One ⌘Z restores the bytes.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await waitFor(() => tabs().length === 3, "three tabs", 10_000);
      await toSheet("Sheet1");
      await clickCell(1, 1);
      await typeOpen("123");
      const prev = version();
      clickTab("Sheet2");
      await settle(prev, "the commit of B2");
      await sleep(400);
      s.check(activeTab() === "Sheet2", `Sheet2 stays the active tab (${activeTab()})`);
      s.check((grid().sheet?.() ?? "Sheet2") === "Sheet2", `the grid shows Sheet2 (${grid().sheet?.()})`);
      const a = grid().active.value;
      s.check(a.row === 0 && a.col === 0, `A1 is selected on Sheet2 (row ${a.row}, col ${a.col})`);
      s.check(!editorEl(), "the cell editor is closed");
      await s.shot("stays");
      const b2 = (await displayed(sheet1, 1, 1, 1, 1)).get("B2")?.text ?? "";
      s.check(b2 === "123", `Sheet1!B2 reads "${b2}" in the file`);
      await toSheet("Sheet1");
      await verified(s, abs, "after the commit");
      await undoTo(s, abs, original, "the value");
    });
    if (!opened) {
      for (const id of ["x-parity-tabs-2", "x-parity-tabs-3"]) h.skip(id, id, "", "skipped: step x-parity-tabs-1 failed");
      return;
    }

    await h.step("x-parity-tabs-2", "Formula pointing on another sheet returns home on Enter", "On Sheet1 type =SUM( in B3, click the Sheet2 tab, drag A2:B5, press Enter. Sheet1 is shown again with B3 selected; B3's formula is =SUM(Sheet2!A2:B5).", async (s) => {
      const before = await fileBytes(abs);
      await toSheet("Sheet1");
      await clickCell(2, 1);
      const ed = await typeOpen("=SUM(");
      clickTab("Sheet2");
      await waitFor(() => activeTab() === "Sheet2", "Sheet2 shown while pointing", 6000);
      await frames(3);
      s.check(!!editorEl(), "the edit is kept while pointing on Sheet2");
      await dragCells(1, 0, 4, 1);
      await frames(2);
      s.note(`the editor reads "${editorEl()?.value ?? ""}" after the drag`);
      await s.shot("pointing");
      const prev = version();
      press("Enter", {}, editorEl() ?? ed);
      await settle(prev, "the formula commit");
      await waitFor(() => activeTab() === "Sheet1", "Sheet1 shown again", 6000);
      const a = grid().active.value;
      s.check(a.row === 3 || a.row === 2, `the selection is back on Sheet1 (row ${a.row}, col ${a.col})`);
      s.check(a.col === 1, `the selection is in column B (col ${a.col})`);
      const f = await formulaOf(abs, "B3");
      s.check(f === "SUM(Sheet2!A2:B5)", `Sheet1!B3's formula is "${f}"`);
      await verified(s, abs, "after the formula");
      await s.shot("home");
      await undoTo(s, abs, before, "the formula");
    });

    await h.step("x-parity-tabs-3", "Formula not at an insert place: commits, stays", "On Sheet1 type =A1 in B4, click the Sheet2 tab: Sheet2 stays shown; Sheet1!B4 holds =A1.", async (s) => {
      const before = await fileBytes(abs);
      await toSheet("Sheet1");
      await clickCell(3, 1);
      await typeOpen("=A1");
      const prev = version();
      clickTab("Sheet2");
      await settle(prev, "the commit of B4");
      await sleep(400);
      s.check(activeTab() === "Sheet2", `Sheet2 stays the active tab (${activeTab()})`);
      s.check(!editorEl(), "the cell editor is closed");
      const f = await formulaOf(abs, "B4");
      s.check(f === "A1", `Sheet1!B4's formula is "${f}"`);
      const b4 = (await displayed(sheet1, 3, 1, 1, 1)).get("B4")?.text ?? "";
      s.check(b4 === "10", `Sheet1!B4 shows ${b4} (Sheet1!A1, not Sheet2!A1)`);
      await s.shot("stays");
      await verified(s, abs, "after the commit");
      await toSheet("Sheet1");
      await undoTo(s, abs, before, "the formula");
    });
  },
};

export default scenario;
