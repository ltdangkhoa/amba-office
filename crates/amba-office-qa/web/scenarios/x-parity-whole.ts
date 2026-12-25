/**
 * Entire rows and columns only from the headers, against the real app on the
 * synthetic `parity5-xlsx` (sheet `Ledger`: the table `SalesTbl` on A1:F202, the sheet's data ends
 * there; sheet `Bare`: the table `BareTbl` on A1:C4, Amount `[@Qty]*[@[Unit price]]`, written as
 * `[[#This Row],Qty]*…`).
 *
 * - a range that merely reaches the data's last row or column (C1:D202, A1:F202) is cells: ⌘⇧= /
 *   ⌘- open the Insert / Delete dialog;
 * - a header click selects to the sheet's end (C1:C1048576, A5:XFD5) and ⌘⇧= / ⌘- change entire
 *   columns or rows at once; the header's menu offers only its own axis;
 * - deleting the Qty column turns `[[#This Row],Qty]` into #REF!.
 *
 * Every step undoes its own writes and compares the file's bytes with how the step found them.
 */
import { SHEET_COLS, SHEET_ROWS } from "amba-office-render";
import { byTestId, click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipNames, zipPart } from "../files";
import { cellPoint, clickCell, clickColumnHeader, clickRowHeader, displayed, fullSelection, grid, gridKey, rowHeaderPoint, sameRect, settle, usedSelection, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Ledger.xlsx";
const SHEET = "Ledger";
/** 0-based last row of the table (its totals row, 202): the sheet's last used row. */
const LAST = 201;
const R = SHEET_ROWS - 1;
const C = SHEET_COLS - 1;
const STRUCTURE_IDS = ["insert-rows-above", "insert-rows-below", "insert-cols-left", "insert-cols-right", "delete-rows", "delete-cols"];

const root = () => viewerRoot() as HTMLElement;
const notice = () => byTestId("canvas-notice", root())?.textContent?.trim() ?? "";
const dialog = () => byTestId("canvas-structure-dialog", viewerRoot());
const tabOf = (name: string) => Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;
/** The open cell menu: an app's own, or the one of the packages. */
const menu = () => document.querySelector<HTMLElement>('.document-context-menu, [data-testid="context-menu"]');
const rect = (firstRow: number, firstCol: number, lastRow: number, lastCol: number) => ({ firstRow, firstCol, lastRow, lastCol });
const show = (r: { firstRow: number; firstCol: number; lastRow: number; lastCol: number }) => `${r.firstRow},${r.firstCol}→${r.lastRow},${r.lastCol}`;

/** Selects columns c0..c1 over the table's whole height: click the top, scroll, Shift+click the bottom. */
async function selectFullHeight(c0: number, c1: number) {
  const g = grid();
  g.scrollTo?.(0, 0);
  await sleep(150);
  await clickCell(0, c0);
  g.scrollTo?.(0, g.geometry.value!.rows.offset(LAST - 10));
  await sleep(300);
  await clickCell(LAST, c1, true);
  g.scrollTo?.(0, 0);
  await sleep(300);
}

async function toTop() {
  grid().scrollTo?.(0, 0);
  await sleep(200);
}

async function toSheet(sheet: string) {
  const tab = await waitFor(() => tabOf(sheet), `the ${sheet} tab`, 20_000);
  if (grid().sheet?.() !== sheet) click(tab);
  await waitFor(() => grid().sheet?.() === sheet || null, `the ${sheet} sheet`, 20_000);
  await frames(4);
  await sleep(300);
}

/** ⌘⇧= / ⌘-: the dialog opens with `choice` checked, then Cancel; the file did not change. */
async function asks(s: StepContext, insert: boolean, choice: string, before: Uint8Array) {
  await gridKey(insert ? "=" : "-", { meta: true, shift: insert });
  const dlg = await testId("canvas-structure-dialog", viewerRoot(), 4000).catch(() => null);
  s.must(!!dlg, `${insert ? "⌘⇧=" : "⌘-"} opens the ${insert ? "Insert" : "Delete"} dialog`);
  const picked = byTestId(`canvas-structure-${choice}`, dlg!) as HTMLInputElement | null;
  s.check(!!picked?.checked, `"${choice}" is chosen`);
  const cancel = dlg!.querySelector<HTMLElement>(".canvas-structure-btn:not(.primary)");
  if (cancel) click(cancel);
  await waitFor(() => !dialog() || null, "the dialog to close", 3000);
  await sleep(400);
  s.check(sameBytes(await fileBytes(FILE_ABS.value), before), "Cancel left the file unchanged");
}

/** ⌘⇧= / ⌘- change at once: no dialog, a write lands. */
async function atOnce(s: StepContext, insert: boolean, what: string) {
  const prev = version();
  await gridKey(insert ? "=" : "-", { meta: true, shift: insert });
  await sleep(150);
  s.check(!dialog(), `${what}: no dialog`);
  await settle(prev, what);
  // "Inserted {what}" / "Đã chèn {what}": the part before {what}.
  const lead = host().texts(insert ? "canvas_inserted" : "canvas_deleted").map((w) => w.split("{what}")[0]);
  s.check(lead.some((w) => notice().startsWith(w)), `the notice reads "${notice()}"`);
}

async function undoTo(s: StepContext, before: Uint8Array) {
  const prev = version();
  await gridKey("z", { meta: true });
  await settle(prev, "⌘Z");
  await sleep(300);
  s.check(sameBytes(await fileBytes(FILE_ABS.value), before), "⌘Z gives back the file byte for byte");
}

/** Right-clicks at (x, y), reads every structure entry in the Insert and Delete submenus, closes the menu. */
async function menuIdsAt(x: number, y: number): Promise<string[]> {
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
  await waitFor(() => menu(), "the cell menu", 5000);
  await frames(3);
  const ids = new Set<string>();
  for (const group of ["insert-menu", "delete-menu"]) {
    const row = menu()?.querySelector<HTMLElement>(`[data-item-id="${group}"]`);
    if (!row) continue;
    // A click opens a group (as cellMenu.menuItem does); an open one stays open.
    if (row.getAttribute("aria-expanded") !== "true") click(row);
    await waitFor(() => document.querySelector("[data-ctx-submenu]"), `the ${group} submenu`, 3000).catch(() => null);
    await frames(3);
    for (const e of document.querySelectorAll<HTMLElement>("[data-ctx-submenu] [data-item-id]")) ids.add(e.dataset.itemId ?? "");
  }
  for (const e of menu()?.querySelectorAll<HTMLElement>("[data-item-id]") ?? []) ids.add(e.dataset.itemId ?? "");
  // Escape only while a menu is open: on the grid it would collapse the selection to the active cell.
  for (let i = 0; i < 3 && menu(); i++) {
    press("Escape", {}, document.activeElement ?? document.body);
    await frames(2);
  }
  await waitFor(() => !menu() || null, "the menu to close", 3000).catch(() => null);
  await frames(2);
  return [...ids].filter((i) => STRUCTURE_IDS.includes(i) || i === "insert-cells" || i === "delete-cells");
}

/** The file's absolute path, set when the scenario starts. */
const FILE_ABS = { value: "" };

const scenario: Scenario = {
  ref: "x-parity-whole",
  title: "Entire rows and columns only from the headers: a range to the data's last row or column opens the Insert / Delete dialog",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity 6 QA", [["parity5-xlsx", FILE]]);
    FILE_ABS.value = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const at = async (a1: string, row: number, col: number, sheet = SHEET) => (await displayed({ ...f, sheet }, row, col, 1, 1)).get(a1);

    const opened = await h.step("p6-whole-1", "Vùng tới hàng cuối dữ liệu: hỏi", "Trang tính có dữ liệu tới hàng 202. Chọn C1:D202, ⌘⇧=: hộp thoại Chèn mở, chọn sẵn \"Dời ô sang phải\"; Hủy: file không đổi.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => (grid().sheet?.() === SHEET ? version() : null), "the sheet layout", 20_000);
      s.must(grid().geometry.value?.lastRow === LAST, `the sheet's data ends at row ${(grid().geometry.value?.lastRow ?? -2) + 1}`);
      const before = await fileBytes(FILE_ABS.value);
      await selectFullHeight(2, 3);
      s.must(sameRect(fullSelection(), rect(0, 2, LAST, 3)), `C1:D202 is selected, no further (${show(fullSelection())})`);
      await asks(s, true, "shift-right", before);
      await s.shot("insert-dialog");
    });
    if (!opened) {
      for (const id of ["p6-whole-2", "p6-whole-3", "p6-whole-4", "p6-whole-5", "p6-ref-qty"]) h.skip(id, id, "", "skipped: step p6-whole-1 failed");
      return;
    }

    await h.step("p6-whole-2", "Vùng tới cột cuối dữ liệu: hỏi", "Chọn A1:F202 (mọi hàng và cột có dữ liệu), ⌘-: hộp thoại Xóa mở, chọn sẵn \"Dời ô sang trái\"; Hủy: file không đổi.", async (s) => {
      const before = await fileBytes(FILE_ABS.value);
      await selectFullHeight(0, 5);
      s.must(sameRect(fullSelection(), rect(0, 0, LAST, 5)), `A1:F202 is selected (${show(fullSelection())})`);
      await asks(s, false, "shift-left", before); // taller than wide: the dialog starts on "Shift cells left"
    });

    await h.step("p6-whole-3", "Bấm tiêu đề cột: chèn cột ngay", "Bấm tiêu đề cột C, Shift+bấm D, ⌘⇧=: chèn ngay hai cột trước C, không hộp thoại; ⌘Z hoàn tác.", async (s) => {
      const before = await fileBytes(FILE_ABS.value);
      await toTop();
      await clickColumnHeader(2);
      await clickColumnHeader(3, true);
      s.must(sameRect(fullSelection(), rect(0, 2, R, 3)), `the headers select C1:D1048576 (${show(fullSelection())})`);
      s.check(sameRect(usedSelection(), rect(0, 2, LAST, 3)), `its used part is C1:D202 (${show(usedSelection())})`);
      await atOnce(s, true, "insert columns C:D");
      s.check((await at("E1", 0, 4))?.text === "Product" && !(await at("C1", 0, 2))?.text?.startsWith("Product"), `Product moved to E1 (E1 = ${(await at("E1", 0, 4))?.text})`);
      await s.shot("cols-inserted");
      await undoTo(s, before);
    });

    await h.step("p6-whole-4", "Bấm tiêu đề hàng: xóa hàng ngay", "Bấm tiêu đề hàng 5, Shift+bấm 7, ⌘-: xóa ngay hàng 5–7, không hộp thoại; ⌘Z hoàn tác.", async (s) => {
      const before = await fileBytes(FILE_ABS.value);
      await toTop();
      const b8 = (await at("B8", 7, 1))?.text;
      await clickRowHeader(4);
      await clickRowHeader(6, true);
      s.must(sameRect(fullSelection(), rect(4, 0, 6, C)), `the headers select A5:XFD7 (${show(fullSelection())})`);
      await atOnce(s, false, "delete rows 5:7");
      s.check((await at("B5", 4, 1))?.text === b8, `row 8 moved up to 5 (B5 = ${(await at("B5", 4, 1))?.text}, was B8 = ${b8})`);
      await undoTo(s, before);
    });

    await h.step("p6-whole-5", "Menu tiêu đề và menu ô", "Chuột phải tiêu đề cột C: chỉ Chèn cột trái/phải và Xóa cột. Chọn C1:D202, chuột phải ô C5: đủ sáu mục cùng Chèn…/Xóa… ô.", async (s) => {
      await toTop();
      const head = cellPoint(0, 2);
      const g = grid();
      const top = g.el.getBoundingClientRect().top + g.el.clientTop + (g.geometry.value!.headerH / 2) * (g.zoom?.value ?? 1);
      await clickCell(9, 0); // a plain cell first, as a person would be on
      let onHeader = await menuIdsAt(head.x, top);
      s.check(sameRect(fullSelection(), rect(0, 2, R, 2)), `the right-click selects column C to the sheet's end (${show(fullSelection())})`);
      if (!onHeader.length) onHeader = await menuIdsAt(head.x, top); // the first menu of the step may still be laying out
      s.check(onHeader.sort().join(",") === ["delete-cols", "insert-cols-left", "insert-cols-right"].join(","), `column C's header menu: ${onHeader.join(", ")}`);
      const onRow = rowHeaderPoint(4);
      const rowIds = await menuIdsAt(onRow.x, onRow.y);
      s.check(rowIds.sort().join(",") === ["delete-rows", "insert-rows-above", "insert-rows-below"].join(","), `row 5's header menu: ${rowIds.join(", ")}`);
      await selectFullHeight(2, 3);
      const c5 = cellPoint(4, 2);
      const onCells = await menuIdsAt(c5.x, c5.y);
      const want = [...STRUCTURE_IDS, "insert-cells", "delete-cells"];
      s.check(want.every((i) => onCells.includes(i)), `C5 inside C1:D202: ${onCells.join(", ")}`);
      s.check(sameRect(fullSelection(), rect(0, 2, LAST, 3)), `the selection stayed C1:D202 (${show(fullSelection())})`);
    });

    await h.step("p6-ref-qty", "Xóa cột bằng tiêu đề; [@Qty] thành #REF!", "Trang Bare: bảng BareTbl với Amount = [@Qty]*[@[Unit price]] (ghi là [[#This Row],Qty]). Bấm tiêu đề cột A (Qty), ⌘-: cột bị xóa ngay, không hộp thoại; công thức Amount thành #REF!. ⌘Z hoàn tác.", async (s) => {
      await toSheet("Bare");
      const before = await fileBytes(FILE_ABS.value);
      const tableXml = async () => {
        for (const n of (await zipNames(FILE_ABS.value)).filter((x) => /^xl\/tables\/table\d+\.xml$/.test(x))) {
          const xml = (await zipPart(FILE_ABS.value, n)) ?? "";
          if (xml.includes('name="BareTbl"')) return xml;
        }
        return "";
      };
      s.must(/\[#This Row\],\s*Qty\]/.test(await tableXml()), "BareTbl's Amount is written [[#This Row],Qty]*…");
      s.note(`C2 = ${(await at("C2", 1, 2, "Bare"))?.text} (${(await at("C2", 1, 2, "Bare"))?.formula}) before the delete`);
      await toTop();
      await clickColumnHeader(0);
      s.must(sameRect(fullSelection(), rect(0, 0, R, 0)), `column A to the sheet's end (${show(fullSelection())})`);
      await atOnce(s, false, "delete column A");
      s.check((await at("A1", 0, 0, "Bare"))?.text === "Unit price", `A1 = ${(await at("A1", 0, 0, "Bare"))?.text}`);
      const amount = await at("B2", 1, 1, "Bare");
      s.check((amount?.formula ?? "").includes("#REF!"), `Amount's formula is ${amount?.formula}`);
      // The shown value is the file's cached result: the recalculation does not evaluate this
      // table's calculated column (it showed 0, not 10, before the delete too), so it is noted.
      s.note(`Amount shows ${amount?.text} (cached result)`);
      await s.shot("ref");
      await undoTo(s, before);
      await toSheet(SHEET);
    });
  },
};

export default scenario;
