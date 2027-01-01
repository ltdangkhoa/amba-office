/**
 * Tables that grow as you type, against the real app on the synthetic
 * `parity10-xlsx` (`Tables`: `Sales` B2:D6 with Tiền = `[@Số]*2`, nothing below it nor in E;
 * `Totals` H2:I8 with a totals row; `Khac` K2:L5 with M empty. `Loc`: table `Loc` A1:B6 with its
 * filter on and Nhóm filtered to A).
 *
 * Tab on a table's last cell adds a row (Enter never does), Ctrl+Space / ⇧Space step through a
 * table, a value typed below or beside a table grows it as its own undo step (not below a totals
 * row), and the table's ▾ buttons follow the layout's `autoFilter` / `filteredCols`. Every writing
 * step undoes its own writes and compares the file's bytes with how it found them.
 */
import { SHEET_COLS, SHEET_ROWS } from "amba-office-render";
import { byTestId, click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, displayed, engineFormat, fullSelection, grid, gridKey, sameRect, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host, type QaTable } from "../host";
import { typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Parity10.xlsx";
type Rect = { firstRow: number; firstCol: number; lastRow: number; lastCol: number };
const rect = (firstRow: number, firstCol: number, lastRow: number, lastCol: number): Rect => ({ firstRow, firstCol, lastRow, lastCol });
const show = (r: Rect | undefined) => (r ? `${r.firstRow},${r.firstCol}→${r.lastRow},${r.lastCol}` : "none");
const root = () => viewerRoot() as HTMLElement;
const tabOf = (name: string) => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;
const button = (col: number) => root().querySelector<HTMLElement>(`[data-testid="canvas-filter-btn"][data-col="${col}"]`);
const popover = () => byTestId("canvas-filter-popover", root());
const items = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-item"]'));

const CTX = { projectId: "", abs: "" };
const f = (sheet = "Tables"): SheetFile => ({ projectId: CTX.projectId, path: FILE, sheet });

async function tables(sheet = "Tables"): Promise<QaTable[]> {
  const l = await host().layout(f(sheet));
  return l.tables ?? [];
}

async function table(name: string, sheet = "Tables"): Promise<QaTable | undefined> {
  return (await tables(sheet)).find((t) => t.name === name);
}

/** Waits until table `name`'s range is `want` (the second write of a typed value may lag). */
async function tableIs(name: string, want: Rect, timeout = 8000): Promise<Rect | undefined> {
  return waitFor(async () => {
    const r = (await table(name))?.range;
    return r && sameRect(r, want) ? r : null;
  }, `${name} on ${show(want)}`, timeout).catch(async () => (await table(name))?.range);
}

async function text(row: number, col: number, sheet = "Tables"): Promise<string> {
  const cells = await displayed(f(sheet), row, col, 1, 1);
  return [...cells.values()][0]?.text ?? "";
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

/** ⌘Z `n` times, each waiting for its write, then the file must be `before` byte for byte. */
async function undoAll(s: StepContext, n: number, before: Uint8Array) {
  for (let i = 0; i < n; i++) {
    const prev = version();
    await gridKey("z", { meta: true });
    await settle(prev, `⌘Z #${i + 1}`);
  }
  await sleep(300);
  s.check(sameBytes(await fileBytes(CTX.abs), before), `${n} ⌘Z give back the file byte for byte`);
}

/** Opens the editor on (row, col) by typing, puts `value` in it and commits with `key`. */
async function typeAndPress(row: number, col: number, value: string, key: "Tab" | "Enter") {
  await clickCell(row, col);
  press("x", {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = value;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(100);
  press(key, {}, ed);
}

/** The formula the sheet XML gives cell `at` ("" without one). */
async function formulaOf(at: string): Promise<string> {
  const xml = (await zipPart(CTX.abs, "xl/worksheets/sheet1.xml")) ?? "";
  const m = new RegExp(`<c r="${at}"[^>]*>([\\s\\S]*?)</c>`).exec(xml);
  return /<f[^>]*>([^<]*)<\/f>/.exec(m?.[1] ?? "")?.[1] ?? "";
}

/** Waits until (row, col) shows `want`; gives back what it shows last. */
async function shows(row: number, col: number, want: string, timeout = 6000): Promise<string> {
  return waitFor(async () => ((await text(row, col)) === want ? want : null), `${want} at row ${row + 1}, col ${col + 1}`, timeout).catch(() => text(row, col));
}

/** The formula bar's text for the active cell ("" while it stays empty). */
async function barText(): Promise<string> {
  const input = (await testId("formula-input", document, 5000)) as HTMLInputElement | HTMLTextAreaElement;
  return waitFor(() => (input.value.length > 0 ? input.value : null), "the formula bar", 5000).catch(() => "");
}

/** Scrolls so (row, col) is on screen. */
function revealCell(row: number, col: number) {
  const g = grid();
  const to = g.geometry.value!.reveal(row, col, g.view.value);
  g.scrollTo?.(to.scrollLeft, to.scrollTop);
}

/** Whether the sheet XML gives cell `at` a formula. */
async function hasFormula(at: string): Promise<boolean> {
  const xml = (await zipPart(CTX.abs, "xl/worksheets/sheet1.xml")) ?? "";
  const m = new RegExp(`<c r="${at}"[^>]*>([\\s\\S]*?)</c>`).exec(xml);
  return !!m && /<f[ >]/.test(m[1]);
}

async function steps(s: StepContext, row: number, col: number, label: string, mods: { ctrl?: boolean; shift?: boolean }, want: Rect[]) {
  await toTop();
  await clickCell(row, col);
  for (const [i, w] of want.entries()) {
    press(" ", mods, grid().el);
    await frames(2);
    const got = fullSelection();
    s.check(sameRect(got, w), `${label}: press #${i + 1} selects ${show(w)} (${show(got)})`);
  }
  const a = grid().active.value;
  s.check(a.row === row && a.col === col, `${label}: the active cell stays (row ${a.row + 1}, col ${a.col + 1})`);
}

const IDS = ["p10-tab-after-edit", "p10-tab-totals", "p10-tab-pushes", "p10-enter-no-row", "p10-ctrl-space", "p10-shift-space", "p10-expand-row", "p10-expand-col", "p10-expand-totals", "p10-totals-open", "p10-totals-tab-type", "p10-totals-edit", "p10-calc-tab-type", "p10-calc-expand", "p10-calc-formula-text", "p10-short-typed", "p10-filter-buttons"];

const scenario: Scenario = {
  ref: "x-parity-grow",
  title: "Tables that grow as you type: Tab adds a row, Ctrl/⇧Space, a typed value grows the table, ▾ buttons from the layout",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity 10 QA", [["parity10-xlsx", FILE]]);
    CTX.projectId = p.project.id;
    CTX.abs = p.abs(FILE);

    const opened = await h.step(
      "p10-tab-new-row",
      "Tab thêm hàng bảng",
      "Bảng Sales trên B2:D6 (không có hàng tổng), cột Tiền là cột tính toán. Bấm D6 rồi Tab: bảng thành B2:D7, B7 được chọn, D7 có công thức Tiền, hàng 7 mang định dạng của hàng 6. ⌘Z xoá hàng đó.",
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => (grid().sheet?.() === "Tables" ? version() : null), "the sheet layout", 20_000);
        await sleep(500);
        const before = await fileBytes(CTX.abs);
        await toTop();
        await clickCell(5, 3);
        const prev = version();
        await gridKey("Tab");
        await settle(prev, "Tab on D6");
        const r = await tableIs("Sales", rect(1, 1, 6, 3));
        s.must(!!r && sameRect(r, rect(1, 1, 6, 3)), `Sales grows to B2:D7 (${show(r)})`);
        await waitFor(() => (grid().active.value.row === 6 ? true : null), "B7 selected", 4000).catch(() => null);
        const a = grid().active.value;
        s.check(a.row === 6 && a.col === 1, `B7 is selected (row ${a.row + 1}, col ${a.col + 1})`);
        s.check(await hasFormula("D7"), "D7 holds the Tiền formula");
        const d7 = await text(6, 3);
        s.check(d7 === "0.00", `D7 shows the formula's result (${d7})`);
        const [c6, c7] = [await engineFormat(f(), 5, 2), await engineFormat(f(), 6, 2)];
        s.check(c6.fill === c7.fill && c6.numFormat === c7.numFormat, `C7 has row 6's format (fill ${c7.fill} / ${c6.fill}, ${c7.numFormat} / ${c6.numFormat})`);
        await s.shot("tab-row");
        await undoAll(s, 1, before);
      },
    );
    if (!opened) {
      for (const id of IDS) h.skip(id, id, "", "skipped: step p10-tab-new-row failed");
      return;
    }

    await h.step("p10-tab-after-edit", "Tab sau khi gõ", "Bấm D6, gõ 9 rồi Tab: D6 hiện 9, bảng có thêm hàng 7 và B7 được chọn.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await typeAndPress(5, 3, "9", "Tab");
      const r = await tableIs("Sales", rect(1, 1, 6, 3));
      s.check(!!r && sameRect(r, rect(1, 1, 6, 3)), `Sales grows to B2:D7 (${show(r)})`);
      const d6 = await text(5, 3);
      s.check(d6.startsWith("9"), `D6 shows ${d6}`);
      await waitFor(() => (grid().active.value.row === 6 ? true : null), "B7 selected", 4000).catch(() => null);
      const a = grid().active.value;
      s.check(a.row === 6 && a.col === 1, `B7 is selected (row ${a.row + 1}, col ${a.col + 1})`);
      await undoAll(s, 2, before);
    });

    await h.step("p10-tab-totals", "Tab trên hàng tổng", "Bảng Totals H2:I8, hàng 8 là hàng tổng. Bấm I7 rồi Tab: có hàng 8 mới, hàng tổng xuống hàng 9 và công thức tổng vẫn cộng cả cột của bảng (gồm hàng 8).", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await clickCell(6, 8);
      const prev = version();
      await gridKey("Tab");
      await settle(prev, "Tab on I7");
      const r = await tableIs("Totals", rect(1, 7, 8, 8));
      s.must(!!r && sameRect(r, rect(1, 7, 8, 8)), `Totals grows to H2:I9 (${show(r)})`);
      s.check((await text(8, 7)) === "Tổng", `H9 holds the totals label (${await text(8, 7)})`);
      // The totals formula sums the table's column, which now takes row 8 in.
      const sum = await formulaOf("I9");
      s.check(/SUBTOTAL\(109,/.test(sum) && !/I7\)/.test(sum), `I9 sums the column with row 8 (${sum})`);
      await s.shot("totals");
      await undoAll(s, 1, before);
    });

    await h.step("p10-tab-pushes", "Tab đẩy dữ liệu bên dưới", "Có giá trị ở B7 ngay dưới Sales (⌘Z bỏ việc bảng tự mở rộng). Bấm D6, Tab: bảng lấy hàng 7 và giá trị chuyển xuống B8.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await typeCell(6, 1, "sau");
      await tableIs("Sales", rect(1, 1, 6, 3));
      let prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "⌘Z of the expansion");
      const back = await tableIs("Sales", rect(1, 1, 5, 3));
      s.must(!!back && sameRect(back, rect(1, 1, 5, 3)) && (await text(6, 1)) === "sau", `B7 keeps "sau" outside Sales (${show(back)})`);
      await clickCell(5, 3);
      prev = version();
      await gridKey("Tab");
      await settle(prev, "Tab on D6");
      const r = await tableIs("Sales", rect(1, 1, 6, 3));
      s.check(!!r && sameRect(r, rect(1, 1, 6, 3)), `Sales takes row 7 (${show(r)})`);
      const [b7, b8] = [await text(6, 1), await text(7, 1)];
      s.check(b7 === "" && b8 === "sau", `B7 "${b7}", B8 "${b8}"`);
      await undoAll(s, 2, before);
    });

    await h.step("p10-enter-no-row", "Enter không thêm hàng", "Bấm D6, Enter (mở ô) rồi Enter: vùng chọn xuống D7, bảng không lớn thêm.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await clickCell(5, 3);
      await gridKey("Enter");
      const ed = byTestId("canvas-cell-editor");
      if (ed) press("Enter", {}, ed);
      await sleep(600);
      const a = grid().active.value;
      s.check(a.row === 6 && a.col === 3, `D7 is selected (row ${a.row + 1}, col ${a.col + 1})`);
      const r = (await table("Sales"))?.range;
      s.check(!!r && sameRect(r, rect(1, 1, 5, 3)), `Sales stays B2:D6 (${show(r)})`);
      s.check(sameBytes(await fileBytes(CTX.abs), before), "the file is unchanged");
    });

    await h.step("p10-ctrl-space", "Ctrl+Space trong bảng", "Bấm C4 trong Sales, Ctrl+Space: chọn C3:C6. Lần nữa: C2:C6. Lần nữa: cả cột C. Ngoài bảng Ctrl+Space chọn cả cột ngay.", async (s) => {
      await steps(s, 3, 2, "C4", { ctrl: true }, [rect(2, 2, 5, 2), rect(1, 2, 5, 2), rect(0, 2, SHEET_ROWS - 1, 2)]);
      await steps(s, 9, 5, "F10", { ctrl: true }, [rect(0, 5, SHEET_ROWS - 1, 5)]);
    });

    await h.step("p10-shift-space", "Shift+Space trong bảng", "Bấm C4, Shift+Space: chọn B4:D4. Lần nữa: cả hàng 4. Ngoài bảng Shift+Space chọn cả hàng ngay; không ô nào được mở để gõ.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await steps(s, 3, 2, "C4", { shift: true }, [rect(3, 1, 3, 3), rect(3, 0, 3, SHEET_COLS - 1)]);
      await steps(s, 9, 5, "F10", { shift: true }, [rect(9, 0, 9, SHEET_COLS - 1)]);
      s.check(!byTestId("canvas-cell-editor"), "no cell editor opened");
      s.check(sameBytes(await fileBytes(CTX.abs), before), "the file is unchanged");
    });

    await h.step("p10-expand-row", "Gõ ngay dưới bảng", "Gõ Mục 5 vào B7 ngay dưới Sales rồi Enter: bảng thành B2:D7, D7 được tính; ⌘Z một lần bỏ hàng khỏi bảng nhưng giữ Mục 5; ⌘Z lần nữa xoá Mục 5.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await typeCell(6, 1, "Mục 5");
      const r = await tableIs("Sales", rect(1, 1, 6, 3));
      s.must(!!r && sameRect(r, rect(1, 1, 6, 3)), `Sales grows to B2:D7 (${show(r)})`);
      s.check(await hasFormula("D7"), "D7 holds the Tiền formula");
      await s.shot("expand-row");
      const prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "⌘Z of the expansion");
      const back = await tableIs("Sales", rect(1, 1, 5, 3));
      s.check(!!back && sameRect(back, rect(1, 1, 5, 3)), `one ⌘Z gives Sales back B2:D6 (${show(back)})`);
      s.check((await text(6, 1)) === "Mục 5", `B7 keeps "${await text(6, 1)}"`);
      await undoAll(s, 1, before);
    });

    await h.step("p10-expand-col", "Gõ bên phải bảng", "Gõ Ghi chú vào E2 cạnh tiêu đề Sales: bảng thành B2:E6 với cột Ghi chú và nút ▾ của nó. Gõ 5 vào M4 cạnh bảng Khac: cột mới tên Column1, có dòng báo; nút trên dòng báo bỏ cột khỏi bảng mà giữ số 5, ⇧⌘Z đưa cột trở lại.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await typeCell(1, 4, "Ghi chú");
      const r = await tableIs("Sales", rect(1, 1, 5, 4));
      s.check(!!r && sameRect(r, rect(1, 1, 5, 4)), `Sales grows to B2:E6 (${show(r)})`);
      const cols = (await table("Sales"))?.columns ?? [];
      s.check(cols[3] === "Ghi chú", `its new column is named "${cols[3]}"`);
      const btn = await waitFor(() => button(4), "the ▾ of column E", 6000).catch(() => null);
      s.check(!!btn, "column E shows a ▾ button");
      await s.shot("expand-col");
      revealCell(3, 12);
      await sleep(300);
      await typeCell(3, 12, "5");
      const k = await tableIs("Khac", rect(1, 10, 4, 12));
      s.check(!!k && sameRect(k, rect(1, 10, 4, 12)), `Khac grows to K2:M5 (${show(k)})`);
      const kc = (await table("Khac"))?.columns ?? [];
      s.check(kc[2] === "Column1", `the new column is named "${kc[2]}"`);
      const said = await testId("canvas-table-grown", document, 5000);
      s.check(/\bM\b/.test(said.textContent ?? ""), `a notice names the column the table took: "${said.textContent?.trim()}"`);
      await s.shot("grown-notice");
      let prev = version();
      click(byTestId("canvas-table-grown-undo")!);
      await settle(prev, "the column to leave the table");
      const left = await tableIs("Khac", rect(1, 10, 4, 11));
      s.check(!!left && sameRect(left, rect(1, 10, 4, 11)), `its button takes the column out again (${show(left)})`);
      s.check((await text(3, 12)) === "5", "M4 keeps the 5");
      s.check(!byTestId("canvas-table-grown"), "the notice is gone");
      prev = version();
      await gridKey("z", { meta: true, shift: true });
      await settle(prev, "⇧⌘Z");
      const again = await tableIs("Khac", rect(1, 10, 4, 12));
      s.check(!!again && sameRect(again, rect(1, 10, 4, 12)), "⇧⌘Z puts it back");
      await undoAll(s, 4, before);
    });

    await h.step("p10-expand-typing-on", "Báo nới bảng khi gõ tiếp", "Gõ liền hai ô cạnh bảng Khac: thông báo còn đó, khung chọn theo ô được bấm, nút của nó bỏ cột và giữ cả hai giá trị.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      revealCell(3, 12);
      await sleep(300);
      await typeCell(3, 12, "5");
      await tableIs("Khac", rect(1, 10, 4, 12));
      await typeCell(4, 12, "6");
      const said = await testId("canvas-table-grown", document, 5000);
      s.check(/\bM\b/.test(said.textContent ?? ""), `the notice stands after the next cell: "${said.textContent?.trim()}"`);
      await clickCell(2, 11);
      const frame = await waitFor(() => grid().el.querySelector<HTMLElement>('.sel-active[data-row="2"][data-col="11"]'), "the frame on L3", 3000).catch(() => null);
      s.check(!!frame, "the frame goes to the pressed cell");
      const prev = version();
      click(byTestId("canvas-table-grown-undo")!);
      await settle(prev, "the column to leave the table");
      const left = await tableIs("Khac", rect(1, 10, 4, 11));
      s.check(!!left && sameRect(left, rect(1, 10, 4, 11)), `the table is K2:L5 again (${show(left)})`);
      const bare = await waitFor(async () => ((await text(1, 12)) ? null : true), "M2 to be empty", 6000).catch(() => null);
      s.check(!!bare, "the name given to the column is gone from M2");
      s.check((await text(3, 12)) === "5" && (await text(4, 12)) === "6", "M4 and M5 keep their values");
      await s.shot("typed-on");
      await undoAll(s, 5, before);
    });

    await h.step("p10-expand-totals", "Không mở rộng dưới hàng tổng", "Gõ một giá trị ngay dưới bảng Totals (có hàng tổng): giá trị được ghi, bảng không lớn thêm.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await typeCell(8, 7, "x");
      await sleep(800);
      const r = (await table("Totals"))?.range;
      s.check(!!r && sameRect(r, rect(1, 7, 7, 8)), `Totals stays H2:I8 (${show(r)})`);
      s.check((await text(8, 7)) === "x", `H9 holds "${await text(8, 7)}"`);
      await undoAll(s, 1, before);
    });

    await h.step("p10-totals-open", "Hàng tổng khi mở tệp", "Mở tệp: hàng tổng của Totals (I8) hiện 20 (2+3+4+5+6), cột Tiền của Sales hiện 2.00, 4.00, 6.00, 8.00.", async (s) => {
      await toTop();
      const i8 = await shows(7, 8, "20");
      s.check(i8 === "20", `I8 shows ${i8}`);
      for (const [i, want] of ["2.00", "4.00", "6.00", "8.00"].entries()) {
        const d = await text(2 + i, 3);
        s.check(d === want, `D${3 + i} shows ${d} (want ${want})`);
      }
    });

    // p10-totals-tab-type and p10-totals-edit share one file state; the second undoes both.
    const totals = { before: null as Uint8Array | null, writes: 0 };
    await h.step("p10-totals-tab-type", "Tab rồi gõ trên bảng có hàng tổng", "Bấm I7, Tab (hàng 8 mới, hàng tổng xuống 9), gõ 100 vào I8, Enter: I9 hiện 120 (2+3+4+5+6+100).", async (s) => {
      totals.before = await fileBytes(CTX.abs);
      await toTop();
      await clickCell(6, 8);
      const prev = version();
      await gridKey("Tab");
      await settle(prev, "Tab on I7");
      totals.writes++;
      const r = await tableIs("Totals", rect(1, 7, 8, 8));
      s.must(!!r && sameRect(r, rect(1, 7, 8, 8)), `Totals grows to H2:I9 (${show(r)})`);
      await typeCell(7, 8, "100");
      totals.writes++;
      const i9 = await shows(8, 8, "120");
      s.check(i9 === "120", `I9 shows ${i9}`);
      const xml = await formulaOf("I9");
      s.check(xml === "SUBTOTAL(109,[Giá trị])", `I9's formula in the file: ${xml}`);
      await s.shot("totals-120");
    });

    await h.step("p10-totals-edit", "Sửa ô trong bảng có hàng tổng", "Sau bước trước, đổi I7 từ 6 thành 16: I9 hiện 130. ⌘Z trả tệp về như cũ.", async (s) => {
      try {
        s.must(totals.writes === 2, "the previous step left row 8 = 100");
        await toTop();
        await typeCell(6, 8, "16");
        totals.writes++;
        const i9 = await shows(8, 8, "130");
        s.check(i9 === "130", `I9 shows ${i9}`);
      } finally {
        if (totals.before && totals.writes > 0) await undoAll(s, totals.writes, totals.before);
      }
    });

    await h.step("p10-calc-tab-type", "Tab rồi gõ trên cột tính toán", "Bấm D6, Tab (hàng 7 mới), gõ 5 vào C7, Enter: D7 hiện 10.00.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await clickCell(5, 3);
      const prev = version();
      await gridKey("Tab");
      await settle(prev, "Tab on D6");
      const r = await tableIs("Sales", rect(1, 1, 6, 3));
      s.must(!!r && sameRect(r, rect(1, 1, 6, 3)), `Sales grows to B2:D7 (${show(r)})`);
      await typeCell(6, 2, "5");
      const d7 = await shows(6, 3, "10.00");
      s.check(d7 === "10.00", `D7 shows ${d7}`);
      await undoAll(s, 2, before);
    });

    await h.step("p10-calc-expand", "Gõ số ngay dưới cột tính toán", "Gõ 7 vào C7 ngay dưới Sales: bảng thành B2:D7, D7 hiện 14.00.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await typeCell(6, 2, "7");
      const r = await tableIs("Sales", rect(1, 1, 6, 3));
      s.must(!!r && sameRect(r, rect(1, 1, 6, 3)), `Sales grows to B2:D7 (${show(r)})`);
      const d7 = await shows(6, 3, "14.00");
      s.check(d7 === "14.00", `D7 shows ${d7}`);
      await undoAll(s, 2, before);
    });

    await h.step("p10-calc-formula-text", "Công thức dạng ngắn", "Chọn D3: thanh công thức hiện =[@Số]*2 (không phải [[#This Row],Số]); trong tệp công thức vẫn là [[#This Row],Số]*2.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await clickCell(2, 3);
      const bar = await barText();
      s.check(bar === "=[@Số]*2", `the formula bar shows ${bar}`);
      const cell = (await displayed(f(), 2, 3, 1, 1)).get("D3");
      s.check(cell?.formula === "[@Số]*2", `the viewer's formula is ${cell?.formula}`);
      const xml = await formulaOf("D3");
      s.check(xml === "[[#This Row],Số]*2", `the file keeps ${xml}`);
      s.check(sameBytes(await fileBytes(CTX.abs), before), "the file is unchanged");
    });

    await h.step("p10-short-typed", "Gõ công thức [@Cột]", "Gõ =[@Số]*3 vào D5: D5 hiện 9.00; trong tệp công thức là Sales[[#This Row],[Số]]*3.", async (s) => {
      const before = await fileBytes(CTX.abs);
      await toTop();
      await typeCell(4, 3, "=[@Số]*3");
      const d5 = await shows(4, 3, "9.00");
      s.check(d5 === "9.00", `D5 shows ${d5}`);
      const xml = await formulaOf("D5");
      s.check(xml === "Sales[[#This Row],[Số]]*3", `D5's formula in the file: ${xml}`);
      await undoAll(s, 1, before);
    });

    await h.step("p10-filter-buttons", "Nút lọc của bảng", "Trang Loc: bảng Loc có bộ lọc bật và cột Nhóm đang lọc. Tiêu đề hiện nút ▾ ngay, nút Nhóm là phễu; bấm vào: danh sách các giá trị của cột hiện ra.", async (s) => {
      await toSheet("Loc");
      const t = await table("Loc", "Loc");
      s.check(t?.autoFilter === true && JSON.stringify(t?.filteredCols ?? []) === "[0]", `the layout carries autoFilter ${t?.autoFilter} and filteredCols ${JSON.stringify(t?.filteredCols ?? [])}`);
      const [b0, b1] = [await waitFor(() => button(0), "the ▾ of Nhóm", 6000).catch(() => null), button(1)];
      s.check(!!b0 && !!b1, "both header cells show a ▾ button");
      s.check(b0?.dataset.filtered === "1" && b1?.dataset.filtered !== "1", "Nhóm shows the funnel, Số the plain ▾");
      if (b0) {
        click(b0);
        await waitFor(() => popover() && items().length > 0 && items(), "the filter popover's values", 8000).catch(() => null);
        const values = items()
          .filter((e) => e.dataset.kind === "item")
          .map((e) => e.textContent?.trim() ?? "");
        s.check(values.includes("A"), `the popover lists the column's values (${values.join(", ")})`);
        await s.shot("filter-popover");
        const cancel = byTestId("canvas-filter-cancel", root());
        if (cancel) click(cancel);
      }
      await toSheet("Tables");
    });
  },
};

export default scenario;
