/**
 * Find in a spreadsheet grid, headless: the state behind a find box over a host that searches
 * the whole sheet.
 *
 * - A query lists the matching cells (sheet coordinates, row-major); the grid never filters
 *   rows. Next and previous jump to them, starting from the active cell, wrapping.
 * - The host searches (`search`, for example `findSearch` over a `FindTransport`), so the grid
 *   never holds the workbook. One search runs at a time; typing while it runs searches only the
 *   latest query once it is back. A failed search finds nothing.
 * - Or the host answers a page at a time (`searchPage`, the crate's `sheet_find_page` with its
 *   `next` cursor): the first page shows at once, the count reads "N+" while more pages are
 *   left, and next / previous fetch further pages when they go past the hits loaded. A new
 *   query, a scope change or closing aborts the search in flight (its `AbortSignal`).
 * - A new query, another sheet or another file version (`rescope`) has no current match until
 *   next / previous picks one.
 * - Keys in the find box: Enter / Shift+Enter jump, Escape closes, the replace key opens the
 *   replace row, ⌘F / Ctrl+F selects the box's text.
 *
 * Framework-free: the host keeps the focus (it focuses its box after `open`) and mirrors the
 * state announced through `onChange`.
 */
import type { OfficeLocale } from "./numberLocale.js";
import type { Cell, FindMarks } from "../grid/paintMarks.js";
import type { FindTransport, SpreadsheetFindResult } from "./editTransport.js";

/** A search's answer: the matching cells, row-major. */
export interface FindAnswer {
  cells: Cell[];
  /** More cells matched than the host returned. */
  truncated: boolean;
}

/**
 * A page of a host search: the matches from the cursor on (row-major), and the cursor of the
 * next page, or null after the last match. The cursor is the host's (the crate's
 * `FindPage.next`, for example `[row, col]`); find only hands it back.
 */
export interface FindPageAnswer<C = unknown> {
  cells: Cell[];
  next: C | null;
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
  o: { hasFile: () => boolean; sheetName: () => string | undefined; locale: () => OfficeLocale },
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
  /** More cells match than `matches` holds: the host's cap, or pages not fetched yet. */
  readonly truncated: boolean;
}

export interface CellFindOptions {
  /** Searches the shown sheet for a (non-empty, trimmed) query, all at once. */
  search?: (query: string) => Promise<FindAnswer>;
  /**
   * Searches a page at a time, from `from` (null: the first page; else the `next` of the page
   * before). Abort when `signal` fires: the query, the scope or the bar changed. Used instead
   * of `search` when given; a failed first page finds nothing, a failed later page keeps the
   * hits loaded (the count stays "N+").
   */
  searchPage?: (query: string, from: unknown, signal: AbortSignal) => Promise<FindPageAnswer>;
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
  /** With `searchPage`: fetches the next page, if any (true when one was added). */
  more(): Promise<boolean>;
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

  function refreshOnce(): Promise<void> {
    if (running) return running;
    const key = wanted();
    if (key === answered) return Promise.resolve();
    if (!key) {
      answered = "";
      set({ matches: [], truncated: false });
      return Promise.resolve();
    }
    const q = s.query.trim();
    const search = o.search ?? (async () => ({ cells: [], truncated: false }));
    running = search(q)
      .catch((): FindAnswer => ({ cells: [], truncated: false }))
      .then((r) => {
        answered = key;
        set({ matches: r.cells, truncated: r.truncated });
      })
      .finally(() => {
        running = null;
      })
      .then(() => (wanted() === answered ? undefined : refreshOnce()));
    return running;
  }

  // ─── Pages (`searchPage`) ───
  /** The query and scope the loaded pages belong to ("" when none). */
  let pageKey = "";
  let pageQuery = "";
  /** Aborts the pages of `pageKey`. */
  let ctrl: AbortController | null = null;
  /** The next page's cursor; null when every page is loaded. */
  let cursor: unknown = null;
  let first: Promise<void> | null = null;
  let later: Promise<boolean> | null = null;

  function startPages(): Promise<void> {
    const key = wanted();
    if (key === pageKey) return first ?? Promise.resolve();
    ctrl?.abort();
    ctrl = null;
    later = null;
    cursor = null;
    pageKey = key;
    if (!key) {
      first = null;
      set({ matches: [], truncated: false });
      return Promise.resolve();
    }
    const c = new AbortController();
    ctrl = c;
    pageQuery = s.query.trim();
    const p: Promise<void> = o.searchPage!(pageQuery, null, c.signal)
      .catch((): FindPageAnswer | null => null)
      .then((r) => {
        if (c.signal.aborted) return;
        cursor = r && r.cells.length ? r.next ?? null : null;
        set({ matches: r ? r.cells : [], truncated: cursor !== null });
      })
      .finally(() => {
        if (first === p) first = null;
      });
    first = p;
    return p;
  }

  async function refreshPages(): Promise<void> {
    for (;;) {
      const key = wanted();
      await startPages();
      if (wanted() === key && pageKey === key) return;
    }
  }

  /** Fetches the page after the loaded ones; false when there is none or the scope moved on. */
  function more(): Promise<boolean> {
    if (!o.searchPage) return Promise.resolve(false);
    if (later) return later;
    if (first || cursor === null || !ctrl) return Promise.resolve(false);
    const c = ctrl;
    const from = cursor;
    const p: Promise<boolean> = o.searchPage(pageQuery, from, c.signal)
      .catch((): FindPageAnswer | null => null)
      .then((r) => {
        if (c.signal.aborted) return false;
        if (!r) {
          // A failed page: keep what is loaded, still "N+", and stop asking.
          cursor = null;
          return false;
        }
        // An empty page cannot move on: take it as the last one.
        cursor = r.cells.length ? r.next ?? null : null;
        set({ matches: [...s.matches, ...r.cells], truncated: cursor !== null });
        return r.cells.length > 0;
      })
      .finally(() => {
        if (later === p) later = null;
      });
    later = p;
    return p;
  }

  const refresh = () => (o.searchPage ? refreshPages() : refreshOnce());

  /** `a` is at or before `b`, row-major. */
  const atOrBefore = (a: Cell, b: Cell) => a.row < b.row || (a.row === b.row && a.col <= b.col);

  async function jump(dir: 1 | -1) {
    await refresh();
    if (o.searchPage) {
      const key = pageKey;
      // The loaded hits must reach past the active cell: the next one after it, or the
      // previous one before it, is then loaded.
      for (;;) {
        const last = s.matches[s.matches.length - 1];
        if (key !== pageKey || cursor === null || (last && !atOrBefore(last, o.active()))) break;
        if (!(await more())) break;
      }
      if (key !== pageKey) return;
      // Previous from the first hit wraps to the last match of the sheet: load them all.
      const i = findJumpIndex(s.matches, o.active(), s.index, dir);
      if (dir < 0 && cursor !== null && i === s.matches.length - 1) {
        while (key === pageKey && cursor !== null && (await more()));
        if (key !== pageKey) return;
      }
    }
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
    more,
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
