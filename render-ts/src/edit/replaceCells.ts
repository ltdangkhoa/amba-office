/**
 * Find and replace in a spreadsheet grid, headless: the state behind a replace row under the
 * find box.
 *
 * - The find box stays the one search box: while the replace row is open its search goes
 *   through the transport's `replaceFind` with the options (match case, entire cell, formulas or
 *   values, sheet or workbook), so the marks and Enter walk exactly the cells a replace would
 *   change. The options take part in find's scope (`replaceScopeKey`): a change searches again.
 * - Replace one: the active cell when it is a match (Excel's Replace), then the next match.
 * - Replace all: every match as ONE owner edit (at most the host's cap of cells per call,
 *   `REPLACE_CAP` unless the `cap` option says otherwise; the status says so when it is hit).
 *   The cap is the host's: it bounds one owner write (one revision snapshot, one undo step).
 * - Each write is one undo step: undo reverts its revision, redo replaces again.
 * - Keys in the replace box: Enter next, Shift+Enter previous, Escape closes the whole bar.
 *
 * Framework-free: the status is a key with params for the host to translate; the state is
 * announced through `onChange`.
 */
import type { OfficeLocale } from "./numberLocale.js";
import { busyNow } from "./busyNow.js";
import type { Cell } from "../grid/paintMarks.js";
import type { ReplaceOptions, ReplaceResult, ReplaceTransport } from "./editTransport.js";
import { cellsOfFlat, type FindAnswer, type FindBoxKey } from "./findCells.js";
import type { EditWriter } from "./pasteFlow.js";
import { ALL_CELLS } from "./structureEdit.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/**
 * Cells one replace-all writes: the default of the `cap` option, the host's own limit on one
 * owner write (one revision snapshot, one undo step). A host that writes more per call says
 * so with `cap`.
 */
export const REPLACE_CAP = 10_000;

/** The options a replace row opens with: Excel's Replace looks in formulas by default. */
export const REPLACE_DEFAULT_OPTIONS: Readonly<ReplaceOptions> = { matchCase: false, entireCell: false, lookIn: "formulas", within: "sheet" };

/** The status keys a replace reports (`done` `{ n }`, `skipped` `{ n, skipped }`, `capped` `{ n, max }`). */
export type ReplaceStatusKey = "canvas_replace_done" | "canvas_replace_skipped" | "canvas_replace_capped" | "canvas_replace_none" | "canvas_edit_busy_notice" | "canvas_edit_conflict";

/** The status line under the replace row. */
export interface ReplaceStatus {
  key: ReplaceStatusKey;
  params?: Record<string, number>;
}

/** What a written replace reports: the cap first, then the skipped cells, else the count. */
export function replaceStatusOf(r: ReplaceResult, cap = REPLACE_CAP): ReplaceStatus {
  const n = r.replaced;
  if (r.capped) return { key: "canvas_replace_capped", params: { n, max: cap } };
  if (r.skipped) return { key: "canvas_replace_skipped", params: { n, skipped: r.skipped } };
  return { key: "canvas_replace_done", params: { n } };
}

/** The options as a key (changes with any of them). */
export function replaceOptionsKey(o: ReplaceOptions): string {
  return `${o.matchCase}|${o.entireCell}|${o.lookIn}|${o.within}`;
}

/** Replace's state; a new object after every change. */
export interface CellReplaceState {
  /** The replace row is open. */
  readonly open: boolean;
  /** The replace box's text. */
  readonly replacement: string;
  readonly options: Readonly<ReplaceOptions>;
  /** The last write's status (or a refusal), null when none; a new query or option clears it. */
  readonly status: ReplaceStatus | null;
  /** The matches over the whole scope (the sheet or the workbook) of the last search. */
  readonly total: number;
}

/** Find's part of the scope while the row is open: the options key, "" when closed. */
export function replaceScopeKey(s: Pick<CellReplaceState, "open" | "options">): string {
  return s.open ? replaceOptionsKey(s.options) : "";
}

/** What replace needs of find (`createCellFind` fits; a host may pass its own wrapper). */
export interface ReplaceFindPort {
  query(): string;
  matches(): readonly Cell[];
  refresh(): Promise<void>;
  next(): Promise<void>;
  prev(): Promise<void>;
  /** Shows the find bar and focuses its box. */
  open(): void;
  /** Closes the whole find bar. */
  close(): void;
}

export interface CellReplaceOptions {
  transport: ReplaceTransport;
  writer: EditWriter;
  find: () => ReplaceFindPort;
  /** Whether there is a file to search and write. */
  hasFile: () => boolean;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  /** The grid's language (values are matched as shown in it). */
  locale: () => OfficeLocale;
  active: () => Cell;
  /** Whether the file may be edited at all. */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  /** A write is saving. */
  saving: () => boolean;
  /** The host's cap of cells one replace-all writes (its `capped` answer); default `REPLACE_CAP`. */
  cap?: number;
}

