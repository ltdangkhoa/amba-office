/**
 * Find in a spreadsheet grid, headless: the state behind a find box over a host that searches
 * the whole sheet.
 *
 * - A query lists the matching cells (sheet coordinates, row-major); the grid never filters
 *   rows. Next and previous jump to them, starting from the active cell, wrapping.
 * - The host searches (`search`, for example `findSearch` over a `FindTransport`), so the grid
 *   never holds the workbook. One search runs at a time; typing while it runs searches only the
 *   latest query once it is back. A failed search finds nothing.
 * - A new query, another sheet or another file version (`rescope`) has no current match until
 *   next / previous picks one.
 * - Keys in the find box: Enter / Shift+Enter jump, Escape closes, the replace key opens the
 *   replace row, ⌘F / Ctrl+F selects the box's text.
 *
 * Framework-free: the host keeps the focus (it focuses its box after `open`) and mirrors the
 * state announced through `onChange`.
 */
import type { Cell, FindMarks } from "../grid/paintMarks.js";
import type { FindTransport, SpreadsheetFindResult } from "./editTransport.js";

/** A search's answer: the matching cells, row-major. */
export interface FindAnswer {
  cells: Cell[];
  /** More cells matched than the host returned. */
  truncated: boolean;
}

/** A key as find reads it (a DOM `KeyboardEvent` fits). */
export interface FindKey {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

/** A key in the find box (a DOM `KeyboardEvent` fits). */
export interface FindBoxKey extends FindKey {
  preventDefault(): void;
}

/** The host's flat `[row, col, row, col, …]` as cells (an odd trailing number is dropped). */
export function cellsOfFlat(flat: readonly number[]): Cell[] {
  const cells: Cell[] = [];
  for (let i = 0; i + 1 < flat.length; i += 2) cells.push({ row: flat[i], col: flat[i + 1] });
  return cells;
}

/** A host find result as an answer. */
export function findAnswerOf(r: SpreadsheetFindResult): FindAnswer {
  return { cells: cellsOfFlat(r.cells), truncated: r.truncated };
}

/**
 * The replace key: Ctrl+H (Windows, Linux) or ⇧⌘H (macOS, as Google Sheets). Plain ⌘H is the
 * macOS "Hide app" key, which the window menu takes before the page sees it.
 */
export function isReplaceKey(e: FindKey): boolean {
  if (e.altKey || e.key.toLowerCase() !== "h") return false;
  return (e.ctrlKey && !e.metaKey) || (e.metaKey && e.shiftKey);
}

/**
 * The match next / previous goes to: from the current match when the active cell is still on
 * it, else the first match after (before) the active cell in row-major order, wrapping. -1
 * when there is none.
 */
export function findJumpIndex(list: readonly Cell[], active: Cell, current: number, dir: 1 | -1): number {
  if (!list.length) return -1;
  const at = current >= 0 ? list[current] : undefined;
  if (at && at.row === active.row && at.col === active.col) return (current + dir + list.length) % list.length;
  if (dir > 0) {
    const i = list.findIndex((c) => c.row > active.row || (c.row === active.row && c.col > active.col));
    return i < 0 ? 0 : i;
  }
  for (let k = list.length - 1; k >= 0; k--) {
    const c = list[k];
    if (c.row < active.row || (c.row === active.row && c.col < active.col)) return k;
  }
  return list.length - 1;
}

/** The count as shown: "20000+" when the host stopped at its cap. */
export function findTotalText(count: number, truncated: boolean): string {
  return truncated ? `${count}+` : String(count);
}

/** A search over the host's `find`: nothing without a file; `sheetName` undefined searches the first sheet. */
export function findSearch(
  transport: FindTransport,
  o: { hasFile: () => boolean; sheetName: () => string | undefined; locale: () => string },
): (query: string) => Promise<FindAnswer> {
  return async (query) => {
    if (!o.hasFile()) return { cells: [], truncated: false };
    return findAnswerOf(await transport.find(o.sheetName() ?? null, query, o.locale()));
  };
}

/** Find's state; a new object after every change. */
export interface CellFindState {
  /** The find box's text. */
  readonly query: string;
  /** The find bar is shown. */
  readonly shown: boolean;
  /** The current match in `matches`, -1 for none. */
  readonly index: number;
  /** The matches of the trimmed query in the current scope, row-major. */
  readonly matches: readonly Cell[];
  readonly truncated: boolean;
}

export interface CellFindOptions {
  /** Searches the shown sheet for a (non-empty, trimmed) query. */
  search: (query: string) => Promise<FindAnswer>;
  /** The shown sheet and file version (and any search options): call `rescope` when it changes. */
  scope: () => string;
  active: () => Cell;
  /** Selects and reveals a match. */
  go: (c: Cell) => void;
  /** Gives the focus back to the grid (on close). */
  focusGrid: () => void;
  /** Selects the find box's text (⌘F / Ctrl+F in the box). */
  selectInput?: () => void;
  /** The replace key in the find box. */
  onReplace?: () => void;
  /** The bar closes (a replace row closes with it). */
  onClose?: () => void;
}

export interface CellFind {
  state(): CellFindState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: CellFindState) => void): () => void;
  query(): string;
  matches(): readonly Cell[];
  /** A new query: no current match, a search for it. */
  setQuery(query: string): void;
  /** Sets the current match (-1: none), for example when the sheet changes. */
  setIndex(index: number): void;
  /** The scope changed: no current match, a search again. */
  rescope(): void;
  /** Brings the matches up to the current query and scope (one search in flight at a time). */
  refresh(): Promise<void>;
  /** Waits for the matches, then goes to the next / previous one. */
  next(): Promise<void>;
  prev(): Promise<void>;
  /** Shows the bar; `text` (trimmed, non-empty) replaces the query. The host then focuses its box. */
  open(text?: string): void;
  /** Hides the bar, clears the query, closes the replace row and gives the focus to the grid. */
  close(): void;
  /** Keys in the find box; true when handled (the default was prevented). */
  handleKey(e: FindBoxKey): boolean;
  /** The highlights to paint, or null without matches. */
  marks(): FindMarks | null;
  /** The count as shown ("N+" when capped). */
  total(): string;
}

