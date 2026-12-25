/**
 * Insert / Delete cells right or left inside a table, against the real app on
 * the synthetic `parity5-xlsx` (sheet `Ledger`: the table `SalesTbl` on A1:F202, Date, Region,
 * Product, Qty, Unit price, Amount; row 202 its totals row; Amount the calculated column
 * `SalesTbl[[#This Row],[Qty]]*SalesTbl[[#This Row],[Unit price]]`; the sheet's data ends with
 * the table; sheet `Analysis`, B1 `=SUM(SalesTbl[Amount])`). A selection of the table's whole
 * height is cells, not entire columns, though it reaches the data's last row
 * (only the headers select entire rows or columns; `x-parity-whole`).
 *
 * - over the table's whole height a shift right adds table columns (`Column1`, …) and a shift
 *   left removes them; a removed column the calculated column names turns it into `#REF!` (the
 *   grid's deletes allow `#REF!`);
 * - over part of its height, or deleting every column, the shift is refused with a notice.
 *
 * Every step undoes its own writes and compares the file's bytes with how the step found them.
 */
import { byTestId, click, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipNames, zipPart } from "../files";
import { clickCell, displayed, dragCells, grid, gridKey, selection, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { texts } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Ledger.xlsx";
const SHEET = "Ledger";
/** 0-based last row of the table (its totals row, 202). */
const LAST = 201;

const root = () => viewerRoot() as HTMLElement;
const notice = () => byTestId("canvas-notice", root())?.textContent?.trim() ?? "";
const shows = (want: string[]) => want.some((w) => notice().includes(w));

/** The Insert / Delete dialog: `choice` picked and OK. */
async function answerStructure(choice: string) {
  const dlg = await testId("canvas-structure-dialog", viewerRoot(), 4000);
  const radio = byTestId(`canvas-structure-${choice}`, dlg) as HTMLInputElement | null;
  if (!radio) throw new Error(`the dialog has no option ${choice}`);
  click(radio);
  await sleep(50);
  if (!radio.checked) throw new Error(`the option ${choice} did not check`);
  click(byTestId("canvas-structure-ok", dlg)!);
  await waitFor(() => !byTestId("canvas-structure-dialog", viewerRoot()), "the dialog to close", 3000);
}

/** ⌘⇧= (insert) or ⌘- (delete) on the selection, then `choice` in the dialog. */
async function structure(insert: boolean, choice: string) {
  await gridKey(insert ? "=" : "-", { meta: true, shift: insert });
  await answerStructure(choice);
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

/** The table's column names, in order. */
const columnNames = (xml: string) => [...xml.matchAll(/<tableColumn [^>]*name="([^"]*)"/g)].map((m) => m[1]);
const tableRef = (xml: string) => /<table [^>]*\bref="([^"]+)"/.exec(xml)?.[1] ?? "";

