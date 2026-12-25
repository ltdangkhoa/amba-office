/**
 * Grid text against the real app on `grid-text-xlsx` (sheet `Chữ`, columns A:F 16
 * characters wide): a wrapped sentence in A1 (row 1 is 60 pt), "Nhãn dọc" rotated 90° in C1,
 * a shrink-to-fit text in E1, a red double bottom border on B4 and a red dashed one on D4, an
 * accounting underline under 1234.5 in A6, and a long text in A8 that overflows into the empty
 * B8 while the same text in A10 stops at B10 = "x", and "Total debit" in bold in A12. Everything
 * is read from canvas pixels.
 */
import { frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { grid, viewerRoot } from "../grid";
import { clusters, fontFor, snap } from "amba-office-render";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Text.xlsx";

type Rgb = [number, number, number];

interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

function box(row: number, col: number): Box {
  const g = grid();
  return g.geometry.value!.boxes({ firstRow: row, firstCol: col, lastRow: row, lastCol: col }, g.view.value)[0];
}

/** Canvas pixels of a `w` × `h` patch at (x, y) in view units, row by row. */
function pixels(x: number, y: number, w: number, h: number): { w: number; h: number; px: Rgb[] } {
  const c = (viewerRoot() as HTMLElement).querySelector<HTMLCanvasElement>("canvas.canvas-paper")!;
  const k = c.width / grid().view.value.width;
  const W = Math.max(1, Math.round(w * k));
  const H = Math.max(1, Math.round(h * k));
  const d = c.getContext("2d")!.getImageData(Math.floor(x * k), Math.floor(y * k), W, H).data;
  const px: Rgb[] = [];
  for (let i = 0; i < d.length; i += 4) px.push([d[i], d[i + 1], d[i + 2]]);
  return { w: W, h: H, px };
}

const dark = (c: Rgb) => c[0] + c[1] + c[2] < 300;
const red = (c: Rgb) => c[0] > 180 && c[1] < 90 && c[2] < 90;

/** Ink of a cell's inside (1 view px clear of its gridlines): rows and columns holding dark pixels. */
/** Inked device columns of a patch: their span and the blank runs between them. */
function columns(p: { w: number; h: number; px: Rgb[] }) {
  const on: boolean[] = Array.from({ length: p.w }, (_, x) => {
    for (let y = 0; y < p.h; y++) if (dark(p.px[y * p.w + x])) return true;
    return false;
  });
  const first = on.indexOf(true);
  const last = on.lastIndexOf(true);
  const gaps: number[] = [];
  let run = 0;
  for (let x = first; first >= 0 && x <= last; x++) {
    if (on[x]) {
      if (run) gaps.push(run);
      run = 0;
    } else run++;
  }
  return { span: first < 0 ? 0 : last - first + 1, gaps };
}

/**
 * `text` as the grid means to draw it: each glyph by its own `fillText` on its pen, the sum of
 * the advances before it snapped to device pixels (`snap`). Black on white, `k` device px per
 * view px.
 */
function reference(text: string, font: string, k: number, w: number, h: number) {
  const c = document.createElement("canvas");
  c.width = Math.round(w * k);
  c.height = Math.round(h * k);
  const ctx = c.getContext("2d")!;
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, c.width, c.height);
  ctx.scale(k, k);
  ctx.font = font;
  ctx.fillStyle = "#000";
  ctx.textBaseline = "middle";
  let pen = 0;
  for (const g of clusters(text)) {
    ctx.fillText(g, 4 + pen, h / 2);
    pen += snap(ctx.measureText(g).width, k);
  }
  const d = ctx.getImageData(0, 0, c.width, c.height).data;
  const px: Rgb[] = [];
  for (let i = 0; i < d.length; i += 4) px.push([d[i], d[i + 1], d[i + 2]]);
  return { w: c.width, h: c.height, px };
}

function ink(row: number, col: number) {
  const b = box(row, col);
  const p = pixels(b.left + 1, b.top + 1, b.width - 3, b.height - 3);
  const rows = new Set<number>();
  const cols = new Set<number>();
  p.px.forEach((c, i) => {
    if (!dark(c)) return;
    rows.add(Math.floor(i / p.w));
    cols.add(i % p.w);
  });
  const span = (s: Set<number>) => (s.size ? Math.max(...s) - Math.min(...s) + 1 : 0);
  // Text lines: runs of inked pixel rows separated by at least 3 blank rows (more than the
  // gap between a letter and its diacritic).
  const sorted = [...rows].sort((a, b) => a - b);
  let lines = sorted.length ? 1 : 0;
  for (let i = 1; i < sorted.length; i++) if (sorted[i] - sorted[i - 1] > 3) lines++;
  return { n: rows.size, height: span(rows), width: span(cols), lines };
}

