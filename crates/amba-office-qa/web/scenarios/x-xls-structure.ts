/**
 * Structural edits on a legacy `.xls` saved back as `.xls`, against the real app on the
 * synthetic `xls-structure` book (`Tổng`: A1:A3 = 1, 2, 3, A4 = SUM(A1:A3), B1 = Data!A1*2;
 * `Data`: A1 7, A2 = Tổng!A4; `Biểu đồ`: a sheet with a chart). The user inserts and deletes a
 * row and a column (the SUM and the cross-sheet formula re-point), adds, renames, moves and
 * deletes a sheet (formulas follow the name, then read #REF!), and merges cells. Deleting the
 * sheet with the chart is refused with the notice and the file stays as it was. ⌘Z then undoes
 * every step, each undo restoring the bytes of the step before, the last the original.
 * Hide/show and tab colour are greyed out with their reason (the .xls save
 * would refuse them), and a line break typed into a cell grows its row, kept after reopening.
 */
import { menuItem } from "../cellMenu";
import { byTestId, click, frames, press, typeInto, waitFor } from "../dom";
import { closeFile, fileBytes, projectWith, sameBytes } from "../files";
import { cellPoint, clickCell, displayed, dragCells, engineFormat, grid, gridKey, pressControl, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { either, isCompoundFile, notice, offReason, openXls, rowHeight, sheetTabs, tabMenuRow, typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Structure.xls";

const bar = () => viewerRoot().querySelector<HTMLElement>('[data-testid="sheet-tabbar"]')!;
const tabOf = (name: string) => Array.from(bar().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name) ?? null;
const inBar = (id: string) => bar().querySelector<HTMLElement>(`[data-testid="${id}"]`);

/** Right-clicks a sheet tab and runs the menu item `id`. */
async function tabMenu(name: string, id: string) {
  const t = tabOf(name);
  if (!t) throw new Error(`no tab ${name}`);
  const r = t.getBoundingClientRect();
  t.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, button: 2, buttons: 2 }));
  click(await waitFor(() => document.querySelector<HTMLElement>(`[data-item-id="${id}"]`), `the menu item ${id}`, 5000));
  await frames(2);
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