const scenario: Scenario = {
  ref: "x-parity-shift-table",
  title: "Insert / Delete cells right or left inside a table add or remove table columns; a partial or whole-table shift is refused",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity 5 QA", [["parity5-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const at = async (a1: string, row: number, col: number, sheet = SHEET) => (await displayed({ ...f, sheet }, row, col, 1, 1)).get(a1);
    const tableXml = async () => {
      const name = (await zipNames(abs)).find((n) => /^xl\/tables\/table\d+\.xml$/.test(n)) ?? "";
      return (await zipPart(abs, name)) ?? "";
    };

    async function wrote(what: string, act: () => Promise<void> | void) {
      const prev = version();
      await act();
      await settle(prev, what);
    }

    async function undoTo(s: StepContext, n: number, before: Uint8Array) {
      for (let i = 0; i < n; i++) await wrote(`⌘Z ${i + 1}`, () => gridKey("z", { meta: true }));
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), before), `${n} × ⌘Z give back the file byte for byte`);
    }

    async function refused(s: StepContext, before: Uint8Array) {
      const want = texts("canvas_shift_refused_table");
      await waitFor(() => (shows(want) ? true : null), `the refusal "${want[0]}"`, 8000).catch(() => null);
      s.check(shows(want), `canvas_shift_refused_table: the notice reads "${notice()}"`);
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), before), "the file did not change");
    }

    async function verified(s: StepContext, what: string) {
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    }

    const opened = await h.step("x-shift-table-col-insert", "Chèn ô sang phải trong bảng: thêm cột bảng", "Bảng SalesTbl A1:F202 (có hàng tổng). Chọn C1:D202, ⌘⇧=, \"Dời ô sang phải\": bảng thành A1:H202, C1 = Column1, D1 = Column2; hàng tổng và cột tính toán giữ nguyên, Analysis!B1 vẫn =SUM(SalesTbl[Amount]).", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => (grid().sheet?.() === SHEET ? version() : null), "the sheet layout", 20_000);
      const before = await fileBytes(abs);
      s.must(tableRef(await tableXml()) === "A1:F202", `the table starts on A1:F202 (${tableRef(await tableXml())})`);
      await selectFullHeight(2, 3);
      const r = selection();
      s.must(r.firstRow === 0 && r.lastRow === LAST && r.firstCol === 2 && r.lastCol === 3, `C1:D202 is selected (${JSON.stringify(r)})`);
      await wrote("insert C1:D202 shifting right", () => structure(true, "shift-right"));
      const xml = await tableXml();
      s.check(tableRef(xml) === "A1:H202", `the table is on ${tableRef(xml)}`);
      const names = columnNames(xml);
      s.check(names.join(",") === "Date,Region,Column1,Column2,Product,Qty,Unit price,Amount", `its columns: ${names.join(", ")}`);
      s.check((await at("C1", 0, 2))?.text === "Column1" && (await at("D1", 0, 3))?.text === "Column2", `C1 = ${(await at("C1", 0, 2))?.text}, D1 = ${(await at("D1", 0, 3))?.text}`);
      s.check((await at("E202", LAST, 4))?.text === "Total" && (await at("F202", LAST, 5))?.formula === "SUBTOTAL(109,[Qty])", `the totals row moved with its columns (E202 = ${(await at("E202", LAST, 4))?.text}, F202 = ${(await at("F202", LAST, 5))?.formula})`);
      const calc = (await at("H2", 1, 7))?.formula ?? "";
      s.check(/Qty/.test(calc) && /Unit ?price/.test(calc) && !calc.includes("#REF!"), `the calculated column still names its columns (H2 = ${calc})`);
      s.check((await at("B1", 0, 1, "Analysis"))?.formula === "SUM(SalesTbl[Amount])", `Analysis!B1 = ${(await at("B1", 0, 1, "Analysis"))?.formula}`);
      s.check(shows(texts("canvas_cells_inserted", { count: 404 })), `the notice reads "${notice()}"`);
      await verified(s, "after the insert");
      await s.shot("inserted");
      await undoTo(s, 1, before);
    });
    if (!opened) {
      for (const id of ["x-shift-table-col-delete", "x-shift-table-partial", "x-shift-table-all"]) h.skip(id, id, "", "skipped: step x-shift-table-col-insert failed");
      return;
    }

    await h.step("x-shift-table-col-delete", "Xóa ô sang trái trong bảng: bớt cột bảng", "Chọn C1:C202 (cột Product, không công thức nào nhắc tới), ⌘-, \"Dời ô sang trái\": bảng A1:E202, 5 cột. Hoàn tác. Chọn D1:D202 (Qty, cột tính toán nhắc tới), \"Dời ô sang trái\": cột bị xóa, cột tính toán thành #REF!.", async (s) => {
      const before = await fileBytes(abs);
      await selectFullHeight(2, 2);
      await wrote("delete C1:C202 shifting left", () => structure(false, "shift-left"));
      let xml = await tableXml();
      s.check(tableRef(xml) === "A1:E202" && columnNames(xml).join(",") === "Date,Region,Qty,Unit price,Amount", `the table is on ${tableRef(xml)}: ${columnNames(xml).join(", ")}`);
      await verified(s, "after the Product delete");
      await undoTo(s, 1, before);
      await selectFullHeight(3, 3);
      await wrote("delete D1:D202 shifting left", () => structure(false, "shift-left"));
      xml = await tableXml();
      s.check(tableRef(xml) === "A1:E202" && columnNames(xml).join(",") === "Date,Region,Product,Unit price,Amount", `the table is on ${tableRef(xml)}: ${columnNames(xml).join(", ")}`);
      const calc = await at("E2", 1, 4);
      s.check(!!calc && (calc.formula ?? "").includes("#REF!"), `the calculated column now reads ${calc?.formula} → ${calc?.text}`);
      await verified(s, "after the Qty delete");
      await s.shot("ref");
      await undoTo(s, 1, before);
    });

    await h.step("x-shift-table-partial", "Dời một phần chiều cao bảng: từ chối", "Chọn C2:C10, ⌘⇧=, \"Dời ô sang phải\": thông báo không thể dời một phần của bảng, file không đổi.", async (s) => {
      const before = await fileBytes(abs);
      grid().scrollTo?.(0, 0);
      await sleep(150);
      await dragCells(1, 2, 9, 2);
      await structure(true, "shift-right");
      await refused(s, before);
      await s.shot("partial");
    });

    await h.step("x-shift-table-all", "Xóa mọi cột của bảng: từ chối", "Chọn A1:F202, ⌘-, \"Dời ô sang trái\": thông báo không thể dời một phần của bảng, file không đổi.", async (s) => {
      const before = await fileBytes(abs);
      await selectFullHeight(0, 5);
      await structure(false, "shift-left");
      await refused(s, before);
    });
  },
};

export default scenario;