export interface CellReplace {
  state(): CellReplaceState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: CellReplaceState) => void): () => void;
  /** Find's part of the scope (`replaceScopeKey`). */
  key(): string;
  options(): ReplaceOptions;
  setReplacement(text: string): void;
  setOptions(patch: Partial<ReplaceOptions>): void;
  /** Find's search while the row is open: the matches with the options, the scope's total kept. */
  search(query: string): Promise<FindAnswer>;
  /** Opens the row (and the find bar). */
  show(): void;
  close(): void;
  /** The active cell when it is a match, then the next match. */
  replaceOne(): Promise<void>;
  /** Every match in the scope, one revision. */
  replaceAll(): Promise<void>;
  /** Keys in the replace box; `focusGrid` after Escape. True when handled. */
  handleKey(e: FindBoxKey, focusGrid: () => void): boolean;
  /** Whether a replace may run now (editable, writable, no editor open, nothing saving). */
  canEdit(): boolean;
}

export function createCellReplace(o: CellReplaceOptions): CellReplace {
  let s: CellReplaceState = { open: false, replacement: "", options: { ...REPLACE_DEFAULT_OPTIONS }, status: null, total: 0 };
  const listeners = new Set<(s: CellReplaceState) => void>();
  function set(next: Partial<CellReplaceState>) {
    s = { ...s, ...next };
    for (const fn of listeners) fn(s);
  }
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing() && !o.saving();
  const options = (): ReplaceOptions => ({ ...s.options });

  /** The query and options the status was last shown for: a new one clears it. */
  let searched = "";
  async function search(query: string): Promise<FindAnswer> {
    const signature = `${replaceScopeKey(s)}\u0000${query}`;
    if (signature !== searched && s.status) set({ status: null });
    searched = signature;
    const sheet = o.sheetName();
    if (!o.hasFile() || !sheet) return { cells: [], truncated: false };
    const r = await o.transport.replaceFind(sheet, query, options(), o.locale());
    set({ total: r.total });
    return { cells: cellsOfFlat(r.cells), truncated: r.truncated };
  }

  /** One owner write of the replace (undo records the revision); null when nothing was written. */
  async function run(find: string, cell: Cell | null, place?: WritePlace): Promise<ReplaceResult | null> {
    if (place && !placeHolds(o, place)) {
      set({ status: { key: "canvas_edit_conflict" } });
      return null;
    }
    const sheet = place ? place.sheet : o.sheetName();
    if (!sheet || !canEdit()) {
      if (place || busyNow(o)) set({ status: { key: "canvas_edit_busy_notice" } });
      return null;
    }
    const opts = options();
    const withText = s.replacement;
    const at = cell ? { row: cell.row, col: cell.col } : null;
    // A redo reads both texts as they were meant.
    const locale = o.locale();
    const send = () => o.writer.send((base) => o.transport.replace(sheet, find, withText, opts, at, base, locale));
    const res = await send();
    if (!res) return null;
    set({ status: replaceStatusOf(res, o.cap ?? REPLACE_CAP) });
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        // Replace all answers how many cells it wrote, not which.
        changes: at ? [{ firstRow: at.row, firstCol: at.col, lastRow: at.row, lastCol: at.col }] : opts.within === "sheet" ? [ALL_CELLS] : "all",
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const again = await send();
          if (again?.revisionId) revision = again.revisionId;
          return !!again?.revisionId;
        },
      });
    }
    return res;
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    key: () => replaceScopeKey(s),
    options,
    setReplacement(text) {
      if (text !== s.replacement) set({ replacement: text });
    },
    setOptions(patch) {
      const next = { ...s.options, ...patch };
      if (replaceOptionsKey(next) !== replaceOptionsKey(s.options)) set({ options: next });
    },
    search,
    show() {
      set({ open: true, status: null });
      o.find().open();
    },
    close() {
      if (s.open || s.status) set({ open: false, status: null });
    },
    async replaceOne() {
      const f = o.find();
      const query = f.query().trim();
      if (query && busyNow(o)) set({ status: { key: "canvas_edit_busy_notice" } });
      if (!query || !canEdit()) return;
      const place = writePlace(o);
      const a = { ...o.active() };
      await f.refresh();
      // Another sheet's matches say nothing about the cell: the host then checks it itself.
      if (place.sheet !== o.sheetName() || f.matches().some((c) => c.row === a.row && c.col === a.col)) {
        if (!(await run(query, a, place))) return;
      }
      await f.next();
    },
    async replaceAll() {
      const query = o.find().query().trim();
      if (!query) return;
      const r = await run(query, null);
      if (r && r.replaced === 0 && !r.skipped) set({ status: { key: "canvas_replace_none" } });
    },
    handleKey(e, focusGrid) {
      if (e.key === "Enter") {
        e.preventDefault();
        void (e.shiftKey ? o.find().prev() : o.find().next());
      } else if (e.key === "Escape") {
        e.preventDefault();
        // Escape closes the whole find bar, as in the find box.
        o.find().close();
        focusGrid();
      } else return false;
      return true;
    },
    canEdit,
  };
}
