/**
 * Where a cell went when a sheet was read again, from the cells the page has of both versions, and
 * whether something else is written in it. Compared is what is written (a formula, a typed value),
 * never what is shown: a new result or another format is no change.
 *
 * Another writer does not say what it did, so a move of rows or columns is concluded, and only from
 * the lines directly beside the cell: they read as before, nothing else on the sheet looks like them,
 * and the cell's line is still between them. A line that ends before the cell says nothing about it.
 *
 * When those beside it cannot tell, the cell can still be known to have stayed: its own row, without
 * the cell, reads as before and like no other one, no row that can be told apart is elsewhere, and one
 * such row stands above it and one below. What was written into the cell's column of such a row does
 * not count, unless cells of that column may have moved. On one of the two sides it is enough that the
 * only row there was edited and is still the same one. A row that reads otherwise beside the cell must
 * have kept something of its own, or be in a list that was looked at from end to end: it may have changed
 * places with one farther away. Otherwise the answer is that nobody knows.
 */
import type { CellRef, CellSource } from "../grid/cellSource.js";
import { inputOf } from "./cellInput.js";

/** Rows and columns looked at on each side of the cell. */
const REACH = 40;
/** So many empty rows end a list. */
const ENDS = 10;

export interface CellPlace {
  row: number;
  col: number;
  /** What was written in the cell, and is now. */
  was: string;
  now: string;
  /** What an editor on the cell shows now. */
  input: string;
}

/** What is written in a cell, whatever its format and its result. */
export function rawOf(ref: CellRef | null): string {
  if (!ref) return "";
  const { formula, value } = ref.cell;
  if (formula) return `=${formula}`;
  return value.kind === "empty" ? "" : `${value.kind}:${"value" in value ? String(value.value) : ""}`;
}

/** Row numbers and column letters in a formula change when its cell moves. */
const still = (raw: string) => (raw.startsWith("=") ? raw.replace(/\$?[A-Z]{1,3}\$?\d+/gi, "@").replace(/\$?\d+:\$?\d+|\$?[A-Z]{1,3}:\$?[A-Z]{1,3}/gi, "@") : raw);

/** By how much a line and the ones behind it moved, and where a line is that can be told from the others. */
interface Shift {
  at: number;
  by: number;
  to(line: number): number | undefined;
}

/** Whether a formula is the one of before, with its references moved as the lines they name were. */
function follows(was: string, now: string, rows: Shift, cols: Shift): boolean {
  if (still(was) !== still(now)) return false;
  const refs = (f: string) => [...f.matchAll(/(.?)(\$?[A-Z]{1,3}\$?\d+|\$?\d+:\$?\d+|\$?[A-Z]{1,3}:\$?[A-Z]{1,3})(?![\w(])/gi)];
  const parts = (ref: string) => ref.toUpperCase().replace(/\$/g, "").match(/[A-Z]+|\d+/g)!;
  const index = (part: string) => (/\d/.test(part) ? +part - 1 : [...part].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) - 1);
  const moved = (a: string, b: string) => {
    const { at, by, to } = /\d/.test(a) ? rows : cols;
    const line = index(a);
    const known = to(line);
    return index(b) === (known ?? line + (line >= at ? by : 0)) || (known === undefined && line < at && index(b) === line + by);
  };
  const next = refs(now);
  return refs(was).every(([, before, ref], i) => {
    const other = parts(next[i][2]);
    // Of another sheet, whose rows did not move with this one's, or the end of a range there.
    if (/[!:]/.test(before) && next[i][2] === ref) return true;
    return parts(ref).every((part, k) => moved(part, other[k]));
  });
}

/** The rows of the block, or its columns: what is written in each, by index. A line not read is in no `read`. */
interface Lines {
  /** The cell's own line. */
  at: number;
  read: Set<number>;
  old: Map<number, string>;
  next: Map<number, string>;
}

