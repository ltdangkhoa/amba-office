/**
 * Head-first large sheets: a 200,000 × 8 workbook (`big-xlsx-10`, synthetic, ~10 MB,
 * generated into the scratch work folder at run time and removed with it; nothing committed)
 * paints its first screen from the sheet's head (`spreadsheet_sheet_layout` answers
 * `complete: false`), the whole sheet is read in the background and its exact layout swaps in
 * on `spreadsheet-sheet-complete`; scrolling reaches the last row, an edit and find work on the
 * whole sheet.
 *
 * The first-paint and completion times are noted on each run (debug app) for the report.
 */
import { invoke } from "@tauri-apps/api/core";
import { frames, press, sleep, testId, waitFor } from "../dom";
import { closeFile, openFromTree, projectWith } from "../files";
import { clickCell, displayed, grid, settle, typeAtFocus, version } from "../grid";
import type { Harness } from "../harness";
import { host, type QaPerfLayout, type QaPerfSink, type QaSheetComplete } from "../host";
import type { Scenario } from "../scenario";

const FILE = "big/Head-200k.xlsx";
const SECOND = "big/Head-200k-b.xlsx";
const SHEET = "Số liệu";
/** 0-based last row: a header and 200,000 data rows. */
const LAST = 200_000;
/** The command answers the head within this (hand-off goal; debug app). */
const HEAD_BUDGET_MS = 300;
const TYPED = "QA đầu trang 150001";
/** Typed down column C from row 150,003 without waiting for a save. */
const FAST = ["nhanh 1", "nhanh 2", "nhanh 3", "nhanh 4", "nhanh 5"];
const FAST_ROW = 150_002;
/**
 * Enter → written version shown (debug app). edit-fast: the crate's cell splice, scoped recalc
 * and scoped gate take ~0.5 s, then the open view is patched in memory (~0.1 s; the
 * sheet was parsed again, ~0.6 s, before), ~0.8 s in all (was ~9 s on the engine's
 * whole-sheet path); the budget keeps 2× margin for IPC and a loaded machine.
 */
const EDIT_BUDGET_MS = 2_000;

const complete = () => grid().layoutComplete?.() ?? true;
const lastRow = () => grid().geometry.value?.lastRow ?? -1;
const saving = () => (grid() as unknown as { edits?: () => { saving: boolean } }).edits?.().saving ?? false;
const textAt = (row: number, col: number) => grid().cellAt?.(row, col)?.cell.text ?? null;

const scenario: Scenario = {
  ref: "x-large-head",
  title: "Large sheet: head first, whole layout swapped in, scroll to the end, edit, find",
  async run(h: Harness) {
    // The grid's own record of each layout it shows (dev perf sink), for the whole scenario.
    const w = window as unknown as { __ambaGridPerf?: QaPerfSink };
    const prevSink = w.__ambaGridPerf;
    const shown: QaPerfLayout[] = [];
    w.__ambaGridPerf = { ...prevSink, layout: (l) => (l.path === FILE ? shown.push(l) : undefined) };
    try {
      await steps(h, shown);
    } finally {
      w.__ambaGridPerf = prevSink;
    }
  },
};

