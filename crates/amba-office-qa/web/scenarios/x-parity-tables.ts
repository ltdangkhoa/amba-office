/**
 * ⌘A through tables, calculated columns recalculated and #REF! after a
 * delete, and a border drag on the whole sheet setting the default row height / column width,
 * against the real app on the synthetic `parity9-xlsx` (`Tables`: `Sales` B2:D6 with E2:E10
 * touching it, `Totals` H2:I8 with a totals row, a plain block K2:L5; `Calc`: `CalcTbl` A1:C4,
 * Amount = `[@Qty]*[@[Unit price]]`) and `xls-structure` for the binary save of the default size.
 *
 * Every writing step undoes its own writes and compares the file's bytes with how it found them.
 */
import { SHEET_COLS, SHEET_ROWS } from "amba-office-render";
import { byTestId, click, drag, frames, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, clickColumnHeader, colEdgeX, displayed, fullSelection, grid, gridKey, headerY, rowHeaderPoint, sameRect, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import { isCompoundFile, rowHeight, typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Parity9.xlsx";
const XLS = "desk/Structure.xls";
const SHEET_ALL = { firstRow: 0, firstCol: 0, lastRow: SHEET_ROWS - 1, lastCol: SHEET_COLS - 1 };
const rect = (firstRow: number, firstCol: number, lastRow: number, lastCol: number) => ({ firstRow, firstCol, lastRow, lastCol });
const show = (r: { firstRow: number; firstCol: number; lastRow: number; lastCol: number }) => `${r.firstRow},${r.firstCol}→${r.lastRow},${r.lastCol}`;
const root = () => viewerRoot() as HTMLElement;
const notice = () => byTestId("canvas-notice", root())?.textContent?.trim() ?? "";
/** A binary refusal names the format (".xls", ".xlsx"); an "Undone" notice left from ⌘Z does not. */
const refused = () => /\.xls/i.test(notice());
const tabOf = (name: string) => Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;

const ABS = { xlsx: "", xls: "" };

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

/** Clicks the corner above row 1 (selects the sheet). */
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

/** ⌘A, then waits for the selection to differ from `from` (the region may load tiles first). */
async function cmdA(): Promise<{ firstRow: number; firstCol: number; lastRow: number; lastCol: number }> {
  const from = show(fullSelection());
  await gridKey("a", { meta: true });
  await waitFor(() => (show(fullSelection()) !== from ? true : null), "⌘A to select", 5000).catch(() => null);
  await frames(2);
  return fullSelection();
}

/** Clicks (row, col), then checks each ⌘A selects the next of `want`, the active cell kept. */
async function steps(s: StepContext, row: number, col: number, label: string, want: Array<{ firstRow: number; firstCol: number; lastRow: number; lastCol: number }>) {
  await toTop();
  await clickCell(row, col);
  for (const [i, w] of want.entries()) {
    const got = await cmdA();
    s.check(sameRect(got, w), `${label}: ⌘A #${i + 1} selects ${show(w)} (${show(got)})`);
  }
  const a = grid().active.value;
  s.check(a.row === row && a.col === col, `${label}: the active cell stays (row ${a.row + 1}, col ${a.col + 1})`);
}

async function sheetXml(abs: string, name: string): Promise<string> {
  const wb = (await zipPart(abs, "xl/workbook.xml")) ?? "";
  const rels = (await zipPart(abs, "xl/_rels/workbook.xml.rels")) ?? "";
  const rid = new RegExp(`<sheet [^>]*name="${name}"[^>]*r:id="([^"]+)"`).exec(wb)?.[1] ?? "";
  const target = new RegExp(`Id="${rid}"[^>]*Target="([^"]+)"|Target="([^"]+)"[^>]*Id="${rid}"`).exec(rels);
  const t = (target?.[1] ?? target?.[2] ?? "").replace(/^\/?xl\//, "");
  return (await zipPart(abs, `xl/${t}`)) ?? "";
}

/** The host's layout of a sheet, as it reads the file now. */
const sheetLayout = (projectId: string, filePath: string, sheetName: string) => host().layout({ projectId, path: filePath, sheet: sheetName });

const formatPr = (xml: string) => /<sheetFormatPr\b[^>]*>/.exec(xml)?.[0] ?? "";
const attr = (tag: string, name: string): number | null => {
  const v = new RegExp(`\\b${name}="([\\d.]+)"`).exec(tag)?.[1];
  return v === undefined ? null : Number(v);
};

/** Drags the bottom border of row `row`'s header by `dy` pixels. */
async function dragRowBorder(row: number, dy: number) {
  const g = grid();
  const z = g.zoom?.value ?? 1;
  const r = g.el.getBoundingClientRect();
  const x = rowHeaderPoint(row).x;
  const y = r.top + g.el.clientTop + (g.geometry.value!.rowY(row + 1, g.view.value) - 1) * z;
  await drag(g.el, x, y, x, y + dy, 4);
}

async function undoTo(s: StepContext, abs: string, before: Uint8Array) {
  const prev = version();
  await gridKey("z", { meta: true });
  await settle(prev, "⌘Z");
  await sleep(300);
  s.check(sameBytes(await fileBytes(abs), before), "one ⌘Z gives back the file byte for byte");
}

const scenario: Scenario = {
  ref: "x-parity-tables",
  title: "⌘A through tables, calculated columns and #REF!, the whole sheet's border drag setting the default size",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity 9 QA", [
      ["parity9-xlsx", FILE],
      ["xls-structure", XLS],
    ]);
    ABS.xlsx = p.abs(FILE);
    ABS.xls = p.abs(XLS);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Tables" };

    const opened = await h.step("p9-cmda-table-data", "⌘A trong dữ liệu bảng", "Bảng Sales trên B2:D6 (tiêu đề hàng 2). Bấm C4, ⌘A: chọn B3:D6 (dữ liệu), C4 vẫn hiện hành. ⌘A lần nữa: B2:D6. Lần ba: cả trang.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => (grid().sheet?.() === "Tables" ? version() : null), "the sheet layout", 20_000);
      await steps(s, 3, 2, "C4", [rect(2, 1, 5, 3), rect(1, 1, 5, 3), SHEET_ALL]);
    });
    if (!opened) {
      for (const id of ["p9-cmda-table-header", "p9-cmda-table-totals", "p9-cmda-two-tables", "p9-cmda-table-touching", "p9-cmda-outside", "p9-calc-column", "p9-calc-ref", "p9-default-row", "p9-default-col", "p9-default-binary"]) h.skip(id, id, "", "skipped: step p9-cmda-table-data failed");
      return;
    }

    await h.step("p9-cmda-table-header", "⌘A trên tiêu đề bảng", "Bấm ô tiêu đề C2 của bảng, ⌘A: chọn B2:D6. ⌘A lần nữa: cả trang.", async (s) => {
      await steps(s, 1, 2, "C2", [rect(1, 1, 5, 3), SHEET_ALL]);
    });

    await h.step("p9-cmda-table-totals", "⌘A với hàng tổng", "Bảng Totals trên H2:I8 (tổng ở hàng 8). Bấm I5, ⌘A: H3:I7 (chỉ dữ liệu). Lần nữa: H2:I8. Lần nữa: cả trang.", async (s) => {
      await steps(s, 4, 8, "I5", [rect(2, 7, 6, 8), rect(1, 7, 7, 8), SHEET_ALL]);
    });

    await h.step("p9-cmda-two-tables", "⌘A theo bảng được bấm", "⌘A trong Sales chọn dữ liệu của nó; rồi bấm một ô trong Totals, ⌘A: chọn dữ liệu của Totals.", async (s) => {
      await steps(s, 3, 2, "C4 (Sales)", [rect(2, 1, 5, 3)]);
      await steps(s, 3, 8, "I4 (Totals)", [rect(2, 7, 6, 8)]);
    });

    await h.step("p9-cmda-table-touching", "Bảng thắng vùng dữ liệu", "E2:E10 có giá trị sát bảng B2:D6. Bấm C4, ⌘A: chỉ B3:D6, không phải B2:E10.", async (s) => {
      await toTop();
      await clickCell(3, 2);
      const got = await cmdA();
      s.check(sameRect(got, rect(2, 1, 5, 3)), `B3:D6, not B2:E10 (${show(got)})`);
    });

    await h.step("p9-cmda-outside", "⌘A ngoài bảng như cũ", "Bấm K3 trong khối dữ liệu K2:L5 (không phải bảng), ⌘A: khối K2:L5, rồi cả trang.", async (s) => {
      await steps(s, 2, 10, "K3", [rect(1, 10, 4, 11), SHEET_ALL]);
    });

    let calcBefore: Uint8Array | null = null;
    await h.step("p9-calc-column", "Cột tính toán cập nhật", "Trang Calc, bảng CalcTbl (Qty, Unit price, Amount = [@Qty]*[@[Unit price]]). Đổi Qty ở A2 thành 7: Amount C2 thành 70 ngay.", async (s) => {
      await toSheet("Calc");
      calcBefore = await fileBytes(ABS.xlsx);
      const c: SheetFile = { ...f, sheet: "Calc" };
      await toTop();
      await typeCell(1, 0, "7");
      const amount = await waitFor(async () => {
        const t = (await displayed(c, 1, 2, 1, 1)).get("C2")?.text;
        return t === "70" ? t : null;
      }, "Amount to read 70", 6000).catch(() => (displayed(c, 1, 2, 1, 1).then((m) => m.get("C2")?.text ?? "")));
      s.check(amount === "70", `C2 = ${amount}`);
      const c3 = (await displayed(c, 2, 2, 1, 1)).get("C3")?.text;
      s.check(c3 === "20", `C3 = ${c3} (2 × 10)`);
      await s.shot("calc");
    });

    await h.step("p9-calc-ref", "#REF! sau khi xóa cột", "Bấm tiêu đề cột A (Qty) của CalcTbl, ⌘-: mọi ô Amount hiện #REF!. ⌘Z hai lần trả file về như trước bước trên.", async (s) => {
      const c: SheetFile = { ...f, sheet: "Calc" };
      await toTop();
      await clickColumnHeader(0);
      const prev = version();
      await gridKey("-", { meta: true });
      await settle(prev, "delete column A");
      const cells = await displayed(c, 1, 1, 3, 1);
      const shown = ["B2", "B3", "B4"].map((a) => cells.get(a)?.text ?? "");
      s.check(shown.every((t) => t === "#REF!"), `Amount shows ${shown.join(", ")}`);
      await s.shot("ref");
      for (let i = 0; i < 2; i++) {
        const v = version();
        await gridKey("z", { meta: true });
        await settle(v, "⌘Z");
      }
      await sleep(300);
      if (calcBefore) s.check(sameBytes(await fileBytes(ABS.xlsx), calcBefore), "two ⌘Z give back the file byte for byte");
      await toSheet("Tables");
    });

    await h.step("p9-default-row", "Kéo viền hàng khi chọn cả trang", "Bấm ô góc, kéo viền dưới hàng 3 cao thêm: chiều cao mặc định của trang tăng (sheetFormatPr), mọi hàng theo; một ⌘Z trả lại.", async (s) => {
      const before = await fileBytes(ABS.xlsx);
      const h0 = attr(formatPr(await sheetXml(ABS.xlsx, "Tables")), "defaultRowHeight") ?? 15;
      await toTop();
      await clickCorner();
      s.must(sameRect(fullSelection(), SHEET_ALL), `the corner selects the sheet (${show(fullSelection())})`);
      const prev = version();
      await dragRowBorder(2, 30);
      await settle(prev, "drag a row border on the whole sheet");
      const pr = formatPr(await sheetXml(ABS.xlsx, "Tables"));
      const h1 = attr(pr, "defaultRowHeight");
      s.check(h1 !== null && h1 > h0, `defaultRowHeight ${h0} → ${h1} (${pr})`);
      s.check(/customHeight="1"/.test(pr), "customHeight is set");
      await undoTo(s, ABS.xlsx, before);
    });

    await h.step("p9-default-col", "Kéo viền cột khi chọn cả trang", "Bấm ô góc, kéo viền phải cột C rộng ra: độ rộng mặc định của trang tăng (defaultColWidth); một ⌘Z trả lại.", async (s) => {
      const before = await fileBytes(ABS.xlsx);
      await toTop();
      await clickCorner();
      s.must(sameRect(fullSelection(), SHEET_ALL), `the corner selects the sheet (${show(fullSelection())})`);
      const prev = version();
      const x = colEdgeX(2);
      await drag(grid().el, x, headerY(), x + 60, headerY(), 4);
      await settle(prev, "drag a column border on the whole sheet");
      const pr = formatPr(await sheetXml(ABS.xlsx, "Tables"));
      const w = attr(pr, "defaultColWidth");
      s.check(w !== null && w > 9, `defaultColWidth is ${w} (${pr})`);
      await undoTo(s, ABS.xlsx, before);
    });

    await h.step("p9-default-binary", ".xls: lưu kích thước mặc định", "Trong file .xls, chọn cả trang và kéo viền hàng cao thêm: lưu ngay vào .xls, chiều cao hàng mặc định tăng khi đọc lại file, hàng trống xa cũng cao theo; một ⌘Z trả lại.", async (s) => {
      await openFromTree(XLS);
      await waitFor(() => (grid().el?.isConnected && grid().sheet?.() ? version() : null), "the .xls layout", 20_000);
      await sleep(500);
      const sheet = grid().sheet?.() ?? "";
      const before = await fileBytes(ABS.xls);
      const d0 = (await sheetLayout(p.project.id, XLS, sheet)).defaultRowHeight;
      const far0 = await rowHeight(p.project.id, XLS, sheet, 499);
      await toTop();
      await clickCorner();
      s.must(sameRect(fullSelection(), SHEET_ALL), `the corner selects the sheet (${show(fullSelection())})`);
      const prev = version();
      await dragRowBorder(1, 30);
      await settle(prev, "drag a row border on the whole .xls sheet");
      s.check(!refused(), `no refusal notice (${notice()})`);
      const saved = await fileBytes(ABS.xls);
      s.check(!sameBytes(saved, before), "the .xls was saved");
      s.check(isCompoundFile(saved), "the file on disk is still an .xls (compound file)");
      const d1 = (await sheetLayout(p.project.id, XLS, sheet)).defaultRowHeight;
      s.check(d1 > d0, `the saved .xls read again: default row height ${d0} → ${d1}`);
      const far1 = await rowHeight(p.project.id, XLS, sheet, 499);
      s.check(far1 > far0, `empty row 500 follows: ${far0} → ${far1}`);
      await s.shot("xls-default-row");
      await undoTo(s, ABS.xls, before);
    });
  },
};

export default scenario;
