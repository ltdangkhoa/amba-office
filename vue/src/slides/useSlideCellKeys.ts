/**
 * The keys of a table cell in slide edit mode, as PowerPoint has them (P-GAPS):
 * - Tab goes to the next cell (left to right, then the next row) and selects its text;
 *   Shift+Tab goes to the previous cell. Tab in the table's last cell adds a row.
 * - Ctrl+Tab types a tab character.
 * - Alt+Shift+→ / Alt+Shift+← demote / promote the paragraph (outside tables that stays Tab).
 * - ↑/↓ on a cell's first or last line and ←/→ at its text's edge go on into the
 *   neighbouring cell (inside a cell they move between its paragraphs first).
 * A cell holds one or more paragraphs; the session edits one, so "its text" is the first
 * paragraph's (or, coming from below or the right, the last one's).
 */
import type { SlideParagraph } from "./slideText";
import { enterLine, isEditable, sameBody, type Taken } from "./slideTyping";
import { neighbourCell, readingOrder, type Cell, type CellMove } from "./slideCellNav";
import type { TypingSession } from "./useSlideTyping";

export interface CellKeysOptions {
  paragraphs: () => SlideParagraph[];
  session: () => TypingSession | null;
  /** Moves the session to the paragraph `find` gives (after the unsaved text is written),
   * with `range` selected; false when there is none. */
  goTo: (find: () => SlideParagraph | null, range: (p: SlideParagraph) => Taken) => boolean;
  begin: (p: SlideParagraph, caret: number) => boolean;
  end: () => Promise<void>;
  focusRoot: () => void;
  insert: (text: string) => void;
  levelKey?: (dir: 1 | -1) => void;
  addTableRow?: (shape: number, row: number) => Promise<boolean>;
}

export function useSlideCellKeys(o: CellKeysOptions) {
  /** The cells of the session's table that hold editable text, in reading order. */
  function cellsOf(x: TypingSession): Cell[] {
    const seen = new Map<string, Cell>();
    for (const p of o.paragraphs()) {
      if (p.slide === x.slide && p.cell && p.editShape === String(x.shape) && isEditable(p)) seen.set(String(p.cell), p.cell);
    }
    return readingOrder([...seen.values()]);
  }

  const parasIn = (slide: number, shape: number, cell: Cell) =>
    o
      .paragraphs()
      .filter((p) => p.slide === slide && sameBody(p, shape, cell) && isEditable(p) && p.lines.length)
      .sort((a, b) => (a.shapePara as number) - (b.shapePara as number));

  /** Whether the session is in the table's last cell (Tab there adds a row). */
  function inLastCell(x: TypingSession): boolean {
    if (!x.cell || x.pending) return false;
    const cells = cellsOf(x);
    return cells.length > 0 && String(cells[cells.length - 1]) === String(x.cell);
  }

  /** Tab in the last cell: adds a row below and goes on in its first cell. */
  async function addRow() {
    const x = o.session();
    if (!x?.cell || !o.addTableRow) return;
    const { slide, shape } = x;
    const row = Math.max(...cellsOf(x).map((c) => c[0]));
    await o.end();
    // The cell's text was not saved: it is open again.
    if (o.session()) return;
    if (!(await o.addTableRow(shape, row))) return o.focusRoot();
    for (let k = 0; k < 40; k++) {
      const q = parasIn(slide, shape, [row + 1, 0])[0];
      if (q) return void o.begin(q, 0);
      await new Promise((r) => setTimeout(r, 50));
    }
    o.focusRoot();
  }

  /** Moves into the neighbouring cell; `last` picks the cell's last paragraph. */
  function move(x: TypingSession, m: CellMove, last: boolean, range: (p: SlideParagraph) => Taken, column?: number): boolean {
    if (!x.cell || x.pending) return false;
    const { slide, shape } = x;
    const boxOf = (c: Cell) => parasIn(slide, shape, c)[0]?.cellBox?.() ?? null;
    const to = neighbourCell(cellsOf(x), x.cell, m, column === undefined ? undefined : { x: column, boxOf });
    if (!to) return false;
    return o.goTo(() => {
      const ps = parasIn(slide, shape, to);
      return (last ? ps[ps.length - 1] : ps[0]) ?? null;
    }, range);
  }

  const all = (p: SlideParagraph): [number, number] => [0, p.chars.length];

  /** ↑/↓ on the first or last line of the cell's first or last paragraph: the cell above or
   * below, at the x the caret keeps. */
  const vertical = (x: TypingSession, column: number, dir: -1 | 1) => move(x, dir < 0 ? "up" : "down", dir < 0, (q) => enterLine(q, dir, column), column);

  /** ← at the start of the cell's first paragraph or → at the end of its last one. */
  function horizontal(x: TypingSession, left: boolean): boolean {
    return move(x, left ? "prev" : "next", left, (q) => (left ? [q.chars.length, q.chars.length] : [0, 0]));
  }

  /** Tab, Shift+Tab, Ctrl+Tab and Alt+Shift+←/→ in a table cell; true when handled (the
   * caller prevents the default). */
  function onKey(e: KeyboardEvent): boolean {
    const x = o.session();
    if (!x?.cell) return false;
    if (e.key === "Tab" && e.ctrlKey && !e.metaKey && !e.altKey) {
      o.insert("\t");
      return true;
    }
    if (e.key === "Tab" && !e.metaKey && !e.ctrlKey && !e.altKey) {
      if (!e.shiftKey && inLastCell(x)) {
        if (o.addTableRow) void addRow();
        return true;
      }
      move(x, e.shiftKey ? "prev" : "next", false, all);
      return true;
    }
    if ((e.key === "ArrowRight" || e.key === "ArrowLeft") && e.altKey && e.shiftKey && !e.metaKey && !e.ctrlKey) {
      o.levelKey?.(e.key === "ArrowRight" ? 1 : -1);
      return true;
    }
    return false;
  }

  return { onKey, vertical, horizontal };
}
