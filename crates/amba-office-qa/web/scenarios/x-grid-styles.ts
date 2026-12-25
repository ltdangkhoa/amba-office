/**
 * Grid styles against the real app on `grid-styles-xlsx` (sheet `Kiểu`: a
 * TableStyleMedium2 table on A1:C5, a gray125 cell E2 and a red-on-yellow lightTrellis F2,
 * H1:H3 = 10, 60, 80 red above 50, a data bar on J1:J3), the real-format `pivot-xlsx`
 * (PivotStyleLight16 on Pivot!A3:G11) and `bin-xls-cf` (an .xls with A1:A3 = 3, 7, 9 red
 * above 5). Colours are read from the canvas pixels and from the host's tiles.
 */
import { click, frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { grid, viewerRoot, type SheetFile } from "../grid";
import { host } from "../host";
import { typeCell } from "../xls";
import { decodeTile, type Tile } from "amba-office-render";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Styles.xlsx";
const PIVOT = "desk/Pivot.xlsx";
const XLS = "desk/Mau.xls";

type Rgb = [number, number, number];

/** The canvas pixels of a `w` × `h` patch at (dx, dy) inside cell (row, col), in view units. */
function patch(row: number, col: number, dx: number, dy: number, w = 1, h = 1): Rgb[] {
  const g = grid();
  const [b] = g.geometry.value!.boxes({ firstRow: row, firstCol: col, lastRow: row, lastCol: col }, g.view.value);
  const c = (viewerRoot() as HTMLElement).querySelector<HTMLCanvasElement>("canvas.canvas-paper")!;
  const k = c.width / g.view.value.width;
  const d = c.getContext("2d")!.getImageData(Math.floor((b.left + dx) * k), Math.floor((b.top + dy) * k), Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))).data;
  const out: Rgb[] = [];
  for (let i = 0; i < d.length; i += 4) out.push([d[i], d[i + 1], d[i + 2]]);
  return out;
}

/** The pixel near the top-right corner of a cell, clear of its text. */
function corner(row: number, col: number): Rgb {
  const g = grid();
  const [b] = g.geometry.value!.boxes({ firstRow: row, firstCol: col, lastRow: row, lastCol: col }, g.view.value);
  return patch(row, col, b.width - 5, 3)[0];
}

/** The pixel near the bottom-left corner of a cell: clear of right-aligned numbers and of
 * the active cell's outline on the row above. */
function lowLeft(row: number, col: number): Rgb {
  const g = grid();
  const [b] = g.geometry.value!.boxes({ firstRow: row, firstCol: col, lastRow: row, lastCol: col }, g.view.value);
  return patch(row, col, 6, b.height - 5)[0];
}

const near = (a: Rgb, b: Rgb, tol = 40) => a.every((v, i) => Math.abs(v - b[i]) <= tol);
const css = (c: Rgb) => c.join(",");

async function tile(f: SheetFile, rows: number, cols: number): Promise<Tile> {
  const buf = await host().tile(f, { row: 0, col: 0, rows, cols }, "en");
  return decodeTile(buf);
}

const tabOf = (name: string) => Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;

async function open(rel: string, sheet: string) {
  await openFromTree(rel);
  const tab = await waitFor(() => tabOf(sheet), `the ${sheet} tab`, 20_000);
  if (grid().sheet?.() !== sheet) click(tab);
  await waitFor(() => grid().sheet?.() === sheet || null, `the ${sheet} sheet`, 20_000);
  await frames(4);
  await sleep(300);
}

