/**
 * Header selections, the corner and ⌘A, against the real app on the synthetic
 * `parity5-xlsx` (sheet `Ledger`: the table `SalesTbl` on A1:F202, the sheet's data ends there;
 * sheet `Bare`: `BareTbl` on A1:C4) and, for one step, `big-xlsx-50` (1,000,000 × 8).
 *
 * - a border drag resizes every selected column only when the selection is whole columns;
 * - the corner selects the sheet and keeps the active cell; ⌘A selects the current region, then
 *   the sheet (an isolated empty cell: the sheet at once); inside a table its
 *   data, then the table, then the sheet;
 * - a whole-column copy copies its used rows; a header selection shows no fill handle.
 *
 * Every step that writes undoes it and compares the file's bytes with how the step found them.
 */
import { invoke } from "@tauri-apps/api/core";
import { SHEET_COLS, SHEET_ROWS } from "amba-office-render";
import { byTestId, click, drag, frames, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, clickColumnHeader, colEdgeX, fullSelection, grid, gridKey, headerY, sameRect, settle, usedSelection, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import { recordClipboard } from "../clipboard";
import type { Scenario } from "../scenario";

const FILE = "desk/Ledger.xlsx";
const BIG = "big/Long-1M.xlsx";
const SHEET = "Ledger";
const PART = "xl/worksheets/sheet1.xml";
/** 0-based last row of the table: the sheet's last used row. */
const LAST = 201;
const R = SHEET_ROWS - 1;
const C = SHEET_COLS - 1;
const SHEET_ALL = { firstRow: 0, firstCol: 0, lastRow: R, lastCol: C };
const rect = (firstRow: number, firstCol: number, lastRow: number, lastCol: number) => ({ firstRow, firstCol, lastRow, lastCol });
const show = (r: { firstRow: number; firstCol: number; lastRow: number; lastCol: number }) => `${r.firstRow},${r.firstCol}→${r.lastRow},${r.lastCol}`;
const tabOf = (name: string) => Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;

/** The stored width of column `idx1` (1-based) in the sheet XML, or null (the default). */
function colWidth(xml: string, idx1: number): number | null {
  for (const m of xml.matchAll(/<col\b[^>]*>/g)) {
    const min = Number(/min="(\d+)"/.exec(m[0])?.[1]);
    const max = Number(/max="(\d+)"/.exec(m[0])?.[1]);
    const w = /width="([\d.]+)"/.exec(m[0])?.[1];
    if (min <= idx1 && idx1 <= max && w) return Number(w);
  }
  return null;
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

/** Clicks the corner above row 1. */
async function clickCorner() {
  const g = grid();
  const r = g.el.getBoundingClientRect();
  const z = g.zoom?.value ?? 1;
  const geo = g.geometry.value!;
  const x = r.left + g.el.clientLeft + (geo.headerW / 2) * z;
  const y = r.top + g.el.clientTop + (geo.headerH / 2) * z;
  for (const type of ["pointerdown", "mousedown", "pointerup", "mouseup", "click"]) {
    const Ev = type.startsWith("pointer") ? PointerEvent : MouseEvent;
    g.el.dispatchEvent(new Ev(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0 }));
  }
  await frames(2);
}

/** ⌘A, then waits for the selection to change from `from` (the region may load tiles first). */
async function selectAll(from: string, timeout = 5000): Promise<number> {
  const t0 = performance.now();
  await gridKey("a", { meta: true });
  await waitFor(() => (show(fullSelection()) !== from ? true : null), "⌘A to select", timeout).catch(() => null);
  return performance.now() - t0;
}

const scenario: Scenario = {
  ref: "x-parity-select",
  title: "Header selections, the corner and ⌘A: whole-column resize, current region then sheet, used-part copy",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity 7 QA", [["parity5-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const sheetXml = async () => (await zipPart(abs, PART)) ?? "";

    async function undoTo(s: StepContext, before: Uint8Array) {
      const prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "⌘Z");
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), before), "⌘Z gives back the file byte for byte");
    }

    async function dragBorder(col: number, dx: number) {
      const prev = version();
      const x = colEdgeX(col);
      await drag(grid().el, x, headerY(), x + dx, headerY(), 4);
      await settle(prev, `widen column ${col + 1}`);
    }

    const opened = await h.step("p7-resize-cells", "Kéo viền cột khi chọn ô", "Dữ liệu tới hàng 202. Chọn C1:D202, kéo viền phải tiêu đề cột D rộng ra: chỉ D rộng ra, C giữ độ rộng. ⌘Z hoàn tác.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => (grid().sheet?.() === SHEET ? version() : null), "the sheet layout", 20_000);
      const before = await fileBytes(abs);
      const [c0, d0] = [colWidth(await sheetXml(), 3), colWidth(await sheetXml(), 4)];
      await selectFullHeight(2, 3);
      s.must(sameRect(fullSelection(), rect(0, 2, LAST, 3)), `C1:D202 is selected (${show(fullSelection())})`);
      await dragBorder(3, 60);
      const [c1, d1] = [colWidth(await sheetXml(), 3), colWidth(await sheetXml(), 4)];
      s.check(d1 !== null && d1 !== d0, `D's width ${d0} → ${d1}`);
      s.check(c1 === c0, `C keeps its width (${c0} → ${c1})`);
      await undoTo(s, before);
    });
    if (!opened) {
      for (const id of ["p7-resize-cols", "p7-corner", "p7-cmda-region", "p7-cmda-empty", "p7-cmda-adjacent", "p7-copy-col", "p7-fill-hidden", "p7-cmda-big"]) h.skip(id, id, "", "skipped: step p7-resize-cells failed");
      return;
    }

    await h.step("p7-resize-cols", "Kéo viền khi chọn tiêu đề cột", "Bấm tiêu đề cột C, Shift+bấm D, kéo viền phải của D rộng ra: cả C và D lấy độ rộng mới. ⌘Z hoàn tác.", async (s) => {
      const before = await fileBytes(abs);
      await toTop();
      await clickColumnHeader(2);
      await clickColumnHeader(3, true);
      s.must(sameRect(fullSelection(), rect(0, 2, R, 3)), `C:D to the sheet's end (${show(fullSelection())})`);
      await dragBorder(3, 60);
      const [c1, d1] = [colWidth(await sheetXml(), 3), colWidth(await sheetXml(), 4)];
      s.check(c1 !== null && c1 === d1, `C and D take one width (C ${c1}, D ${d1})`);
      await undoTo(s, before);
    });

    await h.step("p7-corner", "Ô góc giữ ô hiện hành", "Bấm E8, rồi ô góc trên hàng 1: chọn cả trang (A1:XFD1048576), E8 vẫn là ô hiện hành.", async (s) => {
      await toTop();
      await clickCell(7, 4);
      await clickCorner();
      s.check(sameRect(fullSelection(), SHEET_ALL), `the whole sheet is selected (${show(fullSelection())})`);
      const a = grid().active.value;
      s.check(a.row === 7 && a.col === 4, `E8 stays active (row ${a.row + 1}, col ${a.col + 1})`);
      s.check(sameRect(usedSelection(), rect(0, 0, LAST, 5)), `its used part is A1:F202 (${show(usedSelection())})`);
      await s.shot("corner");
    });

    await h.step("p7-cmda-region", "⌘A: dữ liệu bảng, bảng rồi cả trang", "Bấm B3 trong bảng SalesTbl A1:F202 (hàng tổng 202), ⌘A: chọn dữ liệu A2:F201, B3 vẫn hiện hành. ⌘A lần nữa: cả bảng A1:F202. Lần ba: cả trang.", async (s) => {
      await toTop();
      await clickCell(2, 1);
      await selectAll(show(fullSelection()));
      s.check(sameRect(fullSelection(), rect(1, 0, LAST - 1, 5)), `⌘A selects the table's data A2:F201 (${show(fullSelection())})`);
      const a = grid().active.value;
      s.check(a.row === 2 && a.col === 1, `B3 stays active (row ${a.row + 1}, col ${a.col + 1})`);
      await selectAll(show(fullSelection()));
      s.check(sameRect(fullSelection(), rect(0, 0, LAST, 5)), `a second ⌘A selects the table A1:F202 (${show(fullSelection())})`);
      await selectAll(show(fullSelection()));
      s.check(sameRect(fullSelection(), SHEET_ALL), `a third ⌘A selects the sheet (${show(fullSelection())})`);
    });

    await h.step("p7-cmda-empty", "⌘A trên ô trống", "Bấm K20 (trống, xa dữ liệu), ⌘A: chọn cả trang ngay.", async (s) => {
      await toTop();
      await clickCell(19, 10);
      await selectAll(show(fullSelection()));
      s.check(sameRect(fullSelection(), SHEET_ALL), `the whole sheet at once (${show(fullSelection())})`);
    });

    await h.step("p7-cmda-adjacent", "⌘A cạnh dữ liệu", "Trang Bare: bảng A1:C4. Bấm D5 (chéo dưới phải, trống), ⌘A: chọn A1:D5 (vùng hiện tại).", async (s) => {
      await toSheet("Bare");
      await toTop();
      await clickCell(4, 3);
      await selectAll(show(fullSelection()));
      s.check(sameRect(fullSelection(), rect(0, 0, 4, 3)), `⌘A selects A1:D5 (${show(fullSelection())})`);
      await toSheet(SHEET);
    });

    await h.step("p7-copy-col", "Chép cả cột", "Bấm tiêu đề cột B, ⌘C: chỉ chép hàng 1 tới hàng cuối có dữ liệu (202).", async (s) => {
      const clip = recordClipboard();
      await toTop();
      await clickColumnHeader(1);
      await gridKey("c", { meta: true });
      await waitFor(() => (clip.text !== null ? true : null), "the copy", 5000).catch(() => null);
      const lines = (clip.text ?? "").split("\n");
      s.check(lines.length === LAST + 1, `${lines.length} lines copied (want ${LAST + 1})`);
      s.check(lines[0] === "Region", `the first line is "${lines[0]}"`);
    });

    await h.step("p7-fill-hidden", "Không có ô điền khi chọn tiêu đề", "Bấm tiêu đề cột C: không có ô vuông điền ở cuối lưới.", async (s) => {
      await toTop();
      await clickColumnHeader(2);
      await sleep(200);
      s.check(!byTestId("canvas-fill-handle", viewerRoot()), "no fill handle on a whole column");
      await clickCell(2, 2);
      await sleep(200);
      s.check(!!byTestId("canvas-fill-handle", viewerRoot()), "a cell selection shows it again");
    });

    await h.step("p7-cmda-big", "⌘A trên trang 1 triệu hàng", "Trang có dữ liệu A1:H1000001. Bấm B500000, ⌘A: chọn A1:H1000001 trong vòng một giây; ⌘A lần nữa: cả trang.", async (s) => {
      // Generated now, beside the open file: only this step needs it.
      await invoke("qa_fixture", { kind: "big-xlsx-50", path: p.abs(BIG) });
      await openFromTree(BIG);
      await waitFor(() => (grid().geometry.value && (grid().geometry.value?.lastRow ?? 0) > 900_000 ? true : null), "the 1M-row layout", 180_000);
      const last = grid().geometry.value!.lastRow;
      const lastCol = grid().geometry.value!.lastCol;
      grid().scrollTo?.(0, grid().geometry.value!.rows.offset(499_990));
      await sleep(800);
      await clickCell(499_999, 1);
      const ms = await selectAll(show(fullSelection()), 30_000);
      s.check(sameRect(fullSelection(), rect(0, 0, last, lastCol)), `⌘A selects the region ${show(fullSelection())} (want 0,0→${last},${lastCol})`);
      s.check(ms < 1000, `in ${Math.round(ms)} ms (want < 1000)`);
      await selectAll(show(fullSelection()));
      s.check(sameRect(fullSelection(), SHEET_ALL), `a second ⌘A selects the sheet (${show(fullSelection())})`);
    });
  },
};

export default scenario;
