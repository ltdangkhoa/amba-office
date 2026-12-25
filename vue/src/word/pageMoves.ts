/**
 * How the painted page around a paragraph that is typed in makes room, until the pages are laid out again:
 * what stands below it moves by the height it gained or lost, clipped above the footer. In a table cell the
 * rest of the cell moves inside it, and when the cell no longer holds its text the row grows: everything
 * below the row moves down, and its last strip (its vertical borders) is stretched over the gap. A row whose
 * text was its tallest and lost a line shrinks.
 */
import type { DocxFragmentInfo, DocxPtRect } from "./types";
import { lineParagraph, type PageText } from "./pageText";
import { cellKey } from "./textChange";

/** One step on the painted page, page points, in order. `move`: the band from `y` down to `end`, between `x0`
 * and `x1` (null: the page's whole width), moved by `dy`, clipped at `bottom` (`end` and `bottom` may be
 * infinite: the page's bottom); the room it leaves is painted white. `stretch`: the strip `from` drawn
 * stretched over `to`. `picture`: an inline picture drawn at its new place, as it was before the steps. */
export type ReflowStep =
  | { kind: "move"; y: number; end: number; bottom: number; dy: number; x0: number | null; x1: number | null }
  | { kind: "stretch" | "picture"; from: DocxPtRect; to: DocxPtRect };

/** How the page below the paragraph moves when its line count changed by `dy` points. */
export function reflow(
  pt: PageText,
  frags: DocxFragmentInfo[],
  frag: DocxFragmentInfo,
  absorb: DocxFragmentInfo[],
  oldBottom: number,
  lastBottom: number,
  dy: number,
): { steps: ReflowStep[]; growth: number } {
  const none = { steps: [], growth: 0 };
  if (Math.abs(dy) < 0.01) return none;
  const bottom = pageBottom(pt, frags);
  const cell = frag.cell;
  if (!cell) {
    const [x0, x1] = column(frags, frag.rect.x, frag.rect.x + frag.rect.w, frag.rect.y);
    return bottom > oldBottom ? { steps: [{ kind: "move", y: oldBottom, end: bottom, bottom, dy, x0, x1 }], growth: 0 } : none;
  }
  const cellBottom = cell.y + cell.h;
  const same = (f: DocxFragmentInfo) => !!f.cell && Math.abs(f.cell.x - cell.x) < 0.5 && Math.abs(f.cell.y - cell.y) < 0.5;
  const below = frags.filter((f) => f !== frag && !absorb.includes(f) && same(f) && f.rect.y >= frag.rect.y + frag.rect.h - 0.5);
  const belowBottom = Math.max(oldBottom, ...below.map((f) => f.rect.y + f.rect.h));
  const inRow = frags.filter((f) => f.cell && Math.abs(f.cell.y - cell.y) < 0.5 && Math.abs(f.cell.h - cell.h) < 0.5);
  const rx0 = Math.min(...inRow.map((f) => f.cell!.x)) - 1.5;
  const rx1 = Math.max(...inRow.map((f) => f.cell!.x + f.cell!.w)) + 1.5;
  const [x0, x1] = column(frags, rx0, rx1, cell.y);
  // The row grows when the cell's text no longer fits it. It shrinks when this cell's text
  // was the row's tallest, reached the row's bottom (a row sized by its text, not a set
  // height) and lost lines: up to the next tallest cell's text.
  let growth = dy > 0 ? Math.max(0, Math.max(lastBottom, belowBottom + dy) - cellBottom + 1) : 0;
  if (dy < 0) {
    const others = Math.max(cell.y, ...inRow.filter((f) => !same(f)).map((f) => f.rect.y + f.rect.h));
    if (belowBottom >= others && cellBottom - belowBottom < SIZED_BY_TEXT) growth = -Math.max(0, belowBottom - Math.max(belowBottom + dy, others));
  }
  const steps: ReflowStep[] = [];
  if (growth > 0) {
    // Everything below the row moves down, then the row's last strip fills the gap.
    if (bottom > cellBottom) steps.push({ kind: "move", y: cellBottom, end: bottom, bottom, dy: growth, x0, x1 });
    steps.push({ kind: "stretch", from: { x: rx0, y: cellBottom - 1, w: rx1 - rx0, h: 1 }, to: { x: rx0, y: cellBottom, w: rx1 - rx0, h: growth } });
  }
  if (below.length) steps.push({ kind: "move", y: oldBottom, end: cellBottom, bottom: cellBottom + Math.max(0, growth), dy, x0: cell.x, x1: cell.x + cell.w });
  // A shrinking row: its bottom border and everything below it move up.
  if (growth < -0.01 && bottom > cellBottom) steps.push({ kind: "move", y: cellBottom, end: bottom, bottom, dy: growth, x0, x1 });
  return { steps, growth };
}

