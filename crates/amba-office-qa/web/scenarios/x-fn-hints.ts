/**
 * "Gợi ý hàm khi gõ công thức": against the real app on the synthetic `grid-xlsx`
 * (sheet "Grid", 20 rows × 3 columns A-C): a formula is typed through the cell editor, the
 * function list and the argument hint are read from the DOM the user sees, keys go to the
 * editor as key events, and the computed value is read from the grid's own cells.
 */
import { byTestId, press, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { a1, clickCell, grid, settle, version } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const XLSX = "desk/Grid.xlsx";

/** Opens the editor on a cell by typing `first`; the editor, once it is there. */
async function openEditor(row: number, col: number, first: string): Promise<HTMLTextAreaElement> {
  await clickCell(row, col);
  press(first, {}, grid().el);
  return (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
}

/** Sets the editor's whole text as typing would (caret at the end). */
async function setText(ed: HTMLTextAreaElement, text: string) {
  ed.focus();
  ed.value = text;
  ed.setSelectionRange(text.length, text.length);
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(150);
}

const listed = (): string[] => [...document.querySelectorAll<HTMLElement>('[data-testid="formula-fn-item"]')].map((i) => i.dataset.name ?? "");
const bold = (): string[] => [...document.querySelectorAll<HTMLElement>('[data-testid="formula-arg-current"]')].map((b) => b.textContent ?? "");
const shown = (row: number, col: number): string | null => grid().cellAt?.(row, col)?.cell.text ?? null;

const scenario: Scenario = {
  ref: "x-fn-hints",
  title: "Gợi ý hàm khi gõ công thức",
  async run(h: Harness) {
    await projectWith(h, "Function hints QA", [["grid-xlsx", XLSX]]);
    let ed: HTMLTextAreaElement | null = null;

    const listedOk = await h.step("fh-1", "Gõ =SUM: danh sách hàm hiện SUM đầu tiên", "Mở file Grid.xlsx, chọn ô E2, gõ =SUM: bên dưới ô hiện danh sách hàm, SUM nằm đầu, rồi đến SUMIF, SUMIFS, SUMPRODUCT.", async (s) => {
      await openFromTree(XLSX);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      ed = await openEditor(1, 4, "=");
      await setText(ed, "=SUM");
      await waitFor(() => listed().length > 0, "the function list", 5000).catch(() => {});
      const names = listed();
      s.check(names[0] === "SUM", `the list starts with ${names[0]} (all: ${names.join(", ")})`);
      s.check(names.includes("SUMIF") && names.includes("SUMPRODUCT"), "SUMIF and SUMPRODUCT follow");
      await s.shot();
    });
    if (!listedOk || !ed) {
      for (const [id, short] of [["fh-2", "Tab chèn SUM("], ["fh-3", "Gợi ý đối số: in đậm theo dấu phẩy"], ["fh-4", "Gõ ) và Enter: ô có giá trị"], ["fh-5", "Gõ =XLO: gợi ý XLOOKUP"]]) h.skip(id, short, "", "skipped: fh-1 failed");
      return;
    }
    const editor: HTMLTextAreaElement = ed;

    await h.step("fh-2", "Tab chèn SUM(", "Nhấn Tab: ô chứa =SUM( (không nhảy sang ô khác), danh sách hàm đóng lại.", async (s) => {
      press("Tab", {}, editor);
      await sleep(250);
      s.check(editor.value === "=SUM(", `the editor holds "${editor.value}"`);
      s.check(!!byTestId("canvas-cell-editor"), "the editor is still open");
      s.check(listed().length === 0, "the list closed");
      await s.shot();
    });

    await h.step("fh-3", "Gợi ý đối số: in đậm theo dấu phẩy", "Ngay sau =SUM( có khung gợi ý SUM(number1, [number2, …]) với number1 in đậm; gõ 1, rồi dấu phẩy thì number2 in đậm.", async (s) => {
      await waitFor(() => bold().length > 0, "the argument hint", 5000).catch(() => {});
      s.check(bold().join("|") === "number1", `bold after "(": ${bold().join("|")}`);
      await setText(editor, "=SUM(1,");
      await waitFor(() => bold()[0] === "number2, …", "the second argument in bold", 5000).catch(() => {});
      s.check(bold().join("|") === "number2, …", `bold after the comma: ${bold().join("|")}`);
      await s.shot();
    });

    await h.step("fh-4", "Gõ ) và Enter: ô có giá trị", "Gõ 2) rồi nhấn Enter: khung gợi ý mất đi và ô E2 hiện 3, tức =SUM(1,2).", async (s) => {
      await setText(editor, "=SUM(1,2)");
      s.check(!byTestId("formula-arg-hint"), "no hint after the closing parenthesis");
      const prev = version();
      press("Enter", {}, editor);
      await settle(prev, `typing into ${a1(1, 4)}`);
      await waitFor(() => !byTestId("canvas-cell-editor"), "the editor to close", 5000).catch(() => {});
      await waitFor(() => shown(1, 4) === "3", "E2 to show 3", 8000).catch(() => {});
      s.check(shown(1, 4) === "3", `E2 shows "${shown(1, 4)}"`);
      await s.shot();
    });

    await h.step("fh-5", "Gõ =XLO: gợi ý XLOOKUP", "Chọn ô E3, gõ =XLO: danh sách hiện XLOOKUP; nhấn Esc đóng danh sách và nhấn Esc lần nữa hủy việc nhập.", async (s) => {
      const e2 = await openEditor(2, 4, "=");
      await setText(e2, "=XLO");
      await waitFor(() => listed().length > 0, "the function list", 5000).catch(() => {});
      s.check(listed()[0] === "XLOOKUP", `the list offers ${listed().join(", ")}`);
      press("Escape", {}, e2);
      await sleep(200);
      s.check(listed().length === 0 && !!byTestId("canvas-cell-editor"), "the first Esc closes the list and keeps editing");
      press("Escape", {}, e2);
      await waitFor(() => !byTestId("canvas-cell-editor"), "the editor to close", 5000).catch(() => {});
      s.check(!byTestId("canvas-cell-editor"), "the second Esc cancels the edit");
      await s.shot();
    });
  },
};

export default scenario;