async function steps(h: Harness, shown: QaPerfLayout[]) {
  const p = await projectWith(h, "Large Head QA", [["big-xlsx-10", FILE]]);
  let firstPaintMs = 0;
  let t0 = 0;

  const opened = await h.step("lh-1", "Mở trang 200.000 hàng: hiện phần đầu ngay", `Mở ${FILE} từ cây thư mục: bố cục đầu tiên lưới nhận là phần đầu (complete:false, rowsRead ≥ 2048, hàng cuối < ${LAST + 1}); các hàng đầu (A2, H2) hiện ra, trước khi đọc xong cả trang nếu máy kịp.`, async (s) => {
    // The head contract is asserted on the layouts the grid received (`shown`), not on a race
    // with the background read; the completion event says when that read finished.
    let completeAt = 0;
    const stop = await host().onSheetComplete((e) => {
      if (e.filePath === FILE && !completeAt) completeAt = performance.now();
    });
    try {
      t0 = performance.now();
      await openFromTree(FILE);
      let paintedPartial = false;
      await waitFor(() => {
        if (!grid().geometry.value || !textAt(1, 7)) return null;
        paintedPartial = !complete();
        return true;
      }, "the first rows painted", 120_000);
      firstPaintMs = performance.now() - t0;
      const first = shown[0];
      s.note(`first layout: complete ${first?.complete}, rowsRead ${first?.rowsRead}, last row ${(first?.lastRow ?? -1) + 1}; rows painted after ${Math.round(firstPaintMs)} ms on the ${paintedPartial ? "head" : "whole layout"}${completeAt ? `, whole sheet read after ${Math.round(completeAt - t0)} ms` : ""}`);
      s.check(!!first && !first.complete && (first.rowsRead ?? 0) >= 2048, "the first layout the grid shows is the head (complete:false, rowsRead ≥ 2048)");
      s.check(!!first && (first.lastRow ?? LAST) < LAST, `the head's last row ${(first?.lastRow ?? -1) + 1} is a lower bound (< ${LAST + 1})`);
      // Rows come from the head unless the whole read won the race to the first painted tile.
      s.check(paintedPartial || (completeAt > 0 && completeAt - t0 <= firstPaintMs), paintedPartial ? "rows painted from the head before the whole sheet was read" : "rows painted after the whole read had already completed (loaded machine)");
      s.check(!!textAt(1, 0) && !!textAt(1, 7), `A2 = ${textAt(1, 0)}, H2 = ${textAt(1, 7)}`);
      await s.shot("head");
    } finally {
      stop();
    }
  });
  if (!opened) {
    for (const id of ["lh-2", "lh-3", "lh-4", "lh-7", "lh-5", "lh-6"]) h.skip(id, "", "", "skipped: lh-1 failed");
    return;
  }

  await h.step("lh-2", "Đọc xong cả trang: bố cục đổi tại chỗ", `Khi đọc xong, lưới nhận bố cục đầy đủ (complete:true, hàng cuối ${LAST + 1}) mà không đổi file version, các ô đã hiện vẫn hiện.`, async (s) => {
    const v = version();
    await waitFor(() => (complete() && lastRow() === LAST ? true : null), "the whole layout", 180_000);
    const completeMs = performance.now() - t0;
    s.note(`first paint ${Math.round(firstPaintMs)} ms, whole layout ${Math.round(completeMs)} ms after the open`);
    const whole = shown.find((l) => l.complete);
    s.check(!!whole && whole.fileVersion === shown[0]?.fileVersion && whole.lastRow === LAST, `the head was swapped for the whole layout of the same version (last row ${(whole?.lastRow ?? -1) + 1})`);
    s.check(version() === v, `same file version (${version()})`);
    await frames(3);
    s.check(!!textAt(1, 7), `H2 still painted (${textAt(1, 7)})`);
    await s.shot("whole");
  });

  await h.step("lh-3", "Cuộn tới hàng cuối", `Cuộn tới hàng 150.001 rồi tới hàng ${LAST + 1}: các ô ở đó có giá trị.`, async (s) => {
    const g = grid();
    for (const row of [150_000, LAST]) {
      g.scrollTo?.(0, g.geometry.value!.rows.offset(Math.max(0, row - 5)));
      const t = performance.now();
      const text = await waitFor(() => textAt(row, 2), `row ${row + 1} painted`, 30_000);
      s.check(!!text, `row ${row + 1}: C = ${text}, H = ${textAt(row, 7)} (${Math.round(performance.now() - t)} ms)`);
    }
    await s.shot("end");
    g.scrollTo?.(0, 0);
    await frames(2);
  });

  await h.step("lh-4", "Sửa ô sau khi đọc xong", `Gõ "${TYPED}" vào C150001: file được ghi, lưới hiện bản đã ghi trong vòng ${EDIT_BUDGET_MS / 1000} s, nhận bố cục đầy đủ ngay (không đọc lại cả trang), máy chủ trả đúng giá trị đó cho ô, H150001 (tổng của hàng) được tính lại, lưới vẫn có ${LAST + 1} hàng.`, async (s) => {
    const g = grid();
    g.scrollTo?.(0, g.geometry.value!.rows.offset(149_990));
    await waitFor(() => textAt(150_000, 2), "row 150,001 painted", 30_000);
    await clickCell(150_000, 2);
    const prev = version();
    const sumBefore = textAt(150_000, 7);
    press("x", {}, grid().el);
    const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
    ed.value = TYPED;
    ed.dispatchEvent(new Event("input", { bubbles: true }));
    await sleep(100);
    // Our own edit keeps the written version whole in the host (parsed while the gate ran):
    // the reload gets the exact layout at once, no head and no completion event for it.
    const completions: string[] = [];
    const stop = await host().onSheetComplete((e) => {
      if (e.filePath === FILE) completions.push(e.fileVersion);
    });
    const t = performance.now();
    press("Enter", {}, ed);
    let ms = 0;
    try {
      await waitFor(() => (version() !== prev ? true : null), "the written version shown", 180_000);
      ms = performance.now() - t;
      await settle(prev, "the edit");
    } finally {
      stop();
    }
    s.note(`the written version was shown ${Math.round(ms)} ms after Enter`);
    s.check(ms < EDIT_BUDGET_MS, `shown ${Math.round(ms)} ms after Enter (budget ${EDIT_BUDGET_MS}; cell splice, scoped gate and the patched view: ~0.8 s)`);
    s.check(!completions.includes(version() ?? ""), "the written version came whole: no head and no second read of the sheet");
    const cells = await displayed({ projectId: p.project.id, path: FILE, sheet: SHEET }, 150_000, 2, 1, 1);
    s.check(cells.get("C150001")?.text === TYPED, `the host serves C150001 = ${cells.get("C150001")?.text}`);
    await waitFor(() => (complete() && lastRow() === LAST ? true : null), "the whole layout after the edit", 180_000);
    s.check(lastRow() === LAST, `the grid has ${lastRow() + 1} rows`);
    s.check(textAt(150_000, 2) === TYPED, `the grid paints C150001 = ${textAt(150_000, 2)}`);
    const sumAfter = (await displayed({ projectId: p.project.id, path: FILE, sheet: SHEET }, 150_000, 7, 1, 1)).get("H150001")?.text;
    s.check(!!sumAfter && sumAfter !== sumBefore, `its dependent H150001 was recalculated: ${sumBefore} → ${sumAfter}`);
    const found = await host().find({ projectId: p.project.id, path: FILE, sheet: SHEET }, TYPED, "en");
    s.check(found.cells[0] === 150_000 && found.cells[1] === 2, `find "${TYPED}" → ${found.cells.slice(0, 2).join(",")}`);
    await s.shot("edited");
  });

  await h.step("lh-7", "Gõ nhanh nhiều ô liên tiếp", `Gõ ${FAST.length} ô liền nhau từ C${FAST_ROW + 1}, Enter giữa các ô, không chờ lưu: ô kế tiếp mở ngay khi ô trước đang được ghi, file đã ghi có đủ mọi giá trị đúng ô.`, async (s) => {
    const g = grid();
    g.scrollTo?.(0, g.geometry.value!.rows.offset(149_990));
    await waitFor(() => textAt(FAST_ROW, 2), `row ${FAST_ROW + 1} painted`, 30_000);
    await clickCell(FAST_ROW, 2);
    let during = 0;
    for (const text of FAST) {
      if (saving()) during++;
      press("Enter", {}, await typeAtFocus(text));
      // The editor closes with Enter, not with the end of the save.
      await frames(1);
    }
    s.check(during > 0, `${during} of ${FAST.length} cells were opened while another one was being saved`);
    const file = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const written = async () => {
      try {
        const cells = await displayed(file, FAST_ROW, 2, FAST.length, 1);
        return FAST.map((_, i) => cells.get(`C${FAST_ROW + 1 + i}`)?.text ?? "");
      } catch (e) {
        // A save replaced the file during this read: not yet. Any other error fails the step.
        if (String(e instanceof Error ? e.message : (e as { message?: string })?.message ?? e).includes("changed on disk since it was opened")) return [];
        throw e;
      }
    };
    const last = FAST_ROW + FAST.length - 1;
    const end = performance.now() + 60_000;
    let got = await written();
    while (got.join() !== FAST.join() && performance.now() < end) {
      await sleep(200);
      got = await written();
    }
    s.check(got.join() === FAST.join(), `the file holds C${FAST_ROW + 1}:C${last + 1} = ${got.join(", ")}`);
    await waitFor(() => (!saving() && complete() && FAST.every((text, i) => textAt(FAST_ROW + i, 2) === text) ? true : null), "the grid to show every typed value", 60_000);
    await s.shot("fast");
  });

  await h.step("lh-5", `Lệnh bố cục trả phần đầu dưới ${HEAD_BUDGET_MS} ms`, `Trên một bản sao chưa mở (${SECOND}): spreadsheet_sheet_layout trả complete:false, rowsRead ≥ 2048 trong vòng ${HEAD_BUDGET_MS} ms; sự kiện spreadsheet-sheet-complete đến sau với hàng cuối ${LAST + 1}; tìm "SUM(C150001:" (sau phần đầu) trả H150001.`, async (s) => {
    await invoke("qa_fixture", { kind: "big-xlsx-10", path: p.abs(SECOND) });
    let event: QaSheetComplete | null = null;
    const stop = await host().onSheetComplete((e) => {
      if (e.filePath === SECOND) event = e;
    });
    try {
      const t = performance.now();
      const l = await host().layout({ projectId: p.project.id, path: SECOND, sheet: null });
      const ms = performance.now() - t;
      s.note(`head answer in ${Math.round(ms)} ms: complete ${l.complete}, rowsRead ${l.rowsRead}, last row ${(l.lastRow ?? -1) + 1}`);
      s.check(l.complete === false && (l.rowsRead ?? 0) >= 2048, "the answer is the head");
      s.check(ms < HEAD_BUDGET_MS, `answered in ${Math.round(ms)} ms (budget ${HEAD_BUDGET_MS})`);
      const tf = performance.now();
      const found = await host().find({ projectId: p.project.id, path: SECOND, sheet: SHEET }, "SUM(C150001:", "en");
      s.check(found.cells[0] === 150_000 && found.cells[1] === 7, `find past the head → ${found.cells.slice(0, 2).join(",")} (${Math.round(performance.now() - tf)} ms)`);
      const e = await waitFor(() => event, "the completion event", 180_000);
      s.note(`completion ${Math.round(performance.now() - t)} ms after the request`);
      s.check(!e.error && e.layout?.complete === true && e.layout.lastRow === LAST, `the event carries the whole layout (last row ${(e.layout?.lastRow ?? -1) + 1})`);
      s.check(e.fileVersion === l.fileVersion, "for the version the head was read from");
    } finally {
      stop();
    }
  });

  await h.step("lh-6", "Đóng file khi chưa đọc xong", `Mở lại ${FILE} khi phần đầu vừa hiện rồi đóng ngay: không có lỗi, mở lại lần nữa hiện đủ ${LAST + 1} hàng.`, async (s) => {
    await closeFile(FILE);
    // A new version, so the reopen reads head-first again.
    await invoke("qa_fixture", { kind: "big-xlsx-10", path: p.abs(FILE) });
    await openFromTree(FILE);
    await waitFor(() => (grid().geometry.value ? true : null), "the head", 120_000);
    s.note(`reopened: layout ${complete() ? "whole" : "partial"}`);
    await closeFile(FILE);
    await sleep(500);
    await openFromTree(FILE);
    await waitFor(() => (complete() && lastRow() === LAST ? true : null), "the whole layout after reopening", 180_000);
    s.check(lastRow() === LAST, `${lastRow() + 1} rows`);
    await closeFile(FILE);
  });
}

export default scenario;
