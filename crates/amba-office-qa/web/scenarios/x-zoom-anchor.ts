/**
 * "Thu phóng bằng bánh xe theo con trỏ và gõ số có ký hiệu tiền", against the
 * real app on the synthetic `freeze-xlsx` (sheet "Lưới", 120 rows × 40 columns, every cell reads
 * R<row>C<column>). ⌘ + wheel keeps the sheet point under the pointer (cell F20) under it, with
 * and without a frozen pane (and over the frozen area the pane edge is the anchor); typing
 * `1.500.000 ₫` and `$12.5` stores numbers and gives the cell a currency format. Writes are read
 * back from the host (its tile and its cell format).
 */
import { byTestId, click, frames, press, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { cellPoint, clickCell, displayed, engineFormat, grid, gridKey, settle, version, zoomOf, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { menuItem } from "../cellMenu";
import type { Scenario } from "../scenario";

const FILE = "desk/Luoi.xlsx";
const SHEET = "Lưới";
const F20 = { row: 19, col: 5 };

/** The cell and the sheet point (content pixels) under the client position (x, y), as the grid reads it. */
function under(x: number, y: number) {
  const g = grid();
  const geo = g.geometry.value!;
  const r = g.el.getBoundingClientRect();
  const z = zoomOf(g);
  const vx = (x - r.left - g.el.clientLeft) / z;
  const vy = (y - r.top - g.el.clientTop) / z;
  const v = g.view.value;
  const hit = geo.hit(vx, vy, v);
  return {
    area: hit.area,
    row: "row" in hit ? hit.row : -1,
    col: "col" in hit ? hit.col : -1,
    px: vx < geo.headerW + geo.frozenW ? vx : vx + v.scrollLeft,
    py: vy < geo.headerH + geo.frozenH ? vy : vy + v.scrollTop,
  };
}

/** ⌘ + wheel zooming in (deltaY < 0) or out at the client position, like a trackpad pinch or a mouse wheel. */
async function wheelAt(x: number, y: number, deltaY: number) {
  const ev = new WheelEvent("wheel", { deltaY, metaKey: true, clientX: x, clientY: y, bubbles: true, cancelable: true });
  grid().el.dispatchEvent(ev);
  await sleep(120);
  await frames(3);
  return ev;
}

async function stored(f: SheetFile, row: number, col: number): Promise<{ kind: string; value: unknown }> {
  const c = (await displayed(f, row, col, 1, 1)).get(`${String.fromCharCode(65 + col)}${row + 1}`);
  const v = c?.value as { kind: string; value?: unknown } | undefined;
  return { kind: v?.kind ?? "empty", value: v?.value };
}

/** Types `text` into cell (row, col) with the cell editor and commits with Enter. */
async function typeInto(row: number, col: number, text: string) {
  await clickCell(row, col);
  const prev = version();
  press("1", {}, grid().el);
  const ed = await testId("canvas-cell-editor", document, 5000);
  (ed as HTMLTextAreaElement).value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(100);
  press("Enter", {}, ed);
  await settle(prev, `typing ${text}`);
  await waitFor(() => !byTestId("canvas-cell-editor"), "the editor to close", 5000).catch(() => {});
}

async function menuOn(row: number, col: number, id: string) {
  await clickCell(row, col);
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  const item = await menuItem(id);
  if (item.hasAttribute("disabled")) throw new Error(`the menu item ${id} is disabled`);
  click(item);
  await frames(2);
}

const frozenOf = () => {
  const geo = grid().geometry.value;
  return geo ? [geo.frozenRows, geo.frozenCols].join("x") : "";
};

const scenario: Scenario = {
  ref: "x-zoom-anchor",
  title: "Zoom anchored at the pointer (⌘ + wheel over F20, with a frozen pane) and typing 1.500.000 ₫ and $12.5",
  async run(h: Harness) {
    const p = await projectWith(h, "Zoom anchor QA", [["freeze-xlsx", FILE]]);
    const file: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };

    await h.step("x-zoom-anchor-1", "⌘ + lăn chuột trên ô F20: F20 vẫn dưới con trỏ", "Mở Luoi.xlsx, đặt con trỏ chuột lên ô F20 rồi giữ ⌘ và lăn chuột để phóng to vài lần: ô F20 vẫn nằm ngay dưới con trỏ (lưới không nhảy về góc trên trái).", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      const at = cellPoint(F20.row, F20.col);
      const before = under(at.x, at.y);
      s.check(before.row === F20.row && before.col === F20.col, `the pointer starts over row ${before.row + 1}, column ${before.col + 1}`);
      for (let i = 0; i < 4; i++) {
        const ev = await wheelAt(at.x, at.y, -150);
        s.check(ev.defaultPrevented, `wheel ${i + 1} is taken by the grid`);
      }
      const z = zoomOf();
      s.check(z > 1.4, `the grid zoomed in (${Math.round(z * 100)} %)`);
      const after = under(at.x, at.y);
      s.check(after.row === F20.row && after.col === F20.col, `F20 is still under the pointer (row ${after.row + 1}, column ${after.col + 1})`);
      s.check(Math.abs(after.px - before.px) < 1.5 && Math.abs(after.py - before.py) < 1.5, `the sheet point under the pointer moved by ${(after.px - before.px).toFixed(2)}, ${(after.py - before.py).toFixed(2)} px`);
      await s.shot("zoom-anchor-in");
      // Zooming out at the same place keeps it too (as long as the sheet does not run out at the top left).
      const mid = under(at.x, at.y);
      await wheelAt(at.x, at.y, 100);
      const out = under(at.x, at.y);
      s.check(zoomOf() < z, `the grid zoomed out (${Math.round(zoomOf() * 100)} %)`);
      s.check(out.row === mid.row && out.col === mid.col, `the cell under the pointer stays (row ${out.row + 1}, column ${out.col + 1})`);
    });

    await h.step("x-zoom-anchor-2", "Gõ 1.500.000 ₫: lưu số 1500000 có định dạng ₫", "Bấm ⌘0 về 100%, chọn ô K2, gõ \"1.500.000 ₫\" rồi Enter: file lưu số 1500000 (không phải chữ) và ô có định dạng tiền ₫ (#,##0 ₫).", async (s) => {
      await gridKey("0", { meta: true });
      await waitFor(() => Math.abs(zoomOf() - 1) < 0.001, "the zoom to return to 100 %", 4000).catch(() => false);
      grid().scrollTo?.(0, 0);
      await frames(3);
      await typeInto(1, 10, "1.500.000 ₫");
      const c = await stored(file, 1, 10);
      s.check(c.kind === "number" && c.value === 1_500_000, `K2 is ${c.kind} ${String(c.value)}`);
      const fmt = (await engineFormat(file, 1, 10)).numFormat;
      s.check(fmt.includes("₫") && fmt.includes("#,##0"), `K2 has the format ${fmt}`);
      await s.shot("typed-vnd");
    });

    await h.step("x-zoom-anchor-3", "Gõ $12.5: lưu số 12.5 có định dạng $", "Chọn ô K3, gõ \"$12.5\" rồi Enter: file lưu số 12.5 và ô có định dạng $ ($#,##0.00). Gõ \"5đ khác\" vào K4: vẫn là chữ.", async (s) => {
      await typeInto(2, 10, "$12.5");
      const c = await stored(file, 2, 10);
      s.check(c.kind === "number" && c.value === 12.5, `K3 is ${c.kind} ${String(c.value)}`);
      const fmt = (await engineFormat(file, 2, 10)).numFormat;
      s.check(fmt.includes("$") && fmt.includes("0.00"), `K3 has the format ${fmt}`);
      await typeInto(3, 10, "5đ khác");
      const t = await stored(file, 3, 10);
      s.check(t.kind === "text" && t.value === "5đ khác", `K4 is ${t.kind} ${JSON.stringify(t.value)}`);
    });

    await h.step("x-zoom-anchor-4", "Có cố định dòng/cột: lăn ⌘ vẫn giữ F20, trên vùng cố định thì giữ nguyên", "Chuột phải ô B2 và chọn \"Cố định dòng/cột tại ô này\", cuộn xuống một chút rồi giữ ⌘ và lăn chuột trên ô F20: F20 vẫn dưới con trỏ, dòng 1 và cột A vẫn cố định. Lăn ⌘ trên ô A1 (vùng cố định): vị trí cuộn không đổi.", async (s) => {
      await gridKey("0", { meta: true });
      grid().scrollTo?.(0, 0);
      await frames(3);
      const prev = version();
      await menuOn(1, 1, "freeze-at");
      await settle(prev, "the freeze");
      await waitFor(() => frozenOf() === "1x1", "the grid to freeze row 1 and column A", 8000).catch(() => false);
      s.check(frozenOf() === "1x1", `the grid freezes ${frozenOf()} (rows × columns)`);
      const g = grid();
      g.scrollTo?.(120, 160);
      await sleep(200);
      await frames(3);
      const at = cellPoint(F20.row, F20.col);
      const before = under(at.x, at.y);
      s.check(before.row === F20.row && before.col === F20.col, `the pointer starts over row ${before.row + 1}, column ${before.col + 1}`);
      for (let i = 0; i < 3; i++) {
        await wheelAt(at.x, at.y, -150);
        const v = g.view.value;
        s.note(`wheel ${i + 1}: zoom ${zoomOf().toFixed(3)}, scroll ${v.scrollLeft.toFixed(1)}, ${v.scrollTop.toFixed(1)} (DOM ${g.el.scrollLeft.toFixed(1)}, ${g.el.scrollTop.toFixed(1)})`);
      }
      s.check(zoomOf() > 1.3, `the grid zoomed in (${Math.round(zoomOf() * 100)} %)`);
      const after = under(at.x, at.y);
      s.check(after.row === F20.row && after.col === F20.col, `F20 is still under the pointer (row ${after.row + 1}, column ${after.col + 1})`);
      s.check(Math.abs(after.px - before.px) < 1.5 && Math.abs(after.py - before.py) < 1.5, `the sheet point under the pointer moved by ${(after.px - before.px).toFixed(2)}, ${(after.py - before.py).toFixed(2)} px`);
      s.check(frozenOf() === "1x1", `the freeze stays ${frozenOf()}`);
      await s.shot("zoom-anchor-frozen");
      // Over the frozen area the pane edge is the anchor: the scroll does not change.
      const v0 = { left: g.view.value.scrollLeft, top: g.view.value.scrollTop };
      const a1 = cellPoint(0, 0);
      await wheelAt(a1.x, a1.y, -150);
      const v1 = { left: g.view.value.scrollLeft, top: g.view.value.scrollTop };
      s.check(Math.abs(v1.left - v0.left) < 1.5 && Math.abs(v1.top - v0.top) < 1.5, `over A1 the scroll stays (${v0.left.toFixed(1)}, ${v0.top.toFixed(1)}) → (${v1.left.toFixed(1)}, ${v1.top.toFixed(1)})`);
      s.check(!!byTestId("canvas-zoom-control", document), "the zoom control is still shown");
    });
  },
};

export default scenario;
