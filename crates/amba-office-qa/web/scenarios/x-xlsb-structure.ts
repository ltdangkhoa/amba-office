/**
 * Structural edits on a binary `.xlsb` saved back as `.xlsb`, against the real app on
 * the synthetic `xlsb-sample` book (`Doanh thu`: B2:B4 numbers, C2:C4 a shared formula,
 * B5 = SUM($B$2:$B$4), D5 = 'Chi tiết'!$A$1+1, F5 = A5&"!"; `Chi tiết`: A1 = 7). The user
 * inserts a row above the SUM's range and deletes column A (the SUM follows, F5's reference
 * reads #REF!), merges two cells, adds a sheet and renames `Chi tiết` (the cross-sheet formula
 * follows the name). After every step the file is still an `.xlsb`; two independent readers see a
 * temporary copy the same way, and ⌘Z undoes every step, the last undo restoring the original
 * bytes. Last, on the synthetic `xlsb-pivot` book (the same sheets plus a pivot table on
 * `Chi tiết`!D3:E6 over `Doanh thu`!A1:B5), a row inserted above the pivot saves:
 * the pivot table part moves to D4:E7, its source stays, and ⌘Z restores the bytes.
 * Hide/show and tab colour are greyed out with their reason (the .xlsb save
 * would refuse them), and a line break typed into a cell grows its row, kept after reopening.
 */
import { invoke } from "@tauri-apps/api/core";
import { menuItem } from "../cellMenu";
import { byTestId, click, frames, press, typeInto, waitFor } from "../dom";
import { closeFile, fileBytes, projectWith, sameBytes, zipPart } from "../files";
import { cellPoint, clickCell, displayed, dragCells, engineFormat, grid, gridKey, pressControl, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { offReason, openXls, rowHeight, sheetTabs, tabMenuRow, typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Structure.xlsb";
const PIVOT = "desk/Pivot.xlsb";
const S1 = "Doanh thu";

const bar = () => viewerRoot().querySelector<HTMLElement>('[data-testid="sheet-tabbar"]')!;
const tabOf = (name: string) => Array.from(bar().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name) ?? null;
const inBar = (id: string) => bar().querySelector<HTMLElement>(`[data-testid="${id}"]`);

/** An .xlsb package: a zip holding `xl/workbook.bin`. */
function isXlsb(b: Uint8Array): boolean {
  if (b[0] !== 0x50 || b[1] !== 0x4b) return false;
  const name = new TextEncoder().encode("xl/workbook.bin");
  outer: for (let i = 0; i + name.length <= b.length; i++) {
    for (let j = 0; j < name.length; j++) if (b[i + j] !== name[j]) continue outer;
    return true;
  }
  return false;
}

/** Right-clicks a cell, runs the grid menu's `id` and confirms the "whole row/column?" dialog. */
async function cellMenu(row: number, col: number, id: string) {
  await clickCell(row, col);
  const pt = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: pt.x, clientY: pt.y, button: 2, buttons: 2 }));
  click(await menuItem(id));
  await frames(2);
  const ok = await waitFor(() => byTestId("canvas-structure-ok"), "the structure dialog", 3000).catch(() => null);
  if (ok) click(ok);
}

/** Step 6 as the report shows it; an app may name its own readers. */
const READERS = {
  short: "Hai bộ đọc độc lập đọc bản sao giống nhau",
  text: "Đọc bản sao tạm của file bằng calamine và bộ chuyển đổi của app: cả hai thấy Doanh thu!A6 = 1697.25, Doanh thu!C6 = 8 và Ghi chú!A1 = 7.",
};

