/**
 * A pivot is created from cells, on the synthetic `pivot-source-xlsx`: `Data!A1:D9` (Region,
 * Product, Date, Amount; 8 rows, East 110, North 100, South 150, total 360). A right-click on a
 * cell of the block offers the pivot; rows = Region and values = Sum of Amount go to a new sheet;
 * the pivot survives a reopen and refreshes; a month grouping creates "Pivot 2", which one ⌘Z
 * removes; an overlapping target is refused; two independent readers see the totals of the
 * saved file.
 */
import { invoke } from "@tauri-apps/api/core";
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { cellPoint, clickCell, displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { host } from "../host";
import { texts } from "../slides";
import { menuItem } from "../cellMenu";
import { typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Source.xlsx";
const OTHER = "desk/Other.xlsx";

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

async function menuOn(row: number, col: number, id: string): Promise<HTMLElement> {
  await clickCell(row, col);
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  return menuItem(id);
}

const enabled = (el: HTMLElement) => !el.hasAttribute("disabled") && el.getAttribute("aria-disabled") !== "true";

/** Opens the dialog from Data!B3. */
async function dialog(): Promise<HTMLElement> {
  await showSheet("Data");
  click(await menuOn(2, 1, "pivot-create"));
  return (await testId("canvas-pivot-dialog", document, 10_000)) as HTMLElement;
}

function pick(d: HTMLElement, id: string, values: string[]) {
  const sel = d.querySelector<HTMLSelectElement>(`[data-testid="${id}"]`)!;
  for (const o of Array.from(sel.options)) o.selected = values.includes(o.value);
  sel.dispatchEvent(new Event("change", { bubbles: true }));
}

/** Whether a notice says that the target already holds something: the cell or the pivot it names is not looked at. */
const overlaps = (said: string) =>
  (["canvas_pivot_refusal_overlap_cell", "canvas_pivot_refusal_overlap_pivot"] as const).some((key) => texts(key).some((t) => t.split(/\{\w+\}/).every((part) => said.includes(part.trim()))));

async function ok(d: HTMLElement) {
  await frames(2);
  click(d.querySelector<HTMLElement>('[data-testid="canvas-pivot-ok"]')!);
}

/** The step of the readers as the report shows it; an app may name its own. */
const READERS = {
  short: "Hai bộ đọc độc lập đọc cùng giá trị",
  text: "Đọc bản sao tạm bằng calamine và bộ chuyển đổi của app: cả hai thấy Pivot!B5 = 190 và Pivot!B7 = 450.",
};

export const pivotCreate = ({ readers = READERS }: { readers?: typeof READERS } = {}): Scenario => ({
  ref: "x-pivot-create",
  title: "Tạo pivot từ vùng chọn",
  async run(h: Harness) {
    const p = await projectWith(h, "Pivot create QA", [
      ["pivot-source-xlsx", FILE],
      ["pivot-xlsx", OTHER],
    ]);
    const abs = p.abs(FILE);
    const at = async (sheet: string, rows: number, cols: number) => {
      const t = await displayed({ projectId: p.project.id, path: FILE, sheet } as SheetFile, 2, 0, rows, cols);
      return (a1: string) => t.get(a1)?.text ?? "";
    };

    const created = await h.step(
      "x-pivot-create-1",
      "Tạo pivot: Hàng = Region, Tổng Amount, sheet mới",
      "Mở Source.xlsx, chuột phải B3 → \"Tạo pivot từ vùng chọn…\"; để Hàng = Region, Giá trị = Tổng · Amount, Sheet mới → Tạo pivot: sheet Pivot hiện East 110, North 100, South 150, Grand Total 360.",
      async (s) => {
        await open(FILE);
        const d = await dialog();
        s.check(d.querySelector('[data-testid="canvas-pivot-help"]') !== null, "the dialog has its [?] tip");
        const v0 = version();
        await ok(d);
        await settle(v0, "the create");
        await waitFor(() => grid().sheet?.() === "Pivot" || null, "the Pivot sheet shown", 10_000);
        const c = await at("Pivot", 5, 2);
        const got = ["A4", "B4", "A5", "B5", "A6", "B6", "A7", "B7"].map(c).join(",");
        s.check(got === "East,110,North,100,South,150,Grand Total,360", `Pivot shows ${got}`);
        const v = await officeVerify(abs);
        s.check(v.problems.length === 0, `the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
        await s.shot("created");
      },
    );
    if (!created) {
      for (const id of ["x-pivot-create-2", "x-pivot-create-3", "x-pivot-create-4", "x-pivot-create-5", "x-pivot-create-6", "x-pivot-create-7"]) h.skip(id, id, "", "skipped: step x-pivot-create-1 failed");
      return;
    }

    await h.step("x-pivot-create-2", "Mở lại: pivot còn, Làm mới pivot bật", "Mở file khác rồi mở lại Source.xlsx: danh sách pivot có PivotTable1 trên Pivot; chuột phải B4 của Pivot: \"Làm mới pivot\" bật.", async (s) => {
      await open(OTHER);
      await open(FILE);
      const l = await host().pivots({ projectId: p.project.id, path: FILE });
      s.check(l.pivots.length === 1 && l.pivots[0].sheet === "Pivot" && l.pivots[0].refreshable, `pivots ${JSON.stringify(l.pivots)}`);
      await showSheet("Pivot");
      const item = await menuOn(3, 1, "pivot-refresh");
      s.check(enabled(item), "Làm mới pivot is enabled");
      press("Escape", {}, document.body);
      await frames(2);
    });

    await h.step("x-pivot-create-3", "Sửa nguồn rồi làm mới: tổng đổi", "Trang Data gõ D2 = 100 (North, thay 10); trang Pivot chuột phải B5 → \"Làm mới pivot\": North = 190, Grand Total = 450.", async (s) => {
      await showSheet("Data");
      await typeCell(1, 3, "100");
      await showSheet("Pivot");
      const item = await menuOn(4, 1, "pivot-refresh");
      const v0 = version();
      click(item);
      await settle(v0, "the refresh");
      const c = await at("Pivot", 5, 2);
      s.check(c("B5") === "190" && c("B7") === "450", `North ${c("B5")}, total ${c("B7")}`);
    });

    let beforeMonths = new Uint8Array();
    await h.step("x-pivot-create-4", "Tạo pivot nhóm theo tháng", "Chuột phải B3 của Data → Tạo pivot; Hàng = Date, Nhóm ngày = Tháng → Tạo pivot: sheet Pivot 2 hiện Jan 120, Feb 70, Mar 110, Nov 70, Dec 80, Grand Total 450.", async (s) => {
      beforeMonths = await fileBytes(abs);
      const d = await dialog();
      pick(d, "canvas-pivot-rows", ["Date"]);
      pick(d, "canvas-pivot-group", ["months"]);
      const v0 = version();
      await ok(d);
      await settle(v0, "the month create");
      await waitFor(() => grid().sheet?.() === "Pivot 2" || null, "the Pivot 2 sheet shown", 10_000);
      const c = await at("Pivot 2", 7, 2);
      const got = ["A4", "B4", "A5", "B5", "A6", "B6", "A7", "B7", "A8", "B8", "A9", "B9"].map(c).join(",");
      s.check(got === "Jan,120,Feb,70,Mar,110,Nov,70,Dec,80,Grand Total,450", `Pivot 2 shows ${got}`);
      await s.shot("months");
    });

    await h.step("x-pivot-create-5", "⌘Z sau khi tạo xoá sheet pivot", "Bấm ⌘Z một lần: sheet Pivot 2 biến mất, file đúng từng byte như trước khi tạo.", async (s) => {
      const prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "the undo");
      await waitFor(() => (tabOf("Pivot 2") ? null : true), "the Pivot 2 tab gone", 10_000).catch(() => null);
      s.check(!tabOf("Pivot 2"), "the Pivot 2 tab is gone");
      s.check(sameBytes(await fileBytes(abs), beforeMonths), "the file is byte for byte what it was before the create");
    });

    await h.step("x-pivot-create-6", "Đích chồng lên dữ liệu: từ chối có lý do", "Mở Tạo pivot, chọn \"Sheet này tại ô\" B2 → Tạo pivot: thông báo lý do chồng lên dữ liệu, file không đổi.", async (s) => {
      const before = await fileBytes(abs);
      const d = await dialog();
      click(d.querySelector<HTMLElement>('[data-testid="canvas-pivot-here"]')!);
      const cell = d.querySelector<HTMLInputElement>('[data-testid="canvas-pivot-at"]')!;
      cell.value = "B2";
      cell.dispatchEvent(new Event("input", { bubbles: true }));
      await ok(d);
      const n = await waitFor(() => {
        const el = root().querySelector<HTMLElement>("[data-testid='canvas-notice']");
        return el && overlaps(el.textContent ?? "") ? el : null;
      }, "the refusal notice", 10_000).catch(() => null);
      s.check(!!n, `the notice reads "${n?.textContent?.trim() ?? ""}"`);
      await s.shot("refused");
      s.check(sameBytes(await fileBytes(abs), before), "the file is unchanged");
    });

    await h.step("x-pivot-create-7", readers.short, readers.text, async (s) => {
      const cells = ["Pivot!B4", "Pivot!B5", "Pivot!B7"];
      const want = ["110", "190", "450"];
      const r = await invoke<{ calamine: Record<string, string>; converted?: Record<string, string> | null; convertedSkip?: string | null }>("qa_xlsx_readers", { path: abs, cells });
      s.check(cells.every((c, i) => r.calamine[c] === want[i]), `calamine: ${JSON.stringify(r.calamine)}`);
      if (r.converted) s.check(cells.every((c, i) => r.converted![c] === want[i]), `converted copy: ${JSON.stringify(r.converted)}`);
      else s.check(false, `the converter did not run: ${r.convertedSkip}`);
    });
  },
});

export default pivotCreate();
