/** The cells of a sheet that stay loaded though they are not on screen. */
import type { CellRect, EditingCell, OwedCellText } from "amba-office-render";

/** Cells of a selection that stay, from its start: as many as its text is made of. */
const SELECTED = 10_000;
/** Rows and columns around a typed text: where its cell went is told by those beside it. */
const BESIDE = 40;

export function cellsInUse(sheet: string | undefined, selected: readonly CellRect[], owed: readonly OwedCellText[], open: EditingCell | null): CellRect[] {
  const out: CellRect[] = [];
  let left = SELECTED;
  for (const r of selected) {
    if (left <= 0) break;
    const lastCol = Math.min(r.lastCol, r.firstCol + left - 1);
    const cols = lastCol - r.firstCol + 1;
    const lastRow = Math.min(r.lastRow, r.firstRow + Math.ceil(left / cols) - 1);
    out.push({ firstRow: r.firstRow, lastRow, firstCol: r.firstCol, lastCol });
    left -= cols * (lastRow - r.firstRow + 1);
  }
  const typed = [...owed.filter((c) => c.sheet === sheet), ...(open && (open.sheet ?? sheet) === sheet ? [open] : [])];
  for (const { row, col } of typed) out.push({ firstRow: Math.max(0, row - BESIDE), lastRow: row + BESIDE, firstCol: Math.max(0, col - BESIDE), lastCol: col + BESIDE });
  return out;
}
