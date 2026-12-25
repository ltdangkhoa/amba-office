/**
 * Which cell of a slide table a point is in: columns from the table's stored grid
 * (scaled to the drawn frame), rows from the stored heights grown to the laid-out text of each
 * row, as the layout grows them. Points are slide points; the grid is EMU.
 */
import type { SlidePtRect, SlideTextInfo, SlideTableGrid } from "./types";

const EMU_PER_PT = 12700;
/** A cell's default bottom inset (0.05 in), points. */
const INSET_PT = 3.6;

/** The 0-based (row, column) under (x, y) in the table drawn in `frame`; `lines` are the
 * table's laid-out text lines (each with its `cell`). Null when the point is off the table. */
export function tableCellAt(grid: SlideTableGrid, frame: SlidePtRect, lines: SlideTextInfo[], x: number, y: number): [number, number] | null {
  if (!grid.cols.length || !grid.rows.length) return null;
  if (x < frame.x || x > frame.x + frame.w || y < frame.y) return null;
  const total = grid.cols.reduce((a, b) => a + b, 0);
  const sx = total > 0 ? frame.w / total : 1 / EMU_PER_PT;
  let col = 0;
  for (let c = 0, left = frame.x; c < grid.cols.length; left += grid.cols[c] * sx, c++) if (x >= left) col = c;
  let row = 0;
  let top = frame.y;
  for (let r = 0; r < grid.rows.length; r++) {
    if (y >= top) row = r;
    let bottom = top + grid.rows[r] / EMU_PER_PT;
    for (const l of lines) if (l.cell?.[0] === r) bottom = Math.max(bottom, l.rect.y + l.rect.h + INSET_PT);
    top = bottom;
  }
  return y > top ? null : [row, col];
}