const scenario: Scenario = {
  ref: "x-grid-styles",
  title: "Grid styles: table and pivot styles, pattern fills, conditional fills and data bars, an .xls rule",
  async run(h: Harness) {
    const p = await projectWith(h, "Grid styles QA", [
      ["grid-styles-xlsx", FILE],
      ["pivot-xlsx", PIVOT, ["x-grid-styles-5"]],
      ["bin-xls-cf", XLS, ["x-grid-styles-6"]],
    ]);
    const styles: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Kiểu" };

    await h.step("x-grid-styles-1", "Bảng TableStyleMedium2: tiêu đề và dải màu", "Mở Styles.xlsx: tiêu đề bảng A1:C1 màu xanh đậm, hàng 2 xanh nhạt, hàng 3 trắng (dải xen kẽ), đọc từ điểm ảnh ô C1, C2, C3.", async (s) => {
      await open(FILE, "Kiểu");
      const [head, band, plain] = [corner(0, 2), corner(1, 2), corner(2, 2)];
      s.check(head[2] > head[0] + 40 && head[0] + head[1] + head[2] < 560, `the header C1 is a strong blue (${css(head)})`);
      s.check(band[2] > band[0] + 10 && band[0] > 150, `row 2 is a light blue band (${css(band)})`);
      s.check(near(plain, [255, 255, 255], 12), `row 3 is unbanded white (${css(plain)})`);
      await s.shot("table-style");
    });

    await h.step("x-grid-styles-2", "Ô mẫu gray125 và lightTrellis", "E2 có chấm đen thưa trên nền trắng (gray125); F2 có lưới đỏ trên nền vàng (lightTrellis): vùng 8×8 điểm ảnh có cả hai màu.", async (s) => {
      const gray = patch(1, 4, 8, 4, 8, 8);
      s.check(gray.some((c) => c[0] + c[1] + c[2] < 200) && gray.some((c) => near(c, [255, 255, 255], 20)), "E2 shows dark dots on white");
      const trellis = patch(1, 5, 8, 4, 8, 8);
      s.check(trellis.some((c) => near(c, [255, 0, 0], 60)) && trellis.some((c) => near(c, [255, 255, 0], 60)), "F2 shows red over yellow");
    });

    await h.step("x-grid-styles-3", "Định dạng có điều kiện cellIs đổi màu khi giá trị vượt ngưỡng", "H1 = 10 không tô; gõ 70 vào H1: ô H1 tô đỏ (quy tắc > 50), H2 vẫn đỏ.", async (s) => {
      const before = corner(0, 7);
      s.check(near(before, [255, 255, 255], 12), `H1 = 10 is not filled (${css(before)})`);
      await typeCell(0, 7, "70");
      await waitFor(() => near(corner(0, 7), [255, 0, 0], 40) || null, "H1 turns red", 8000).catch(() => null);
      const after = corner(0, 7);
      s.check(near(after, [255, 0, 0], 40), `H1 = 70 is red (${css(after)})`);
      s.check(near(corner(1, 7), [255, 0, 0], 40), "H2 stays red");
      await s.shot("cell-is");
    });

    await h.step("x-grid-styles-4", "Data bar", "J1:J3 = 1, 5, 10 có thanh dữ liệu: thanh J3 dài hơn J1, màu xanh ở mép trái ô.", async (s) => {
      const t = await tile(styles, 3, 10);
      const bar = (r: number) => {
        const g = t.cells.find((c) => c.row === r && c.col === 9)?.graphic;
        return g?.kind === "dataBar" ? g.end - g.start : -1;
      };
      s.check(bar(0) > 0 && bar(2) > bar(1) && bar(1) > bar(0), `bar lengths grow (${bar(0)}, ${bar(1)}, ${bar(2)})`);
      const px = patch(2, 9, 6, 10)[0];
      s.check(px[2] > px[0] + 40, `the J3 bar is drawn in blue (${css(px)})`);
      await s.shot("data-bar");
    });

    await h.step("x-grid-styles-5", "Pivot có kiểu PivotStyleLight16", "Mở Pivot.xlsx sheet Pivot: vùng pivot A3:G11 có viền hoặc nền từ kiểu pivot (dòng tiêu đề và dòng tổng), ô ngoài pivot thì không.", async (s) => {
      await open(PIVOT, "Pivot");
      const t = await tile({ projectId: p.project.id, path: PIVOT, sheet: "Pivot" }, 14, 9);
      const styled = (r: number, c: number) => {
        const cell = t.cells.find((x) => x.row === r && x.col === c);
        const st = cell ? t.styles[cell.style] : null;
        return !!st && (st.fill !== null || st.borders.some((e) => e.style !== "none") || st.bold);
      };
      const inside = [2, 3, 10].filter((r) => [0, 1, 2].some((c) => styled(r, c)));
      s.check(inside.length >= 2, `pivot header and total rows carry the style (rows ${inside.map((r) => r + 1).join(", ")})`);
      s.check(!styled(13, 8), "a cell outside the pivot is plain");
      await s.shot("pivot-style");
    });

    await h.step("x-grid-styles-6", "File .xls có định dạng có điều kiện: ô tô màu", "Mở Mau.xls: A2 = 7 và A3 = 9 tô đỏ (quy tắc > 5 của bản .xls), A1 = 3 không tô; cột B có thanh dữ liệu.", async (s) => {
      await open(XLS, "Màu");
      const [a1, a2] = [lowLeft(0, 0), lowLeft(1, 0)];
      s.check(near(a1, [255, 255, 255], 12), `A1 = 3 is not filled (${css(a1)})`);
      s.check(near(a2, [255, 0, 0], 40), `A2 = 7 is red (${css(a2)})`);
      const t = await tile({ projectId: p.project.id, path: XLS, sheet: "Màu" }, 3, 2);
      const bars = t.cells.filter((c) => c.col === 1 && c.graphic?.kind === "dataBar").length;
      s.check(bars === 3, `column B has ${bars} data bars`);
      await s.shot("xls-cf");
    });
  },
};

export default scenario;
