/** A table edited by the rules of the file's own edits (merge, split, rows, cells pasted), for specs of what
 * became of its paragraphs: every paragraph has an id, and an undo or a redo puts the same ones back. */
import type { DocxPageLayout, DocxPastedTable, DocxTableCell, DocxTableEdit } from "./types";

export interface Para {
  id: number;
  text: string;
  /** Something the page does not show in its text (a formula, a floating picture). */
  hidden?: boolean;
}
export interface Cell {
  row: number;
  col: number;
  colSpan: number;
  vMerge: 0 | 1 | 2;
  ps: Para[];
}
export interface Doc {
  before: Para[];
  cells: Cell[];
  after: Para[];
}

let ids = 0;
export const para = (text = ""): Para => ({ id: ++ids, text });
export const blankCell = (row: number, col: number, text = ""): Cell => ({ row, col, colSpan: 1, vMerge: 0, ps: [para(text)] });
export const copy = (d: Doc): Doc => JSON.parse(JSON.stringify(d)) as Doc;
export const paras = (d: Doc): Para[] => [...d.before, ...d.cells.flatMap((c) => c.ps), ...d.after];
const sorted = (cells: Cell[]) => cells.sort((a, b) => a.row - b.row || a.col - b.col);
const rowsOf = (d: Doc) => Math.max(...d.cells.map((c) => c.row)) + 1;
const under = (d: Doc, c: Cell) => {
  const out: Cell[] = [];
  for (let r = c.row + 1, n; c.vMerge && (n = d.cells.find((x) => x.row === r && x.col === c.col && x.colSpan === c.colSpan && x.vMerge === 2)); r++) out.push(n);
  return out;
};

/** The pages' map of the tables of `d`. */
export function tablesOf(d: Doc): { cells: DocxTableCell[] }[] {
  let n = d.before.length;
  return [{ cells: d.cells.map(({ ps, ...c }) => ({ ...c, first: n, last: (n += ps.length) - 1 })) }];
}

/** What the pages of `d` tell about its paragraphs. */
export function layoutOf(d: Doc): DocxPageLayout {
  const fragments = paras(d).map((p, paragraph) => ({ paragraph, start: 0, text: p.text, page: 0 }));
  return { fragments, tables: tablesOf(d), paragraphCount: fragments.length, stories: [], revisions: [] } as unknown as DocxPageLayout;
}

/** `edit` done to `d`; false when the file refuses it. */
export function editTable(d: Doc, edit: DocxTableEdit): boolean {
  const rows = rowsOf(d);
  if (edit.kind === "insertRows") {
    const at = edit.side === "below" ? edit.at + 1 : edit.at;
    const like = d.cells.filter((c) => c.row === edit.at);
    const through = (c: Cell) => d.cells.some((x) => x.row === at && x.col === c.col && x.colSpan === c.colSpan && x.vMerge === 2);
    const added = Array.from({ length: edit.count }, (_, i) => like.map((c): Cell => ({ ...blankCell(at + i, c.col), colSpan: c.colSpan, vMerge: through(c) ? 2 : 0 }))).flat();
    for (const c of d.cells) if (c.row >= at) c.row += edit.count;
    d.cells.push(...added);
  } else if (edit.kind === "deleteRows") {
    const next = edit.at + edit.count;
    if (edit.count >= rows) return false;
    for (const c of d.cells.filter((x) => x.vMerge === 1 && x.row >= edit.at && x.row < next)) {
      const heir = under(d, c).find((x) => x.row === next);
      if (heir) Object.assign(heir, { ps: c.ps, vMerge: 1 });
    }
    d.cells = d.cells.filter((c) => c.row < edit.at || c.row >= next);
    for (const c of d.cells) if (c.row >= next) c.row -= edit.count;
    for (const c of d.cells) if (c.vMerge === 1 && !under(d, c).length) c.vMerge = 0;
  } else if (edit.kind === "mergeCells") {
    const { row, col, rows: h, cols: w } = edit.rect;
    const inside = d.cells.filter((c) => c.row >= row && c.row < row + h && c.col < col + w && c.col + c.colSpan > col);
    const whole = (c: Cell) => c.col >= col && c.col + c.colSpan <= col + w && (c.vMerge !== 2 || inside.some((x) => under(d, x).includes(c))) && under(d, c).every((x) => inside.includes(x));
    if (inside.filter((c) => c.vMerge !== 2).length < 2 || !inside.every(whole)) return false;
    const [top, ...others] = inside.filter((c) => c.vMerge !== 2);
    const says = (p: Para) => p.text !== "" || !!p.hidden;
    const more = others.flatMap((c) => c.ps).filter(says);
    const ps = [...(more.length && !top.ps.some(says) ? [] : top.ps), ...more];
    d.cells = d.cells.filter((c) => !inside.includes(c));
    for (let r = 0; r < h; r++) d.cells.push({ row: row + r, col, colSpan: w, vMerge: h === 1 ? 0 : r ? 2 : 1, ps: r ? [para()] : ps });
  } else if (edit.kind === "splitCell") {
    const hit = d.cells.find((c) => c.row === edit.row && c.col <= edit.col && edit.col < c.col + c.colSpan)!;
    const top = hit.vMerge === 2 ? d.cells.find((c) => under(d, c).includes(hit))! : hit;
    if (top.colSpan === 1 && !top.vMerge) return false;
    for (const c of [top, ...under(d, top)]) {
      for (let j = 1; j < c.colSpan; j++) d.cells.push(blankCell(c.row, c.col + j));
      Object.assign(c, { colSpan: 1, vMerge: 0, ps: c === top ? c.ps : c.ps.slice(0, 1) });
    }
  } else return false;
  sorted(d.cells);
  return true;
}

/** Cells pasted from (`row`, `col`) on: a line a paragraph, the first keeping the id of the cell's first. */
export function fillCells(d: Doc, row: number, col: number, pasted: DocxPastedTable) {
  const more = row + pasted.rows.length - rowsOf(d);
  if (more > 0) {
    const like = d.cells.filter((c) => c.row === rowsOf(d) - 1);
    const at = rowsOf(d);
    for (let i = 0; i < more; i++) d.cells.push(...like.map((c) => ({ ...blankCell(at + i, c.col), colSpan: c.colSpan })));
  }
  // The source on a grid of its own: what a merged cell covers is taken.
  const taken = pasted.rows.map(() => [] as true[]);
  const seen = new Set<Cell>();
  pasted.rows.forEach((r, i) =>
    r.forEach((source) => {
      let k = 0;
      while (taken[i][k]) k++;
      const [w, h] = [source.colSpan || 1, source.rowSpan || 1];
      for (const row of taken.slice(i, i + h)) for (let x = k; x < k + w; x++) row[x] = true;
      const c = d.cells.find((x) => x.row === row + i && x.col <= col + k && col + k < x.col + x.colSpan);
      if (!c || c.vMerge === 2 || seen.has(c)) return;
      seen.add(c);
      const [first, ...lines] = source.text.split("\n");
      c.ps = [{ id: c.ps[0].id, text: first }, ...lines.map(para)];
    }),
  );
}