export function createCellFind(o: CellFindOptions): CellFind {
  let s: CellFindState = { query: "", shown: false, index: -1, matches: [], truncated: false };
  const listeners = new Set<(s: CellFindState) => void>();
  function set(next: Partial<CellFindState>) {
    s = { ...s, ...next };
    for (const fn of listeners) fn(s);
  }

  /** The query and scope `matches` answer ("" when none). */
  let answered = "";
  let running: Promise<void> | null = null;
  const wanted = () => {
    const q = s.query.trim();
    return q ? `${o.scope()}\u0000${q}` : "";
  };

  function refresh(): Promise<void> {
    if (running) return running;
    const key = wanted();
    if (key === answered) return Promise.resolve();
    if (!key) {
      answered = "";
      set({ matches: [], truncated: false });
      return Promise.resolve();
    }
    const q = s.query.trim();
    running = o
      .search(q)
      .catch((): FindAnswer => ({ cells: [], truncated: false }))
      .then((r) => {
        answered = key;
        set({ matches: r.cells, truncated: r.truncated });
      })
      .finally(() => {
        running = null;
      })
      .then(() => (wanted() === answered ? undefined : refresh()));
    return running;
  }

  async function jump(dir: 1 | -1) {
    await refresh();
    const i = findJumpIndex(s.matches, o.active(), s.index, dir);
    set({ index: i });
    if (i >= 0) o.go(s.matches[i]);
  }

  function setQuery(query: string) {
    if (query === s.query) return;
    set({ query, index: -1 });
    void refresh();
  }

  function close() {
    setQuery("");
    set({ shown: false });
    o.onClose?.();
    o.focusGrid();
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    query: () => s.query,
    matches: () => s.matches,
    setQuery,
    setIndex(index) {
      if (index !== s.index) set({ index });
    },
    rescope() {
      set({ index: -1 });
      void refresh();
    },
    refresh,
    next: () => jump(1),
    prev: () => jump(-1),
    open(text) {
      if (text?.trim()) setQuery(text.trim());
      if (!s.shown) set({ shown: true });
    },
    close,
    handleKey(e) {
      if (e.key === "Enter") {
        e.preventDefault();
        void jump(e.shiftKey ? -1 : 1);
      } else if (e.key === "Escape") {
        e.preventDefault();
        close();
      } else if (isReplaceKey(e)) {
        e.preventDefault();
        o.onReplace?.();
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        o.selectInput?.();
      } else return false;
      return true;
    },
    marks: () => (s.matches.length ? { matches: s.matches, current: s.index } : null),
    total: () => findTotalText(s.matches.length, s.truncated),
  };
}