export const xlsbStructure = ({ readers = READERS }: { readers?: typeof READERS } = {}): Scenario => ({
  ref: "x-xlsb-structure",
  title: "Binary .xlsb: insert a row, delete a column, merge, add and rename a sheet; formulas follow, saved as .xlsb; readers agree; ⌘Z restores the bytes; a row above a pivot table moves it",
  async run(h: Harness) {
    const p = await projectWith(h, "Xlsb structure QA", [["xlsb-sample", FILE], ["xlsb-pivot", PIVOT]]);
    const abs = p.abs(FILE);
    const shots: Uint8Array[] = [];
    const on = (sheet: string): SheetFile => ({ projectId: p.project.id, path: FILE, sheet });
    const cells = (sheet: string) => displayed(on(sheet), 0, 0, 8, 6);

    /** One write: the file changed, is still an .xlsb, and is kept for the undo checks. */
    async function wrote(s: StepContext, what: string, act: () => Promise<void>) {
      const prev = version();
      await act();
      await settle(prev, what);
      const now = await fileBytes(abs);
      s.check(isXlsb(now), `${what}: the file on disk is still an .xlsb`);
      s.check(!sameBytes(shots[shots.length - 1], now), `${what}: the file bytes changed`);
      shots.push(now);
    }

    await h.step("x-xlsb-structure-1", "Mở Structure.xlsb", "Bấm Structure.xlsb trong cây file: bảng canvas hiện 2 tab Doanh thu, Chi tiết; B5 = SUM($B$2:$B$4).", async (s) => {
      await openXls(FILE, S1);
      shots.push(await fileBytes(abs));
      s.check(isXlsb(shots[0]), "the file starts as an .xlsb");
      const t = await cells(S1);
      s.check(t.get("B5")?.formula === "SUM($B$2:$B$4)", `B5 = ${t.get("B5")?.formula}`);
      s.check(JSON.stringify(sheetTabs()) === JSON.stringify([S1, "Chi tiết"]), `tabs ${sheetTabs().join(" | ")}`);
    });

    await h.step("x-xlsb-structure-2", "Chèn dòng phía trên vùng SUM", "Chuột phải ô B3, Chèn dòng phía trên: SUM chuyển xuống B6 = SUM($B$2:$B$5), C5 = B5*2; file vẫn là .xlsb.", async (s) => {
      await wrote(s, "insert row", () => cellMenu(2, 1, "insert-rows-above"));
      const t = await cells(S1);
      s.check(t.get("B6")?.formula === "SUM($B$2:$B$5)", `B6 = ${t.get("B6")?.formula}`);
      s.check(t.get("C5")?.formula === "B5*2", `C5 = ${t.get("C5")?.formula}`);
    });

    await h.step("x-xlsb-structure-3", "Xoá cột A: tham chiếu tới A thành #REF!", "Chuột phải ô A2, Xoá cột: SUM thành A6 = SUM($A$2:$A$5); E6 (trước là F6 = A6&\"!\") thành #REF!&\"!\".", async (s) => {
      await wrote(s, "delete column", () => cellMenu(1, 0, "delete-cols"));
      const t = await cells(S1);
      s.check(t.get("A6")?.formula === "SUM($A$2:$A$5)", `A6 = ${t.get("A6")?.formula}`);
      s.check(t.get("E6")?.formula === '#REF!&"!"', `E6 = ${t.get("E6")?.formula}`);
    });

    await h.step("x-xlsb-structure-4", "Gộp ô A8:B8", "Chọn A8:B8, bấm Gộp ô trên thanh định dạng: hai ô gộp lại và file lưu lại dạng .xlsb.", async (s) => {
      await wrote(s, "merge", async () => {
        await dragCells(7, 0, 7, 1);
        await pressControl("merge");
      });
      s.check(!!(await engineFormat(on(S1), 7, 0)).merged, "A8 is merged");
    });

    await h.step("x-xlsb-structure-5", "Thêm sheet, đổi tên Chi tiết", "Bấm \"+\": thêm một sheet mới. Bấm đúp tab Chi tiết, gõ \"Ghi chú\" + Enter: C6 của Doanh thu thành 'Ghi chú'!$A$1+1.", async (s) => {
      const before = sheetTabs().length;
      await wrote(s, "add sheet", async () => click(inBar("sheet-add")!));
      s.check(sheetTabs().length === before + 1, `tabs ${sheetTabs().join(" | ")}`);
      await wrote(s, "rename", async () => {
        tabOf("Chi tiết")!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
        const input = (await waitFor(() => inBar("sheet-rename-input"), "the rename field", 4000)) as HTMLInputElement;
        typeInto(input, "Ghi chú");
        await frames(2);
        press("Enter", {}, input);
      });
      const c6 = (await cells(S1)).get("C6")?.formula;
      s.check(c6 === "'Ghi chú'!$A$1+1", `C6 = ${c6}`);
      await s.shot("sheets");
    });

    await h.step("x-xlsb-structure-6", readers.short, readers.text, async (s) => {
      const want: Record<string, string> = { [`${S1}!A6`]: "1697.25", [`${S1}!C6`]: "8", "Ghi chú!A1": "7" };
      const r = await invoke<{ calamine: Record<string, string>; converted?: Record<string, string> | null; convertedSkip?: string | null }>("qa_xlsb_readers", { path: abs, cells: Object.keys(want) });
      s.check(Object.entries(want).every(([c, v]) => r.calamine[c] === v), `calamine: ${JSON.stringify(r.calamine)}`);
      if (r.converted) s.check(Object.entries(want).every(([c, v]) => r.converted![c] === v), `converted copy: ${JSON.stringify(r.converted)}`);
      else s.check(false, `the converter did not run: ${r.convertedSkip}`);
    });

    await h.step("x-xlsb-structure-7", "⌘Z từng bước: file về đúng từng byte", "Bấm ⌘Z một lần cho mỗi thay đổi: sau mỗi lần file có đúng byte của trạng thái trước đó; lần cuối bằng file gốc, lại 2 tab Doanh thu, Chi tiết.", async (s) => {
      for (let i = shots.length - 1; i >= 1; i--) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `undo ${shots.length - i}`);
        s.check(sameBytes(shots[i - 1], await fileBytes(abs)), `after undo ${shots.length - i} the file equals the state ${i - 1}`);
      }
      s.check(sameBytes(shots[0], await fileBytes(abs)), "the file equals the original byte for byte");
      s.check(JSON.stringify(sheetTabs()) === JSON.stringify([S1, "Chi tiết"]), `tabs ${sheetTabs().join(" | ")}`);
      await s.shot("undone");
    });

    await h.step("x-xlsb-structure-8", "Chèn dòng phía trên bảng pivot", "Mở Pivot.xlsb, sang tab Chi tiết (pivot ở D3:E6, nguồn Doanh thu!A1:B5). Chuột phải ô A2, Chèn dòng phía trên: lưu được, file vẫn là .xlsb, chữ Ghi chú xuống A3, pivot dời xuống D4:E7, nguồn giữ nguyên; ⌘Z trả file về đúng từng byte.", async (s) => {
      const abs2 = p.abs(PIVOT);
      // BrtBeginSXLocation: area (r0, r1, c0, c1), first header row, first data row, first data column (0-based, 4 bytes each).
      const loc = (v: number[]) => String.fromCharCode(...v.flatMap((n) => [n, 0, 0, 0]));
      const table = () => zipPart(abs2, "xl/pivotTables/pivotTable1.bin").then((t) => t ?? "");
      const source = () => zipPart(abs2, "xl/pivotCache/pivotCacheDefinition1.bin");
      await openXls(PIVOT, S1);
      click(tabOf("Chi tiết")!);
      await frames(4);
      const original = await fileBytes(abs2);
      const src = await source();
      s.check((await table()).includes(loc([2, 5, 3, 4, 2, 3, 4])), "the pivot starts at D3:E6");
      const prev = version();
      await cellMenu(1, 0, "insert-rows-above");
      await settle(prev, "insert row above the pivot");
      const now = await fileBytes(abs2);
      s.check(isXlsb(now) && !sameBytes(original, now), "saved: the file changed and is still an .xlsb");
      const t = await displayed({ projectId: p.project.id, path: PIVOT, sheet: "Chi tiết" }, 0, 0, 4, 2);
      s.check(t.get("A3")?.text === "Ghi chú", `A3 = ${t.get("A3")?.text}`);
      s.check((await table()).includes(loc([3, 6, 3, 4, 3, 4, 4])), "the pivot moved to D4:E7 with its header and data rows");
      s.check((await source()) === src, "the pivot's source Doanh thu!A1:B5 is unchanged");
      await s.shot("pivot");
      const back = version();
      await gridKey("z", { meta: true });
      await settle(back, "undo the insert");
      s.check(sameBytes(original, await fileBytes(abs2)), "⌘Z restores the original bytes");
    });

    await h.step("x-xlsb-structure-9", "Ẩn sheet và màu thẻ bị tắt, có lý do", "Đóng Pivot.xlsb, quay lại Structure.xlsb. Chuột phải tab Doanh thu: \"Ẩn sheet\" và \"Màu thẻ\" mờ đi, rê chuột lên thấy \"File .xlsb không hỗ trợ ẩn hoặc hiện sheet…\" (và màu thẻ sheet); file không đổi byte.", async (s) => {
      await closeFile(PIVOT);
      await openXls(FILE, S1);
      const before = await fileBytes(abs);
      const hide = await tabMenuRow(tabOf(S1)!, "sheet-hide");
      s.check(hide.disabled && offReason("binary_off_hide", ".xlsb").has(hide.title), `hide: disabled ${hide.disabled}, tip "${hide.title}"`);
      const color = await tabMenuRow(tabOf(S1)!, "sheet-color");
      s.check(color.disabled && offReason("binary_off_color", ".xlsb").has(color.title), `colour: disabled ${color.disabled}, tip "${color.title}"`);
      s.check(sameBytes(before, await fileBytes(abs)), "the .xlsb is unchanged");
    });

    await h.step("x-xlsb-structure-10", "Xuống dòng trong ô: hàng cao lên và giữ sau khi mở lại", "Gõ \"Dòng 1\", xuống dòng, \"Dòng 2\" vào ô A9 của Doanh thu + Enter: hàng 9 cao lên, file vẫn là .xlsb. Đóng file rồi mở lại: hàng 9 vẫn cao như vậy và ô vẫn có 2 dòng.", async (s) => {
      const row = 8;
      const before = await rowHeight(p.project.id, FILE, S1, row);
      await typeCell(row, 0, "Dòng 1\nDòng 2");
      s.check(isXlsb(await fileBytes(abs)), "the file on disk is still an .xlsb");
      const grown = await rowHeight(p.project.id, FILE, S1, row);
      s.check(grown > before, `row 9 grew: ${before} → ${grown}`);
      await closeFile(FILE);
      await openXls(FILE, S1);
      const after = await rowHeight(p.project.id, FILE, S1, row);
      s.check(Math.abs(after - grown) < 0.5, `after reopening row 9 is ${after} (saved ${grown})`);
      const a9 = (await displayed(on(S1), row, 0, 1, 1)).get("A9")?.text;
      s.check(a9 === "Dòng 1\nDòng 2", `A9 = ${JSON.stringify(a9)}`);
      await s.shot("line-break");
    });
  },
});

export default xlsbStructure();
