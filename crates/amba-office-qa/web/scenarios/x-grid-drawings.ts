/**
 * Drawings on the grid. `Drawings.xlsx` (sheet `Hình`): a red PNG over B2:D6, a text box "Ghi chú
 * QA" over F2:H6 and a green rectangle over B9:D12. `Ghi chu.xls`: a text box over F2:H6 and an
 * oval. `Bieu do.xls`: a BIFF column chart over E2:K16. `Hinh khoi.xls`: a group of a red rectangle
 * and a blue arrow over B2:F12 with a callout text box and a freeform. Colours are read from the
 * canvas pixels; objects from the grid's drawing layer. Then: drag a picture, resize a shape with a
 * handle, move a group and delete a picture in .xls (`Hinh anh.xls`), and a BIFF pie with varied
 * colours and data labels (`Banh.xls`).
 */
import { drag, frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { clickCell, dragCells, grid, gridKey, nextVersion, version, viewerRoot } from "../grid";
import { typeCell } from "../xls";
import type { Harness } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Drawings.xlsx";
const XLS = "desk/Ghi chu.xls";
const CHART_XLS = "desk/Bieu do.xls";
const SHAPES_XLS = "desk/Hinh khoi.xls";
const PICTURES_XLS = "desk/Hinh anh.xls";
const PIE_XLS = "desk/Banh.xls";

type Rgb = [number, number, number];

/** The canvas pixel at view point (x, y). */
function pixel(x: number, y: number): Rgb {
  const c = (viewerRoot() as HTMLElement).querySelector<HTMLCanvasElement>("canvas.canvas-paper")!;
  const k = c.width / grid().view.value.width;
  const d = c.getContext("2d")!.getImageData(Math.floor(x * k), Math.floor(y * k), 1, 1).data;
  return [d[0], d[1], d[2]];
}

/** View point `dx`, `dy` inside cell (row, col). */
function inCell(row: number, col: number, dx: number, dy: number): { x: number; y: number } {
  const g = grid();
  const [b] = g.geometry.value!.boxes({ firstRow: row, firstCol: col, lastRow: row, lastCol: col }, g.view.value);
  return { x: b.left + dx, y: b.top + dy };
}

const near = (a: Rgb, b: Rgb, tol = 40) => a.every((v, i) => Math.abs(v - b[i]) <= tol);
const css = (c: Rgb) => c.join(",");
const RED: Rgb = [0xe0, 0x20, 0x20];

const tabOf = (name: string) => Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;

async function open(rel: string, sheet: string) {
  await openFromTree(rel);
  await waitFor(() => tabOf(sheet), `the ${sheet} tab`, 20_000);
  await waitFor(() => grid().sheet?.() === sheet || null, `the ${sheet} sheet`, 20_000);
  await frames(4);
  await sleep(500);
}

const scenario: Scenario = {
  ref: "x-grid-drawings",
  title: "Drawings on the grid: a picture that follows its column, a text box, a filled shape, an .xls text box, delete, move, resize and undo (.xlsx and .xls), a pie with labels",
  async run(h: Harness) {
    const p = await projectWith(h, "Grid drawings QA", [
      ["grid-drawings-xlsx", FILE],
      ["bin-xls-text-box", XLS],
      ["bin-xls-column-chart", CHART_XLS],
      ["bin-xls-shape-group", SHAPES_XLS],
      ["bin-xls-pictures", PICTURES_XLS],
      ["bin-xls-pie-chart", PIE_XLS],
    ]);
    const objects = async (path: string, sheet: string) => (await host().charts({ projectId: p.project.id, path, sheet }, "en")).charts;

    await h.step("x-grid-drawings-1", "Ảnh PNG nằm trong ô neo và đi theo cột", "Mở Drawings.xlsx: ô C4 (giữa ảnh B2:D6) có màu đỏ của ảnh. Nới cột A rộng hơn: ảnh dời sang phải theo cột B.", async (s) => {
      await open(FILE, "Hình");
      const at = inCell(3, 2, 10, 5);
      const red = await waitFor(() => (near(pixel(at.x, at.y), RED) ? pixel(at.x, at.y) : null), "the picture is drawn", 8000).catch(() => pixel(at.x, at.y));
      s.check(near(red, RED), `C4 shows the picture (${css(red)})`);
      const bLeft = inCell(3, 1, 3, 5);
      s.check(near(pixel(bLeft.x, bLeft.y), RED), "the picture starts at column B");
      const prev = version()!;
      await host().resizeCols({ projectId: p.project.id, path: FILE, sheet: "Hình" }, [{ col: 0, width: 30 }], prev);
      await nextVersion(prev, "column A widened");
      await frames(4);
      await sleep(500);
      const old = pixel(bLeft.x, bLeft.y);
      s.check(!near(old, RED), `the old left edge of the picture is now column A (${css(old)})`);
      const moved = inCell(3, 1, 3, 5);
      s.check(moved.x > bLeft.x + 20 && near(pixel(moved.x, moved.y), RED), `the picture moved with column B (${bLeft.x} → ${moved.x})`);
      await s.shot("picture-moved");
    });

    await h.step("x-grid-drawings-2", "Hộp văn bản hiện chữ", "Hộp văn bản trên F2:H6 có chữ \"Ghi chú QA\": lớp vẽ có hình kiểu shape tại F2 và trong vùng có điểm ảnh tối của chữ.", async (s) => {
      const all = await objects(FILE, "Hình");
      const tb = all.find((o) => o.kind === "shape" && o.from.col === 5);
      s.check(!!tb, `a text box at F2 (${all.map((o) => `${o.kind}@${o.from.col},${o.from.row}`).join(" ")})`);
      let dark = 0;
      for (let dx = 4; dx < 120; dx += 2) for (let dy = 2; dy < 20; dy += 2) {
        const pt = inCell(1, 5, dx, dy);
        const c = pixel(pt.x, pt.y);
        if (c[0] + c[1] + c[2] < 300) dark++;
      }
      s.check(dark > 3, `text ink in the box (${dark} dark samples)`);
    });

    await h.step("x-grid-drawings-3", "Hình chữ nhật có màu nền", "Hình trên B9:D12 tô xanh lá: điểm ảnh ô C10 là màu xanh lá.", async (s) => {
      const pt = inCell(9, 2, 10, 5);
      const c = pixel(pt.x, pt.y);
      s.check(near(c, [0x00, 0xb0, 0x50], 50), `C10 is green (${css(c)})`);
      await s.shot("shapes");
    });

    await h.step("x-grid-drawings-4", "Chọn ảnh, xoá, ⌘Z trả lại", "Bấm vào ảnh: ảnh được chọn (khung và 8 tay nắm). Bấm Delete: ảnh biến mất khỏi file. ⌘Z: ảnh trở lại.", async (s) => {
      const before = await objects(FILE, "Hình");
      await clickCell(3, 2);
      await frames(2);
      let prev = version();
      await gridKey("Delete");
      await nextVersion(prev, "the picture is deleted");
      const after = await objects(FILE, "Hình");
      s.check(after.length === before.length - 1 && !after.some((o) => o.kind === "picture"), `the picture is gone (${before.length} → ${after.length})`);
      prev = version();
      await gridKey("z", { meta: true });
      await nextVersion(prev, "undo");
      const back = await objects(FILE, "Hình");
      s.check(back.length === before.length && back.some((o) => o.kind === "picture"), `⌘Z brings it back (${back.length})`);
    });

    await h.step("x-grid-drawings-5", "Hộp văn bản trong .xls: hiện và giữ sau khi lưu", "Mở Ghi chu.xls: hộp văn bản \"Xin chào\" có trên lưới. Gõ 2 vào A2 (lưu .xls) rồi mở lại: hộp văn bản vẫn còn.", async (s) => {
      await open(XLS, "Ghi chú");
      const first = await objects(XLS, "Ghi chú");
      s.check(first.some((o) => o.kind === "shape" && o.from.col === 5), `the text box is drawn (${first.length} objects)`);
      await typeCell(1, 0, "2");
      await sleep(500);
      const again = await objects(XLS, "Ghi chú");
      s.check(again.some((o) => o.kind === "shape" && o.from.col === 5), `the text box is kept after the save (${again.length} objects)`);
      await s.shot("xls-text-box");
    });

    await h.step("x-grid-drawings-6", "Biểu đồ cột trong .xls được vẽ", "Mở Bieu do.xls: lớp vẽ có một biểu đồ vẽ thật (không phải khung thay thế) trên E2:K16, và vùng đó có nhiều điểm ảnh không trắng.", async (s) => {
      await open(CHART_XLS, "Biểu đồ");
      const all = await objects(CHART_XLS, "Biểu đồ");
      const chart = all.find((o) => o.kind === "chart");
      s.check(!!chart && chart.native && chart.from.col === 4 && chart.from.row === 1, `a native chart at E2 (${all.map((o) => `${o.kind}@${o.from.col},${o.from.row}`).join(" ")})`);
      await frames(4);
      let ink = 0;
      for (let r = 2; r < 15; r++) for (let c = 4; c < 10; c++) {
        const pt = inCell(r, c, 20, 8);
        const px = pixel(pt.x, pt.y);
        if (px[0] + px[1] + px[2] < 700) ink++;
      }
      s.check(ink > 8, `the chart area is not blank (${ink} of 78 samples inked)`);
      await s.shot("xls-chart");
    });

    await h.step("x-grid-drawings-7", "Nhóm hình chữ nhật và mũi tên trong .xls được vẽ", "Mở Hinh khoi.xls: nhóm trên B2:F12 có hình chữ nhật đỏ (ô C4 màu đỏ) và mũi tên xanh dương ở nửa dưới.", async (s) => {
      await open(SHAPES_XLS, "Hình khối");
      const all = await objects(SHAPES_XLS, "Hình khối");
      s.check(all.length === 3 && all.some((o) => o.kind === "shape" && o.from.col === 1 && o.from.row === 1), `the group and two shapes (${all.map((o) => `${o.kind}@${o.from.col},${o.from.row}`).join(" ")})`);
      await frames(4);
      const at = inCell(3, 2, 10, 5);
      const red = pixel(at.x, at.y);
      s.check(near(red, [255, 0, 0], 60), `the rectangle is red at C4 (${css(red)})`);
      let blue = 0;
      for (let r = 7; r < 11; r++) for (let c = 1; c < 6; c++) for (let dx = 0; dx < 60; dx += 3) for (let dy = 0; dy < 18; dy += 2) {
        const pt = inCell(r, c, dx, dy);
        const px = pixel(pt.x, pt.y);
        if (px[2] > 150 && px[0] < 110 && px[1] < 110) blue++;
      }
      s.check(blue > 3, `the arrow is drawn in blue (${blue} blue samples)`);
      await s.shot("xls-group");
    });

    await h.step("x-grid-drawings-8", "Biểu đồ và nhóm hình giữ sau khi lưu", "Gõ 2 vào A2 của mỗi file (lưu .xls) rồi đọc lại: biểu đồ vẫn vẽ thật, nhóm hình vẫn đủ 3 đối tượng.", async (s) => {
      await typeCell(1, 0, "2");
      await sleep(500);
      const shapes = await objects(SHAPES_XLS, "Hình khối");
      s.check(shapes.length === 3, `the group is kept after the save (${shapes.length} objects)`);
      await open(CHART_XLS, "Biểu đồ");
      await typeCell(5, 0, "2");
      await sleep(500);
      const charts = await objects(CHART_XLS, "Biểu đồ");
      s.check(charts.some((o) => o.kind === "chart" && o.native), `the chart is kept after the save (${charts.length} objects)`);
    });

    await h.step("x-grid-drawings-9", "Kéo ảnh xuống 2 ô, mở lại vẫn ở chỗ mới", "Mở Drawings.xlsx, kéo ảnh từ C4 xuống C6: neo của ảnh xuống 2 dòng. Đọc lại file: ảnh vẫn ở chỗ mới.", async (s) => {
      await open(FILE, "Hình");
      const before = (await objects(FILE, "Hình")).find((o) => o.kind === "picture")!;
      const prev = version();
      await dragCells(3, 2, 5, 2);
      await nextVersion(prev, "the picture is moved");
      const after = (await objects(FILE, "Hình")).find((o) => o.kind === "picture");
      s.check(after?.from.row === before.from.row + 2 && after.from.col === before.from.col, `the anchor moved down 2 rows (${before.from.row} → ${after?.from.row})`);
      await frames(4);
      const pt = inCell(after!.from.row + 2, 2, 10, 5);
      s.check(near(pixel(pt.x, pt.y), RED), "the picture is drawn at its new place");
      await s.shot("picture-dragged");
    });

    await h.step("x-grid-drawings-10", "Kéo tay nắm đổi cỡ hình, ⌘Z trả lại", "Chọn hình xanh lá B9:D12, kéo tay nắm góc dưới phải ra 60 px: hình rộng hơn. ⌘Z: hình về cỡ cũ.", async (s) => {
      const green = () => objects(FILE, "Hình").then((all) => all.find((o) => o.kind === "shape" && o.from.col === 1)!);
      const before = await green();
      await clickCell(9, 2);
      await frames(2);
      const g = grid();
      const corner = inCell(before.from.row, before.from.col, before.width, before.height);
      const r = g.el.getBoundingClientRect();
      const z = g.zoom?.value ?? 1;
      const cx = r.left + g.el.clientLeft + corner.x * z;
      const cy = r.top + g.el.clientTop + corner.y * z;
      let prev = version();
      await drag(g.el, cx, cy, cx + 60 * z, cy + 30 * z);
      await nextVersion(prev, "the shape is resized");
      const bigger = await green();
      s.check(bigger.width > before.width + 40 && bigger.from.row === before.from.row, `the shape is wider (${Math.round(before.width)} → ${Math.round(bigger.width)} px)`);
      prev = version();
      await gridKey("z", { meta: true });
      await nextVersion(prev, "undo");
      const back = await green();
      s.check(Math.abs(back.width - before.width) < 2, `⌘Z restores the size (${Math.round(back.width)} px)`);
    });

    await h.step("x-grid-drawings-11", ".xls: dời nhóm hình, xoá ảnh, mở lại", "Hinh khoi.xls: kéo nhóm hình từ C4 xuống 2 dòng. Hinh anh.xls: chọn ảnh PNG ở C3, bấm Delete. Đọc lại hai file: nhóm ở chỗ mới, ảnh đã mất, các hình khác còn.", async (s) => {
      await open(SHAPES_XLS, "Hình khối");
      const group = async () => (await objects(SHAPES_XLS, "Hình khối")).find((o) => o.from.col === 1 && o.kind === "shape");
      const before = (await group())!;
      let prev = version();
      await dragCells(3, 2, 5, 2);
      await nextVersion(prev, "the group is moved");
      const moved = await group();
      s.check(moved?.from.row === before.from.row + 2, `the group moved down 2 rows (${before.from.row} → ${moved?.from.row})`);
      await open(PICTURES_XLS, "Hình");
      const was = await objects(PICTURES_XLS, "Hình");
      await clickCell(2, 2);
      await frames(2);
      prev = version();
      await gridKey("Delete");
      await nextVersion(prev, "the .xls picture is deleted");
      const now = await objects(PICTURES_XLS, "Hình");
      s.check(now.length === was.length - 1, `one object fewer after the save (${was.length} → ${now.length})`);
      s.check(!now.some((o) => o.from.col === 1 && o.from.row === 1), "the PNG on B2 is gone");
      await s.shot("xls-picture-deleted");
    });

    await h.step("x-grid-drawings-12", "Biểu đồ tròn nhiều màu và có nhãn dữ liệu", "Mở Banh.xls: biểu đồ tròn vẽ thật, có ít nhất 3 màu lát khác nhau và nhãn \"17%\".", async (s) => {
      await open(PIE_XLS, "Bánh");
      const pie = (await objects(PIE_XLS, "Bánh")).find((o) => o.kind === "chart");
      s.check(!!pie?.native, "a native pie chart");
      s.check(!!pie && atob(pie.list).includes("17%"), "the data labels show the percent (17%)");
      await frames(4);
      const colours = new Set<string>();
      for (let r = 2; r < 15; r++) for (let c = 4; c < 10; c++) for (let dx = 0; dx < 60; dx += 6) {
        const pt = inCell(r, c, dx, 8);
        const px = pixel(pt.x, pt.y);
        const spread = Math.max(...px) - Math.min(...px);
        if (spread > 60) colours.add(px.map((v) => Math.round(v / 32)).join(","));
      }
      s.check(colours.size >= 3, `the slices have several colours (${colours.size})`);
      await s.shot("xls-pie");
    });
  },
};

export default scenario;
