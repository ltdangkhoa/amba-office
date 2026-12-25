/**
 * The format bar of the sheet editor, against the real app on a
 * synthetic BCTC-like workbook (`qa_fixture` "bctc-xlsx": header row 1, items 2–7 with a
 * negative and zero amounts, total row 8 with `=SUM`; columns A–D, amounts in C and D).
 *
 * Every step drives the real controls (opening a file, canvas grid, format bar, shortcuts) and checks the
 * result where it is real: the bar's readout as shown, the host's display text and format of
 * the file (its tiles, its cell formats), and in step 4/6 a fresh engine read
 * of the file on disk with the Office verifier (`qa_office_check`).
 */
import { invoke } from "@tauri-apps/api/core";
import { byTestId, click, frames, press, sleep, testId, waitFor } from "../dom";
import type { Harness, StepContext } from "../harness";
import type { SpreadsheetCellFormat } from "amba-office-render";
import { a1, bar, barShows, clickCell, control, clickColumnHeader, displayed, dragCells, engineFormat, gridKey, pickControl, pressControl, readBar, sameRect, selection, settle, version, type SheetFile } from "../grid";
import { count, openFromTree, projectWith, zipPart } from "../files";
import { host } from "../host";
import type { Scenario } from "../scenario";

const SHEET = "CĐKT";
const FILE = "desk/BCTC.xlsx";
const ACCOUNTING = '#,##0;(#,##0);"-"';
/** Rows (0-based): header 0, items 1–6, total 7; columns A–D. */
const TOTAL = 7;
const AMOUNT = 2;

interface Edge {
  style: string;
}
interface Border {
  left: Edge;
  right: Edge;
  top: Edge;
  bottom: Edge;
}
interface ProbedCell {
  row: number;
  col: number;
  format: { bold: boolean; fill: string | null; numFormat: string; merged: { firstRow: number; firstCol: number; lastRow: number; lastCol: number } | null; cellStyle: string | null } | null;
  border: Border | null;
  error: string | null;
}
interface OfficeCheck {
  problems: string[];
  notes: string[];
  cells: ProbedCell[];
  merges: Array<[string, Array<{ firstRow: number; firstCol: number; lastRow: number; lastCol: number }>]>;
}

const has = (e: Edge | undefined) => !!e && e.style !== "none";

async function officeCheck(file: string, cells: Array<[number, number]>): Promise<{ check: OfficeCheck; at: (row: number, col: number) => ProbedCell }> {
  const check = await invoke<OfficeCheck>("qa_office_check", { path: file, cells: cells.map(([row, col]) => ({ sheet: SHEET, row, col })) });
  const at = (row: number, col: number) => {
    const c = check.cells.find((x) => x.row === row && x.col === col);
    if (!c) throw new Error(`cell ${a1(row, col)} was not probed`);
    return c;
  };
  return { check, at };
}

/** Writes through one control and waits for the file to change. */
async function write(what: string, act: () => Promise<void>) {
  const prev = version();
  await act();
  await settle(prev, what);
}

async function undoRedo(redo: boolean, what: string) {
  const prev = version();
  await gridKey("z", { meta: true, shift: redo });
  await settle(prev, what);
}

/**
 * `f` carries the cell style `name`: linked to it, or with its look (fill, bold) when the
 * workbook does not define the built-in style (the engine then applies it as direct formatting).
 */
function styled(s: StepContext, f: SpreadsheetCellFormat, name: string): boolean {
  if (f.cellStyle?.toLowerCase() === name.toLowerCase()) return true;
  const choice = f.styles.find((x) => x.name.toLowerCase() === name.toLowerCase());
  if (!choice) return false;
  const same = (choice.fill ?? null) === (f.fill ?? null) && choice.bold === f.bold;
  if (same) s.note(`${name}: applied as direct formatting, no named-style link (the workbook does not define "${name}")`);
  return same;
}

/** The `<cellStyle>` entries named `name` in the workbook's styles.xml. */
async function cellStyleEntries(abs: string, name: string): Promise<string[]> {
  const xml = (await zipPart(abs, "xl/styles.xml")) ?? "";
  return (xml.match(/<cellStyle\b[^>]*\/?>/g) ?? []).filter((e) => e.includes(`name="${name}"`));
}

