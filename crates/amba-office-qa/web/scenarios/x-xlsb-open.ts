/**
 * A binary `.xlsb` through the crate's own BIFF12 reader, against the real app on the
 * synthetic `xlsb-sample` book (sheets `Doanh thu` and `Chi tiết`: Vietnamese text, numbers, a
 * SUM, a shared formula C2:C4 = B*2, a cross-sheet D5 = 'Chi tiết'!A1+1, a text formula, a merge
 * and a frozen row). It opens from the tree in the canvas grid (editable, with its short
 * banner), the host reads the same cells and formula text, a reference into it resolves with a
 * preview, and the banner's "Lưu bản sao .xlsx" writes `Sample.xlsx` next to it.
 */
import { click, sleep, waitFor } from "../dom";
import { fileBytes, fileExists, projectWith, sameBytes } from "../files";
import { displayed, grid, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { host, hostCan } from "../host";
import { either, onTop, openXls, sheetTabs } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Sample.xlsb";
const same = (a: readonly string[], b: readonly string[]) => JSON.stringify(a) === JSON.stringify(b);

const scenario: Scenario = {
  ref: "x-xlsb-open",
  title: "Binary .xlsb: opens in the canvas grid through our reader, formulas and refs work, a copy saves as .xlsx",
  async run(h: Harness) {
    const p = await projectWith(h, "Xlsb QA", [["xlsb-sample", FILE]]);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Doanh thu" };

    await h.step("x-xlsb-open-1", "Mở Sample.xlsb trong bảng canvas", "Bấm Sample.xlsb trong cây file: bảng canvas hiện (sửa được) với dải \"Excel nhị phân (.xlsb)\", nút \"Lưu bản sao .xlsx\" và [?]; 2 tab \"Doanh thu\" và \"Chi tiết\".", async (s) => {
      await openXls(FILE, "Doanh thu");
      s.check(same(sheetTabs(), ["Doanh thu", "Chi tiết"]), `sheet tabs: ${sheetTabs().join(" | ")}`);
      const note = onTop("[data-testid='canvas-legacy-note']")[0]?.textContent?.trim() ?? "";
      s.check(either("canvas_xlsb_note").has(note), `the banner note reads: ${note}`);
      s.check(either("canvas_xls_save_copy").has(onTop("[data-testid='canvas-legacy-save-as']")[0]?.textContent?.trim() ?? ""), "the banner's button offers the .xlsx copy");
      s.check(!!document.querySelector("[data-testid='canvas-legacy-help']"), "the [?] tip is there");
      const edits = (grid() as unknown as { edits?: () => { readOnly: boolean } }).edits?.();
      s.check(edits?.readOnly === false, "the canvas is editable (not read-only)");
      await s.shot("xlsb-open");
    });

    await h.step("x-xlsb-open-2", "Chữ tiếng Việt, số và công thức", "Host đọc qua tile: A1 \"Doanh thu tháng 1\", A2 \"Tháng\", C2 = B2*2 (3001), C3 = B3*2 (400), B5 là SUM, D5 = 'Chi tiết'!A1+1 (8), F5 \"Tổng cộng!\".", async (s) => {
      const t = await displayed(f, 0, 0, 6, 6);
      s.check(t.get("A1")?.text === "Doanh thu tháng 1", `A1 reads ${t.get("A1")?.text}`);
      s.check(t.get("A2")?.text === "Tháng", `A2 reads ${t.get("A2")?.text}`);
      s.check(t.get("C2")?.formula === "B2*2" && t.get("C2")?.text === "3001", `C2 = ${t.get("C2")?.formula} → ${t.get("C2")?.text}`);
      s.check(t.get("C3")?.formula === "B3*2" && t.get("C3")?.text === "400", `C3 = ${t.get("C3")?.formula} → ${t.get("C3")?.text}`);
      s.check(/^SUM\(/.test(t.get("B5")?.formula ?? ""), `B5 = ${t.get("B5")?.formula}`);
      s.check(t.get("D5")?.formula === "'Chi tiết'!$A$1+1" && t.get("D5")?.text === "8", `D5 = ${t.get("D5")?.formula} → ${t.get("D5")?.text}`);
      s.check(t.get("F5")?.text === "Tổng cộng!", `F5 reads ${t.get("F5")?.text}`);
    });

    await h.step("x-xlsb-open-3", "Tham chiếu vào file .xlsb", "Tham chiếu desk/Sample.xlsb#'Chi tiết'!A1:A2 hợp lệ và xem trước hiện 7 và \"Ghi chú\"; tham chiếu tới ô ngoài vùng có dữ liệu bị báo out_of_range.", async (s) => {
      const resolve = hostCan("resolveReference");
      const ok = await resolve(p.project.id, `${FILE}#'Chi tiết'!A1:A2`);
      s.check(ok.valid, "the reference resolves");
      s.check(/7/.test(ok.preview ?? "") && /Ghi chú/.test(ok.preview ?? ""), `preview: ${ok.preview}`);
      const far = await resolve(p.project.id, `${FILE}#'Chi tiết'!Z99`);
      s.check(!far.valid && far.problem === "out_of_range", `far reference: ${far.problem}`);
    });

    await h.step("x-xlsb-open-4", "Lưu bản sao .xlsx", "Bấm \"Lưu bản sao .xlsx\": Sample.xlsx xuất hiện cạnh file (.xlsb không đổi byte), mở ra với đúng 2 tab và C2 = B2*2.", async (s) => {
      const before = await fileBytes(p.abs(FILE));
      await host().willSave("desk/Sample.xlsx");
      click(await waitFor(() => onTop("[data-testid='canvas-legacy-save-as']")[0], "the banner's save-as button", 10_000));
      await waitFor(() => (onTop("[data-testid='canvas-legacy-banner']").length === 0 && same(sheetTabs(), ["Doanh thu", "Chi tiết"])) || null, "the canvas grid of the .xlsx", 20_000);
      await sleep(300);
      s.check(await fileExists(p.abs("desk/Sample.xlsx")), "Sample.xlsx was written");
      s.check(sameBytes(before, await fileBytes(p.abs(FILE))), "the .xlsb is unchanged");
      const t = await displayed({ ...f, path: "desk/Sample.xlsx" }, 0, 0, 3, 3);
      s.check(t.get("C2")?.formula === "B2*2", `C2 = ${t.get("C2")?.formula}`);
      await s.shot("upgraded");
    });
  },
};

export default scenario;