/** The lines that hold something no other one does. */
function onlyOnce(lines: Map<number, string>): Map<string, number> {
  const seen = new Map<string, number>();
  const twice = new Set<string>();
  for (const [i, key] of lines) {
    if (!key) continue;
    if (seen.has(key)) twice.add(key);
    seen.set(key, i);
  }
  for (const key of twice) seen.delete(key);
  return seen;
}

/** Where a line of the old block that can be told from all others is now. */
function finder(old: Map<number, string>, next: Map<number, string>) {
  const a = onlyOnce(old);
  const b = onlyOnce(next);
  return (i: number): number | undefined => {
    const key = old.get(i);
    return key !== undefined && a.get(key) === i ? b.get(key) : undefined;
  };
}

/**
 * Where the cell's line is now: between the two lines it was between. `edge`: one side is the sheet's
 * edge or the empty rest behind the last line (`ends`), so only the other one says so.
 */
function between(l: Lines): { to: number; edge: boolean; ends: boolean } | null {
  const now = finder(l.old, l.next);
  const emptyBehind = (lines: Map<number, string>, i: number) => l.read.has(i + 1) && ![...lines.keys()].some((k) => k > i);
  const before = l.at === 0 ? -1 : now(l.at - 1);
  if (before === undefined) return null;
  const to = before + 1;
  if (now(l.at + 1) === to + 1) return { to, edge: l.at === 0, ends: false };
  return l.at > 0 && emptyBehind(l.old, l.at) && emptyBehind(l.next, to) ? { to, edge: true, ends: true } : null;
}

/**
 * `spillAnchor`: the anchor of the spill the old sheet had at a cell. Null: not known, because the
 * cells were not read in both versions or the page cannot tell where the cell went.
 */