/** The style picker's checked entry as the bar shows it (the menu opened and closed again). */
async function pickerShows(): Promise<string> {
  click(await control("cellStyle"));
  const on = await waitFor(() => document.querySelector<HTMLElement>('[data-testid="fb-pop-cellStyle"] .fb-item.on'), "the style menu's checked item", 3000).catch(() => null);
  const shown = on?.dataset.testid?.replace(/^fb-cellStyle-/, "") ?? "";
  press("Escape", {}, document.querySelector('[data-testid="fb-pop-cellStyle"]') ?? document.body);
  if (byTestId("fb-pop-cellStyle")) click(await control("cellStyle"));
  await frames(2);
  return shown;
}

async function selectRange(r0: number, c0: number, r1: number, c1: number) {
  await clickCell(r0, c0);
  await clickCell(r1, c1, true);
}

const scenario: Scenario = {
  ref: "x-format-bar",
  title: "Format bar",
  async run(h: Harness) {
    const absFile = `${h.config.workDir}/BCTC QA/${FILE}`;
    let f: SheetFile | null = null;

    const opened = await h.step("1", "Open from the tree, bar above the formula bar, readout", "Open the .xlsx from the file tree. The format bar sits above the formula bar. Click an amount cell: the font, size, Bold button and number format show the cell's real values.", async (s) => {
      const p = await projectWith(h, "BCTC QA", [["bctc-xlsx", FILE]]);
      f = { projectId: p.project.id, path: FILE, sheet: SHEET };
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      const b = await testId("office-format-bar", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      const top = document.querySelector<HTMLElement>(".canvas-topbar");
      s.must(!!top, "the formula bar is shown");
      s.check(b.getBoundingClientRect().bottom <= top!.getBoundingClientRect().top + 1, "the format bar sits above the formula bar");
      s.check(b.getAttribute("aria-disabled") === "false", "the bar is enabled");

      await clickCell(1, AMOUNT);
      s.must(sameRect(selection(), { firstRow: 1, firstCol: AMOUNT, lastRow: 1, lastCol: AMOUNT }), `the click selected ${a1(1, AMOUNT)}`);
      const real = await engineFormat(f, 1, AMOUNT);
      const shown = await barShows((r) => r.font === real.fontName, `font ${real.fontName}`);
      s.check(shown.font === "Times New Roman", `font shows the cell's Times New Roman (shown "${shown.font}")`);
      s.check(Number(shown.size) === real.fontSize && real.fontSize === 12, `size shows 12 (shown "${shown.size}", file ${real.fontSize})`);
      s.check(shown.bold === real.bold && !real.bold, "Bold is off, as in the file");
      click(await testId("fb-number", bar()));
      const active = await waitFor(() => document.querySelector<HTMLElement>('[data-testid="fb-pop-number"] .fb-item.on'), "the number menu's checked item", 3000);
      // `#,##0` is its own entry (Số nguyên) in the menu; other number codes stay under "Số".
      const expectedEntry = real.numFormat === "#,##0" ? "code:#,##0" : real.numberKind;
      s.check(active.dataset.testid === `fb-number-${expectedEntry}`, `number format shows "${shown.number}" = the file's ${real.numFormat} (${real.numberKind})`);
      click(await testId("fb-number", bar()));
      await frames(2);
      await s.shot();
    });
    if (!opened || !f) {
      for (const [id, short] of [["2", "Accounting format"], ["3", "Header: bold, fill, merge, undo/redo"], ["4", "Borders"], ["x-style-1", "Good on a workbook without it"], ["x-style-4", "No duplicate Good"], ["5", "Cell styles, painter, clear"], ["6", "Round-trip and busy lock"]]) h.skip(id, short, "", "skipped: step 1 failed");
      return;
    }
    const file: SheetFile = f;

    await h.step("2", "Accounting: (negatives), zero as -, +decimal, ⌘Z", "Select the amount column, Number format → Accounting: negatives show in parentheses, zero shows \"-\". Increase decimal adds one decimal. ⌘Z undoes it.", async (s) => {
      await clickColumnHeader(AMOUNT);
      const sel = selection();
      s.must(sel.firstCol === AMOUNT && sel.lastCol === AMOUNT && sel.firstRow === 0 && sel.lastRow >= TOTAL, `the column header selected column C (${a1(sel.firstRow, sel.firstCol)}:${a1(sel.lastRow, sel.lastCol)})`);
      await write("accounting", () => pickControl("number", "accounting"));
      let cells = await displayed(file, 0, AMOUNT, TOTAL + 1, 1);
      const neg = cells.get("C5")?.text?.trim() ?? "";
      const zero = cells.get("C3")?.text?.trim() ?? "";
      s.check(/^\(\s*45[.,]000[.,]000\s*\)$/.test(neg), `negative C5 shows "${neg}" in parentheses`);
      s.check(zero === "-", `zero C3 shows "${zero}" as -`);
      s.check((await engineFormat(file, 1, AMOUNT)).numFormat === ACCOUNTING, "C2 has the accounting code");
      await s.shot("accounting");

      await write("increase decimal", () => pressControl("decimalsUp"));
      cells = await displayed(file, 0, AMOUNT, TOTAL + 1, 1);
      const c2 = cells.get("C2")?.text?.trim() ?? "";
      s.check(/[.,]\d$/.test(c2) && !/[.,]\d\d$/.test(c2), `C2 shows one decimal: "${c2}"`);
      s.check((await engineFormat(file, 4, AMOUNT)).numFormat === '#,##0.0;(#,##0.0);"-"', "the code gained one decimal in every section");
      await s.shot("decimal");

      await undoRedo(false, "⌘Z of increase decimal");
      cells = await displayed(file, 0, AMOUNT, TOTAL + 1, 1);
      const back = cells.get("C2")?.text?.trim() ?? "";
      s.check(!/[.,]\d$/.test(back.replace(/[.,]000$/, "")) && (await engineFormat(file, 1, AMOUNT)).numFormat === ACCOUNTING, `⌘Z took the decimal back: "${back}"`);
      await s.shot("undo");
    });

    await h.step("3", "Header: ⌘B, yellow fill, merge; ⌘Z steps, ⌘⇧Z redoes", "Select the header row: ⌘B, yellow fill, Merge & centre. ⌘Z undoes step by step, ⌘⇧Z redoes.", async (s) => {
      await selectRange(0, 0, 0, 3);
      s.must(sameRect(selection(), { firstRow: 0, firstCol: 0, lastRow: 0, lastCol: 3 }), "the header row A1:D1 is selected");
      await write("⌘B", () => gridKey("b", { meta: true }));
      s.check((await engineFormat(file, 0, 3)).bold, "⌘B made the header bold (D1 in the file)");
      s.check((await barShows((r) => r.bold, "Bold on")).bold, "the Bold button shows on");
      await write("yellow fill", () => pickControl("fill", "FFFF00", true));
      s.check((await engineFormat(file, 0, 1)).fill === "FFFF00", "B1 has the yellow fill");
      await write("merge & centre", () => pressControl("merge"));
      const merged = (await engineFormat(file, 0, 0)).merged;
      s.check(!!merged && sameRect(merged, { firstRow: 0, firstCol: 0, lastRow: 0, lastCol: 3 }), "A1:D1 is merged");
      s.check((await barShows((r) => r.merged, "merged")).merged, "the Merge button shows on");
      await s.shot("applied");

      await undoRedo(false, "⌘Z merge");
      let a = await engineFormat(file, 0, 0);
      s.check(!a.merged && a.fill === "FFFF00" && a.bold, "⌘Z 1: unmerged, fill and bold kept");
      await undoRedo(false, "⌘Z fill");
      a = await engineFormat(file, 0, 0);
      s.check(!a.merged && a.fill === null && a.bold, "⌘Z 2: fill gone, bold kept");
      await undoRedo(false, "⌘Z bold");
      a = await engineFormat(file, 0, 0);
      s.check(!a.bold && a.fill === null, "⌘Z 3: bold gone");
      await s.shot("undone");

      for (const what of ["bold", "fill", "merge"]) await undoRedo(true, `⌘⇧Z ${what}`);
      a = await engineFormat(file, 0, 0);
      s.check(a.bold && a.fill === "FFFF00" && !!a.merged, "⌘⇧Z ×3 redid bold, fill and merge");
      await s.shot("redone");
    });

    await h.step("4", "Outside borders on the table, bottom on the total row", "Select the table, Borders → Outside borders; on the total row → Bottom border. Existing edges are kept.", async (s) => {
      // The number label changes with the selection; the bar must not re-fit (moving Borders
      // into "more" as it is clicked closed its menu).
      const inline = async (row: number, col: number) => {
        await clickCell(row, col);
        await sleep(400);
        return [...bar().querySelectorAll<HTMLElement>(".fb-items [data-testid^='fb-']")].map((e) => e.dataset.testid).join(",");
      };
      const onText = await inline(1, 0);
      const onTotal = await inline(TOTAL, 3);
      s.check(onText === onTotal, `the bar keeps its inline controls from a text cell to D8 "Số nguyên (#,##0)"${onText === onTotal ? "" : ` (${onText} vs ${onTotal})`}`);
      await dragCells(0, 0, TOTAL, 3);
      s.must(sameRect(selection(), { firstRow: 0, firstCol: 0, lastRow: TOTAL, lastCol: 3 }), "the drag selected the table A1:D8");
      await write("outside borders", () => pickControl("borders", "outside"));
      await selectRange(TOTAL, 0, TOTAL, 3);
      await write("bottom border", () => pickControl("borders", "bottom"));
      const { check, at } = await officeCheck(absFile, [[0, 0], [0, 3], [3, 0], [3, 3], [4, 2], [TOTAL, 0], [TOTAL, 2], [TOTAL, 3]]);
      s.check(!check.problems.length, `the file passes the Office verifier${check.problems.length ? `: ${check.problems.join("; ")}` : ""}`);
      const b = (r: number, c: number) => at(r, c).border;
      s.check(has(b(0, 0)?.top) && has(b(0, 0)?.left), "outside: A1 top and left");
      s.check(has(b(0, 3)?.top) && has(b(0, 3)?.right), "outside: D1 top and right");
      s.check(has(b(3, 0)?.left) && has(b(3, 3)?.right), "outside: A4 left, D4 right");
      s.check(has(b(TOTAL, 0)?.bottom) && has(b(TOTAL, 0)?.left) && has(b(TOTAL, 3)?.right), "outside: A8 bottom/left, D8 right");
      s.check(!has(b(4, 2)?.left) && !has(b(4, 2)?.right), "no edges added inside the table (C5)");
      s.check(has(b(TOTAL, 2)?.top), "kept: the total row's existing top edge (C8)");
      s.check(has(b(TOTAL, 2)?.bottom), "bottom border on the total row (C8)");
      await s.shot();
    });

    await h.step("x-style-1", "Good on a workbook without it adds the named style", "After applying Good to B2 on a workbook without it, styles.xml has <cellStyle name=\"Good\" builtinId=\"26\"> and the readout cellStyle is \"Good\".", async (s) => {
      s.must((await cellStyleEntries(absFile, "Good")).length === 0, "the fixture workbook does not define Good");
      await clickCell(1, 1);
      await write("Good on B2", () => pickControl("cellStyle", "Good"));
      const entries = await cellStyleEntries(absFile, "Good");
      s.check(entries.length === 1 && /builtinId="26"/.test(entries[0]), `styles.xml has the Good cellStyle with builtinId 26 (${entries.join(" ") || "none"})`);
      const f = await engineFormat(file, 1, 1);
      s.check(f.cellStyle === "Good", `the readout of B2 is cellStyle "${f.cellStyle}"`);
      const shown = await pickerShows();
      s.check(shown === "Good", `the bar's style picker checks "${shown}"`);
      await s.shot();
    });

    await h.step("x-style-4", "A second use adds no duplicate", "Applying Good to a second cell adds no second Good entry.", async (s) => {
      await clickCell(2, 1);
      await write("Good on B3", () => pickControl("cellStyle", "Good"));
      const xml = (await zipPart(absFile, "xl/styles.xml")) ?? "";
      const entries = await cellStyleEntries(absFile, "Good");
      s.check(entries.length === 1, `one Good cellStyle after the second use (${entries.length})`);
      s.check(count(xml, /builtinId="26"/) === 1, "one builtinId 26 in styles.xml");
      s.check((await engineFormat(file, 2, 1)).cellStyle === "Good", "B3 reads as Good");
      const { check } = await officeCheck(absFile, [[1, 1], [2, 1]]);
      s.check(!check.problems.length, `the file passes the Office verifier${check.problems.length ? `: ${check.problems.join("; ")}` : ""}`);
      await s.shot();
    });

    await h.step("5", "Cell styles Total/Good/Bad, format painter, clear format", "Cell styles: \"Total\" on the total row, Good/Bad on a few cells; Format painter; Clear format.", async (s) => {
      await selectRange(TOTAL, 0, TOTAL, 3);
      await write("Total style", () => pickControl("cellStyle", "Total"));
      const total = await engineFormat(file, TOTAL, 2);
      s.check(styled(s, total, "Total"), `the total row has the Total style (bold ${total.bold}, style ${total.cellStyle})`);
      await clickCell(1, AMOUNT);
      await write("Good", () => pickControl("cellStyle", "Good"));
      const good = await engineFormat(file, 1, AMOUNT);
      s.check(styled(s, good, "Good"), `C2 is Good (fill ${good.fill}, style ${good.cellStyle})`);
      await clickCell(4, AMOUNT);
      await write("Bad", () => pickControl("cellStyle", "Bad"));
      const bad = await engineFormat(file, 4, AMOUNT);
      s.check(styled(s, bad, "Bad") && bad.fill !== good.fill, `C5 is Bad (fill ${bad.fill}, style ${bad.cellStyle})`);
      await s.shot("styles");

      await pressControl("painter");
      s.check(!!document.querySelector('[data-testid="fb-painter"].on') || !!document.querySelector(".fb-more-btn"), "the painter is armed");
      await write("format painter onto D5", () => clickCell(4, 3));
      const painted = await engineFormat(file, 4, 3);
      s.check(painted.fill === bad.fill && painted.bold === bad.bold && painted.cellStyle === bad.cellStyle, `the painter copied C5's format to D5 (fill ${painted.fill}, style ${painted.cellStyle})`);
      await s.shot("painter");

      await write("clear format", () => pressControl("clear"));
      const cleared = await engineFormat(file, 4, 3);
      s.check(!cleared.fill && !cleared.cellStyle && cleared.numFormat === "General" && !cleared.bold, `Clear format left D5 plain (${cleared.numFormat}, fill ${cleared.fill})`);
      await s.shot("cleared");
    });

    await h.step("6", "Round-trip; the bar is disabled during an agent write", "The file round-trips (engine re-read). While an agent write is in progress, the bar is disabled.", async (s) => {
      const { check, at } = await officeCheck(absFile, [[0, 0], [1, AMOUNT], [2, AMOUNT], [4, AMOUNT], [4, 3], [TOTAL, 0], [TOTAL, 2]]);
      s.check(!check.problems.length, `Office verifier: well-formed parts and relationships${check.problems.length ? ` — ${check.problems.join("; ")}` : ""}`);
      const fmt = (r: number, c: number) => at(r, c).format;
      const m = fmt(0, 0)?.merged;
      s.check(!!m && sameRect(m, { firstRow: 0, firstCol: 0, lastRow: 0, lastCol: 3 }) && !!fmt(0, 0)?.bold && fmt(0, 0)?.fill === "FFFF00", "re-read: header merged A1:D1, bold, yellow");
      s.check(fmt(2, AMOUNT)?.numFormat === ACCOUNTING, "re-read: C3 keeps the accounting code");
      const look = (r: number, c: number, fill: string) => fmt(r, c)?.fill === fill;
      s.check(look(1, AMOUNT, "C6EFCE") && look(4, AMOUNT, "FFC7CE") && !!fmt(TOTAL, 2)?.bold, "re-read: the Good, Bad and Total looks");
      s.check(!fmt(4, 3)?.fill && !fmt(4, 3)?.cellStyle, "re-read: D5 cleared");
      s.check(has(at(TOTAL, 0).border?.bottom) && has(at(0, 0).border?.left), "re-read: borders");
      const kept = await invoke<string>("qa_keep_file", { path: absFile, name: "BCTC-after.xlsx" });
      s.note(`file kept as ${kept}`);

      await host().hold(file, true);
      try {
        await waitFor(() => bar().getAttribute("aria-disabled") === "true", "the bar disabled while the file is held", 8000);
        s.check(readBar().disabled, "the bar is disabled while an agent writes the file");
        s.check(!!document.querySelector('[data-testid="canvas-readonly"]'), "the grid shows it is read-only");
        const before = version();
        await gridKey("b", { meta: true });
        await sleep(800);
        s.check(version() === before, "⌘B writes nothing while the file is held");
        await s.shot("busy");
      } finally {
        await host().hold(file, false);
      }
      await waitFor(() => bar().getAttribute("aria-disabled") === "false", "the bar enabled again after the write", 10_000);
      s.check(!readBar().disabled, "the bar is enabled again once the write ended");
      await s.shot("free");
    });
  },
};

export default scenario;