const scenario: Scenario = {
  ref: "x-xls-structure",
  title: "Legacy .xls: insert/delete rows and columns, add/rename/move/delete sheets, merge; formulas follow, saved as .xls; ⌘Z restores the bytes",
  async run(h: Harness) {
    const p = await projectWith(h, "Xls structure QA", [["xls-structure", FILE]]);
    const abs = p.abs(FILE);
    const shots: Uint8Array[] = [];
    const on = (sheet: string): SheetFile => ({ projectId: p.project.id, path: FILE, sheet });
    const cells = (sheet: string) => displayed(on(sheet), 0, 0, 7, 4);

    /** One write: the file changed, is still an .xls, and is kept for the undo checks. */
    async function wrote(s: StepContext, what: string, act: () => Promise<void>) {
      const prev = version();
      await act();
      await settle(prev, what);
      const now = await fileBytes(abs);
      s.check(isCompoundFile(now), `${what}: the file on disk is still an .xls (compound file)`);
      s.check(!sameBytes(shots[shots.length - 1], now), `${what}: the file bytes changed`);
      shots.push(now);
    }

    await h.step("x-xls-structure-1", "Mở Structure.xls", "Bấm Structure.xls trong cây file: bảng canvas hiện 3 tab Tổng, Data, Biểu đồ; A4 = SUM(A1:A3) cho 6.", async (s) => {
      await openXls(FILE, "Tổng");
      shots.push(await fileBytes(abs));
      const t = await cells("Tổng");
      s.check(t.get("A4")?.formula === "SUM(A1:A3)" && t.get("A4")?.text === "6", `A4 = ${t.get("A4")?.formula} → ${t.get("A4")?.text}`);
      s.check(JSON.stringify(sheetTabs()) === JSON.stringify(["Tổng", "Data", "Biểu đồ"]), `tabs ${sheetTabs().join(" | ")}`);
    });

    await h.step("x-xls-structure-2", "Chèn dòng: SUM và công thức sheet khác đi theo", "Chuột phải ô B2, Chèn dòng phía trên: SUM chuyển xuống A5 = SUM(A1:A4), Data!A2 thành Tổng!A5; file vẫn là .xls.", async (s) => {
      await wrote(s, "insert row", () => cellMenu(1, 1, "insert-rows-above"));
      const t = await cells("Tổng");
      s.check(t.get("A5")?.formula === "SUM(A1:A4)", `A5 = ${t.get("A5")?.formula}`);
      s.check((await cells("Data")).get("A2")?.formula === "Tổng!A5", `Data!A2 = ${(await cells("Data")).get("A2")?.formula}`);
    });

    await h.step("x-xls-structure-3", "Xoá dòng vừa chèn", "Chuột phải ô B2, Xoá dòng: A4 lại là SUM(A1:A3) và Data!A2 là Tổng!A4.", async (s) => {
      await wrote(s, "delete row", () => cellMenu(1, 1, "delete-rows"));
      s.check((await cells("Tổng")).get("A4")?.formula === "SUM(A1:A3)", "A4 = SUM(A1:A3)");
      s.check((await cells("Data")).get("A2")?.formula === "Tổng!A4", "Data!A2 = Tổng!A4");
    });

    await h.step("x-xls-structure-4", "Chèn cột bên trái A, rồi xoá", "Chuột phải ô A1, Chèn cột bên trái: SUM thành B4 = SUM(B1:B3), Data!A2 = Tổng!B4. Rồi chuột phải ô A1, Xoá cột: về như cũ.", async (s) => {
      await wrote(s, "insert column", () => cellMenu(0, 0, "insert-cols-left"));
      s.check((await cells("Tổng")).get("B4")?.formula === "SUM(B1:B3)", `B4 = ${(await cells("Tổng")).get("B4")?.formula}`);
      s.check((await cells("Data")).get("A2")?.formula === "Tổng!B4", "Data!A2 = Tổng!B4");
      await wrote(s, "delete column", () => cellMenu(0, 0, "delete-cols"));
      s.check((await cells("Tổng")).get("A4")?.formula === "SUM(A1:A3)", "A4 = SUM(A1:A3) again");
    });

    await h.step("x-xls-structure-5", "Gộp ô A6:B6", "Chọn A6:B6, bấm Gộp ô trên thanh định dạng: hai ô gộp lại và file lưu lại dạng .xls.", async (s) => {
      await wrote(s, "merge", async () => {
        await dragCells(5, 0, 5, 1);
        await pressControl("merge");
      });
      s.check(!!(await engineFormat(on("Tổng"), 5, 0)).merged, "A6 is merged");
    });

    await h.step("x-xls-structure-6", "Thêm sheet, đổi tên Data, di chuyển", "Bấm \"+\": thêm một sheet mới. Bấm đúp tab Data, gõ \"Dữ liệu\" + Enter: B1 của Tổng thành 'Dữ liệu'!A1*2. Chuột phải tab Dữ liệu, Di chuyển sang trái.", async (s) => {
      const before = sheetTabs().length;
      await wrote(s, "add sheet", async () => click(inBar("sheet-add")!));
      s.check(sheetTabs().length === before + 1, `tabs ${sheetTabs().join(" | ")}`);
      await wrote(s, "rename", async () => {
        tabOf("Data")!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
        const input = (await waitFor(() => inBar("sheet-rename-input"), "the rename field", 4000)) as HTMLInputElement;
        typeInto(input, "Dữ liệu");
        await frames(2);
        press("Enter", {}, input);
      });
      s.check((await cells("Tổng")).get("B1")?.formula === "'Dữ liệu'!A1*2", `B1 = ${(await cells("Tổng")).get("B1")?.formula}`);
      const at = sheetTabs().indexOf("Dữ liệu");
      await wrote(s, "move", () => tabMenu("Dữ liệu", "sheet-move-left"));
      s.check(sheetTabs().indexOf("Dữ liệu") === at - 1, `tabs ${sheetTabs().join(" | ")}`);
      await s.shot("sheets");
    });

    await h.step("x-xls-structure-7", "Xoá sheet có biểu đồ bị từ chối", "Chuột phải tab Biểu đồ, Xoá…, bấm Xoá: hiện dòng báo chưa lưu được vào .xls kèm \"Lưu bản sao .xlsx\"; file không đổi byte.", async (s) => {
      const before = await fileBytes(abs);
      await tabMenu("Biểu đồ", "sheet-delete");
      click(await waitFor(() => inBar("sheet-delete-ok"), "the delete confirm", 6000));
      const n = await waitFor(() => (either("canvas_xls_refused").has(notice()?.firstChild?.textContent?.trim() ?? "") ? notice() : null), "the refusal notice", 8000).catch(() => null);
      s.check(!!n, "the refusal notice is shown");
      s.check(sameBytes(before, await fileBytes(abs)), "the .xls is unchanged");
      s.check(sheetTabs().includes("Biểu đồ"), "the chart sheet is still there");
      await s.shot("refused");
    });

    await h.step("x-xls-structure-8", "Xoá sheet Dữ liệu: công thức thành #REF!", "Chuột phải tab Dữ liệu, Xoá…, bấm Xoá: tab biến mất, B1 của Tổng thành #REF!*2.", async (s) => {
      await wrote(s, "delete sheet", async () => {
        await tabMenu("Dữ liệu", "sheet-delete");
        click(await waitFor(() => inBar("sheet-delete-ok"), "the delete confirm", 6000));
      });
      s.check(!sheetTabs().includes("Dữ liệu"), `tabs ${sheetTabs().join(" | ")}`);
      s.check((await cells("Tổng")).get("B1")?.formula === "#REF!*2", `B1 = ${(await cells("Tổng")).get("B1")?.formula}`);
    });

    await h.step("x-xls-structure-9", "⌘Z từng bước: file về đúng từng byte", "Bấm ⌘Z một lần cho mỗi thay đổi: sau mỗi lần file có đúng byte của trạng thái trước đó; lần cuối bằng file gốc.", async (s) => {
      for (let i = shots.length - 1; i >= 1; i--) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `undo ${shots.length - i}`);
        s.check(sameBytes(shots[i - 1], await fileBytes(abs)), `after undo ${shots.length - i} the file equals the state ${i - 1}`);
      }
      s.check(sameBytes(shots[0], await fileBytes(abs)), "the file equals the original byte for byte");
      s.check(JSON.stringify(sheetTabs()) === JSON.stringify(["Tổng", "Data", "Biểu đồ"]), `tabs ${sheetTabs().join(" | ")}`);
      await s.shot("undone");
    });

    await h.step("x-xls-structure-10", "Di chuyển hoặc nhân đôi sheet biểu đồ bị từ chối", "Chuột phải tab Biểu đồ, Di chuyển sang trái rồi Nhân đôi: mỗi lần hiện dòng báo chưa lưu được vào .xls kèm nút \"Lưu bản sao .xlsx\"; file không đổi byte.", async (s) => {
      const before = await fileBytes(abs);
      for (const item of ["sheet-move-left", "sheet-duplicate"]) {
        await waitFor(() => (notice() ? null : true), "the previous notice to clear", 12_000);
        await tabMenu("Biểu đồ", item);
        const n = await waitFor(() => (either("canvas_xls_refused").has(notice()?.firstChild?.textContent?.trim() ?? "") ? notice() : null), `the refusal notice for ${item}`, 8000).catch(() => null);
        s.check(!!n, `${item}: the refusal notice is shown`);
        s.check(!!n?.querySelector("[data-testid='canvas-xls-save-copy']"), `${item}: the "Lưu bản sao .xlsx" button is shown`);
      }
      s.check(sameBytes(before, await fileBytes(abs)), "the .xls is unchanged");
      s.check(JSON.stringify(sheetTabs()) === JSON.stringify(["Tổng", "Data", "Biểu đồ"]), `tabs ${sheetTabs().join(" | ")}`);
    });

    await h.step("x-xls-structure-11", "Ẩn sheet và màu thẻ bị tắt, có lý do", "Chuột phải tab Tổng: \"Ẩn sheet\" và \"Màu thẻ\" mờ đi, rê chuột lên thấy \"File .xls không hỗ trợ ẩn hoặc hiện sheet…\" (và màu thẻ sheet); file không đổi byte.", async (s) => {
      const before = await fileBytes(abs);
      const hide = await tabMenuRow(tabOf("Tổng")!, "sheet-hide");
      s.check(hide.disabled && offReason("binary_off_hide", ".xls").has(hide.title), `hide: disabled ${hide.disabled}, tip "${hide.title}"`);
      const color = await tabMenuRow(tabOf("Tổng")!, "sheet-color");
      s.check(color.disabled && offReason("binary_off_color", ".xls").has(color.title), `colour: disabled ${color.disabled}, tip "${color.title}"`);
      const rename = await tabMenuRow(tabOf("Tổng")!, "sheet-rename");
      s.check(!rename.disabled && !rename.title, "rename stays on, with no tip");
      s.check(sameBytes(before, await fileBytes(abs)), "the .xls is unchanged");
    });

    await h.step("x-xls-structure-12", "Xuống dòng trong ô: hàng cao lên và giữ sau khi mở lại", "Gõ \"Dòng 1\", xuống dòng, \"Dòng 2\" vào ô A9 của Tổng + Enter: hàng 9 cao lên, file vẫn là .xls. Đóng file rồi mở lại: hàng 9 vẫn cao như vậy và ô vẫn có 2 dòng.", async (s) => {
      const row = 8;
      const before = await rowHeight(p.project.id, FILE, "Tổng", row);
      await typeCell(row, 0, "Dòng 1\nDòng 2");
      s.check(isCompoundFile(await fileBytes(abs)), "the file on disk is still an .xls (compound file)");
      const grown = await rowHeight(p.project.id, FILE, "Tổng", row);
      s.check(grown > before, `row 9 grew: ${before} → ${grown}`);
      await closeFile(FILE);
      await openXls(FILE, "Tổng");
      const after = await rowHeight(p.project.id, FILE, "Tổng", row);
      s.check(Math.abs(after - grown) < 0.5, `after reopening row 9 is ${after} (saved ${grown})`);
      const a9 = (await displayed(on("Tổng"), row, 0, 1, 1)).get("A9")?.text;
      s.check(a9 === "Dòng 1\nDòng 2", `A9 = ${JSON.stringify(a9)}`);
      await s.shot("line-break");
    });
  },
};

export default scenario;
