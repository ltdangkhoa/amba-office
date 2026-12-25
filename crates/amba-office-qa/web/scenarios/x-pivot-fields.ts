/**
 * The field panel of a pivot, on `pivot-source-xlsx` (`Data!A1:D9`: Region, Product, Date, Amount;
 * East 110, North 100, South 150, total 360), the real-format `pivot-xlsx` and `pivot-dated-xlsx`
 * (dates grouped by Years › Months). A pivot is created and the panel opens; fields are dragged to
 * the rows and the columns, the value becomes an average, a second value is added, dates are
 * grouped by quarter, the layout becomes tabular, one change is undone with ⌘Z, the file is
 * reopened and the pivot refreshed; on the real-format pivot a field is moved and the pivot
 * refreshed; a chip is moved with the keyboard only; the pivot of years and months keeps its
 * groups while a field is moved, a value added and a filter set, and ⌘Z restores the bytes.
 */
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { cellPoint, clickCell, displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { host } from "../host";
import { menuItem } from "../cellMenu";
import type { Scenario } from "../scenario";

const FILE = "desk/Source.xlsx";
const OTHER = "desk/Pivot.xlsx";
const DATED = "desk/SalesByMonth.xlsx";

const root = () => viewerRoot() as HTMLElement;
const panelEl = () => root().querySelector<HTMLElement>('[data-testid="canvas-pivot-fields"]');
const q = (id: string) => panelEl()?.querySelector<HTMLElement>(`[data-testid="${id}"]`) ?? null;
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

/** Drags `from` (a field of the list or a chip) onto `to` (a zone or a chip). */
function drag(from: HTMLElement, to: HTMLElement) {
  const dt = new DataTransfer();
  from.dispatchEvent(new DragEvent("dragstart", { bubbles: true, cancelable: true, dataTransfer: dt }));
  to.dispatchEvent(new DragEvent("dragover", { bubbles: true, cancelable: true, dataTransfer: dt }));
  to.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: dt }));
  from.dispatchEvent(new DragEvent("dragend", { bubbles: true, dataTransfer: dt }));
}

const field = (name: string) => panelEl()!.querySelector<HTMLElement>(`[data-field="${name}"]`)!;

/** Runs one panel change and waits for its write (debounce, edit). */
async function change(what: string, act: () => void) {
  const v0 = version();
  act();
  await settle(v0, what);
  await sleep(300);
}

