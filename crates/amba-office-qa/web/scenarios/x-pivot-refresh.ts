/**
 * Pivots are refreshed, on the synthetic `pivot-xlsx`: `Data!A1:D6` (Region, Product, Quarter,
 * Amount) and on `Pivot` a compact pivot at A3:G11 (Region › Product by Quarter, Sum and Count of
 * Amount; B6 = N/Q1 sum 10, F11 = grand sum 105, G11 = count 5). A new amount is typed on Data,
 * the pivot refreshed from its cell menu, the file reopened, and ⌘Z pressed; two independent
 * readers see the refreshed totals. `pivot-dated-xlsx` (dates grouped by Years › Months) gains a
 * month after a new row, `pivot-ranked-xlsx` (sorted by value) reorders when a total changes, and
 * `pivot-calc-xlsx` (a calculated field) is refused.
 */
import { invoke } from "@tauri-apps/api/core";
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { cellPoint, clickCell, displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import { texts as wordings } from "../slides";
import { menuItem } from "../cellMenu";
import { typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Sales.xlsx";
const DATED = "desk/SalesByMonth.xlsx";
const RANKED = "desk/TopProducts.xlsx";
const CALC = "desk/SalesCalc.xlsx";

const root = () => viewerRoot() as HTMLElement;
const tabOf = (name: string) => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name) ?? null;

async function showSheet(name: string) {
  const tab = await waitFor(() => tabOf(name), `the ${name} tab`, 10_000);
  if (grid().sheet?.() !== name) {
    click(tab);
    await waitFor(() => grid().sheet?.() === name || null, `the ${name} sheet`, 10_000);
  }
  await frames(4);
  await sleep(200);
}

async function open(file: string) {
  await openFromTree(file);
  await testId("canvas-sheet-viewer", document, 20_000);
  await waitFor(() => version(), "the sheet layout", 20_000);
}

/** Right-clicks a cell and returns the menu item `id` (the menu stays open). */
async function menuOn(row: number, col: number, id: string): Promise<HTMLElement> {
  await clickCell(row, col);
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  return menuItem(id);
}

/** The pivot totals as the host reads the file: B6 (N/Q1 sum), C6 (count), F11 and G11 (grand). */
async function totals(f: SheetFile) {
  const t = await displayed(f, 5, 1, 6, 6);
  const num = (a1: string) => (t.get(a1)?.value as { value?: number } | undefined)?.value;
  return { b6: num("B6"), c6: num("C6"), f11: num("F11"), g11: num("G11") };
}

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** The step of the readers as the report shows it; an app may name its own. */
const READERS = {
  short: "Hai bộ đọc độc lập đọc cùng giá trị",
  text: "Đọc bản sao tạm bằng calamine và bộ chuyển đổi của app: cả hai thấy Pivot!B6 = 100 và Pivot!F11 = 195.",
};

export const pivotRefresh = ({ readers = READERS }: { readers?: typeof READERS } = {}): Scenario => ({
  ref: "x-pivot-refresh",
  title: "Làm mới pivot sau khi sửa dữ liệu nguồn",
  async run(h: Harness) {
    const p = await projectWith(h, "Pivot QA", [
      ["pivot-xlsx", FILE],
      ["pivot-dated-xlsx", DATED],
      ["pivot-ranked-xlsx", RANKED],
      ["pivot-calc-xlsx", CALC],
    ]);
    const abs = p.abs(FILE);
    const pivot: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Pivot" };
    const rest = ["x-pivot-refresh-2", "x-pivot-refresh-3", "x-pivot-refresh-4", "x-pivot-refresh-5"];
    let beforeRefresh = new Uint8Array();

    const refreshed = await h.step(
      "x-pivot-refresh-1",
      "Sửa nguồn rồi Làm mới pivot: tổng mới",
      "Mở Sales.xlsx, trang Data gõ D2 = 100 (thay 10); sang trang Pivot, chuột phải B6 → \"Làm mới pivot\": B6 = 100, C6 = 1, tổng chung F11 = 195, G11 = 5.",
      async (s) => {
        await open(FILE);
        await showSheet("Data");
        await clickCell(1, 3);
        const prev = version();
        press("x", {}, grid().el);
        const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
        ed.value = "100";
        ed.dispatchEvent(new Event("input", { bubbles: true }));
        await sleep(100);
        press("Enter", {}, ed);
        await settle(prev, "typing 100");
        await showSheet("Pivot");
        const stale = await totals(pivot);
        s.check(stale.b6 === 10 && stale.f11 === 105, `before refresh the pivot still shows the old totals (${JSON.stringify(stale)})`);
        beforeRefresh = await fileBytes(abs);
        const item = await menuOn(5, 1, "pivot-refresh");
        s.check(!item.hasAttribute("disabled") && item.getAttribute("aria-disabled") !== "true", "Làm mới pivot is enabled");
        const v0 = version();
        click(item);
        await settle(v0, "the refresh");
        const got = await totals(pivot);
        s.check(got.b6 === 100 && got.c6 === 1 && got.f11 === 195 && got.g11 === 5, `refreshed totals ${JSON.stringify(got)}`);
        await s.shot("refreshed");
      },
    );
    if (!refreshed) {
      for (const id of [...rest, "x-pivot-refresh-6", "x-pivot-refresh-7", "x-pivot-refresh-8"]) h.skip(id, id, "", "skipped: step x-pivot-refresh-1 failed");
      return;
    }

    await h.step("x-pivot-refresh-2", "Mở lại: tổng còn đó, file hợp lệ", "Mở file khác rồi mở lại Sales.xlsx: trang Pivot vẫn B6 = 100, F11 = 195; bộ kiểm tra Office không thấy lỗi.", async (s) => {
      await open(DATED);
      await open(FILE);
      await showSheet("Pivot");
      const got = await totals(pivot);
      s.check(got.b6 === 100 && got.f11 === 195, `after reopening ${JSON.stringify(got)}`);
      await verified(s, abs, "after the refresh");
    });

    await h.step("x-pivot-refresh-3", readers.short, readers.text, async (s) => {
      const cells = ["Pivot!B6", "Pivot!F11", "Pivot!G11"];
      const want = ["100", "195", "5"];
      const r = await invoke<{ calamine: Record<string, string>; converted?: Record<string, string> | null; convertedSkip?: string | null }>("qa_xlsx_readers", { path: abs, cells });
      s.check(cells.every((c, i) => r.calamine[c] === want[i]), `calamine: ${JSON.stringify(r.calamine)}`);
      if (r.converted) s.check(cells.every((c, i) => r.converted![c] === want[i]), `converted copy: ${JSON.stringify(r.converted)}`);
      else s.check(false, `the converter did not run: ${r.convertedSkip}`);
    });

    await h.step("x-pivot-refresh-4", "⌘Z một lần trả lại đúng từng byte", "Bấm ⌘Z một lần trên lưới: file trở lại đúng từng byte như trước khi làm mới (B6 = 10 cũ).", async (s) => {
      const prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "the undo");
      s.check(sameBytes(await fileBytes(abs), beforeRefresh), "the file is byte for byte what it was before the refresh");
      const got = await totals(pivot);
      s.check(got.b6 === 10, `B6 is back to ${got.b6}`);
    });

    await h.step("x-pivot-refresh-5", "Làm mới tất cả pivot có gợi ý", "File có lệnh \"Làm mới tất cả pivot\" với gợi ý; bấm vào: tổng lại thành 195.", async (s) => {
      const item = await host().refreshAllPivots(10_000);
      s.check(!!item, "the app offers Làm mới tất cả pivot");
      if (!item) return;
      s.check(!!item.getAttribute("title"), `the tip reads "${item.getAttribute("title")}"`);
      const prev = version();
      click(item);
      await settle(prev, "refresh all");
      const got = await totals(pivot);
      s.check(got.f11 === 195, `F11 = ${got.f11}`);
      await verified(s, abs, "after refresh all");
    });

    /** Display text of a block of `Pivot` cells, by A1 name. */
    const texts = async (path: string, row0: number, rows: number, cols: number) => {
      const t = await displayed({ projectId: p.project.id, path, sheet: "Pivot" }, row0, 0, rows, cols);
      return (a1: string) => t.get(a1)?.text ?? "";
    };
    const refreshAt = async (row: number, col: number) => {
      const item = await menuOn(row, col, "pivot-refresh");
      const enabled = !item.hasAttribute("disabled") && item.getAttribute("aria-disabled") !== "true";
      if (!enabled) throw new Error(`Làm mới pivot is disabled: "${item.textContent?.trim()}"`);
      const v0 = version();
      click(item);
      await settle(v0, "the refresh");
    };

    await h.step("x-pivot-refresh-6", "Pivot nhóm theo tháng/năm: thêm dòng tháng mới", "Mở SalesByMonth.xlsx (2024: Jan, Feb, Nov; 2025: Jan, Mar). Trang Data: chuột phải hàng 7 → chèn hàng phía trên, gõ A7 = 45453 (10/6/2024), B7 = 12. Trang Pivot: chuột phải A5 → \"Làm mới pivot\": dưới 2024 hiện Jun = 12, tổng chung B12 = 92.", async (s) => {
      await open(DATED);
      await showSheet("Data");
      const ins = await menuOn(6, 0, "insert-rows-above");
      const v0 = version();
      click(ins);
      await settle(v0, "insert row");
      await typeCell(6, 0, "45453");
      await typeCell(6, 1, "12");
      await showSheet("Pivot");
      await refreshAt(4, 0);
      const at = await texts(DATED, 3, 9, 2);
      const labels = ["A4", "A5", "A6", "A7", "A8"].map(at);
      s.check(labels.join(",") === "2024,Jan,Feb,Jun,Nov", `2024 lists ${labels.join(", ")}`);
      s.check(at("B7") === "12" && at("A12") === "Grand Total" && at("B12") === "92", `Jun = ${at("B7")}, ${at("A12")} = ${at("B12")}`);
      await s.shot("new-month");
      await verified(s, p.abs(DATED), "after the month refresh");
    });

    await h.step("x-pivot-refresh-7", "Pivot sắp xếp theo giá trị: thứ tự đổi theo tổng", "Mở TopProducts.xlsx (B 30, C 20, A 15, lớn trước). Trang Data gõ B3 = 1 (B: 30 → 1); trang Pivot chuột phải A4 → \"Làm mới pivot\": thứ tự thành C 20, A 15, B 1.", async (s) => {
      await open(RANKED);
      await showSheet("Pivot");
      const before = await texts(RANKED, 3, 3, 1);
      s.check(["A4", "A5", "A6"].map(before).join(",") === "B,C,A", `before: ${["A4", "A5", "A6"].map(before).join(", ")}`);
      await showSheet("Data");
      await typeCell(2, 1, "1");
      await showSheet("Pivot");
      await refreshAt(3, 0);
      const at = await texts(RANKED, 3, 4, 2);
      const order = ["A4", "A5", "A6"].map(at).join(",");
      const sums = ["B4", "B5", "B6"].map(at).join(",");
      s.check(order === "C,A,B" && sums === "20,15,1", `after: ${order} / ${sums}`);
      await s.shot("reordered");
    });

    await h.step("x-pivot-refresh-8", "Pivot có trường tính toán: báo lý do, không ghi", "Mở SalesCalc.xlsx, chuột phải trong pivot: \"Làm mới pivot\" bị tắt và ghi lý do \"trường tính toán — chưa làm mới được\"; file không đổi.", async (s) => {
      const calcAbs = p.abs(CALC);
      const before = await fileBytes(calcAbs);
      await open(CALC);
      await showSheet("Pivot");
      const item = await menuOn(5, 1, "pivot-refresh");
      const disabled = item.hasAttribute("disabled") || item.getAttribute("aria-disabled") === "true" || item.hasAttribute("data-disabled");
      s.check(disabled, "Làm mới pivot is disabled");
      s.check(wordings("canvas_pivot_refusal_feature_calc_field").some((w) => (item.textContent ?? "").includes(w)), `the item reads "${item.textContent?.trim()}"`);
      await s.shot("refused");
      press("Escape", {}, document.body);
      await frames(2);
      s.check(sameBytes(await fileBytes(calcAbs), before), "the file is unchanged");
    });
  },
});

export default pivotRefresh();
