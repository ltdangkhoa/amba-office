/**
 * A legacy `.xls` is edited in the canvas grid and saved back as `.xls`, against the real
 * app on the synthetic `xls-formulas` book (sheets `Tổng` and `Data`: A1:A3 = 1, 2, 3, the shared
 * formula B1:B3 = A*2, C1 = Data!A2+1). The user edits a value (its dependent B1 must show the
 * fresh result), a formula, bold, the "#,##0 ₫" number format, a column width and freeze panes.
 * After every step the file on disk is still a compound file and our reader sees the change;
 * ⌘Z then undoes the steps one by one and each undo restores the bytes of the step before, the
 * last one the original file byte for byte.
 *
 * On `bin-xls-noted` (a PNG on B2:D5 and a note on B2) a row inserted above B2 moves the
 * picture and the note down one row; on `bin-xls-interleaved` (a drawing between the cells of
 * A1 and A41) typing a value saves.
 *
 * On `bin-xls-chart` (A1:A3, a page break before row 3, a chart on A1:A3) a row inserted
 * above A1 moves the break and the chart's series range down one row.
 *
 * On `bin-xls-ranges` (A1:A4 under an autofilter on A1:B4, a list validation on B2:B4, a
 * conditional format on A2:A4) a row inserted above A3 grows all three by one row.
 *
 * On `bin-xls-scales` (a colour scale on A1:A5 and a data bar on B1:B5, each up to the
 * last cell) a row inserted above A3 grows both to row 6 and their maximum follows A5/B5.
 *
 * On `bin-xls-pivot` (a pivot table `Doanh thu` on Pivot!B4:C7) a row inserted above it
 * moves its SxView and its cells down one row, the reopened file still lists the pivot at
 * B5:C8, and a row inserted inside it is refused and leaves the file unchanged.
 */
