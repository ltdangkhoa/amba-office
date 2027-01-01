/**
 * Sort and AutoFilter in the canvas grid, against the real app on the synthetic `sort-filter-xlsx` (sheet "BCTC", header A1:F1, rows 2–6: Mã số, Chỉ tiêu, Nhóm,
 * Năm nay, Năm trước, Chênh lệch = Dn-En; H1 = D2 outside the block). A person drives the
 * grid with the right-click menu, keys and the ▾ popover; every check on a write reads the
 * file on disk (the host's tile of it and the sheet XML).
 */
import { byTestId, click, clickAt, frames, press, sleep, testId, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { cellPoint, clickCell, displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { menuItem } from "../cellMenu";
import type { Scenario } from "../scenario";

const FILE = "desk/BCTC.xlsx";
const SHEET = "BCTC";
const SHEET_XML = "xl/worksheets/sheet1.xml";
const ORIGINAL = ["110", "120", "130", "310", "410"];

const root = () => viewerRoot() as HTMLElement;
const buttons = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-btn"]'));
const button = (col: number) => root().querySelector<HTMLElement>(`[data-testid="canvas-filter-btn"][data-col="${col}"]`);
const popover = () => byTestId("canvas-filter-popover", root());
const items = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-item"]'));

/** Codes of rows 2–6 as the file on disk shows them. */
async function codes(f: SheetFile): Promise<string[]> {
  const t = await displayed(f, 1, 0, 5, 1);
  return [2, 3, 4, 5, 6].map((r) => t.get(`A${r}`)?.text ?? "");
}

async function sheetXml(abs: string): Promise<string> {
  return (await zipPart(abs, SHEET_XML)) ?? "";
}

/** 1-based rows of the sheet XML marked hidden. */
function hiddenRows(xml: string): number[] {
  return Array.from(xml.matchAll(/<row\b[^>]*>/g))
    .map((m) => m[0])
    .filter((tag) => /\bhidden="(1|true)"/.test(tag))
    .map((tag) => Number(/\br="(\d+)"/.exec(tag)?.[1] ?? 0));
}

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** Right-clicks cell (row, col) and runs the host menu's item `id`. */
async function menuOn(row: number, col: number, id: string) {
  await clickCell(row, col);
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  const item = await menuItem(id);
  if (item.hasAttribute("disabled")) throw new Error(`the menu item ${id} is disabled`);
  click(item);
  await frames(2);
}

/** Clicks the ▾ of column `col` where a person would. */
async function openButton(col: number) {
  const b = await waitFor(() => button(col), `the ▾ of column ${col}`, 8000);
  const r = b.getBoundingClientRect();
  clickAt(r.left + r.width / 2, r.top + r.height / 2);
  await waitFor(() => popover() && items().length > 1 && items(), "the filter popover's values", 8000);
}

/** Whether 0-based row `row` takes no height in the grid (it is hidden). */
function rowHiddenOnScreen(row: number): boolean {
  const g = grid();
  const geo = g.geometry.value;
  if (!geo) return false;
  const [b] = geo.boxes({ firstRow: row, lastRow: row, firstCol: 0, lastCol: 0 }, g.view.value);
  return !b || b.height < 1;
}

const scenario: Scenario = {
  ref: "x-sort-filter",
  title: "Sort and AutoFilter: right-click sort, undo, Ctrl+Shift+L, ▾ filter, clear",
  async run(h: Harness) {
    const p = await projectWith(h, "Sort filter QA", [["sort-filter-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };

    const sorted = await h.step(
      "x-sort-filter-1",
      "Sắp xếp giảm dần từ menu chuột phải",
      "Mở BCTC.xlsx, chuột phải vào ô D3 (Năm nay) và chọn \"Sắp xếp Z → A\": file trên đĩa có thứ tự dòng 410, 130, 310, 110, 120; dòng tiêu đề giữ nguyên; công thức Chênh lệch đi theo dòng mới (F2 = D2-E2 = 200); H1 = D2 không bị đổi.",
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        s.check((await codes(f)).join(",") === ORIGINAL.join(","), "the file starts in its original order");
        const prev = version();
        await menuOn(2, 3, "sort-desc");
        await settle(prev, "the sort");
        const got = await codes(f);
        s.check(got.join(",") === "410,130,310,110,120", `rows 2–6 read ${got.join(", ")}`);
        const t = await displayed(f, 0, 0, 2, 8);
        s.check(t.get("A1")?.text === "Mã số", "the header row stays");
        s.check(t.get("F2")?.text === "200", `F2 shows ${t.get("F2")?.text} (900 − 700)`);
        const xml = await sheetXml(abs);
        s.check(/<c r="F2"[^>]*><f>D2-E2<\/f>/.test(xml), "F2's formula points at its new row (D2-E2)");
        s.check(/<c r="F6"[^>]*><f>D6-E6<\/f>/.test(xml), "F6's formula points at its new row (D6-E6)");
        s.check(/<c r="H1"[^>]*><f>D2<\/f>/.test(xml), "H1 still reads D2: references from outside are not rewritten");
        await verified(s, abs, "after the sort");
        await s.shot("sorted");
      },
    );
    if (!sorted) {
      for (const id of ["x-sort-filter-2", "x-sort-filter-3", "x-sort-filter-4", "x-sort-filter-5", "x-sort-filter-6"]) h.skip(id, id, "", "skipped: step x-sort-filter-1 failed");
      return;
    }

    await h.step("x-sort-filter-2", "Hoàn tác sắp xếp bằng ⌘Z", "Bấm ⌘Z: file trở lại thứ tự 110, 120, 130, 310, 410 và F2 lại là D2-E2 của dòng Tiền.", async (s) => {
      const prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "the undo");
      const got = await codes(f);
      s.check(got.join(",") === ORIGINAL.join(","), `after ⌘Z rows 2–6 read ${got.join(", ")}`);
      const t = await displayed(f, 1, 5, 1, 1);
      s.check(t.get("F2")?.text === "100", `F2 shows ${t.get("F2")?.text} (500 − 400)`);
      await verified(s, abs, "after the undo");
    });

    await h.step("x-sort-filter-3", "Ctrl+Shift+L bật bộ lọc: hiện nút ▾", "Chọn ô B3 và bấm Ctrl+Shift+L: dòng tiêu đề A1:F1 có 6 nút ▾, file có <autoFilter ref=\"A1:F6\">.", async (s) => {
      await clickCell(2, 1);
      const prev = version();
      press("L", { ctrl: true, shift: true }, grid().el);
      await settle(prev, "the filter turned on");
      await waitFor(() => buttons().length === 6, "six ▾ buttons", 8000);
      s.check(buttons().length === 6, `${buttons().length} ▾ buttons on the header row`);
      const b = button(2)!.getBoundingClientRect();
      const head = cellPoint(0, 2);
      s.check(Math.abs(b.top + b.height / 2 - head.y) < 14, "the ▾ of C sits on the header row");
      s.check(buttons().every((x) => x.dataset.filtered === "0"), "no column filters yet");
      const xml = await sheetXml(abs);
      s.check(xml.includes('<autoFilter ref="A1:F6"/>'), "the file has <autoFilter ref=\"A1:F6\"/>");
      await verified(s, abs, "with the filter on");
      await s.shot("buttons");
    });

    await h.step("x-sort-filter-4", "Bỏ chọn một giá trị, OK: dòng bị ẩn", "Bấm ▾ ở cột Nhóm, bỏ chọn \"Nguồn vốn\", bấm OK: dòng 5 và 6 bị ẩn trong file và trên lưới, autoFilter ghi <filter val=\"Tài sản\"/>, nút ▾ hiện phễu lọc.", async (s) => {
      await openButton(2);
      const texts = items().map((e) => e.textContent?.trim() ?? "");
      s.check(texts.includes("Tài sản") && texts.includes("Nguồn vốn"), `the list shows ${texts.join(", ")}`);
      const bg = getComputedStyle(popover()!).backgroundColor;
      s.check(!/rgba\(.*,\s*0\)$/.test(bg) && bg !== "transparent", `the popover has a solid background (${bg})`);
      const nv = items().find((e) => e.textContent?.trim() === "Nguồn vốn");
      if (!nv) throw new Error("no Nguồn vốn item");
      click(nv);
      await frames(2);
      s.check(nv.getAttribute("aria-selected") === "false", "Nguồn vốn is unticked");
      await s.shot("popover");
      const prev = version();
      click(byTestId("canvas-filter-ok", root())!);
      await settle(prev, "the filter");
      const xml = await sheetXml(abs);
      const hidden = hiddenRows(xml);
      s.check(hidden.join(",") === "5,6", `hidden rows in the file: ${hidden.join(", ") || "none"}`);
      s.check(/<autoFilter ref="A1:F6"><filterColumn colId="2"><filters><filter val="Tài sản"\/><\/filters><\/filterColumn><\/autoFilter>/.test(xml), "autoFilter keeps only Tài sản in column C");
      await waitFor(() => rowHiddenOnScreen(4) && rowHiddenOnScreen(5), "rows 5 and 6 hidden on the grid", 6000).catch(() => false);
      s.check(rowHiddenOnScreen(4) && rowHiddenOnScreen(5), "rows 5 and 6 take no height on the grid");
      s.check(!rowHiddenOnScreen(3), "row 4 is still shown");
      await waitFor(() => button(2)?.dataset.filtered === "1", "the funnel on C", 6000).catch(() => false);
      s.check(button(2)?.dataset.filtered === "1", "the ▾ of column C shows the funnel");
      await verified(s, abs, "after filtering");
      await s.shot("filtered");
    });

    await h.step("x-sort-filter-5", "Xoá lọc: các dòng hiện lại", "Bấm ▾ ở cột Nhóm, chọn \"Xoá lọc ở cột này\": file không còn dòng ẩn, autoFilter vẫn còn nhưng không lọc cột nào. Bấm Ctrl+Shift+L lần nữa: autoFilter bị xoá khỏi file và các nút ▾ biến mất.", async (s) => {
      await openButton(2);
      let prev = version();
      click(await testId("canvas-filter-clear", root(), 5000));
      await settle(prev, "the cleared filter");
      let xml = await sheetXml(abs);
      s.check(hiddenRows(xml).length === 0, `hidden rows after clearing: ${hiddenRows(xml).join(", ") || "none"}`);
      s.check(xml.includes('<autoFilter ref="A1:F6"/>'), "the filter stays on without criteria");
      await waitFor(() => !rowHiddenOnScreen(4) && !rowHiddenOnScreen(5), "rows 5 and 6 back on the grid", 6000).catch(() => false);
      s.check(!rowHiddenOnScreen(4) && !rowHiddenOnScreen(5), "rows 5 and 6 are shown again");
      prev = version();
      await clickCell(2, 1);
      press("L", { ctrl: true, shift: true }, grid().el);
      await settle(prev, "the filter turned off");
      xml = await sheetXml(abs);
      s.check(!xml.includes("autoFilter"), "the file has no autoFilter");
      await waitFor(() => buttons().length === 0, "the ▾ buttons to go", 6000).catch(() => false);
      s.check(buttons().length === 0, "the ▾ buttons are gone");
      await sleep(100);
      await verified(s, abs, "at the end");
    });

    await h.step("x-sort-filter-6", "Sort by two columns", "Right-click D3 and choose \"Sort…\": by Nhóm A → Z, add a level, then by Năm nay Z → A, Sort. The rows read 410, 310, 130, 110, 120. One ⌘Z brings back 110, 120, 130, 310, 410.", async (s) => {
      let prev = version();
      await menuOn(2, 3, "sort-custom");
      const dialog = await testId("canvas-sort-dialog", document, 8000);
      const pick = (id: string, value: string) => {
        const select = byTestId(id, dialog) as HTMLSelectElement;
        select.value = value;
        select.dispatchEvent(new Event("change", { bubbles: true }));
      };
      pick("canvas-sort-col", "2");
      click(byTestId("canvas-sort-add", dialog)!);
      await frames(2);
      pick("canvas-sort-then-col", "3");
      (byTestId("canvas-sort-then-order", dialog) as HTMLSelectElement).selectedIndex = 1;
      byTestId("canvas-sort-then-order", dialog)!.dispatchEvent(new Event("change", { bubbles: true }));
      await frames(2);
      await s.shot("two levels");
      click(byTestId("canvas-sort-ok", dialog)!);
      await settle(prev, "the sort");
      let got = (await codes(f)).join(",");
      s.check(got === "410,310,130,110,120", `rows 2–6 read ${got}`);
      await verified(s, abs, "after the sort by two columns");
      prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "the undo");
      got = (await codes(f)).join(",");
      s.check(got === ORIGINAL.join(","), `after ⌘Z rows 2–6 read ${got}`);
    });
  },
};

export default scenario;
