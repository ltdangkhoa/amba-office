/**
 * "Nhập số có dấu phân cách hàng nghìn": numbers copied from the
 * web, a PDF or Excel (`454,800`, `1,029,600`) and typed (`1.000.000`) must be stored as numbers,
 * a code such as `0123` pasted stays text. Against the real app on the synthetic `grid-xlsx`
 * (sheet "Grid", 20 rows × 3 columns A-C): the paste goes through the grid's own `paste` event
 * (the clipboard path of ⌘V), the typing through the cell editor; every check reads the file
 * back from the host (`spreadsheet_tile`: the stored value's kind, not the display text).
 */
import { byTestId, press, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { clickCell, displayed, grid, settle, version, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const XLSX = "desk/Grid.xlsx";
const SHEET = "Grid";

/** The cell as stored in the file: its value kind and value. */
async function stored(f: SheetFile, row: number, col: number): Promise<{ kind: string; value: unknown }> {
  const c = (await displayed(f, row, col, 1, 1)).get(`${String.fromCharCode(65 + col)}${row + 1}`);
  const v = c?.value as { kind: string; value?: unknown } | undefined;
  return { kind: v?.kind ?? "empty", value: v?.value };
}

/** ⌘V with `text` on the clipboard: the native `paste` event the grid listens to. */
function pasteText(text: string) {
  const g = grid();
  g.el.focus({ preventScroll: true });
  const data = new DataTransfer();
  data.setData("text/plain", text);
  g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

const scenario: Scenario = {
  ref: "x-number-input",
  title: "Nhập số có dấu phân cách hàng nghìn",
  async run(h: Harness) {
    const p = await projectWith(h, "Number input QA", [["grid-xlsx", XLSX]]);
    const file: SheetFile = { projectId: p.project.id, path: XLSX, sheet: SHEET };

    await h.step("numin-1", "Dán 454,800 và 1,029,600: thành số", "Mở file Grid.xlsx, chọn ô D2 rồi dán hai số \"454,800\" và \"1,029,600\" (cách nhau bằng tab, như khi sao chép từ web, PDF hay Excel): cả hai ô trong file là số 454800 và 1029600, không phải số thập phân hay chữ.", async (s) => {
      await openFromTree(XLSX);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await clickCell(1, 3);
      const prev = version();
      pasteText("454,800\t1,029,600");
      await settle(prev, "the paste");
      const a = await stored(file, 1, 3);
      const b = await stored(file, 1, 4);
      s.check(a.kind === "number" && a.value === 454_800, `D2 is ${a.kind} ${String(a.value)}`);
      s.check(b.kind === "number" && b.value === 1_029_600, `E2 is ${b.kind} ${String(b.value)}`);
      await s.shot();
    });

    await h.step("numin-2", "Gõ 1.000.000 rồi Enter: thành số", "Chọn ô D4, gõ \"1.000.000\" trong ô và nhấn Enter: file lưu số 1000000, không phải chữ.", async (s) => {
      await clickCell(3, 3);
      const prev = version();
      press("1", {}, grid().el);
      const ed = await testId("canvas-cell-editor", document, 5000);
      (ed as HTMLTextAreaElement).value = "1.000.000";
      ed.dispatchEvent(new Event("input", { bubbles: true }));
      await sleep(100);
      press("Enter", {}, ed);
      await settle(prev, "the typed number");
      await waitFor(() => !byTestId("canvas-cell-editor"), "the editor to close", 5000).catch(() => {});
      const c = await stored(file, 3, 3);
      s.check(c.kind === "number" && c.value === 1_000_000, `D4 is ${c.kind} ${String(c.value)}`);
      await s.shot();
    });

    await h.step("numin-3", "Dán 0123: vẫn là chữ", "Chọn ô D3 rồi dán \"0123\": file giữ chữ \"0123\" (mã có số 0 đứng đầu), không đổi thành số 123.", async (s) => {
      await clickCell(2, 3);
      const prev = version();
      pasteText("0123");
      await settle(prev, "the paste of 0123");
      const c = await stored(file, 2, 3);
      s.check(c.kind === "text" && c.value === "0123", `D3 is ${c.kind} ${JSON.stringify(c.value)}`);
      // The numbers of the first step are untouched.
      const a = await stored(file, 1, 3);
      s.check(a.kind === "number" && a.value === 454_800, `D2 is still ${a.kind} ${String(a.value)}`);
    });
  },
};

export default scenario;