import { invoke } from "@tauri-apps/api/core";
import { fileBytes, projectWith, sameBytes } from "../files";
import { menuItem } from "../cellMenu";
import { byTestId, click, drag, frames, waitFor } from "../dom";
import { cellPoint, clickCell, colEdgeX, displayed, engineFormat, grid, gridKey, headerY, pressControl, settle, version, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import { either, isCompoundFile, notice, openXls, typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Formulas.xls";
const NOTED = "desk/Ghi chu.xls";
const INTERLEAVED = "desk/Xen ke.xls";
const CHART = "desk/Bieu do.xls";
const RANGES = "desk/Loc.xls";
const SCALES = "desk/Thang mau.xls";
const PIVOT = "desk/Pivot.xls";

const has = (b: Uint8Array, want: number[]) => b.some((_, i) => want.every((x, k) => b[i + k] === x));
/** The chart's series range `'Biểu đồ'!$A$<r0+1>:$A$<r1+1>` (ptgArea3d through entry 0). */
const seriesOn = (b: Uint8Array, r0: number, r1: number) => has(b, [0x3b, 0, 0, r0, 0, r1, 0, 0, 0, 0, 0]);
/** A one-rectangle `SqRefU` over rows `r0..=r1` (0-based) of column `col`. */
const sqrefOn = (b: Uint8Array, r0: number, r1: number, col: number) => has(b, [1, 0, r0, 0, r1, 0, col, 0, col, 0]);
/** The `_FilterDatabase` range `$A$1:$B$<r1+1>` (ptgArea3d through entry 0). */
const filterTo = (b: Uint8Array, r1: number) => has(b, [0x3b, 0, 0, 0, 0, r1, 0, 0, 0, 1, 0]);
/** A threshold (CFVO) whose formula is the absolute cell (`row`, `col`), 0-based. */
const maxAt = (b: Uint8Array, row: number, col: number) => has(b, [7, 5, 0, 0x24, row, 0, col, 0]);
/** The pivot's SxView record (76 bytes) on rows `r0..=r1` (0-based), columns B:C. */
const pivotOn = (b: Uint8Array, r0: number, r1: number) => has(b, [0xb0, 0, 76, 0, r0, 0, r1, 0, 1, 0, 2, 0]);
/** A HORIZONTALPAGEBREAKS record with one break before 0-based `row`. */
const breakAt = (b: Uint8Array, row: number) => has(b, [0x1b, 0, 8, 0, 1, 0, row, 0, 0, 0, 255, 0]);

/** A NOTE record (19 bytes: row, column, flags, object id, an author of four letters) on `row`, column B. */
const noteOn = (b: Uint8Array, row: number) => {
  const want = [0x1c, 0, 19, 0, row, 0, 1, 0];
  return b.some((_, i) => want.every((x, k) => b[i + k] === x));
};

const scenario: Scenario = {
  ref: "x-xls-edit-save",
  title: "Legacy .xls: edit values, formulas, formats, widths and freeze panes, saved as .xls; ⌘Z restores the bytes",
  async run(h: Harness) {
    const p = await projectWith(h, "Xls edit QA", [
      ["xls-formulas", FILE],
      ["bin-xls-noted", NOTED, ["x-xls-edit-10"]],
      ["bin-xls-interleaved", INTERLEAVED, ["x-xls-edit-11"]],
      ["bin-xls-chart", CHART, ["x-xls-edit-12"]],
      ["bin-xls-ranges", RANGES, ["x-xls-edit-13"]],
      ["bin-xls-scales", SCALES, ["x-xls-edit-14"]],
      ["bin-xls-pivot", PIVOT, ["x-xls-edit-15", "x-xls-edit-16"]],
    ]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Tổng" };
    const shots: Uint8Array[] = [];
    const shown = (rows = 3, cols = 3) => displayed(f, 0, 0, rows, cols);
    const colWidth = (col: number) => {
      const geo = grid().geometry.value!;
      return geo.colX(col + 1, grid().view.value) - geo.colX(col, grid().view.value);
    };
    let widthBefore = 0;

    /** The file after a step: still a compound file, and different from the step before. */
    async function saved(s: StepContext) {
      const now = await fileBytes(abs);
      s.check(isCompoundFile(now), "the file on disk is still an .xls (compound file)");
      s.check(!sameBytes(shots[shots.length - 1], now), "the file bytes changed");
      shots.push(now);
    }
    const menuOn = async (row: number, col: number, id: string) => {
      await clickCell(row, col);
      const pt = cellPoint(row, col);
      grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: pt.x, clientY: pt.y, button: 2, buttons: 2 }));
      click(await menuItem(id));
      await frames(2);
    };

    await h.step("x-xls-edit-1", "Mở Formulas.xls để sửa", "Bấm Formulas.xls trong cây file: bảng canvas hiện với dải \"Excel 97–2003 (.xls)\"; Host đọc B1 = A1*2 với giá trị 2.", async (s) => {
      await openXls(FILE, "Tổng");
      shots.push(await fileBytes(abs));
      s.check(isCompoundFile(shots[0]), "the file starts as an .xls (compound file)");
      s.check((await shown()).get("B1")?.text === "2", "B1 reads 2");
    });

    await h.step("x-xls-edit-2", "Sửa một giá trị: ô phụ thuộc có kết quả mới", "Gõ 5 vào ô A1: A1 hiện 5, B1 (= A1*2) hiện 10 và file vẫn là .xls.", async (s) => {
      await typeCell(0, 0, "5");
      const t = await shown();
      s.check(t.get("A1")?.text === "5", `A1 reads ${t.get("A1")?.text}`);
      s.check(t.get("B1")?.text === "10" && t.get("B1")?.formula === "A1*2", `B1 = ${t.get("B1")?.formula} → ${t.get("B1")?.text}`);
      await saved(s);
    });

    await h.step("x-xls-edit-3", "Sửa một công thức", "Gõ =A1+1 vào ô A2: A2 hiện 6 và B2 (= A2*2) hiện 12.", async (s) => {
      await typeCell(1, 0, "=A1+1");
      const t = await shown();
      s.check(t.get("A2")?.formula === "A1+1" && t.get("A2")?.text === "6", `A2 = ${t.get("A2")?.formula} → ${t.get("A2")?.text}`);
      s.check(t.get("B2")?.text === "12", `B2 reads ${t.get("B2")?.text}`);
      await saved(s);
    });

    await h.step("x-xls-edit-4", "In đậm một ô", "Chọn ô A3 và bấm nút In đậm trên thanh định dạng: Host đọc A3 là chữ đậm, A1 thì không.", async (s) => {
      await clickCell(2, 0);
      const prev = version();
      await pressControl("bold");
      await settle(prev, "bold");
      s.check((await engineFormat(f, 2, 0)).bold, "A3 is bold");
      s.check(!(await engineFormat(f, 0, 0)).bold, "A1 is not bold");
      await saved(s);
    });

    await h.step("x-xls-edit-5", "Định dạng số mới #,##0 ₫", "Chuột phải ô B3, chọn Định dạng ▸ Định dạng số ▸ Tiền tệ (₫): Host đọc định dạng số của B3 có ký hiệu ₫.", async (s) => {
      const prev = version();
      await clickCell(2, 1);
      const at = cellPoint(2, 1);
      grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: at.x, clientY: at.y, button: 2, buttons: 2 }));
      click(await menuItem("format-menu"));
      click(await menuItem("number-menu"));
      click(await menuItem("fmt-currency-vnd"));
      await frames(2);
      await settle(prev, "the number format");
      const fmt = await engineFormat(f, 2, 1);
      s.check(/₫/.test(fmt.numFormat), `B3 number format ${fmt.numFormat}`);
      await saved(s);
    });

    await h.step("x-xls-edit-6", "Đổi độ rộng cột", "Kéo mép phải cột C sang phải 60 px: cột C rộng hơn và file lưu lại.", async (s) => {
      grid().scrollTo?.(0, 0);
      await frames(2);
      widthBefore = colWidth(2);
      const prev = version();
      const x = colEdgeX(2);
      await drag(grid().el, x, headerY(), x + 60, headerY(), 4);
      await settle(prev, "the column width");
      s.check(colWidth(2) > widthBefore + 30, `column C is ${Math.round(colWidth(2))} px wide (was ${Math.round(widthBefore)})`);
      await saved(s);
    });

    await h.step("x-xls-edit-7", "Cố định dòng và cột", "Chuột phải ô B2, chọn Cố định ▸ Cố định đến ô này: lưới giữ dòng 1 và cột A cố định và file lưu lại.", async (s) => {
      const prev = version();
      await menuOn(1, 1, "freeze-at");
      await settle(prev, "the freeze");
      const geo = grid().geometry.value!;
      s.check(geo.frozenRows === 1 && geo.frozenCols === 1, `frozen ${geo.frozenRows} row(s) × ${geo.frozenCols} column(s)`);
      await saved(s);
      await s.shot("edited");
    });

    await h.step("x-xls-edit-8", "Đọc lại file đã lưu trên đĩa", "Host đọc lại file đã lưu trên đĩa: đủ các thay đổi (A1 = 5, A2 = A1+1, A3 đậm, B3 có ₫, cột C có độ rộng riêng, cố định 1×1) và công thức dùng chung B1:B3 vẫn còn.", async (s) => {
      const t = await shown();
      s.check(t.get("A1")?.text === "5" && t.get("A2")?.formula === "A1+1", `A1 = ${t.get("A1")?.text}, A2 = ${t.get("A2")?.formula}`);
      s.check([1, 2, 3].every((r) => t.get(`B${r}`)?.formula === `A${r}*2`), "B1:B3 still hold A*2");
      s.check(t.get("B1")?.text === "10" && t.get("B2")?.text === "12" && /^6(\s|\u00a0)?₫?$/.test(t.get("B3")?.text ?? ""), `B1:B3 read ${[1, 2, 3].map((r) => t.get(`B${r}`)?.text).join(", ")}`);
      s.check(t.get("C1")?.formula === "Data!A2+1" && t.get("C1")?.text === "21", `C1 = ${t.get("C1")?.formula} → ${t.get("C1")?.text}`);
      s.check((await engineFormat(f, 2, 0)).bold && /₫/.test((await engineFormat(f, 2, 1)).numFormat), "A3 is bold and B3 keeps ₫");
      const layout = await host().layout({ projectId: f.projectId, path: FILE, sheet: f.sheet });
      s.check(layout.cols.some((c) => c.first <= 2 && c.last >= 2), "column C has its own width");
      s.check(layout.frozen?.rows === 1 && layout.frozen?.cols === 1, `frozen ${layout.frozen?.rows} × ${layout.frozen?.cols}`);
    });

    await h.step("x-xls-edit-9", "⌘Z từng bước: file về đúng từng byte", "Bấm ⌘Z sáu lần (cố định, độ rộng, định dạng số, đậm, công thức, giá trị): sau mỗi lần file có đúng byte của trạng thái trước đó; lần cuối bằng file gốc.", async (s) => {
      // Six edits: shots[0] is the original, shots[6] the last state.
      for (let i = shots.length - 1; i >= 1; i--) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `undo ${shots.length - i}`);
        s.check(sameBytes(shots[i - 1], await fileBytes(abs)), `after undo ${shots.length - i} the file equals the state ${i - 1}`);
      }
      s.check(sameBytes(shots[0], await fileBytes(abs)), "the file equals the original byte for byte");
      const t = await shown();
      s.check(t.get("A1")?.text === "1" && t.get("B1")?.text === "2", `A1 reads ${t.get("A1")?.text}, B1 ${t.get("B1")?.text}`);
      await s.shot("undone");
    });

    const pngRow = async () => {
      const r = await host().charts({ projectId: p.project.id, path: NOTED, sheet: "Hình" }, "en");
      return r.charts.find((c) => c.native)?.from.row;
    };

    await h.step("x-xls-edit-10", "Chèn dòng trên ô có ghi chú và ảnh: cả hai đi theo", "Mở \"Ghi chu.xls\", chuột phải ô A2 (bên trái ảnh), Chèn dòng phía trên: ảnh PNG chuyển từ dòng 2 xuống dòng 3, ghi chú của B2 chuyển sang B3 và file vẫn là .xls.", async (s) => {
      await openXls(NOTED, "Hình");
      const before = await fileBytes(p.abs(NOTED));
      s.check((await pngRow()) === 1 && noteOn(before, 1), "the PNG and the note start on row 2");
      const prev = version();
      // A2, as the picture covers B2 and has a menu of its own.
      await menuOn(1, 0, "insert-rows-above");
      const ok = await waitFor(() => byTestId("canvas-structure-ok"), "the structure dialog", 3000).catch(() => null);
      if (ok) click(ok);
      await settle(prev, "insert row");
      const now = await fileBytes(p.abs(NOTED));
      s.check(isCompoundFile(now) && !sameBytes(before, now), "the file is still an .xls and changed");
      s.check((await pngRow()) === 2, `the PNG starts on row ${((await pngRow()) ?? -1) + 1}`);
      s.check(noteOn(now, 2) && !noteOn(now, 1), "the note moved to B3");
      await s.shot("noted-inserted");
    });

    await h.step("x-xls-edit-11", "Gõ vào file có hình vẽ xen giữa các ô", "Mở \"Xen ke.xls\" (có hình vẽ nằm giữa ô A1 và A41), gõ 7 vào ô B2: B2 hiện 7, A1 vẫn là 1 và file vẫn là .xls.", async (s) => {
      await openXls(INTERLEAVED, "Sổ");
      const before = await fileBytes(p.abs(INTERLEAVED));
      await typeCell(1, 1, "7");
      const g: SheetFile = { projectId: p.project.id, path: INTERLEAVED, sheet: "Sổ" };
      const t = await displayed(g, 0, 0, 2, 2);
      s.check(t.get("B2")?.text === "7" && t.get("A1")?.text === "1", `B2 reads ${t.get("B2")?.text}, A1 ${t.get("A1")?.text}`);
      const now = await fileBytes(p.abs(INTERLEAVED));
      s.check(isCompoundFile(now) && !sameBytes(before, now), "the file is still an .xls and changed");
    });

    await h.step("x-xls-edit-12", "Chèn dòng trên bảng có biểu đồ và ngắt trang: cả hai đi theo", "Mở \"Bieu do.xls\", chuột phải ô A1, Chèn dòng phía trên: biểu đồ đọc A2:A4 thay vì A1:A3, ngắt trang chuyển từ trước dòng 3 xuống trước dòng 4 và file vẫn là .xls.", async (s) => {
      await openXls(CHART, "Biểu đồ");
      const before = await fileBytes(p.abs(CHART));
      s.check(seriesOn(before, 0, 2) && breakAt(before, 2), "the chart reads A1:A3 and the break is before row 3");
      const prev = version();
      await menuOn(0, 0, "insert-rows-above");
      const ok = await waitFor(() => byTestId("canvas-structure-ok"), "the structure dialog", 3000).catch(() => null);
      if (ok) click(ok);
      await settle(prev, "insert row");
      const now = await fileBytes(p.abs(CHART));
      s.check(isCompoundFile(now) && !sameBytes(before, now), "the file is still an .xls and changed");
      s.check(seriesOn(now, 1, 3) && !seriesOn(now, 0, 2), "the chart now reads A2:A4");
      s.check(breakAt(now, 3) && !breakAt(now, 2), "the page break moved before row 4");
      const g: SheetFile = { projectId: p.project.id, path: CHART, sheet: "Biểu đồ" };
      const t = await displayed(g, 0, 0, 4, 1);
      s.check(t.get("A2")?.text === "1" && t.get("A4")?.text === "3", `A2 reads ${t.get("A2")?.text}, A4 ${t.get("A4")?.text}`);
      await s.shot("chart-inserted");
    });

    await h.step("x-xls-edit-13", "Chèn dòng trong bảng có bộ lọc, kiểm tra dữ liệu và định dạng có điều kiện", "Mở \"Loc.xls\", chuột phải ô A3, Chèn dòng phía trên: danh sách chọn phủ B2:B5, định dạng có điều kiện phủ A2:A5, bộ lọc phủ A1:B5 và file vẫn là .xls.", async (s) => {
      await openXls(RANGES, "Lọc");
      const before = await fileBytes(p.abs(RANGES));
      s.check(sqrefOn(before, 1, 3, 1) && sqrefOn(before, 1, 3, 0) && filterTo(before, 3), "the validation, the format and the filter start on rows 2–4");
      const prev = version();
      await menuOn(2, 0, "insert-rows-above");
      const ok = await waitFor(() => byTestId("canvas-structure-ok"), "the structure dialog", 3000).catch(() => null);
      if (ok) click(ok);
      await settle(prev, "insert row");
      const now = await fileBytes(p.abs(RANGES));
      s.check(isCompoundFile(now) && !sameBytes(before, now), "the file is still an .xls and changed");
      s.check(sqrefOn(now, 1, 4, 1) && !sqrefOn(now, 1, 3, 1), "the validation now covers B2:B5");
      s.check(sqrefOn(now, 1, 4, 0) && !sqrefOn(now, 1, 3, 0), "the conditional format now covers A2:A5");
      s.check(filterTo(now, 4) && !filterTo(now, 3), "the filter now covers A1:B5");
      const g: SheetFile = { projectId: p.project.id, path: RANGES, sheet: "Lọc" };
      const t = await displayed(g, 0, 0, 5, 1);
      s.check(t.get("A2")?.text === "1" && t.get("A4")?.text === "2" && t.get("A5")?.text === "3", `A2 reads ${t.get("A2")?.text}, A4 ${t.get("A4")?.text}, A5 ${t.get("A5")?.text}`);
      await s.shot("ranges-inserted");
    });

    await h.step("x-xls-edit-14", "Chèn dòng trong bảng có thang màu và thanh dữ liệu", "Mở \"Thang mau.xls\", chuột phải ô A3, Chèn dòng phía trên: thang màu phủ A1:A6, thanh dữ liệu phủ B1:B6, giá trị lớn nhất của cả hai vẫn là ô cuối (A6, B6) và file vẫn là .xls.", async (s) => {
      await openXls(SCALES, "Thang");
      const before = await fileBytes(p.abs(SCALES));
      s.check(sqrefOn(before, 0, 4, 0) && sqrefOn(before, 0, 4, 1), "the colour scale and the data bar start on rows 1–5");
      const prev = version();
      await menuOn(2, 0, "insert-rows-above");
      const ok = await waitFor(() => byTestId("canvas-structure-ok"), "the structure dialog", 3000).catch(() => null);
      if (ok) click(ok);
      await settle(prev, "insert row");
      const now = await fileBytes(p.abs(SCALES));
      s.check(isCompoundFile(now) && !sameBytes(before, now), "the file is still an .xls and changed");
      s.check(sqrefOn(now, 0, 5, 0) && !sqrefOn(now, 0, 4, 0), "the colour scale now covers A1:A6");
      s.check(sqrefOn(now, 0, 5, 1) && !sqrefOn(now, 0, 4, 1), "the data bar now covers B1:B6");
      s.check(maxAt(now, 5, 0) && maxAt(now, 5, 1) && !maxAt(now, 4, 0), "both maximums follow the last cell to row 6");
      const g: SheetFile = { projectId: p.project.id, path: SCALES, sheet: "Thang" };
      const t = await displayed(g, 0, 0, 6, 1);
      s.check(t.get("A2")?.text === "2" && t.get("A4")?.text === "3" && t.get("A6")?.text === "5", `A2 reads ${t.get("A2")?.text}, A4 ${t.get("A4")?.text}, A6 ${t.get("A6")?.text}`);
      await s.shot("scales-inserted");
    });

    await h.step("x-xls-edit-15", "Chèn dòng phía trên bảng tổng hợp (pivot): bảng đi theo", "Mở \"Pivot.xls\", chuột phải ô A2, Chèn dòng phía trên: bảng tổng hợp Doanh thu chuyển từ B4:C7 xuống B5:C8 cùng các ô của nó, mở lại file vẫn thấy bảng ở B5:C8 và file vẫn là .xls.", async (s) => {
      await openXls(PIVOT, "Pivot");
      const before = await fileBytes(p.abs(PIVOT));
      s.check(pivotOn(before, 3, 6), "the pivot starts on B4:C7");
      const prev = version();
      await menuOn(1, 0, "insert-rows-above");
      const ok = await waitFor(() => byTestId("canvas-structure-ok"), "the structure dialog", 3000).catch(() => null);
      if (ok) click(ok);
      await settle(prev, "insert row");
      const now = await fileBytes(p.abs(PIVOT));
      s.check(isCompoundFile(now) && !sameBytes(before, now), "the file is still an .xls and changed");
      s.check(pivotOn(now, 4, 7) && !pivotOn(now, 3, 6), "the pivot now covers B5:C8");
      const g: SheetFile = { projectId: p.project.id, path: PIVOT, sheet: "Pivot" };
      const t = await displayed(g, 0, 0, 8, 3);
      s.check(t.get("A1")?.text === "1" && t.get("C8")?.text === "106" && !t.get("C4")?.text, `A1 reads ${t.get("A1")?.text}, C8 ${t.get("C8")?.text}, C4 ${t.get("C4")?.text}`);
      const listed = (await invoke<string | null>("qa_zip_part", { path: p.abs(PIVOT), part: "xl/legacyPivots.xml" })) ?? "";
      s.check(/name="Doanh thu" ref="B5:C8"/.test(listed), `the reopened file lists ${listed.match(/<pivot [^>]*>/)?.[0] ?? "no pivot"}`);
      await s.shot("pivot-moved");
    });

    await h.step("x-xls-edit-16", "Chèn dòng giữa bảng tổng hợp bị từ chối", "Chuột phải ô B6 (giữa bảng tổng hợp), Chèn dòng phía trên: hiện dòng báo chưa lưu được vào .xls, file không đổi byte và bảng vẫn ở B5:C8.", async (s) => {
      const before = await fileBytes(p.abs(PIVOT));
      await menuOn(5, 1, "insert-rows-above");
      const ok = await waitFor(() => byTestId("canvas-structure-ok"), "the structure dialog", 3000).catch(() => null);
      if (ok) click(ok);
      const n = await waitFor(() => (either("canvas_xls_refused").has(notice()?.firstChild?.textContent?.trim() ?? "") ? notice() : null), "the refusal notice", 8000).catch(() => null);
      s.check(!!n, "the refusal notice is shown");
      const now = await fileBytes(p.abs(PIVOT));
      s.check(sameBytes(before, now), "the .xls is unchanged");
      s.check(pivotOn(now, 4, 7), "the pivot still covers B5:C8");
      await s.shot("pivot-refused");
    });
  },
};

export default scenario;
