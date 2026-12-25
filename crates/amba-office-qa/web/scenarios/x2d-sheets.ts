/**
 * The canvas grid's sheet tab bar, against the real app on synthetic workbooks:
 * `sheets-xlsx` (Sheet1 values and print titles; Sheet2 formulas, a list validation, a
 * conditional format and a chart on Sheet1; Sheet3; the name `Total` on Sheet1) and
 * `sheets15-xlsx` (15 sheets `Tháng 1`…`Tháng 15`) and `sheets-hidden-xlsx` (Sheet1, Sheet2, `Ẩn`
 * hidden and `Macro` very hidden), and `big-xlsx-10` (200,000 rows, columns A to H), whose saves are
 * long enough to press a key during one.
 *
 * Every step drives the app's own UI (file tree, tab bar, its "+" and sheet list, double-click,
 * the host's right-click menu, a pointer drag, ⌘Z) and checks the file on disk: the package
 * parts (`qa_zip_part`: workbook.xml, the worksheets, the chart) and the Office verifier.
 */
import { byTestId, testId, click, drag, frames, press, sleep, typeInto, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { cellPoint, clickCell, colEdgeX, displayed, grid, gridKey, headerY, nextVersion, settle, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Sheets.xlsx";
const MANY = "desk/Months.xlsx";
const HIDDEN = "desk/Hidden.xlsx";
const LONG = "desk/Long.xlsx";
const RENAMED = "Doanh thu";
const SHEET2_XML = "xl/worksheets/sheet2.xml";

const unescape = (x: string) => x.replace(/&apos;/g, "'").replace(/&quot;/g, '"').replace(/&gt;/g, ">").replace(/&lt;/g, "<").replace(/&amp;/g, "&");

function bar(): HTMLElement {
  const b = viewerRoot().querySelector<HTMLElement>('[data-testid="sheet-tabbar"]');
  if (!b) throw new Error("the sheet tab bar is not shown");
  return b;
}
const tabs = () => Array.from(bar().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]'));
const tabNames = () => tabs().map((t) => t.dataset.sheet ?? "");
const tabOf = (name: string) => tabs().find((t) => t.dataset.sheet === name) ?? null;
const activeTab = () => tabs().find((t) => t.classList.contains("active"))?.dataset.sheet ?? null;
const inBar = (id: string) => bar().querySelector<HTMLElement>(`[data-testid="${id}"]`);

/** The sheet names of workbook.xml in tab order, with their `state`. */
async function fileSheets(abs: string): Promise<Array<{ name: string; state: string }>> {
  const wb = (await zipPart(abs, "xl/workbook.xml")) ?? "";
  return Array.from(wb.matchAll(/<sheet\b[^>]*>/g)).map((m) => ({ name: unescape(/name="([^"]*)"/.exec(m[0])?.[1] ?? ""), state: /state="([^"]*)"/.exec(m[0])?.[1] ?? "visible" }));
}

/** Runs one tab bar action and waits for the file to change. */
async function write(what: string, act: () => Promise<void> | void) {
  const prev = version();
  await act();
  await settle(prev, what);
  await frames(2);
}

/** Right-clicks a tab and runs the host menu's item `id`. */
async function menu(name: string, id: string) {
  const t = tabOf(name);
  if (!t) throw new Error(`no tab ${name}`);
  const r = t.getBoundingClientRect();
  t.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, button: 2, buttons: 2 }));
  const item = await waitFor(() => document.querySelector<HTMLElement>(`[data-item-id="${id}"]`), `the menu item ${id}`, 5000);
  if (item.hasAttribute("disabled")) throw new Error(`the menu item ${id} is disabled`);
  click(item);
  await frames(2);
}

const MONTHS = { first: "Tháng 1", second: "Tháng 2", firstXml: "xl/worksheets/sheet1.xml", secondXml: "xl/worksheets/sheet2.xml" };

/** The number stored in cell `ref` of a worksheet part. */
const stored = (xml: string, ref: string) => Number(new RegExp(`<c r="${ref}"[^>]*><v>([^<]*)</v>`).exec(xml)?.[1] ?? NaN);

/** Shows the first month from its top-left corner, with A1 selected. */
async function firstMonth() {
  click(tabOf(MONTHS.first)!);
  await waitFor(() => activeTab() === MONTHS.first, "the first month selected", 4000);
  await frames(3);
  grid().el.scrollTo(0, 0);
  await frames(3);
  await clickCell(0, 0);
}

/** Opens the menu command `id` on cell A1 of the first month, and its dialog. */
async function monthDialog(id: string, dialog: string): Promise<HTMLElement> {
  await firstMonth();
  const at = cellPoint(0, 0);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: at.x, clientY: at.y, button: 2, buttons: 2 }));
  click(await menuItem(id));
  return testId(dialog, viewerRoot(), 6000);
}

/**
 * With a dialog of the first month open: the second month's tab is clicked, then `ok`. The first
 * month is written (`written`) and named in the notice, the second month's part keeps its bytes, and one ⌘Z restores the file.
 */