export function cellPlace(old: CellSource | null, next: CellSource | null, row: number, col: number, spillAnchor?: (row: number, col: number) => { row: number; col: number } | null): CellPlace | null {
  if (!old || !next || !old.loaded(row, col) || !next.loaded(row, col)) return null;
  const r0 = Math.max(0, row - REACH);
  const c0 = Math.max(0, col - REACH);
  const cols: number[] = [];
  for (let c = c0; c <= col + REACH; c++) if (old.loaded(row, c) && next.loaded(row, c)) cols.push(c);
  const rows: number[] = [];
  for (let r = r0; r <= row + REACH; r++) if (old.loaded(r, col) && next.loaded(r, col)) rows.push(r);

  const lines = (at: number): Lines => ({ at, read: new Set(), old: new Map(), next: new Map() });
  const byRow = lines(row);
  const byCol = lines(col);
  // The rows without the cell's column, which may hold another value now, and with nothing but the columns beside it.
  const rest = lines(row);
  const beside = lines(row);
  // The columns without the cell's row.
  const down = lines(col);
  const add = (m: Map<number, string>, i: number, across: number, raw: string) => void m.set(i, `${m.get(i) ?? ""}${JSON.stringify([across, raw])}`);
  for (const c of cols) byCol.read.add(c);
  for (const r of rows) {
    if (!cols.every((c) => old.loaded(r, c) && next.loaded(r, c))) continue;
    for (const l of [byRow, rest, beside]) l.read.add(r);
    for (const [src, side] of [[old, "old"], [next, "next"]] as const) {
      src.forRow(r, cols[0], cols[cols.length - 1], (ref) => {
        const c = ref.cell.col;
        // A result of a spill changes with what it is made from.
        const spill = ref.cell.formula ? null : spillAnchor?.(r, c);
        const raw = spill ? `spill ${r - spill.row},${c - spill.col}` : still(rawOf(ref));
        if (!raw) return;
        add(byRow[side], r, c, raw);
        add(byCol[side], c, r, raw);
        if (c !== col) add(rest[side], r, c, raw);
        if (r !== row) add(down[side], c, r, raw);
        if (side === "old" && Math.abs(c - col) === 1) add(beside.old, r, c, raw);
      });
    }
  }
  beside.next = beside.old;
  const sameRest = rest.old.get(row) === rest.next.get(row);
  const same = sameRest && rows.every((r) => r === row || byRow.old.get(r) === byRow.next.get(r));

  const columnOf = finder(byCol.old, byCol.next);
  const rowOf = finder(rest.old, rest.next);
  const wasRow = finder(rest.next, rest.old);
  const wasColumn = finder(byCol.next, byCol.old);
  const restOf = finder(down.old, down.next);
  const wasRest = finder(down.next, down.old);
  const lastOf = (l: Map<number, string>) => Math.max(-1, ...l.keys());

  /** What the row holds from the column on, by the distance to it. */
  const tail = (src: CellSource, r: number, from: number, own: boolean) => {
    const cells: unknown[] = [];
    if (rest.read.has(r)) src.forRow(r, from, cols[cols.length - 1], (ref) => void ((own || ref.cell.col !== from) && rawOf(ref) && cells.push([ref.cell.col - from, still(rawOf(ref))])));
    return cells.length ? JSON.stringify(cells) : "";
  };
  /**
   * Whether the column went to `to`, the rows to `row + by`: one row still holds the same from there on.
   * With nothing there before, no column can have been taken from it.
   */
  function columnAt(to: number, by: number): boolean {
    if ([columnOf(col), restOf(col)].some((c) => (c ?? to) !== to) || [wasColumn(to), wasRest(to)].some((c) => (c ?? col) !== col)) return false;
    const from = rows.filter((r) => tail(old!, r, col, r !== row));
    // What the column itself holds says more than what is behind it: another one may have come in its place.
    const own = from.filter((r) => r !== row && rawOf(old!.cellAt(r, col)));
    const once = (r: number, raw: string) => cols.every((c) => c === col || still(rawOf(old!.cellAt(r, c))) !== raw);
    const stands = (r: number, n: number) => {
      const raw = own.length && rest.read.has(n) ? still(rawOf(old!.cellAt(r, col))) : "";
      return (!!raw && raw === still(rawOf(next!.cellAt(n, to))) && once(r, raw)) || tail(next!, n, to, true) === tail(old!, r, col, true);
    };
    return !from.length || (own.length ? own : from).some((r) => stands(r, r) || stands(r, r + by));
  }

  /** Whether cells of the column alone may have moved in it: one holds now what another one held before. */
  function shifted(): boolean {
    const held = (src: CellSource, r: number) => still(rawOf(src.cellAt(r, col)));
    const written = rows.filter((r) => held(old!, r) !== held(next!, r));
    const before = new Set(written.map((r) => held(old!, r)).filter(Boolean));
    return written.some((r) => before.has(held(next!, r)));
  }

  /**
   * The only row with content on one side of the cell was edited beside the column, and is still that
   * row: it kept a cell, and the one in the column. None of its cells holds what another one of it did.
   */
  function edited(above: boolean): boolean {
    const side = (l: Map<number, string>) => [...l.keys()].filter((r) => (above ? r < row : r > row));
    const [r, ...more] = side(byRow.old);
    if (r === undefined || more.length || side(byRow.next).join() !== `${r}` || shifted()) return false;
    // Every row up to the sheet's edge, or to an empty one behind it, was read.
    const [from, to] = above ? [0, row] : [row, r + 1];
    for (let i = from; i <= to; i++) if (!rest.read.has(i)) return false;
    const cells = cols.map((c) => ({ c, was: still(rawOf(old!.cellAt(r, c))), now: still(rawOf(next!.cellAt(r, c))) }));
    const held = new Set(cells.map((x) => x.was));
    const changed = cells.filter((x) => x.was !== x.now);
    return cells.some((x) => x.was && x.was === x.now) && changed.every((x) => x.c !== col && (!x.now || !held.has(x.now)));
  }

  /** The cell stands where it was, by its own row and the rows on both sides that can be told apart. */
  function stayed(): boolean {
    if (rowOf(row) !== row) return false;
    const now = finder(byRow.old, byRow.next);
    // Told apart by what is beside the column: once before and once now, never by nothing.
    const beyond = shifted() ? () => false : (r: number) => rowOf(r) === r;
    const known = [...byRow.old.keys()].filter((r) => now(r) !== undefined || beyond(r));
    if (known.some((r) => (now(r) ?? r) !== r) || [...rest.old.keys()].some((r) => (rowOf(r) ?? r) !== r)) return false;
    const end = lastOf(rest.old);
    const above = known.some((r) => r < row);
    const below = known.some((r) => r > row);
    if ((row === 0 || above) && (below || (rest.read.has(row + 1) && end === row && lastOf(rest.next) === end))) return true;
    return above ? edited(false) : below && edited(true);
  }

  function place(): { row: number; col: number } | null {
    // The columns beside it, and in them the rows above and below: these say both.
    const c = between(byCol);
    const rowsBeside = c && between(beside);
    let r = between(byRow);
    // The rows around it are there, but its own went elsewhere, or another one came in its place.
    if (r && (((r.edge || r.to !== row) && rest.old.get(row) !== rest.next.get(r.to)) || (rowOf(row) ?? r.to) !== r.to || (wasRow(r.to) ?? row) !== row)) r = null;
    if (c && rowsBeside && (!r || r.to === row) && (rowOf(row) ?? row) === row && (wasRow(row) ?? row) === row && columnAt(c.to, 0)) {
      // Those columns end above it: its row stands only when the whole sheet ends there, too.
      const ends = lastOf(rest.old) <= row && lastOf(rest.next) <= row && sameRest;
      if (!rowsBeside.ends || (c.to === col && ends)) return { row, col: c.to };
    }
    // Some column is elsewhere now: whether the cell's own is, nobody knows.
    if (cols.some((i) => (columnOf(i) ?? i) !== i)) return null;
    const at = r ? r.to : stayed() ? row : null;
    return at !== null && columnAt(col, at - row) ? { row: at, col } : null;
  }
  /**
   * The rows may have changed places: what stood beside the cell stands beside another one now that had
   * something else there, or what stands beside it now stood beside another one that has lost it.
   */
  function exchanged(): boolean {
    const went = (from: Map<number, string>, to: Map<number, string>) => {
      const own = from.get(row);
      return !!own && [...to].some(([r, held]) => held === own && from.get(r) !== own);
    };
    return went(rest.old, rest.next) || went(rest.next, rest.old);
  }
  /**
   * Its row reads otherwise beside the cell and may be one from farther away than was looked: nothing in
   * it is as before that no other row holds. Not asked when the whole list was looked at.
   */
  function replaced(): boolean {
    const last = Math.max(lastOf(rest.old), lastOf(rest.next), row);
    const whole = Array.from({ length: last + 1 + ENDS }, (_, r) => r).every((r) => rest.read.has(r));
    const kept = (c: number) => {
      const raw = still(rawOf(old!.cellAt(row, c)));
      return c !== col && !!raw && raw === still(rawOf(next!.cellAt(row, c))) && [...rest.read].every((r) => r === row || still(rawOf(old!.cellAt(r, c))) !== raw);
    };
    return !whole && !cols.some(kept);
  }
  const to = same ? { row, col } : place();
  if (to?.row === row && !sameRest && (exchanged() || replaced())) return null;
  if (!to || !next.loaded(to.row, to.col)) return null;
  const was = rawOf(old.cellAt(row, col));
  const ref = next.cellAt(to.row, to.col);
  let now = rawOf(ref);
  // A cell of a spill holds a result: nothing is written in it as long as its formula still spills.
  const anchor = now === was || ref?.cell.formula ? null : (spillAnchor?.(row, col) ?? null);
  if (anchor) {
    const before = old.cellAt(anchor.row, anchor.col);
    const after = next.cellAt(anchor.row + to.row - row, anchor.col + to.col - col);
    if (after?.cell.formula && still(rawOf(after)) === still(rawOf(before)) && after.cell.value.kind !== "error") now = was;
  }
  if (now !== was && follows(was, now, { at: row, by: to.row - row, to: rowOf }, { at: col, by: to.col - col, to: columnOf })) now = was;
  return { ...to, was, now, input: inputOf(ref) };
}
