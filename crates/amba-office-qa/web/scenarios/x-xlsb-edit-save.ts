/**
 * A binary `.xlsb` edited in the canvas grid and saved back as `.xlsb`, against the real
 * app on the synthetic `xlsb-sample` book (sheet `Chi tiết`: A1 = 7, A2 = "Ghi chú"; sheet
 * `Doanh thu` has D5 = 'Chi tiết'!A1+1). The user types a value, a formula and bolds a cell;
 * after every step the file is still an `.xlsb` (a zip with `xl/workbook.bin`) and the host
 * reads the change. calamine and a second reader see temporary copies the same way, typing
 * into the anchor of a shared formula is refused with the notice and "Lưu bản sao .xlsx" (row
 * and sheet operations save: `x-xlsb-structure`), and ⌘Z restores each step's bytes,
 * the last undo the original file byte for byte.
 */
import { invoke } from "@tauri-apps/api/core";
import { byTestId, click, frames, press, waitFor } from "../dom";
import { fileBytes, projectWith, sameBytes } from "../files";
import { clickCell, displayed, engineFormat, grid, gridKey, pressControl, settle, version, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { dropRefusedText, notice, onTop, openXls, refusalNotice, typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Sample.xlsb";
const SHEET = "Chi tiết";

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

const scenario: Scenario = {
  ref: "x-xlsb-edit-save",
  title: "Binary .xlsb: edit a value, a formula and bold, saved as .xlsb; readers agree; a shared formula anchor edit is refused; ⌘Z restores the bytes",
  async run(h: Harness) {
    const p = await projectWith(h, "Xlsb edit QA", [["xlsb-sample", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const shots: Uint8Array[] = [];
    const shown = () => displayed(f, 0, 0, 3, 3);

    async function saved(s: StepContext) {
      const now = await fileBytes(abs);
      s.check(isXlsb(now), "the file on disk is still an .xlsb");
      s.check(!sameBytes(shots[shots.length - 1], now), "the file bytes changed");
      shots.push(now);
    }

    await h.step("x-xlsb-edit-1", "Mở Sample.xlsb, sheet Chi tiết", "Bấm Sample.xlsb trong cây file rồi tab \"Chi tiết\": dải \"Excel nhị phân (.xlsb)\" hiện, A1 = 7.", async (s) => {
      await openXls(FILE, "Doanh thu");
      click(await waitFor(() => onTop("[data-testid='sheet-tab']").find((e) => e.textContent?.trim() === SHEET) ?? null, "the Chi tiết tab", 6000));
      await waitFor(() => (grid() && true) || null, "the grid", 6000);
      await frames(4);
      shots.push(await fileBytes(abs));
      s.check(isXlsb(shots[0]), "the file starts as an .xlsb");
      s.check((await shown()).get("A1")?.text === "7", "A1 reads 7");
    });

    await h.step("x-xlsb-edit-2", "Sửa một giá trị", "Gõ 42 vào ô A1: A1 hiện 42 và file vẫn là .xlsb.", async (s) => {
      await typeCell(0, 0, "42");
      s.check((await shown()).get("A1")?.text === "42", "A1 reads 42");
      await saved(s);
    });

    await h.step("x-xlsb-edit-3", "Sửa một công thức", "Gõ =A1*2 vào ô B1: B1 hiện 84.", async (s) => {
      await typeCell(0, 1, "=A1*2");
      const t = await shown();
      s.check(t.get("B1")?.formula === "A1*2" && t.get("B1")?.text === "84", `B1 = ${t.get("B1")?.formula} → ${t.get("B1")?.text}`);
      await saved(s);
    });

    await h.step("x-xlsb-edit-4", "In đậm một ô", "Chọn ô A2 và bấm In đậm trên thanh định dạng: Host đọc A2 là chữ đậm, A1 thì không.", async (s) => {
      await clickCell(1, 0);
      const prev = version();
      await pressControl("bold");
      await settle(prev, "bold");
      s.check((await engineFormat(f, 1, 0)).bold, "A2 is bold");
      s.check(!(await engineFormat(f, 0, 0)).bold, "A1 is not bold");
      await saved(s);
      await s.shot("edited");
    });

    await h.step("x-xlsb-edit-5", "Đọc lại file trên đĩa", "Host đọc lại file đã lưu: A1 = 42, B1 = A1*2 (84), A2 \"Ghi chú\" đậm; sheet Doanh thu D5 = 'Chi tiết'!A1+1 hiện 43.", async (s) => {
      const t = await shown();
      s.check(t.get("A1")?.text === "42" && t.get("B1")?.text === "84" && t.get("A2")?.text === "Ghi chú", `A1 ${t.get("A1")?.text}, B1 ${t.get("B1")?.text}, A2 ${t.get("A2")?.text}`);
      const d = await displayed({ ...f, sheet: "Doanh thu" }, 4, 3, 1, 1);
      s.check(d.get("D5")?.text === "43", `Doanh thu!D5 reads ${d.get("D5")?.text}`);
    });

    await h.step("x-xlsb-edit-6", "calamine và bộ đọc thứ hai đọc bản sao giống nhau", "Đọc bản sao tạm của file bằng calamine và một bộ đọc thứ hai: cả hai thấy A1 = 42, B1 = 84, A2 = \"Ghi chú\" và Doanh thu!D5 = 43.", async (s) => {
      const cells = [`${SHEET}!A1`, `${SHEET}!B1`, `${SHEET}!A2`, "Doanh thu!D5"];
      const r = await invoke<{ calamine: Record<string, string>; converted?: Record<string, string> | null; convertedSkip?: string | null }>("qa_xlsb_readers", { path: abs, cells });
      const want = ["42", "84", "Ghi chú", "43"];
      s.check(cells.every((c, i) => r.calamine[c] === want[i]), `calamine: ${JSON.stringify(r.calamine)}`);
      if (r.converted) s.check(cells.every((c, i) => r.converted![c] === want[i]), `converted copy: ${JSON.stringify(r.converted)}`);
      else s.check(false, `the converter did not run: ${r.convertedSkip}`);
    });

    await h.step("x-xlsb-edit-7", "Sửa ô gốc của công thức dùng chung bị từ chối", "Mở tab Doanh thu, gõ 5 vào ô C2 (ô gốc của công thức dùng chung C2:C4): hiện dòng báo chưa lưu được vào file gốc kèm nút \"Lưu bản sao .xlsx\"; file không đổi byte.", async (s) => {
      const before = await fileBytes(abs);
      click(await waitFor(() => onTop("[data-testid='sheet-tab']").find((e) => e.textContent?.trim() === "Doanh thu") ?? null, "the Doanh thu tab", 6000));
      await frames(4);
      await clickCell(1, 2);
      press("x", {}, grid().el);
      const ed = (await waitFor(() => byTestId("canvas-cell-editor"), "the cell editor", 5000)) as HTMLTextAreaElement;
      ed.value = "5";
      ed.dispatchEvent(new Event("input", { bubbles: true }));
      await frames(2);
      press("Enter", {}, ed);
      const n = await waitFor(refusalNotice, "the refusal notice", 8000).catch(() => null);
      s.check(!!n, "the refusal notice is shown");
      s.check(!!onTop("[data-testid='canvas-xls-save-copy']")[0], "the notice offers \"Lưu bản sao .xlsx\"");
      s.check(sameBytes(before, await fileBytes(abs)), "the .xlsb is unchanged");
      await s.shot("refused");
      dropRefusedText();
      await frames(2);
      click(await waitFor(() => onTop("[data-testid='sheet-tab']").find((e) => e.textContent?.trim() === SHEET) ?? null, "the Chi tiết tab", 6000));
      await frames(4);
    });

    await h.step("x-xlsb-edit-8", "⌘Z từng bước: file về đúng từng byte", "Bấm ⌘Z ba lần (đậm, công thức, giá trị): sau mỗi lần file có đúng byte của bước trước; lần cuối bằng file gốc, A1 lại là 7.", async (s) => {
      await waitFor(() => (notice() ? null : true), "the notice to clear", 12_000).catch(() => null);
      for (let i = shots.length - 1; i >= 1; i--) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `undo ${shots.length - i}`);
        s.check(sameBytes(shots[i - 1], await fileBytes(abs)), `after undo ${shots.length - i} the file equals the state ${i - 1}`);
      }
      s.check(sameBytes(shots[0], await fileBytes(abs)), "the file equals the original byte for byte");
      s.check((await shown()).get("A1")?.text === "7", "A1 reads 7 again");
      await s.shot("undone");
    });
  },
};

export default scenario;