const scenario: Scenario = {
  ref: "x-pivot-fields",
  title: "Bảng trường pivot",
  async run(h: Harness) {
    const p = await projectWith(h, "Pivot fields QA", [
      ["pivot-source-xlsx", FILE],
      ["pivot-xlsx", OTHER],
      ["pivot-dated-xlsx", DATED, ["x-pivot-fields-12"]],
    ]);
    const panel = (file = FILE, sheet = "Pivot") => host().pivotPanel({ projectId: p.project.id, path: file, sheet }, "PivotTable1").then((r) => r.panel);
    const at = async (rows: number, cols: number) => {
      const t = await displayed({ projectId: p.project.id, path: FILE, sheet: "Pivot" } as SheetFile, 2, 0, rows, cols);
      return (a1: string) => t.get(a1)?.text ?? "";
    };

    const opened = await h.step("x-pivot-fields-1", "Tạo pivot: bảng trường mở", "Mở Source.xlsx, chuột phải B3 → \"Tạo pivot từ vùng chọn…\" → Tạo pivot: sheet Pivot hiện, bảng \"Trường pivot\" mở bên phải với Region ở Hàng.", async (s) => {
      await open(FILE);
      await showSheet("Data");
      click(await menuOn(2, 1, "pivot-create"));
      const d = (await testId("canvas-pivot-dialog", document, 10_000)) as HTMLElement;
      const v0 = version();
      await frames(2);
      click(d.querySelector<HTMLElement>('[data-testid="canvas-pivot-ok"]')!);
      await settle(v0, "the create");
      await waitFor(() => q("canvas-pivot-chip-rows-0"), "the panel with a Hàng chip", 10_000);
      s.check(q("canvas-pivot-fields-help") !== null, "the panel has its [?] tip");
      s.check(q("canvas-pivot-chip-rows-0")!.textContent!.includes("Region"), "Region sits in Hàng");
      // Docked, not floating: the grid ends where the panel starts, so no cell hides under it.
      const gridBox = grid().el.getBoundingClientRect();
      const panelBox = panelEl()!.getBoundingClientRect();
      s.check(gridBox.right <= panelBox.left + 1, `the panel shrinks the grid (grid right ${Math.round(gridBox.right)}, panel left ${Math.round(panelBox.left)})`);
      await s.shot("panel");
    });
    if (!opened) {
      for (let i = 2; i <= 12; i++) h.skip(`x-pivot-fields-${i}`, `x-pivot-fields-${i}`, "", "skipped: step x-pivot-fields-1 failed");
      return;
    }

    await h.step("x-pivot-fields-2", "Kéo Product vào Hàng", "Kéo Product từ danh sách vào vùng Hàng: dưới East hiện Coffee 40, Tea 70.", async (s) => {
      await change("the Hàng drop", () => drag(field("Product"), q("canvas-pivot-zone-rows")!));
      const c = await at(10, 2);
      s.check(c("A4") === "East" && c("A5") === "Coffee" && c("B5") === "40", `A4..B5 ${c("A4")},${c("A5")},${c("B5")}`);
    });

    await h.step("x-pivot-fields-3", "Kéo Product sang Cột", "Kéo chip Product từ Hàng sang Cột: hàng tiêu đề cột hiện Coffee, Juice, Tea.", async (s) => {
      await change("the Cột drop", () => drag(q("canvas-pivot-chip-rows-1")!, q("canvas-pivot-zone-cols")!));
      const c = await at(4, 5);
      s.check(c("B3") === "Column Labels" && c("B4") === "Coffee", `B3 ${c("B3")}, B4 ${c("B4")}`);
    });

    await h.step("x-pivot-fields-4", "Đổi giá trị sang Trung bình", "Menu ⋯ của chip giá trị → Trung bình: ô A3 thành Average of Amount, East · Tea = 70.", async (s) => {
      click(q("canvas-pivot-chip-menu-values-0")!);
      await frames(2);
      await change("the average", () => click(q("canvas-pivot-agg-average")!));
      const c = await at(4, 5);
      s.check(c("A3") === "Average of Amount" && c("D5") === "70", `A3 ${c("A3")}, D5 ${c("D5")}`);
    });

    await h.step("x-pivot-fields-5", "Thêm giá trị thứ hai", "Kéo Amount vào Giá trị: có hai giá trị (Trung bình, Tổng).", async (s) => {
      await change("the second value", () => drag(field("Amount"), q("canvas-pivot-zone-values")!));
      const v = (await panel()).values;
      s.check(v.length === 2 && v[0].agg === "average" && v[1].agg === "sum", `values ${JSON.stringify(v)}`);
    });

    await h.step("x-pivot-fields-6", "Nhóm ngày theo quý", "Kéo Date vào Hàng, menu ⋯ của chip Date → Quý: Date nhóm theo quý.", async (s) => {
      await change("the Date drop", () => drag(field("Date"), q("canvas-pivot-zone-rows")!));
      click(q("canvas-pivot-chip-menu-rows-1")!);
      await frames(2);
      await change("the quarters", () => click(q("canvas-pivot-group-quarters")!));
      const r = (await panel()).rows;
      s.check(r[1]?.field === "Date" && r[1]?.group === "quarters", `rows ${JSON.stringify(r)}`);
    });

    await h.step("x-pivot-fields-7", "Bố cục Bảng", "Chọn Bố cục = Bảng: pivot dạng bảng, Region thành tiêu đề cột A.", async (s) => {
      const sel = q("canvas-pivot-layout") as HTMLSelectElement;
      await change("the layout", () => {
        sel.value = "tabular";
        sel.dispatchEvent(new Event("change", { bubbles: true }));
      });
      s.check((await panel()).layout === "tabular", "layout tabular");
    });

    await h.step("x-pivot-fields-8", "⌘Z hoàn tác một thay đổi", "Bấm ⌘Z trên lưới: bố cục về Gọn, nhóm quý vẫn còn.", async (s) => {
      const v0 = version();
      await gridKey("z", { meta: true });
      await settle(v0, "the undo");
      const pn = await panel();
      s.check(pn.layout === "compact" && pn.rows[1]?.group === "quarters", `layout ${pn.layout}, rows ${JSON.stringify(pn.rows)}`);
    });

    await h.step("x-pivot-fields-9", "Lưu, mở lại, làm mới: như cũ", "Mở file khác rồi mở lại Source.xlsx, Làm mới pivot: các ô pivot không đổi.", async (s) => {
      const before = await at(12, 8);
      const cells = ["A3", "A5", "B5", "C5", "B6"].map(before);
      await open(OTHER);
      await open(FILE);
      await showSheet("Pivot");
      const v0 = version();
      await host().refreshPivot({ projectId: p.project.id, path: FILE, sheet: "Pivot" }, "PivotTable1", v0!);
      await settle(v0, "the refresh");
      const after = ["A3", "A5", "B5", "C5", "B6"].map(await at(12, 8));
      s.check(JSON.stringify(cells) === JSON.stringify(after), `before ${cells} after ${after}`);
    });

    await h.step("x-pivot-fields-10", "Pivot định dạng thật: chuyển trường, vẫn làm mới được", "Mở Pivot.xlsx, chuột phải B6 của Pivot → \"Trường pivot…\"; menu ⋯ của Product → Chuyển tới Lọc: pivot vẫn làm mới được.", async (s) => {
      await open(OTHER);
      await showSheet("Pivot");
      click(await menuOn(5, 1, "pivot-fields"));
      await waitFor(() => q("canvas-pivot-chip-rows-1"), "the panel on PivotTable1", 10_000);
      click(q("canvas-pivot-chip-menu-rows-1")!);
      await frames(2);
      const v0 = version();
      click(q("canvas-pivot-move-filters")!);
      await settle(v0, "the move");
      await sleep(300);
      const pn = await panel(OTHER);
      s.check(pn.filters.includes("Product"), `filters ${pn.filters}`);
      const l = await host().pivots({ projectId: p.project.id, path: OTHER });
      s.check(l.pivots[0]?.refreshable === true, `refreshable ${JSON.stringify(l.pivots)}`);
    });

    await h.step("x-pivot-fields-11", "Chuyển trường chỉ bằng bàn phím", "Mở lại Source.xlsx, mở Trường pivot; Tab tới chip Region ở Hàng, bấm → : Date lên trước Region.", async (s) => {
      await open(FILE);
      await showSheet("Pivot");
      click(await menuOn(4, 0, "pivot-fields"));
      const chip = await waitFor(() => q("canvas-pivot-chip-rows-0"), "the Hàng chip", 10_000);
      // Tabs stay mounted, so the panel from step 9 is still open and its chip exists before
      // the menu's reload lands; a key pressed earlier is overwritten by that reload.
      await panel();
      await frames(2);
      chip.focus();
      const v0 = version();
      const why = `rows ${(await panel()).rows.map((a) => a.field)}, chips ${panelEl()!.querySelectorAll('[data-chip^="rows-"]').length}, focused ${document.activeElement === chip}, connected ${chip.isConnected}, panels ${document.querySelectorAll('[data-testid="canvas-pivot-fields"]').length}`;
      press("ArrowRight", {}, chip);
      await settle(v0, `the keyboard move (${why})`);
      const r = (await panel()).rows.map((a) => a.field);
      s.check(r.join(",") === "Date,Region", `rows ${r}`);
      press("Escape", {}, panelEl()!);
    });

    await h.step("x-pivot-fields-12", "Pivot nhóm theo năm và tháng: đổi trường, thêm giá trị, đặt lọc; nhóm còn nguyên", "Mở SalesByMonth.xlsx, chuột phải A5 của Pivot → \"Trường pivot…\". Kéo Years sang Cột: 2024 và 2025 thành cột, Jan = 15, 30, tổng 45. Kéo Amount vào Giá trị: có hai giá trị. Menu ⋯ của Years → Chuyển tới Lọc: A1 là Years. Sau mỗi bước Date vẫn nhóm theo tháng, Years theo năm. ⌘Z ba lần: mỗi lần file về đúng từng byte của bước trước.", async (s) => {
      const abs = p.abs(DATED);
      await open(DATED);
      await showSheet("Pivot");
      click(await menuOn(4, 0, "pivot-fields"));
      await waitFor(() => q("canvas-pivot-chip-rows-1"), "the panel on the dated pivot", 10_000);
      const groups = async () => {
        const { rows, cols } = await panel(DATED);
        const names = (axis: typeof rows) => axis.map((a) => `${a.field}:${a.group}`).join(",");
        return `${names(rows)} | ${names(cols)}`;
      };
      const cells = async () => {
        const t = await displayed({ projectId: p.project.id, path: DATED, sheet: "Pivot" }, 0, 0, 12, 8);
        return (a1: string) => t.get(a1)?.text ?? "";
      };
      const states = [await fileBytes(abs)];
      const changed = async (what: string, act: () => void) => {
        await change(what, act);
        states.push(await fileBytes(abs));
      };
      s.must((await groups()) === "Years:years,Date:months | ", `the groups at first: ${await groups()}`);

      await changed("the years to Cột", () => drag(q("canvas-pivot-chip-rows-0")!, q("canvas-pivot-zone-cols")!));
      s.check((await groups()) === "Date:months | Years:years", `after the move: ${await groups()}`);
      let c = await cells();
      const jan = ["B4", "C4", "A5", "B5", "C5", "D5"].map(c).join(",");
      s.check(jan === "2024,2025,Jan,15,30,45", `the months by year: ${jan}`);

      await changed("the second value", () => drag(field("Amount"), q("canvas-pivot-zone-values")!));
      s.check((await groups()) === "Date:months | Years:years" && (await panel(DATED)).values.length === 2, `after the second value: ${await groups()}, ${(await panel(DATED)).values.length} values`);

      click(q("canvas-pivot-chip-menu-cols-0")!);
      await frames(2);
      await changed("the filter", () => click(q("canvas-pivot-move-filters")!));
      const pn = await panel(DATED);
      s.check((await groups()).startsWith("Date:months | ") && pn.filters.join() === "Years", `after the filter: ${await groups()}, filters ${pn.filters}`);
      c = await cells();
      s.check(c("A1") === "Years", `A1 = ${c("A1")}`);
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
      await s.shot("groups");

      for (let i = states.length - 1; i >= 1; i--) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `undo ${states.length - i}`);
        s.check(sameBytes(await fileBytes(abs), states[i - 1]), `⌘Z ${states.length - i} gives back the bytes of before`);
      }
      s.check((await groups()) === "Years:years,Date:months | ", `the groups at the end: ${await groups()}`);
    });
  },
};

export default scenario;