/** Where moved content ends: above the footer (text below the body's last paragraph or cell,
 * outside them), else at the page's bottom: content may fall past it until the new layout. */
function pageBottom(pt: PageText, frags: DocxFragmentInfo[]): number {
  const last = Math.max(...frags.map((f) => (f.cell ? f.cell.y + f.cell.h + 1.5 : f.rect.y + f.rect.h)));
  const footer = pt.lines.filter((l) => l.top >= last && lineParagraph(l, frags) === null).map((l) => l.top - 2);
  return Math.min(Infinity, ...footer);
}

/** Paragraphs a pending join or deletion took in that are not drawn as part of the typed one (on
 * another page or text column than the joined paragraph, or after a table): the
 * band below them moves up over them, per text column, until the new layout is painted. */
export function hideSteps(pt: PageText, frags: DocxFragmentInfo[], hidden: DocxFragmentInfo[]): ReflowStep[] {
  const bottom = pageBottom(pt, frags);
  const groups = new Map<string, { y0: number; y1: number; x0: number | null; x1: number | null }>();
  for (const f of hidden) {
    const box = f.cell ? { y: f.cell.y - 2, h: f.cell.h + 4 } : f.rect;
    const [x0, x1] = column(frags, f.rect.x, f.rect.x + f.rect.w, f.rect.y);
    const key = `${x0 === null ? "" : Math.round(x0)}`;
    const g = groups.get(key);
    if (g) {
      g.y0 = Math.min(g.y0, box.y);
      g.y1 = Math.max(g.y1, box.y + box.h);
    } else groups.set(key, { y0: box.y, y1: box.y + box.h, x0, x1 });
  }
  return [...groups.values()].map((g) => {
    // Nothing below to move up: the room is only painted white.
    const end = Math.max(bottom, g.y1 + 0.01);
    return { kind: "move" as const, y: g.y1, end, bottom: end, dy: g.y0 - g.y1, x0: g.x0, x1: g.x1 };
  });
}

/** The leading run of `absorbed` that stands right below `frag` in its column (one under the
 * other, same cell): drawn as part of the joined paragraph. */
export function stackedBelow(frag: DocxFragmentInfo, absorbed: DocxFragmentInfo[]): DocxFragmentInfo[] {
  const out: DocxFragmentInfo[] = [];
  let prev = frag;
  for (const f of absorbed) {
    const p = prev.rect;
    if (cellKey(f) !== cellKey(frag) || f.rect.y < p.y + p.h - 1 || f.rect.x >= p.x + p.w || p.x >= f.rect.x + f.rect.w) break;
    out.push(f);
    prev = f;
  }
  return out;
}

/** Room under a cell's text, points, below which its row is taken as sized by its text. */
const SIZED_BY_TEXT = 8;

/** The horizontal extent that moves: the page's width, or the text column `[x0, x1]` is in
 * when text stands beside it from `y` down (a page of text columns). */
function column(frags: DocxFragmentInfo[], x0: number, x1: number, y: number): [number | null, number | null] {
  const beside = frags.some((f) => !f.cell && f.rect.y + f.rect.h > y && (f.rect.x >= x1 || f.rect.x + f.rect.w <= x0));
  return beside ? [x0 - 6, x1 + 6] : [null, null];
}

export function intersect(a: DocxPtRect, b: DocxPtRect): DocxPtRect {
  const x = Math.max(a.x, b.x);
  const y = Math.max(a.y, b.y);
  return { x, y, w: Math.max(0, Math.min(a.x + a.w, b.x + b.w) - x), h: Math.max(0, Math.min(a.y + a.h, b.y + b.h) - y) };
}
