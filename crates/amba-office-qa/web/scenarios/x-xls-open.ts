/**
 * Legacy `.xls` through amba-office, against the real app on two synthetic BIFF8
 * books made by the debug app (`xls-values`: sheets `Số liệu` and `Ghi chú`, a custom number
 * format, a date, a merge; `xls-formulas`: sheets `Tổng` and `Data`, a shared formula B1:B3 =
 * A1*2 and the cross-sheet C1 = Data!A2+1). Each opens from the tree in the canvas grid (editable, with its short banner),
 * the host reads the same cells and formula text, the banner's "Lưu bản sao .xlsx" button writes `<name>.xlsx`
 * next to the file (the .xls stays as it was) and the .xlsx reopens with the same cells.
 */
import { click, sleep, testId, waitFor } from "../dom";
import { fileBytes, fileExists, openFromTree, projectWith, sameBytes } from "../files";
import { displayed, grid, type SheetFile } from "../grid";
import { either, isCompoundFile, openXls, typeCell } from "../xls";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const VALUES = "desk/Values.xls";
const FORMULAS = "desk/Formulas.xls";
const MACROS = "desk/Macros.xls";
const LOCKED = "desk/Locked.xls";
const DAMAGED = "desk/Hong.xls";

/** Open tabs keep their previews mounted, stacked: the ones on top are the file on screen. */
function onTop(sel: string, root: ParentNode = document): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(sel)).filter((e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && e.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
  });
}
const canvasTabs = () => onTop("[data-testid='sheet-tab']").map((e) => e.textContent?.trim() ?? "");
const same = (a: readonly string[], b: readonly string[]) => JSON.stringify(a) === JSON.stringify(b);

/** Clicks the banner's copy button of the file on screen. */
async function clickUpgrade(to: string) {
  await host().willSave(to);
  click(await waitFor(() => onTop("[data-testid='canvas-legacy-save-as']")[0], "the banner's save-as button", 10_000));
}

interface Shown {
  text: string | null;
  formula: string | null;
}

/** Opens `rel` from the tree and waits for the canvas grid (editable, with its short banner) to show the sheet `text`. */
async function openLegacy(rel: string, text: string) {
  await openFromTree(rel);
  await waitFor(() => (canvasTabs().includes(text) && onTop("[data-testid='canvas-legacy-banner']").length === 1) || null, `the canvas grid with the ${text} sheet and its banner`, 20_000);
  await sleep(200);
}