async function answeredFromAnotherSheet(s: StepContext, abs: string, dialog: HTMLElement, ok: string, written: (xml: string) => boolean, what: string) {
  const original = await fileBytes(abs);
  const second = await zipPart(abs, MONTHS.secondXml);
  s.must(!!second, `the fixture has ${MONTHS.secondXml}`);
  click(tabOf(MONTHS.second)!);
  await waitFor(() => activeTab() === MONTHS.second, "the second month selected", 4000);
  await frames(3);
  s.must(dialog.isConnected, "the dialog stays open when another sheet is shown");
  await s.shot("dialog");
  await write(what, () => click(byTestId(ok, dialog)!));
  const said = () => byTestId("canvas-notice", viewerRoot() as HTMLElement)?.textContent?.trim() ?? "";
  s.check(said().endsWith(MONTHS.first), `${what}: the notice names ${MONTHS.first} ("${said()}")`);
  s.check(written((await zipPart(abs, MONTHS.firstXml)) ?? ""), `${what}: written on ${MONTHS.first}, where it was chosen`);
  s.check((await zipPart(abs, MONTHS.secondXml)) === second, `${what}: ${MONTHS.secondXml} is unchanged`);
  s.check(activeTab() === MONTHS.second, `the view stays on ${MONTHS.second} (${activeTab()})`);
  await verified(s, abs, `after the ${what}`);
  await s.shot("written");
  const before = version();
  await gridKey("z", { meta: true });
  await settle(before, `⌘Z of the ${what}`);
  s.check(said().endsWith(MONTHS.first), `⌘Z of the ${what}: the notice names ${MONTHS.first} ("${said()}")`);
  await sleep(200);
  s.check(sameBytes(await fileBytes(abs), original), "one ⌘Z restores the bytes");
  s.check(activeTab() === MONTHS.second, `the view is still on ${MONTHS.second} (${activeTab()})`);
}

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** Types `text` in the active cell and presses Enter. */
async function typeCell(text: string) {
  press(text[0], {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await frames(1);
  press("Enter", {}, ed);
}

function pasteText(text: string) {
  const data = new DataTransfer();
  data.setData("text/plain", text);
  grid().el.focus({ preventScroll: true });
  grid().el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

const scenario: Scenario = {
  ref: "x2d-sheets",
  title: "Sheet tab bar: add, rename, duplicate, move, hide, delete, undo",
  async run(h: Harness) {
    const p = await projectWith(h, "Sheets QA", [
      ["sheets-xlsx", FILE],
      ["sheets15-xlsx", MANY],
      ["sheets-hidden-xlsx", HIDDEN],
      ["big-xlsx-10", LONG, ["x2d-21", "x2d-22"]],
    ]);
    const abs = p.abs(FILE);
    const original = await fileBytes(abs);
    let undoSteps = 0;

    const opened = await h.step("x2d-1", "Open: tab bar under the grid, its own hit area", "Open Sheets.xlsx from the file tree. One slim tab row under the grid: \"+\", the sheet list, then Sheet1 Sheet2 Sheet3 with the active tab raised. The grid's scrollbar ends above the tab row.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await waitFor(() => tabNames().length === 3, "three tabs", 10_000);
      s.check(tabNames().join(",") === "Sheet1,Sheet2,Sheet3", `tabs ${tabNames().join(", ")}`);
      s.check(activeTab() === "Sheet1", `Sheet1 is the active tab (${activeTab()})`);
      const b = bar().getBoundingClientRect();
      s.check(b.height >= 26 && b.height <= 36, `the bar is one slim row (${Math.round(b.height)} px)`);
      const scroller = grid().el.getBoundingClientRect();
      s.check(scroller.bottom <= b.top + 1, `the grid (and its scrollbar) ends above the tab row (${Math.round(scroller.bottom)} ≤ ${Math.round(b.top)})`);
      const strip = inBar("sheet-strip")!;
      s.check(strip.offsetHeight - strip.clientHeight <= 1, "the tab strip shows no scrollbar");
      s.check(!!inBar("sheet-add") && !!inBar("sheet-list-btn"), "\"+\" and the sheet list come first");
      await s.shot("bar");
    });
    if (!opened) {
      for (const id of ["x2d-2", "x2d-3", "x2d-4", "x2d-5", "x2d-6", "x2d-7", "x2d-8", "x2d-9", "x2d-10", "x2d-11", "x2d-12", "x2d-13", "x2d-14", "x2d-15", "x2d-16", "x2d-17", "x2d-18", "x2d-19", "x2d-20", "x2d-21", "x2d-22"]) h.skip(id, id, "", "skipped: step x2d-1 failed");
      return;
    }

    await h.step("x2d-2", "+ adds Sheet4 after the active sheet", "Click \"+\": a new Sheet4 appears right after Sheet1 and is selected.", async (s) => {
      await write("add", () => click(inBar("sheet-add")!));
      undoSteps++;
      s.check(tabNames().join(",") === "Sheet1,Sheet4,Sheet2,Sheet3", `tabs ${tabNames().join(", ")}`);
      s.check(activeTab() === "Sheet4", `Sheet4 is selected (${activeTab()})`);
      const f = await fileSheets(abs);
      s.check(f.map((x) => x.name).join(",") === "Sheet1,Sheet4,Sheet2,Sheet3", `workbook.xml order ${f.map((x) => x.name).join(", ")}`);
      await verified(s, abs, "after add");
      await s.shot();
    });

    await h.step("x2d-3", "Rename Sheet1: rules inline, formulas, name, chart, validation follow", `Double-click Sheet1: an invalid name shows the reason inline; "${RENAMED}" + Enter renames it. Sheet2's formulas, the name Total, the chart series, the list validation and the conditional format now name '${RENAMED}'.`, async (s) => {
      tabOf("Sheet1")!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
      const input = (await waitFor(() => bar().querySelector<HTMLInputElement>('[data-testid="sheet-rename-input"]'), "the rename field", 4000)) as HTMLInputElement;
      typeInto(input, "sheet2");
      await frames(2);
      const taken = inBar("sheet-rename-problem")?.textContent?.trim() ?? "";
      s.check(!!taken, `"sheet2" is refused inline: "${taken}"`);
      typeInto(input, "Q1/Q2");
      await frames(2);
      const chars = inBar("sheet-rename-problem")?.textContent?.trim() ?? "";
      s.check(!!chars && chars !== taken, `"Q1/Q2" is refused with its own reason: "${chars}"`);
      await s.shot("invalid");
      typeInto(input, RENAMED);
      await frames(2);
      s.check(!inBar("sheet-rename-problem"), "a valid name shows no problem");
      await write("rename", () => press("Enter", {}, input));
      undoSteps++;
      s.check(tabNames()[0] === RENAMED, `the first tab reads "${tabNames()[0]}"`);
      const s2 = unescape((await zipPart(abs, SHEET2_XML)) ?? "");
      s.check(s2.includes(`'${RENAMED}'!A1*2`), "Sheet2!A1 = 'Doanh thu'!A1*2");
      s.check(s2.includes(`SUM('${RENAMED}'!A1:A3)`), "Sheet2!A2 = SUM('Doanh thu'!A1:A3)");
      s.check(/<formula1>[^<]*'Doanh thu'!\$A\$1:\$A\$3/.test(s2), "the list validation's source follows");
      s.check(/<formula>[^<]*'Doanh thu'!\$A\$1>0/.test(s2), "the conditional format's formula follows");
      s.check(!s2.includes("Sheet1!"), "Sheet2 no longer names Sheet1");
      const wb = unescape((await zipPart(abs, "xl/workbook.xml")) ?? "");
      s.check(/<definedName name="Total"[^>]*>'Doanh thu'!\$A\$1:\$A\$3</.test(wb), "the name Total follows");
      s.check(/_xlnm\.Print_Titles"[^>]*>'Doanh thu'!\$1:\$1</.test(wb), "Doanh thu's print titles follow");
      const chart = unescape((await zipPart(abs, "xl/charts/chart1.xml")) ?? "");
      s.check(chart.includes(`<c:f>'${RENAMED}'!$A$1:$A$3</c:f>`), "the chart series follows");
      await verified(s, abs, "after rename");
      await s.shot();
    });

    await h.step("x2d-4", "Duplicate Sheet3 → Sheet3 (2) after it", "Right-click Sheet3 → Duplicate: \"Sheet3 (2)\" appears right after it, selected, with Sheet3's content.", async (s) => {
      await write("duplicate", () => menu("Sheet3", "sheet-duplicate"));
      undoSteps++;
      s.check(tabNames().join(",") === `${RENAMED},Sheet4,Sheet2,Sheet3,Sheet3 (2)`, `tabs ${tabNames().join(", ")}`);
      s.check(activeTab() === "Sheet3 (2)", `the copy is selected (${activeTab()})`);
      await verified(s, abs, "after duplicate");
      await s.shot();
    });

    await h.step("x2d-5", "Move: drag a tab (drop line), then Move right", "Drag \"Sheet3 (2)\" before Sheet4: a drop line shows and it lands there. Then right-click it → Move right: it moves one place right.", async (s) => {
      const from = tabOf("Sheet3 (2)")!.getBoundingClientRect();
      const to = tabOf("Sheet4")!.getBoundingClientRect();
      const prev = version();
      let line = false;
      const watch = new MutationObserver(() => (line ||= !!inBar("sheet-drop-line")));
      watch.observe(bar(), { childList: true, subtree: true });
      await drag(tabOf("Sheet3 (2)")!, from.left + from.width / 2, from.top + from.height / 2, to.left + 4, to.top + to.height / 2, 8);
      watch.disconnect();
      const moved = await waitFor(() => version() !== prev, "the drag's write", 6000).then(() => true, () => false);
      if (moved) {
        await settle(prev, "drag");
        undoSteps++;
        s.check(line, "a drop line showed while dragging");
        s.check(tabNames().join(",") === `${RENAMED},Sheet3 (2),Sheet4,Sheet2,Sheet3`, `after the drag: ${tabNames().join(", ")}`);
      } else {
        s.note("the pointer drag did not move the tab in WKWebView; the menu move below covers the write");
        s.check(false, "the drag moved the tab");
      }
      await s.shot("drag");
      const name = "Sheet3 (2)";
      const before = tabNames().indexOf(name);
      await write("move right", () => menu(name, "sheet-move-right"));
      undoSteps++;
      s.check(tabNames().indexOf(name) === before + 1, `Move right: ${tabNames().join(", ")}`);
      const f = await fileSheets(abs);
      s.check(f.map((x) => x.name).join(",") === tabNames().join(","), "workbook.xml has the same order");
      const wb = (await zipPart(abs, "xl/workbook.xml")) ?? "";
      const titles = /localSheetId="(\d+)"[^>]*>[^<]*Doanh thu/.exec(unescape(wb));
      s.check(!!titles && f[Number(titles[1])]?.name === RENAMED, "the print titles still belong to Doanh thu (localSheetId follows the move)");
      await verified(s, abs, "after move");
      await s.shot("menu");
    });

    await h.step("x2d-6", "Hide Sheet3, then unhide it from the sheet list", "Right-click Sheet3 → Hide: its tab goes, the file marks it hidden. The sheet list shows it marked hidden; clicking it there unhides it.", async (s) => {
      await write("hide", () => menu("Sheet3", "sheet-hide"));
      undoSteps++;
      s.check(!tabNames().includes("Sheet3"), `Sheet3's tab is gone (${tabNames().join(", ")})`);
      s.check((await fileSheets(abs)).find((x) => x.name === "Sheet3")?.state === "hidden", "workbook.xml: Sheet3 state=\"hidden\"");
      s.check(!((await zipPart(abs, "xl/workbook.xml")) ?? "").includes("veryHidden"), "never \"veryHidden\"");
      click(inBar("sheet-list-btn")!);
      const item = await waitFor(() => bar().querySelector<HTMLElement>('[data-testid="sheet-list-item"][data-sheet="Sheet3"]'), "Sheet3 in the sheet list", 4000);
      s.check(item.classList.contains("sheet-hidden"), "the list marks Sheet3 hidden (class sheet-hidden since Vue step 2)");
      await s.shot("list");
      await write("unhide", () => click(item));
      undoSteps++;
      s.check(tabNames().includes("Sheet3") && activeTab() === "Sheet3", `Sheet3 is back and selected (${tabNames().join(", ")})`);
      s.check((await fileSheets(abs)).find((x) => x.name === "Sheet3")?.state === "visible", "workbook.xml: Sheet3 visible again");
      await verified(s, abs, "after unhide");
      await s.shot();
    });

    await h.step("x2d-7", "Delete Doanh thu: the confirm counts the #REF!", `Right-click "${RENAMED}" → Delete…: the confirm names the sheet and says how many formulas become #REF!. Delete: Sheet2's formulas read #REF!.`, async (s) => {
      await menu(RENAMED, "sheet-delete");
      const title = await waitFor(() => inBar("sheet-delete-title"), "the delete confirm", 4000);
      const refs = await waitFor(() => (/\d/.test(inBar("sheet-delete-refs")?.textContent ?? "") ? inBar("sheet-delete-refs") : null), "the #REF! count", 6000);
      s.check((title.textContent ?? "").includes(RENAMED), `the confirm names the sheet: "${title.textContent?.trim()}"`);
      s.check(/\b4\b/.test(refs.textContent ?? ""), `it counts 4 references (two formulas, the name, the chart): "${refs.textContent?.trim()}"`);
      await s.shot("confirm");
      await write("delete", () => click(inBar("sheet-delete-ok")!));
      undoSteps++;
      s.check(!tabNames().includes(RENAMED), `the tab is gone (${tabNames().join(", ")})`);
      const s2 = unescape((await zipPart(abs, SHEET2_XML)) ?? "");
      s.check(/<f>#REF!\*2<\/f>/.test(s2), "Sheet2!A1 is now =#REF!*2");
      const wb = unescape((await zipPart(abs, "xl/workbook.xml")) ?? "");
      s.check(/<definedName name="Total"[^>]*>#REF!/.test(wb), "the name Total is #REF!");
      await verified(s, abs, "after delete");
      await s.shot();
    });

    await h.step("x2d-8", "⌘Z back to the original bytes", "Press ⌘Z once per change: every change is one undo step, and the file ends byte-identical to the original.", async (s) => {
      for (let i = 0; i < undoSteps; i++) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `⌘Z ${i + 1}`);
      }
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), original), `after ${undoSteps} × ⌘Z the file is byte-identical to the original`);
      await waitFor(() => tabNames().join(",") === "Sheet1,Sheet2,Sheet3", "the original tabs", 6000).catch(() => null);
      s.check(tabNames().join(",") === "Sheet1,Sheet2,Sheet3", `tabs ${tabNames().join(", ")}`);
      await s.shot();
    });

    await h.step("x2d-9", "Read-only while an agent writes the file", "While an agent holds the file, the tab bar shows read-only, \"+\" is disabled and a double-click does not rename.", async (s) => {
      await host().hold({ projectId: p.project.id, path: FILE }, true);
      try {
        await waitFor(() => inBar("sheet-tabbar-busy"), "the read-only notice", 8000);
        s.check(inBar("sheet-add")!.hasAttribute("disabled"), "\"+\" is disabled");
        tabOf("Sheet2")!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
        await frames(2);
        s.check(!inBar("sheet-rename-input"), "a double-click does not rename");
        await s.shot("busy");
      } finally {
        await host().hold({ projectId: p.project.id, path: FILE }, false);
      }
      await waitFor(() => !inBar("sheet-tabbar-busy"), "the bar editable again", 10_000);
      s.check(!inBar("sheet-add")!.hasAttribute("disabled"), "\"+\" is enabled again");
      s.check(sameBytes(await fileBytes(abs), original), "nothing was written while held");
      await s.shot("free");
    });
    await h.step("x2d-10", "15 sheets: arrows and the list reach the last; clicks never scroll the grid", "Open Months.xlsx (15 sheets). The tab strip scrolls with ‹ › (no scrollbar): Tháng 15 is reached by the arrows and by the sheet list. Scroll the grid, then click the active tab, the arrows and the list: the grid's scroll position stays.", async (s) => {
      await openFromTree(MANY);
      await waitFor(() => tabNames().length === 15, "15 tabs", 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      const right = inBar("sheet-scroll-right")!;
      const left = inBar("sheet-scroll-left")!;
      s.check(right.offsetParent !== null && left.offsetParent !== null, "the ‹ › arrows show for 15 tabs");
      const strip = inBar("sheet-strip")!;
      s.check(strip.offsetHeight - strip.clientHeight <= 1, "the strip has no visible scrollbar");
      await s.shot("before");
      const g = grid().el;
      g.scrollTo(400, 600);
      await frames(3);
      const at = { top: g.scrollTop, left: g.scrollLeft };
      s.check(at.top > 0 && at.left > 0, `the grid scrolled to ${at.left},${at.top}`);
      for (let i = 0; i < 20 && !right.hasAttribute("disabled"); i++) {
        click(right);
        await frames(1);
      }
      const last = tabOf("Tháng 15")!;
      const sr = strip.getBoundingClientRect();
      const lr = last.getBoundingClientRect();
      s.check(lr.right <= sr.right + 1 && lr.left >= sr.left - 1, "› scrolled Tháng 15 into view");
      click(tabOf(activeTab()!)!);
      click(left);
      await frames(3);
      s.check(g.scrollTop === at.top && g.scrollLeft === at.left, `the active tab and the arrows left the grid's scroll at ${g.scrollLeft},${g.scrollTop}`);
      const wheel = new WheelEvent("wheel", { deltaY: 200, bubbles: true, cancelable: true });
      strip.dispatchEvent(wheel);
      await frames(2);
      s.check(wheel.defaultPrevented && g.scrollTop === at.top, "the wheel over the tabs scrolls the tabs only");
      for (let i = 0; i < 20 && !right.hasAttribute("disabled"); i++) click(right);
      await frames(2);
      click(tabOf("Tháng 15")!);
      await waitFor(() => activeTab() === "Tháng 15", "Tháng 15 selected by its tab", 4000);
      s.check(activeTab() === "Tháng 15", "the last sheet is reached by the arrows");
      await s.shot("arrows");
      click(tabOf("Tháng 15")!);
      await frames(2);
      const g15 = grid().el;
      g15.scrollTo(200, 300);
      await frames(3);
      const at15 = { top: g15.scrollTop, left: g15.scrollLeft };
      click(tabOf("Tháng 15")!);
      await frames(3);
      s.check(g15.scrollTop === at15.top && g15.scrollLeft === at15.left, "clicking the active tab does not move the grid");
      click(inBar("sheet-list-btn")!);
      const first = await waitFor(() => bar().querySelector<HTMLElement>('[data-testid="sheet-list-item"][data-sheet="Tháng 1"]'), "Tháng 1 in the list", 4000);
      click(first);
      await waitFor(() => activeTab() === "Tháng 1", "Tháng 1 selected from the list", 4000);
      click(inBar("sheet-list-btn")!);
      const item = await waitFor(() => bar().querySelector<HTMLElement>('[data-testid="sheet-list-item"][data-sheet="Tháng 15"]'), "Tháng 15 in the list", 4000);
      await s.shot("list");
      click(item);
      await waitFor(() => activeTab() === "Tháng 15", "Tháng 15 selected from the list", 4000);
      s.check(activeTab() === "Tháng 15", "the last sheet is reached through the sheet list");
      await s.shot("after");
    });

    await h.step("x2d-11", "The wheel scrolls inside the sheet list", "In Months.xlsx (15 sheets) open the sheet list: it is taller than its box and a wheel over its rows scrolls the list itself. The tab bar no longer swallows it: the event is not cancelled, the tab strip does not move and the grid does not scroll.", async (s) => {
      click(inBar("sheet-list-btn")!);
      const panel = await waitFor(() => bar().querySelector<HTMLElement>('[data-testid="sheet-panel"]'), "the sheet list", 4000);
      const row = panel.querySelectorAll<HTMLElement>('[data-testid="sheet-list-item"]')[4]!;
      const strip = inBar("sheet-strip")!;
      const g = grid().el;
      const before = { strip: strip.scrollLeft, top: g.scrollTop, left: g.scrollLeft };
      const ev = new WheelEvent("wheel", { deltaY: 80, bubbles: true, cancelable: true });
      row.dispatchEvent(ev);
      // A synthetic wheel does not scroll natively; scroll the list as WebKit would when the event is left to it.
      if (!ev.defaultPrevented) panel.scrollTop += 80;
      await frames(2);
      s.note(`list ${panel.scrollHeight}px in a ${panel.clientHeight}px box; wheel cancelled: ${ev.defaultPrevented}; list scrollTop ${panel.scrollTop}`);
      s.check(panel.scrollHeight > panel.clientHeight, "the list of 15 sheets is taller than its box");
      s.check(!ev.defaultPrevented && panel.scrollTop > 0, "a wheel over the list scrolls the list");
      s.check(strip.scrollLeft === before.strip, "the tab strip did not move");
      s.check(g.scrollTop === before.top && g.scrollLeft === before.left, "the grid did not scroll");
      await s.shot("list-wheel");
      press("Escape", {}, panel);
      // The footer holds only "+", the list and the tabs, over the full width (the zoom control
      // moved into the format bar): 15 tabs scroll inside the bar and never push it out.
      const footer = viewerRoot().querySelector<HTMLElement>(".canvas-footer");
      const fr = footer?.getBoundingClientRect();
      const vr = (viewerRoot() as Element).getBoundingClientRect();
      s.note(`footer ${fr ? `${Math.round(fr.left)}–${Math.round(fr.right)}` : "missing"} px in a viewer ending at ${Math.round(vr.right)} px`);
      s.check(!!footer && !footer.querySelector('[data-testid="canvas-zoom-control"]'), "the footer has no zoom control");
      s.check(!!footer && footer.scrollWidth <= footer.clientWidth + 1 && !!fr && fr.right <= vr.right + 1, "the footer with 15 tabs does not overflow the viewer");
    });

    // A dialog belongs to the sheet it was opened on, whatever tab is clicked before its OK.
    await h.step("x2d-15", "A sort confirmed from another sheet", "In Months.xlsx open Sort… on Tháng 1, choose Z to A, click the tab Tháng 2, then OK: Tháng 1 is sorted, the part of Tháng 2 is byte-identical, and one ⌘Z restores the file.", async (s) => {
      const dialog = await monthDialog("sort-custom", "canvas-sort-dialog");
      const order = byTestId("canvas-sort-order", dialog) as HTMLSelectElement;
      order.selectedIndex = 1;
      order.dispatchEvent(new Event("change", { bubbles: true }));
      const header = byTestId("canvas-sort-header", dialog) as HTMLInputElement;
      if (header.checked) click(header);
      await frames(2);
      s.must(!header.checked && order.selectedIndex === 1, "the dialog sorts every row, Z to A");
      await answeredFromAnotherSheet(s, p.abs(MANY), dialog, "canvas-sort-ok", (xml) => stored(xml, "A1") === 1119 && stored(xml, "A120") === 1000, "sort");
    });

    // This one acts on the cells selected at its OK, so it goes with its sheet.
    await h.step("x2d-16", "The Insert cells box closes with its sheet", "Select A1 of Tháng 1, Insert cells…, Shift cells down, then click the tab Tháng 2: the box closes and the file keeps its bytes.", async (s) => {
      const many = p.abs(MANY);
      const original = await fileBytes(many);
      const dialog = await monthDialog("insert-cells", "canvas-structure-dialog");
      const down = byTestId("canvas-structure-shift-down", dialog) as HTMLInputElement;
      click(down);
      await frames(2);
      s.must(down.checked, "Shift cells down is chosen");
      click(tabOf(MONTHS.second)!);
      await waitFor(() => activeTab() === MONTHS.second, "the second month selected", 4000);
      await frames(3);
      s.check(!dialog.isConnected && !byTestId("canvas-structure-dialog", viewerRoot() as HTMLElement), "the box is closed");
      await sleep(500);
      s.check(sameBytes(await fileBytes(many), original), "nothing was written");
      await s.shot();
    });

    // The user's own fast work is no change from outside.
    await h.step("x2d-17", "A column width dragged right after a typed cell", "On Tháng 1 type 5 in A1, press Enter and at once drag the border of column B: both are in the file, no warning is shown, and two ⌘Z restore it.", async (s) => {
      const many = p.abs(MANY);
      const original = await fileBytes(many);
      await firstMonth();
      const first = version();
      press("5", {}, grid().el);
      const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      ed.value = "5";
      ed.dispatchEvent(new Event("input", { bubbles: true }));
      await frames(1);
      press("Enter", {}, ed);
      const x = colEdgeX(1);
      await drag(grid().el, x, headerY(), x + 40, headerY(), 3);
      const warned = viewerRoot().querySelector('[data-testid="canvas-notice"].warn')?.textContent?.trim() ?? "";
      s.check(!warned, `no warning${warned ? `: "${warned}"` : ""}`);
      const width = (xml: string) => Number(/<col\b(?=[^>]*\bmin="2")[^>]*\bwidth="([^"]+)"/.exec(xml)?.[1] ?? 0);
      const both = await waitFor(async () => {
        const xml = (await zipPart(many, MONTHS.firstXml)) ?? "";
        return stored(xml, "A1") === 5 && width(xml) > 10 ? xml : null;
      }, "the value and the width in the file", 10_000).catch(() => null);
      s.check(!!both, "A1 is 5 and column B is wider, both in the file");
      await settle(first, "the typed cell and the width");
      await verified(s, many, "after both");
      await s.shot();
      for (const what of ["the width", "the typed cell"]) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `⌘Z of ${what}`);
      }
      await sleep(200);
      s.check(sameBytes(await fileBytes(many), original), "two ⌘Z restore the bytes");
    });

    await h.step("x2d-18", "A comment saved from another sheet", "In Months.xlsx open Comment on A1 of Tháng 1, type a text, click the tab Tháng 2, then Save: the comment is on A1 of Tháng 1, the part of Tháng 2 is byte-identical, and one ⌘Z restores the file.", async (s) => {
      const dialog = await monthDialog("comment", "canvas-note-dialog");
      typeInto(byTestId("canvas-note-text", dialog) as HTMLInputElement, "Check this month");
      await frames(1);
      await answeredFromAnotherSheet(s, p.abs(MANY), dialog, "canvas-note-save", (xml) => /<legacyDrawing\b/.test(xml), "comment");
    });

    // Cells that moved are not the cells that were cut.
    await h.step("x2d-19", "A cut, a row inserted above, a paste", "On Tháng 1 cut A2 (1001), insert a row above row 1, then paste at D5: the cut is dropped with a notice when the row comes in, no cell is emptied by the paste (A2 is 1000, A3 is 1001), and two ⌘Z restore the file.", async (s) => {
      const many = p.abs(MANY);
      const original = await fileBytes(many);
      const ants = () => byTestId("canvas-cut-ants", viewerRoot() as HTMLElement);
      await firstMonth();
      await clickCell(1, 0);
      await gridKey("x", { meta: true });
      await waitFor(() => ants(), "the marching ants", 3000);
      await clickCell(0, 0);
      const at = cellPoint(0, 0);
      await write("insert a row", async () => {
        grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: at.x, clientY: at.y, button: 2, buttons: 2 }));
        click(await menuItem("insert-rows-above"));
      });
      s.check(!ants(), "the marching ants are gone");
      s.check(!!viewerRoot().querySelector('[data-testid="canvas-notice"].warn'), "a notice says that the cut was cancelled");
      await s.shot("dropped");
      await clickCell(4, 3);
      await write("paste", () => {
        const data = new DataTransfer();
        data.setData("text/plain", "1001");
        grid().el.focus({ preventScroll: true });
        grid().el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
      });
      const xml = (await zipPart(many, MONTHS.firstXml)) ?? "";
      const cells = ["A2", "A3", "A4", "D5"].map((ref) => stored(xml, ref));
      s.check(cells.join() === "1000,1001,1002,1001", `A2, A3, A4 and D5 hold ${cells.join(", ")}`);
      await verified(s, many, "after the paste");
      for (const what of ["the paste", "the inserted row"]) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `⌘Z of ${what}`);
      }
      await sleep(200);
      s.check(sameBytes(await fileBytes(many), original), "two ⌘Z restore the bytes");
    });

    await h.step("x2d-20", "⌘Z pressed right after a typed cell", "On Tháng 1 type 7 in A1, press Enter and at once ⌘Z: the file has its bytes back. ⌘⇧Z writes the 7, and one more ⌘Z restores the bytes.", async (s) => {
      const many = p.abs(MANY);
      const original = await fileBytes(many);
      await firstMonth();
      press("7", {}, grid().el);
      const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      ed.value = "7";
      ed.dispatchEvent(new Event("input", { bubbles: true }));
      await frames(1);
      press("Enter", {}, ed);
      // As a real key press: to the element that has the focus, which is the text field still.
      s.must(document.activeElement === ed, "the text field has the focus when ⌘Z is pressed");
      press("z", { meta: true });
      await sleep(1500);
      s.check(sameBytes(await fileBytes(many), original), "the typed cell is undone");
      await write("⌘⇧Z", () => gridKey("z", { meta: true, shift: true }));
      s.check(stored((await zipPart(many, MONTHS.firstXml)) ?? "", "A1") === 7, "⌘⇧Z writes the 7: it had been written and undone");
      await write("⌘Z", () => gridKey("z", { meta: true }));
      await sleep(200);
      s.check(sameBytes(await fileBytes(many), original), "⌘Z restores the bytes");
    });

    // A save that lasts: what is pressed meanwhile is about the write that runs.
    const longAbs = p.abs(LONG);
    /** What cells of the long sheet show in the file, joined. */
    const shown = async (...cells: string[]) => {
      const got = await displayed({ projectId: p.project.id, path: LONG, sheet: "Số liệu" }, 0, 9, 6, 2);
      return cells.map((c) => got.get(c)?.text ?? "").join();
    };
    const openLong = async () => {
      const bytes = await fileBytes(longAbs);
      await openFromTree(LONG);
      await waitFor(() => version() && !viewerRoot().querySelector('[data-testid="sheet-tab"][data-sheet="Sheet1"], [data-testid="sheet-tab"][data-sheet="Tháng 1"]'), "the long sheet's layout", 60_000);
      return bytes;
    };
    /** Scrolls the long sheet to its first empty columns: a window may be too narrow for I to K beside the data. */
    const showEmptyColumns = async () => {
      const g = grid();
      const left = (col: number) => g.geometry.value!.colX(col, g.view.value);
      const head = () => g.geometry.value!.headerW;
      g.el.scrollLeft = (left(8) - head() + g.view.value.scrollLeft) * (g.zoom?.value ?? 1);
      await waitFor(() => left(8) >= head() - 1 && left(11) <= g.view.value.width, "the columns I to K on screen", 5000);
      await frames(2);
    };
    const longSaved = async (what: string, act: () => Promise<void> | void) => {
      const prev = version();
      await act();
      await nextVersion(prev, what, 60_000);
      await frames(2);
    };
    await h.step("x2d-21", "⌘Z pressed while a paste is being saved", "Open Long.xlsx (200,000 rows) and scroll right to the empty columns. Type first in J1 and wait for the save. Paste a text at J3 and press ⌘Z while the paste is still being saved: the paste is undone, J1 keeps its text. One more ⌘Z empties J1: no other undo step is left, and the file has its bytes back.", async (s) => {
      const original = await openLong();
      await showEmptyColumns();
      await clickCell(0, 9);
      await longSaved("the typed cell", () => typeCell("first"));
      await clickCell(2, 9);
      const prev = version();
      pasteText("pasted");
      await sleep(50);
      // Read in the turn of the key press: a save that has just ended is no pass.
      const saving = grid().edits?.().saving;
      const pressed = gridKey("z", { meta: true });
      s.must(saving === true && version() === prev, "the paste is still being saved when ⌘Z is pressed");
      await pressed;
      const landed = await nextVersion(prev, "the paste", 60_000);
      await nextVersion(landed, "⌘Z of the paste", 60_000).catch(() => null);
      await sleep(500);
      const after = await shown("J1", "J3");
      s.check(after === "first,", `J1 and J3 show "${after}" (expected J1 as typed and J3 empty)`);
      await s.shot("undone");
      await longSaved("⌘Z of the typed cell", () => gridKey("z", { meta: true }));
      await sleep(200);
      s.check(sameBytes(await fileBytes(longAbs), original), "one more ⌘Z restores the bytes");
      const last = version();
      await gridKey("z", { meta: true });
      await sleep(1000);
      s.check(version() === last, "no undo step is left");
    });

    await h.step("x2d-22", "A cut, a value typed into the cut cell, a paste", "In Long.xlsx, scrolled to the empty columns, type 11 in J2, cut J2, type 22 in J2, then paste at K5: the cut ends with a notice when the 22 is written, the paste writes a copy (K5 is 11) and J2 keeps the 22. Three ⌘Z restore the file.", async (s) => {
      const original = await openLong();
      const ants = () => byTestId("canvas-cut-ants", viewerRoot() as HTMLElement);
      await showEmptyColumns();
      await clickCell(1, 9);
      await longSaved("the first value", () => typeCell("11"));
      await clickCell(1, 9);
      await gridKey("x", { meta: true });
      await waitFor(() => ants(), "the marching ants", 3000);
      await longSaved("the value typed into the cut cell", () => typeCell("22"));
      s.check(!ants(), "the marching ants are gone");
      s.check(!!viewerRoot().querySelector('[data-testid="canvas-notice"].warn'), "a notice says that the cut was cancelled");
      await s.shot("dropped");
      await clickCell(4, 10);
      await longSaved("the paste", () => pasteText("11"));
      const after = await shown("J2", "K5");
      s.check(after === "22,11", `J2 and K5 show "${after}" (expected 22,11)`);
      for (const what of ["the paste", "the second value", "the first value"]) await longSaved(`⌘Z of ${what}`, () => gridKey("z", { meta: true }));
      await sleep(200);
      s.check(sameBytes(await fileBytes(longAbs), original), "three ⌘Z restore the bytes");
    });

    // Very hidden sheets, Shift+F11, the 31-character limit.
    const hiddenAbs = p.abs(HIDDEN);
    const hiddenOriginal = await fileBytes(hiddenAbs);
    const hiddenOpen = await h.step("x2d-12", "Very hidden is never offered", "Open Hidden.xlsx (Sheet1, Sheet2, Ẩn hidden, Macro very hidden). The sheet list and the Unhide panel show Ẩn but never Macro. Unhiding Ẩn from the list writes the file, and the file still marks Macro very hidden; ⌘Z restores the bytes.", async (s) => {
      await openFromTree(HIDDEN);
      await waitFor(() => tabNames().join(",") === "Sheet1,Sheet2", "the two visible tabs", 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      const f0 = await fileSheets(hiddenAbs);
      s.must(f0.find((x) => x.name === "Macro")?.state === "veryHidden" && f0.find((x) => x.name === "Ẩn")?.state === "hidden", `the fixture: ${f0.map((x) => `${x.name}=${x.state}`).join(", ")}`);
      click(inBar("sheet-list-btn")!);
      await waitFor(() => bar().querySelector('[data-testid="sheet-list-item"]'), "the sheet list", 4000);
      const listed = Array.from(bar().querySelectorAll<HTMLElement>('[data-testid="sheet-list-item"]')).map((e) => e.dataset.sheet ?? "");
      s.check(listed.join(",") === "Sheet1,Sheet2,Ẩn", `the sheet list shows ${listed.join(", ")}`);
      await s.shot("list");
      press("Escape", {}, bar().querySelector('[data-testid="sheet-panel"]') ?? bar());
      await frames(2);
      await menu("Sheet1", "sheet-unhide");
      await waitFor(() => bar().querySelector('[data-testid="sheet-panel"][data-kind="unhide"]'), "the Unhide panel", 4000);
      const unhide = Array.from(bar().querySelectorAll<HTMLElement>('[data-testid="sheet-unhide-item"]')).map((e) => e.dataset.sheet ?? "");
      s.check(unhide.join(",") === "Ẩn", `the Unhide panel offers ${unhide.join(", ")}`);
      await s.shot("unhide");
      press("Escape", {}, bar().querySelector('[data-testid="sheet-panel"]') ?? bar());
      await frames(2);
      click(inBar("sheet-list-btn")!);
      const item = await waitFor(() => bar().querySelector<HTMLElement>('[data-testid="sheet-list-item"][data-sheet="Ẩn"]'), "Ẩn in the sheet list", 4000);
      await write("unhide Ẩn", () => click(item));
      s.check(tabNames().includes("Ẩn") && !tabNames().includes("Macro"), `tabs ${tabNames().join(", ")}`);
      const f1 = await fileSheets(hiddenAbs);
      s.check(f1.find((x) => x.name === "Ẩn")?.state === "visible", "workbook.xml: Ẩn visible");
      s.check(f1.find((x) => x.name === "Macro")?.state === "veryHidden", "workbook.xml: Macro still very hidden after the write");
      await verified(s, hiddenAbs, "after the unhide");
      const prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "⌘Z of the unhide");
      await sleep(200);
      s.check(sameBytes(await fileBytes(hiddenAbs), hiddenOriginal), "one ⌘Z restores the bytes");
    });
    if (!hiddenOpen) {
      for (const id of ["x2d-13", "x2d-14"]) h.skip(id, id, "", "skipped: step x2d-12 failed");
      return;
    }

    await h.step("x2d-13", "Shift+F11 inserts before the active sheet", "Select Sheet2, press Shift+F11 on the grid: a new sheet (the next free SheetN) appears right before Sheet2 and is selected; Macro stays very hidden; one ⌘Z removes it and the bytes match.", async (s) => {
      await waitFor(() => tabNames().join(",") === "Sheet1,Sheet2", "the two visible tabs again", 6000);
      click(tabOf("Sheet2")!);
      await waitFor(() => activeTab() === "Sheet2", "Sheet2 selected", 4000);
      const before = await fileSheets(hiddenAbs);
      const names = before.map((x) => x.name.toLowerCase());
      let n = before.length + 1;
      while (names.includes(`sheet${n}`)) n++;
      const added = `Sheet${n}`;
      await write("Shift+F11", () => gridKey("F11", { shift: true }));
      s.check(tabNames().join(",") === `Sheet1,${added},Sheet2`, `tabs ${tabNames().join(", ")} (expected ${added} before Sheet2)`);
      s.check(activeTab() === added, `${added} is selected (${activeTab()})`);
      const f = await fileSheets(hiddenAbs);
      const order = f.map((x) => x.name);
      s.check(order.indexOf(added) === order.indexOf("Sheet2") - 1, `workbook.xml order ${order.join(", ")}`);
      s.check(f.find((x) => x.name === "Macro")?.state === "veryHidden", "Macro is still very hidden");
      await verified(s, hiddenAbs, "after Shift+F11");
      await s.shot("inserted");
      const prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "⌘Z of the insert");
      await sleep(200);
      s.check(sameBytes(await fileBytes(hiddenAbs), hiddenOriginal), "one ⌘Z removes it: the bytes match the original");
      await waitFor(() => tabNames().join(",") === "Sheet1,Sheet2", "the original tabs", 6000).catch(() => null);
      s.check(tabNames().join(",") === "Sheet1,Sheet2", `tabs ${tabNames().join(", ")}`);
    });

    await h.step("x2d-14", "31-character names", "Double-click Sheet1: a name of 32 x is refused inline; 31 x shows no problem and Enter renames the sheet in the file; ⌘Z restores the bytes.", async (s) => {
      tabOf("Sheet1")!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
      const input = (await waitFor(() => bar().querySelector<HTMLInputElement>('[data-testid="sheet-rename-input"]'), "the rename field", 4000)) as HTMLInputElement;
      typeInto(input, "x".repeat(32));
      await frames(2);
      const long = inBar("sheet-rename-problem")?.textContent?.trim() ?? "";
      s.check(!!long, `32 characters are refused inline: "${long}"`);
      await s.shot("32");
      const name = "x".repeat(31);
      typeInto(input, name);
      await frames(2);
      s.check(!inBar("sheet-rename-problem"), "31 characters show no problem");
      await write("rename to 31 x", () => press("Enter", {}, input));
      s.check(tabNames()[0] === name, `the first tab reads ${tabNames()[0]} (${tabNames()[0]?.length} characters)`);
      s.check((await fileSheets(hiddenAbs))[0]?.name === name, "workbook.xml names the sheet with 31 x");
      await verified(s, hiddenAbs, "after the rename");
      const prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "⌘Z of the rename");
      await sleep(200);
      s.check(sameBytes(await fileBytes(hiddenAbs), hiddenOriginal), "one ⌘Z restores the bytes");
    });

  },
};

export default scenario;