const scenario: Scenario = {
  ref: "x-grid-text",
  title: "Grid text: wrap, 90° rotation, shrink to fit, double and dashed borders, accounting underline, overflow",
  async run(h: Harness) {
    await projectWith(h, "Grid text QA", [["grid-text-xlsx", FILE]]);
    await openFromTree(FILE);
    await waitFor(() => grid().sheet?.() === "Chữ" || null, "the Chữ sheet", 20_000);
    await frames(4);
    await sleep(500);

    await h.step("x-grid-text-1", "Ô ngắt dòng có nhiều dòng", "A1 ngắt dòng một câu dài trong hàng cao 60 pt: thấy ít nhất 3 dòng chữ, không tràn sang B1.", async (s) => {
      const a1 = ink(0, 0);
      s.check(a1.lines >= 3, `A1 shows ${a1.lines} text lines`);
      s.check(ink(0, 1).n === 0, "B1 stays empty");
      await s.shot("wrap");
    });

    await h.step("x-grid-text-2", "Nhãn xoay 90°", "C1 'Nhãn dọc' xoay 90°: vết chữ cao hơn rộng.", async (s) => {
      const c1 = ink(0, 2);
      s.check(c1.height > 2 * c1.width && c1.width > 0, `C1 ink is ${c1.width} wide × ${c1.height} high (device px)`);
    });

    await h.step("x-grid-text-3", "Thu nhỏ cho vừa ô", "E1 bật thu nhỏ cho vừa ô: chữ nằm trong E1, F1 không có chữ.", async (s) => {
      const e1 = ink(0, 4);
      s.check(e1.n > 0, "E1 shows its text");
      s.check(ink(0, 5).n === 0, "nothing overflows into F1");
      await s.shot("rotate-shrink");
    });

    await h.step("x-grid-text-4", "Viền đôi và viền gạch", "B4 có viền dưới đôi màu đỏ (đỏ, trắng, đỏ theo chiều dọc); D4 có viền dưới gạch đứt (đỏ xen trắng theo chiều ngang).", async (s) => {
      const b = box(3, 1);
      const col = pixels(b.left + b.width / 2, b.top + b.height - 4, 1, 7).px;
      const pattern = col.map((c) => (red(c) ? "r" : "w")).join("").replace(/(.)\1+/g, "$1");
      s.check(/rwr/.test(pattern), `B4's bottom edge reads ${pattern} top to bottom`);
      const d = box(3, 3);
      const edge = (dy: number) => pixels(d.left + 4, d.top + d.height + dy, d.width - 8, 1).px;
      const line = [-2, -1, 0].map(edge).find((px) => px.filter(red).length > px.length / 4) ?? edge(-1);
      const reds = line.filter(red).length;
      s.check(reds > line.length / 4 && reds < line.length * 0.95, `D4's bottom edge is dashed (${reds} of ${line.length} pixels red)`);
      await s.shot("borders");
    });

    await h.step("x-grid-text-5", "Gạch chân kế toán", "A6 = 1.234,50 gạch chân kiểu kế toán: đường gạch chạy gần hết chiều rộng ô, cả bên trái nơi không có chữ.", async (s) => {
      const b = box(5, 0);
      const p = pixels(b.left + 3, b.top + 1, b.width - 7, b.height - 3);
      let full = false;
      for (let y = 0; y < p.h && !full; y++) {
        const row = p.px.slice(y * p.w, (y + 1) * p.w);
        full = row.filter(dark).length > row.length * 0.9;
      }
      s.check(full, "a dark line spans A6 under the number");
      await s.shot("accounting");
    });

    await h.step("x-grid-text-6", "Tràn sang ô trống, dừng ở ô có giá trị", "A8 tràn chữ sang B8 trống (đường lưới giữa A8 và B8 bị xoá); A10 dừng trước B10 = 'x' (đường lưới còn nguyên).", async (s) => {
      s.check(ink(7, 1).n > 0, "the A8 text reaches into B8");
      const gridline = (row: number) => {
        const b = box(row, 0);
        return pixels(b.left + b.width - 1, b.top + 2, 1, b.height - 5).px;
      };
      const grey = (c: Rgb) => c[0] > 180 && c[0] < 240 && Math.abs(c[0] - c[2]) < 12;
      const g8 = gridline(7).filter(grey).length;
      const g10 = gridline(9);
      s.check(g8 < gridline(7).length / 2, `the A8|B8 gridline is erased (${g8} grey pixels)`);
      s.check(g10.filter(grey).length > g10.length / 2, "the A10|B10 gridline stays");
      await s.shot("overflow");
    });

    await h.step("x-grid-text-7", "Chữ đậm không hở giữa từ", "A12 'Total debit' in đậm: mỗi chữ nằm đúng vị trí đã đo (khớp bản vẽ mẫu từng chữ), một khoảng trống giữa hai từ, không hở trong từ.", async (s) => {
      const font = fontFor({ fontName: "Calibri", fontSize: 11, bold: true, italic: false });
      await document.fonts.load(font, "Total debit");
      await frames(3);
      const b = box(11, 0);
      const c = (viewerRoot() as HTMLElement).querySelector<HTMLCanvasElement>("canvas.canvas-paper")!;
      const k = c.width / grid().view.value.width;
      const got = columns(pixels(b.left + 1, b.top + 1, b.width - 3, b.height - 3));
      const want = columns(reference("Total debit", font, k, b.width, b.height));
      // Gaps at least 60 % of the word space: the reference has exactly one, the space.
      const space = Math.max(...want.gaps);
      const wide = (g: number[]) => g.filter((x) => x >= Math.max(2, space * 0.6)).length;
      s.note(`grid span ${got.span} gaps ${got.gaps.join(",")} · reference span ${want.span} gaps ${want.gaps.join(",")} (k ${k})`);
      s.check(want.span > 0 && wide(want.gaps) === 1, "the reference drawing has one word space");
      s.check(wide(got.gaps) === 1, `A12 shows one word-sized gap, not ${wide(got.gaps)}`);
      // Letter by letter: each blank run between glyphs matches the reference within 1 device
      // px. A run drawn by one `fillText` kerns ("To") and ends short of the next run's pen,
      // which left a gap inside the word (0.7c, "Total deb it").
      const worst = got.gaps.length === want.gaps.length ? Math.max(...got.gaps.map((g, i) => Math.abs(g - want.gaps[i]))) : Infinity;
      s.check(worst <= 1, `the gaps between A12's letters match the reference (worst ${worst} device px off)`);
      s.check(Math.abs(got.span - want.span) <= Math.max(3, want.span * 0.04), `A12's text is ${got.span} device px wide, the reference ${want.span}`);
      await s.shot("bold");
    });
  },
};

export default scenario;