const scenario: Scenario = {
  ref: "x-xls-open",
  title: "Legacy .xls: opens through amba-office, formulas kept, upgrade writes an .xlsx next to it",
  async run(h: Harness) {
    const p = await projectWith(h, "Xls QA", [
      ["xls-values", VALUES],
      ["xls-formulas", FORMULAS],
      ["xls-macros", MACROS],
      ["xls-locked", LOCKED],
      ["xls-damaged", DAMAGED],
    ]);
    const values: SheetFile = { projectId: p.project.id, path: VALUES, sheet: "Số liệu" };
    const formulas: SheetFile = { projectId: p.project.id, path: FORMULAS, sheet: "Tổng" };

    const cellsOf = (f: SheetFile, rows: number, cols: number): Promise<Map<string, Shown>> => displayed(f, 0, 0, rows, cols);

    await h.step("x-xls-1", "Mở Values.xls: 2 sheet, chữ, số, ngày, ô gộp", "Bấm Values.xls trong cây file: bảng canvas hiện (sửa được, có dải \"Excel 97–2003 (.xls)\" và nút \"Lưu bản sao .xlsx\"), có 2 tab sheet \"Số liệu\" và \"Ghi chú\"; Host đọc các ô qua tile:  B2 là 2.500 (định dạng số riêng), A3 là ngày, A4 là \"Gộp\".", async (s) => {
      await openLegacy(VALUES, "Số liệu");
      s.check(same(canvasTabs(), ["Số liệu", "Ghi chú"]), `sheet tabs: ${canvasTabs().join(" | ")}`);
      const note = onTop("[data-testid='canvas-legacy-note']")[0]?.textContent?.trim() ?? "";
      s.check(either("canvas_xls_note").has(note), `the banner note reads: ${note}`);
      s.check(either("canvas_xls_save_copy").has(onTop("[data-testid='canvas-legacy-save-as']")[0]?.textContent?.trim() ?? ""), "the banner's button offers the .xlsx copy");
      s.check(!!document.querySelector("[data-testid='canvas-legacy-help']"), "the [?] tip is there");
      const edits = (grid() as unknown as { edits?: () => { readOnly: boolean } }).edits?.();
      s.check(edits?.readOnly === false, "the canvas is editable (not read-only)");
      const t = await cellsOf(values, 4, 3);
      s.check(t.get("B2")?.text === "2.500", `B2 reads ${t.get("B2")?.text}`);
      s.check(/2024/.test(t.get("A3")?.text ?? ""), `A3 reads ${t.get("A3")?.text}`);
      s.check(t.get("A4")?.text === "Gộp", `A4 reads ${t.get("A4")?.text}`);
      await s.shot("values-xls");
    });

    await h.step("x-xls-2", "Mở Formulas.xls: công thức chéo sheet và công thức dùng chung", "Bấm Formulas.xls: tab \"Tổng\" và \"Data\". Host đọc C1 = Data!A2+1 (giá trị 21), B1:B3 = A1*2, A2*2, A3*2 (giá trị 2, 4, 6).", async (s) => {
      await openLegacy(FORMULAS, "Tổng");
      s.check(same(canvasTabs(), ["Tổng", "Data"]), `sheet tabs: ${canvasTabs().join(" | ")}`);
      const t = await cellsOf(formulas, 3, 3);
      s.check(t.get("C1")?.formula === "Data!A2+1" && t.get("C1")?.text === "21", `C1 = ${t.get("C1")?.formula} → ${t.get("C1")?.text}`);
      for (const [i, want] of ["2", "4", "6"].entries()) s.check(t.get(`B${i + 1}`)?.formula === `A${i + 1}*2` && t.get(`B${i + 1}`)?.text === want, `B${i + 1} = ${t.get(`B${i + 1}`)?.formula} → ${t.get(`B${i + 1}`)?.text}`);
      await s.shot("formulas-xls");
    });

    for (const [n, rel, file, sheets, probe] of [
      ["x-xls-3", VALUES, values, ["Số liệu", "Ghi chú"], async (s: StepContext, f: SheetFile) => {
        const t = await cellsOf(f, 4, 3);
        s.check(t.get("B2")?.text === "2.500", `B2 reads ${t.get("B2")?.text}`);
        s.check(/2024/.test(t.get("A3")?.text ?? ""), `A3 reads ${t.get("A3")?.text}`);
        s.check(t.get("A4")?.text === "Gộp", `A4 reads ${t.get("A4")?.text}`);
      }],
      ["x-xls-4", FORMULAS, formulas, ["Tổng", "Data"], async (s: StepContext, f: SheetFile) => {
        const t = await cellsOf(f, 3, 3);
        s.check(t.get("C1")?.formula === "Data!A2+1" && t.get("C1")?.text === "21", `C1 = ${t.get("C1")?.formula} → ${t.get("C1")?.text}`);
        for (let r = 1; r <= 3; r++) s.check(t.get(`B${r}`)?.formula === `A${r}*2`, `B${r} = ${t.get(`B${r}`)?.formula}`);
      }],
    ] as const) {
      const base = rel.replace(/\.xls$/, "");
      await h.step(n, `Nâng ${rel.split("/")[1]} lên .xlsx rồi mở lại`, `Mở ${rel.split("/")[1]}, bấm \"Lưu bản sao .xlsx\": file ${base.split("/")[1]}.xlsx xuất hiện cạnh file .xls (.xls không đổi byte), mở ra bảng canvas với đúng các tab và các ô/công thức như trước.`, async (s) => {
        const before = await fileBytes(p.abs(rel));
        await openLegacy(rel, rel === VALUES ? "Số liệu" : "Tổng");
        await clickUpgrade(`${base}.xlsx`);
        await waitFor(() => same(canvasTabs(), sheets) || null, "the canvas grid of the .xlsx", 20_000);
        await sleep(300);
        s.check(await fileExists(p.abs(`${base}.xlsx`)), `${base}.xlsx was written`);
        s.check(sameBytes(before, await fileBytes(p.abs(rel))), "the .xls is unchanged");
        s.check(same(canvasTabs(), sheets), `canvas tabs: ${canvasTabs().join(" | ")}`);
        await probe(s, { ...file, path: `${base}.xlsx` });
        await s.shot("upgraded");
      });
    }

    await h.step("x-xls-5", "File có macro: nâng cấp báo macro không được giữ", "Mở Macros.xls (có dự án VBA), bấm \"Lưu bản sao .xlsx\": file Macros.xlsx mở ra và có dòng cảnh báo vàng nói macro (VBA) không được giữ lại.", async (s) => {
      await openLegacy(MACROS, "Macro");
      s.check(!host().fileNotice("macros"), "no notice before the upgrade");
      await clickUpgrade("desk/Macros.xlsx");
      await waitFor(() => same(canvasTabs(), ["Macro", "Ghi chú"]) || null, "the canvas grid of Macros.xlsx", 20_000);
      const note = await waitFor(() => host().fileNotice("macros"), "the macro notice", 10_000);
      s.check(await fileExists(p.abs("desk/Macros.xlsx")), "Macros.xlsx was written");
      s.check(/macro/i.test(note.textContent ?? ""), `the notice reads: ${note.textContent?.trim()}`);
      await s.shot("macros-notice");
    });

    await h.step("x-xls-6", "File có mật khẩu: hỏi mật khẩu", "Mở Locked.xls (đặt mật khẩu): khung xem hiện hộp \"File có mật khẩu\" để nhập mật khẩu, không hiện mã lỗi thô (xls_encrypted).", async (s) => {
      await openFromTree(LOCKED);
      const msg = await testId("office-password-prompt", document, 20_000);
      s.check(/mật khẩu|password/i.test(msg.textContent ?? ""), `the prompt reads: ${msg.textContent?.trim()}`);
      s.check(!/xls_encrypted/.test(msg.textContent ?? ""), "no raw error code is shown");
      await s.shot("locked");
    });

    await h.step("x-xls-7", "File hỏng nhẹ: mở được, lưu xong báo đã sửa", "Mở Hong.xls (vỏ file hỏng nhẹ): bảng canvas hiện tab \"Tổng\" như Formulas.xls. Gõ 5 vào A1: file lưu lại vẫn là .xls và hiện dòng \"Đã sửa file khi lưu.\" có nút [?].", async (s) => {
      s.check(!host().fileNotice("repaired"), "no notice before the save");
      await openXls(DAMAGED, "Tổng");
      await typeCell(0, 0, "5");
      const line = await waitFor(() => host().fileNotice("repaired"), "the repaired notice", 15_000);
      s.check(host().texts("bin_save_repaired").some((t) => line.textContent!.includes(t)), `notice: ${line.textContent}`);
      s.check(!!host().fileNotice("repairedTip"), "the [?] tip is there");
      s.check(isCompoundFile(await fileBytes(p.abs(DAMAGED))), "still an .xls");
      await s.shot("repaired");
    });
  },
};

export default scenario;
