/**
 * An AutoFilter over a sheet of styled blanks, against the real app.
 * Fixtures (synthetic, generated into the scratch work folder at run time; never a customer
 * file; `fixtures::filter_wide` of this crate): one sheet `Kho`, a tall header row (52.5 pt),
 * values in A..AM (A "MH-0002"…, G "Kho A"/"Kho B"), every row styled out to the last column
 * with blank cells, `<autoFilter ref="A1:{last}{rows}">` keeping "Kho A" in G, every third row
 * (3, 6, 9 …) hidden.
 * - `filter-blanks-tall`: 60 rows to column OJ (quick).
 * - `filter-blanks-wide`: 900 rows to XEY: the sheet XML (~300 MB) is past the 256 MB part cap
 *   of a whole-part read (the shape that lost its ▾ buttons). A filter change and turning the
 *   filter off must be written (stream splice of the one sheet part), within a time budget.
 */
import { byTestId, click, clickAt, frames, press, testId, waitFor } from "../dom";
import { openFromTree, projectWith, zipPart } from "../files";
import { clickCell, colEdgeX, grid, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const TALL = "desk/Kho-cao.xlsx";
const WIDE = "desk/Kho-rong.xlsx";
/** Data columns (A..AM) and the filtered column (G). */
const DATA_COLS = 39;
const FILTER_COL = 6;
/** Most a write of the wide sheet may take, from the first run with margin (first run: 875 ms; budget about 9x that). */
const WRITE_BUDGET_MS = 8000;

const root = () => viewerRoot() as HTMLElement;
const buttons = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-btn"]'));
const button = (col: number) => root().querySelector<HTMLElement>(`[data-testid="canvas-filter-btn"][data-col="${col}"]`);
const popover = () => byTestId("canvas-filter-popover", root());
const items = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-item"]'));

/** Whether 0-based row `row` takes no height in the grid (it is hidden). */
function rowHiddenOnScreen(row: number): boolean {
  const g = grid();
  const geo = g.geometry.value;
  if (!geo) return false;
  const [b] = geo.boxes({ firstRow: row, lastRow: row, firstCol: 0, lastCol: 0 }, g.view.value);
  return !b || b.height < 1;
}

/** Client box of cell (row, col). */
function cellBox(row: number, col: number) {
  const g = grid();
  const geo = g.geometry.value!;
  const [b] = geo.boxes({ firstRow: row, firstCol: col, lastRow: row, lastCol: col }, g.view.value);
  const r = g.el.getBoundingClientRect();
  const z = g.zoom?.value ?? 1;
  const x0 = r.left + g.el.clientLeft;
  const y0 = r.top + g.el.clientTop;
  return { left: x0 + b.left * z, top: y0 + b.top * z, right: x0 + (b.left + b.width) * z, bottom: y0 + (b.top + b.height) * z };
}

async function open(file: string, timeout: number) {
  await openFromTree(file);
  await testId("canvas-sheet-viewer", document, 20_000);
  await waitFor(() => version(), "the sheet layout", timeout);
}

/** The ▾ buttons sit on the data columns only, G carries the funnel, rows 3/6/9 stay hidden. */
async function checkButtons(s: StepContext, timeout: number) {
  await waitFor(() => button(FILTER_COL) && button(0), "the ▾ buttons of A and G", timeout);
  const cols = buttons().map((b) => Number(b.dataset.col));
  s.check(cols.length > 1 && cols.length <= DATA_COLS, `${cols.length} ▾ buttons drawn (the columns in view, not the filter's whole range)`);
  s.check(cols.every((c) => c >= 0 && c < DATA_COLS), `every ▾ is on a data column (${cols.join(", ")})`);
  await waitFor(() => button(FILTER_COL)?.dataset.filtered === "1", "the funnel on G", 8000).catch(() => false);
  s.check(button(FILTER_COL)?.dataset.filtered === "1", "the ▾ of G shows the funnel");
  s.check(buttons().filter((b) => b.dataset.filtered === "1").length === 1, "only G is filtered");
  s.check(rowHiddenOnScreen(2) && rowHiddenOnScreen(5) && rowHiddenOnScreen(8), "rows 3, 6 and 9 take no height on the grid");
  s.check(!rowHiddenOnScreen(1) && !rowHiddenOnScreen(3), "rows 2 and 4 are shown");
}

const scenario: Scenario = {
  ref: "x-filter-wide",
  title: "AutoFilter over styled blanks to XEY: ▾ on the data columns, funnel, hidden rows, small ▾ on a tall header",
  async run(h: Harness) {
    const p = await projectWith(h, "Filter wide QA", [
      ["filter-blanks-tall", TALL],
      ["filter-blanks-wide", WIDE],
    ]);

    await h.step(
      "x-filter-wide-1",
      "Tiêu đề cao: ▾ là ô vuông nhỏ ở góc dưới phải",
      "Mở Kho-cao.xlsx (dòng tiêu đề cao 52,5 pt, bộ lọc A1:OJ60 lọc cột G): các nút ▾ chỉ ở các cột có dữ liệu, ▾ cột G có phễu, dòng 3, 6, 9 bị ẩn; mỗi ▾ là ô vuông cao không quá 18 px nằm ở góc dưới bên phải ô tiêu đề, không cao bằng cả ô.",
      async (s) => {
        await open(TALL, 20_000);
        await checkButtons(s, 10_000);
        for (const col of [0, FILTER_COL]) {
          const b = button(col)!.getBoundingClientRect();
          const cell = cellBox(0, col);
          s.check(b.height <= 18 && b.width <= 18, `the ▾ of column ${col} is ${b.width.toFixed(1)} × ${b.height.toFixed(1)} px (≤ 18)`);
          s.check(cell.bottom - cell.top > 2 * b.height, `the header cell (${(cell.bottom - cell.top).toFixed(1)} px tall) is more than twice the ▾`);
          s.check(Math.abs(cell.bottom - b.bottom) <= 4, `the ▾ of column ${col} sits on the cell's bottom (${(cell.bottom - b.bottom).toFixed(1)} px above it)`);
          s.check(Math.abs(Math.min(cell.right, colEdgeX(col) + 1) - b.right) <= 4, `the ▾ of column ${col} sits on the cell's right edge (${(cell.right - b.right).toFixed(1)} px left of it)`);
        }
        await s.shot("tall-header");
      },
    );

    const wide = await h.step(
      "x-filter-wide-2",
      "Bộ lọc tới cột XEY: ▾ hiện ở các cột thật",
      "Mở Kho-rong.xlsx (900 dòng, các ô trống có định dạng tới cột XEY, phần XML của trang tính lớn hơn 256 MB, bộ lọc A1:XEY900 lọc cột G): các nút ▾ hiện trên các cột có dữ liệu trong khung nhìn, ▾ cột G có phễu, dòng 3, 6, 9 bị ẩn trên lưới.",
      async (s) => {
        await open(WIDE, 120_000);
        await checkButtons(s, 60_000);
        await s.shot("wide");
      },
    );
    if (!wide) {
      h.skip("x-filter-wide-3", "x-filter-wide-3", "", "skipped: step x-filter-wide-2 failed");
      return;
    }

    // The change must be written: the sheet's XML is past what the engine reads whole, so the
    // filter is spliced into the part (filter-splice). Budget from the first run, with margin.
    const written = await h.step(
      "x-filter-wide-3",
      "Đổi bộ lọc trên trang rộng: file phải được ghi",
      `Trên Kho-rong.xlsx bấm ▾ ở cột G, bỏ chọn "Kho A", tích "Kho B", bấm OK: file được ghi trong ${WRITE_BUDGET_MS / 1000} giây (không báo lỗi), chỉ dòng 3, 6, 9 còn hiện trên lưới, ▾ cột G vẫn có phễu. Ghi lại thời gian.`,
      async (s) => {
        const b = button(FILTER_COL)!.getBoundingClientRect();
        clickAt(b.left + b.width / 2, b.top + b.height / 2);
        await waitFor(() => popover() && items().length > 1 && items(), "the filter popover's values", 60_000);
        const kb = items().find((e) => e.textContent?.trim() === "Kho B");
        s.must(!!kb, `the list offers Kho B (${items().map((e) => e.textContent?.trim()).join(", ")})`);
        const ka = items().find((e) => e.textContent?.trim() === "Kho A");
        s.must(!!ka, "the list offers Kho A");
        click(kb!);
        click(ka!);
        await frames(2);
        s.check(kb!.getAttribute("aria-selected") === "true" && ka!.getAttribute("aria-selected") === "false", "only Kho B is ticked");
        const before = version();
        const t0 = performance.now();
        click(byTestId("canvas-filter-ok", root())!);
        await waitFor(() => version() !== before, "the filter change to be written", 180_000);
        const ms = Math.round(performance.now() - t0);
        s.note(`the filter change was written in ${ms} ms (budget ${WRITE_BUDGET_MS} ms)`);
        s.check(ms <= WRITE_BUDGET_MS, `written in ${ms} ms, within ${WRITE_BUDGET_MS} ms`);
        await waitFor(() => !rowHiddenOnScreen(2) && !rowHiddenOnScreen(5), "rows 3 and 6 shown", 60_000).catch(() => false);
        s.check(!rowHiddenOnScreen(2) && !rowHiddenOnScreen(5) && !rowHiddenOnScreen(8), "rows 3, 6 and 9 are shown now");
        s.check(rowHiddenOnScreen(1) && rowHiddenOnScreen(3) && rowHiddenOnScreen(4), "rows 2, 4 and 5 (Kho A) are hidden now");
        await waitFor(() => button(FILTER_COL)?.dataset.filtered === "1", "the funnel on G", 20_000).catch(() => false);
        s.check(button(FILTER_COL)?.dataset.filtered === "1", "the ▾ of G keeps the funnel");
        const xml = (await zipPart(p.abs("desk/Kho-rong.xlsx"), "xl/workbook.xml")) ?? "";
        s.check(xml.includes("_xlnm._FilterDatabase"), "the workbook keeps its _xlnm._FilterDatabase");
        await s.shot("written");
      },
    );
    if (!written) {
      h.skip("x-filter-wide-4", "x-filter-wide-4", "", "skipped: step x-filter-wide-3 failed");
      return;
    }

    await h.step(
      "x-filter-wide-4",
      "Tắt bộ lọc trên trang rộng: không còn dòng ẩn, nút ▾ biến mất",
      "Chọn ô B3 trên Kho-rong.xlsx và bấm Ctrl+Shift+L: không dòng nào bị ẩn, các nút ▾ biến mất, file được ghi.",
      async (s) => {
        await clickCell(2, 1);
        const before = version();
        const t0 = performance.now();
        press("L", { ctrl: true, shift: true }, grid().el);
        await waitFor(() => version() !== before, "the filter to be turned off", 180_000);
        const ms = Math.round(performance.now() - t0);
        s.note(`the filter was turned off in ${ms} ms`);
        s.check(ms <= WRITE_BUDGET_MS, `turned off in ${ms} ms, within ${WRITE_BUDGET_MS} ms`);
        await waitFor(() => buttons().length === 0, "the ▾ buttons to go", 20_000).catch(() => false);
        s.check(buttons().length === 0, `${buttons().length} ▾ buttons left`);
        s.check([1, 2, 3, 4, 5, 8, 11, 14].every((r) => !rowHiddenOnScreen(r)), "no row of the first screen is hidden");
        await s.shot("off");
      },
    );
  },
};

export default scenario;
