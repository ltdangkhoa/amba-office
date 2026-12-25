/**
 * Freeze panes and zoom in the canvas grid, against the real app on the
 * synthetic `freeze-xlsx` (sheet "Lưới", 120 rows × 40 columns, nothing frozen, every cell
 * reads R<row>C<column>). A person drives the grid with the right-click menu, the wheel and
 * the zoom control; every check on a write reads the file on disk.
 */
import { click, frames, sleep, testId, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { cellPoint, clickCell, grid, gridKey, settle, version, viewerRoot, zoomInPlace, zoomOf, zoomPicker, zoomPlace } from "../grid";
import type { Harness, StepContext } from "../harness";
import { menuItem } from "../cellMenu";
import type { Scenario } from "../scenario";

const FILE = "desk/Luoi.xlsx";
const SHEET_XML = "xl/worksheets/sheet1.xml";

const root = () => viewerRoot() as HTMLElement;
const sheetXml = async (abs: string) => (await zipPart(abs, SHEET_XML)) ?? "";
const select = zoomPicker;
/** Picks a preset of the zoom list, as a person does. */
function pick(value: string) {
  const el = select()!;
  el.value = value;
  el.dispatchEvent(new Event("change", { bubbles: true }));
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

const frozenOf = () => {
  const geo = grid().geometry.value;
  return geo ? [geo.frozenRows, geo.frozenCols].join("x") : "";
};

/** Screen positions of A1, B2 and the cells of rows 1–2 / columns A–B, as the grid places them. */
const anchors = () => [cellPoint(0, 0), cellPoint(1, 0), cellPoint(0, 1), cellPoint(1, 1)].map((p) => `${Math.round(p.x)},${Math.round(p.y)}`).join(" ");

/** The canvas pixel at view point (x, y), as "r,g,b". */
function pixelAt(x: number, y: number): [number, number, number] {
  const c = root().querySelector<HTMLCanvasElement>("canvas.canvas-paper")!;
  const ctx = c.getContext("2d")!;
  const k = c.width / grid().view.value.width;
  const d = ctx.getImageData(Math.floor(x * k), Math.floor(y * k), 1, 1).data;
  return [d[0], d[1], d[2]];
}

const scenario: Scenario = {
  ref: "x-freeze-zoom",
  title: "Freeze panes and zoom: freeze at C3 from the menu, scroll, unfreeze, zoom 150 % and ⌘0",
  async run(h: Harness) {
    const p = await projectWith(h, "Freeze zoom QA", [["freeze-xlsx", FILE]]);
    const abs = p.abs(FILE);

    const frozen = await h.step(
      "x-freeze-zoom-1",
      "Cố định tại ô C3, cuộn xuống và sang phải",
      "Mở Luoi.xlsx, chuột phải vào ô C3 và chọn \"Cố định dòng/cột tại ô này\": dòng 1–2 và cột A–B được cố định, đường phân cách hiện rõ. Cuộn xuống và sang phải: các ô tiêu đề dòng 1–2 và cột A–B vẫn nằm đúng vị trí trên màn hình.",
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        s.check(frozenOf() === "0x0", `the file starts unfrozen (${frozenOf()})`);
        const prev = version();
        await menuOn(2, 2, "freeze-at");
        await settle(prev, "the freeze");
        await waitFor(() => frozenOf() === "2x2", "the grid to freeze rows 1–2 and columns A–B", 8000).catch(() => false);
        s.check(frozenOf() === "2x2", `the grid freezes ${frozenOf()} (rows × columns)`);
        const before = anchors();
        const g = grid();
        g.scrollTo?.(900, 1200);
        await sleep(200);
        await frames(3);
        s.check(g.view.value.scrollTop > 400 && g.view.value.scrollLeft > 400, `the sheet scrolled to ${Math.round(g.view.value.scrollLeft)}, ${Math.round(g.view.value.scrollTop)}`);
        const after = anchors();
        s.check(before === after, `rows 1–2 and columns A–B stay put (${before}) → (${after})`);
        // The dividers: a darker line under row 2 and right of column B, over the scrolling cells.
        const geo = g.geometry.value!;
        const below = pixelAt(geo.headerW + geo.frozenW + 40, geo.headerH + geo.frozenH - 1);
        const right = pixelAt(geo.headerW + geo.frozenW - 1, geo.headerH + geo.frozenH + 40);
        const dark = (c: number[]) => c[0] + c[1] + c[2] < 480;
        s.check(dark(below), `the line under row 2 is drawn (${below.join(",")})`);
        s.check(dark(right), `the line right of column B is drawn (${right.join(",")})`);
        await s.shot("frozen-scrolled");
      },
    );
    if (!frozen) {
      for (const id of ["x-freeze-zoom-2", "x-freeze-zoom-3", "x-freeze-zoom-4", "x-freeze-zoom-5"]) h.skip(id, id, "", "skipped: step x-freeze-zoom-1 failed");
      return;
    }

    await h.step("x-freeze-zoom-2", "File trên đĩa có pane frozen", "Đọc xl/worksheets/sheet1.xml: có <pane xSplit=\"2\" ySplit=\"2\" topLeftCell=\"C3\" activePane=\"bottomRight\" state=\"frozen\"/>, ghi đúng chuẩn; công cụ kiểm tra Office không báo lỗi.", async (s) => {
      const xml = await sheetXml(abs);
      s.check(/<pane [^>]*state="frozen"/.test(xml), "the file has pane state=\"frozen\"");
      s.check(/<pane xSplit="2" ySplit="2" topLeftCell="C3" activePane="bottomRight" state="frozen"\/>/.test(xml), "the pane splits after column B and row 2 (C3)");
      await verified(s, abs, "with the freeze");
    });

    await h.step("x-freeze-zoom-3", "Bỏ cố định: pane bị xoá khỏi file", "Chuột phải vào ô F10 và chọn \"Bỏ cố định\": lưới không còn dòng/cột cố định và file không còn <pane>.", async (s) => {
      grid().scrollTo?.(0, 0);
      await sleep(200);
      await frames(3);
      const prev = version();
      await menuOn(9, 5, "unfreeze");
      await settle(prev, "the unfreeze");
      await waitFor(() => frozenOf() === "0x0", "the grid to unfreeze", 8000).catch(() => false);
      s.check(frozenOf() === "0x0", `the grid shows ${frozenOf()} frozen`);
      const xml = await sheetXml(abs);
      s.check(!xml.includes("<pane"), "the file has no <pane>");
      s.check(!xml.includes('state="frozen"'), "nothing in the file says frozen");
      await verified(s, abs, "after the unfreeze");
    });

    await h.step("x-freeze-zoom-4", "Thu phóng 150% bằng ô chọn, bấm một ô", "Về đầu trang tính, chọn 125% rồi 150% trong ô thu phóng ở tiêu đề file: ô chọn hiện 150%. Bấm vào ô E6: ô E6 được chọn đúng (vùng chọn và lưới khớp nhau).", async (s) => {
      grid().scrollTo?.(0, 0);
      await frames(3);
      s.check(zoomInPlace(select()), `the zoom control sits in the ${zoomPlace()}`);
      s.check(select()?.value === "100", `the control starts at ${select()?.value}%`);
      pick("125");
      await frames(2);
      pick("150");
      await waitFor(() => select()?.value === "150", "the control to read 150%", 4000).catch(() => false);
      await sleep(150);
      await frames(2);
      s.check(select()?.value === "150", `the control reads ${select()?.value}%`);
      s.check(Math.abs(zoomOf() - 1.5) < 0.001, `the grid zoom is ${zoomOf()}`);
      await clickCell(5, 4);
      const a = grid().active.value;
      s.check(a.row === 5 && a.col === 4, `clicking E6 at 150% selects row ${a.row + 1}, column ${a.col + 1}`);
      // The selection box sits on the cell the pointer hit.
      const box = root().querySelector<HTMLElement>(".sel-active");
      const rect = box?.getBoundingClientRect();
      const pt = cellPoint(5, 4);
      s.check(!!rect && pt.x >= rect.left && pt.x <= rect.right && pt.y >= rect.top && pt.y <= rect.bottom, "the selection box is drawn over the clicked cell");
      await s.shot("zoom-150");
    });

    await h.step("x-freeze-zoom-5", "⌘0 về 100%", "Bấm ⌘0 trên lưới: thu phóng trở về 100% và bấm một ô vẫn chọn đúng ô.", async (s) => {
      await gridKey("0", { meta: true });
      await waitFor(() => select()?.value === "100", "the control to read 100%", 4000).catch(() => false);
      await sleep(150);
      s.check(select()?.value === "100", `the control reads ${select()?.value}%`);
      s.check(Math.abs(zoomOf() - 1) < 0.001, `the grid zoom is ${zoomOf()}`);
      await clickCell(3, 2);
      const a = grid().active.value;
      s.check(a.row === 3 && a.col === 2, `clicking C4 at 100% selects row ${a.row + 1}, column ${a.col + 1}`);
    });
  },
};

export default scenario;
