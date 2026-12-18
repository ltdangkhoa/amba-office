/**
 * The headless edit history of a grid: owner writes of one file through an `EditTransport`, the
 * file version they are based on, and the session's undo/redo steps. The file is the truth: the
 * history keeps no copy of cell values, only each step's inputs before and after (or a replay
 * of its own). Framework-free: the state is plain data replaced on every change and announced
 * through `onChange`, so a host can mirror it into its own store (a Vue ref, a signal); notices,
 * reloads, the optimistic preview and the selection go through callbacks.
 *
 * Versions: every write sends the version the tiles were read from, or the one our own last
 * write produced while the reload to it has not landed. A version change that is not ours
 * (another writer) ends the undo history: undo then does nothing instead of failing on a file
 * that no longer matches.
 *
 * Refusals: `conflict` clears the history and reloads; `busy` makes the grid read-only for
 * `BUSY_MS`; an `invalid` refusal of a binary save the host recognises gets its own notice; a
 * sheet past the engine's size limit (`package_too_large`) a short one; anything else the
 * failure notice with the message.
 */
import { editErrorOf, type EditTransport, type SpreadsheetCellEditResult, type SpreadsheetCellInput } from "./editTransport.js";

/** Sizes before and after a resize: stored column widths, row heights in points (null: automatic). */
export interface ResizeStep {
  cols: Array<{ col: number; before: number; after: number }>;
  rows: Array<{ row: number; before: number | null; after: number | null }>;
}

/** One undoable write. */
export interface EditStep {
  sheet: string;
  /** `beforeFormat`: the number format undo sets back (a typed date made a General cell a date). */
  cells: Array<{ row: number; col: number; before: string; after: string; beforeFormat?: string }>;
  /** A column/row resize (`cells` is then empty): replayed through the host's `replayResize`. */
  resize?: ResizeStep;
  /** Any other write (a fill, a paste, a row/column insert or delete): writes one side again; true when written. */
  replay?: (side: "before" | "after") => Promise<boolean>;
}

/** A cell shown optimistically while its write saves. */
export interface PendingCell {
  row: number;
  col: number;
  value: string;
}

/** The host's optimistic overlay of one write. */
export interface EditPreview {
  /** The write succeeded: `version` is the file that holds the values. */
  settle(version: string): void;
  /** The write was refused: the tiles' values show again. */
  drop(): void;
}

/** The notices the history reports; the host translates them. */
export type EditNoticeKey =
  | "canvas_edit_failed"
  | "canvas_edit_conflict"
  | "canvas_edit_busy_notice"
  | "canvas_xls_refused"
  | "canvas_edit_too_large"
  | "canvas_edit_undone"
  | "canvas_edit_redone";

/** How long a refused (`busy`) edit keeps the grid read-only before the next try is allowed. */
export const BUSY_MS = 4000;
/** The most undo steps kept; the oldest goes first. */
export const UNDO_LIMIT = 100;
/** How long an undo or redo pressed during a save waits for it to land. */
export const IDLE_WAIT_MS = 30_000;

/** The history's state; a new object (and new stacks when they changed) after every change. */
export interface EditHistoryState {
  readonly undoStack: readonly EditStep[];
  readonly redoStack: readonly EditStep[];
  /** A write is in flight. */
  readonly saving: boolean;
  /** Read-only until this time (ms) after a `busy` refusal. */
  readonly busyUntil: number;
  /** The clock when the busy state last changed: read-only while `busyUntil > now`. */
  readonly now: number;
}

export interface EditHistoryOptions {
  transport: EditTransport;
  /** The version (`fileVersion` of the sheet layout) the tiles were read from. */
  fileVersion: () => string | undefined;
  /** The sheet shown: previews and the selection after undo/redo apply only to it. */
  sheetName: () => string | undefined;
  /** Whether the host has a file to write at all (else a write fails with "no file version"). */
  canWrite?: () => boolean;
  /** Read-only for a reason of the host's (a lock, another writer at work). */
  blocked?: () => boolean;
  /** Reloads layout and tiles from the file. */
  reload: () => Promise<void> | void;
  notify: (key: EditNoticeKey, params?: Record<string, string | number>) => void;
  /** Paints values being written until the reloaded tiles hold them. */
  preview?: (cells: PendingCell[]) => EditPreview;
  /** Selects the cells an undo or redo wrote, called only when they are on the sheet shown. */
  selectCells?: (cells: Array<{ row: number; col: number }>) => void;
  /** A cell an undo or redo wrote. */
  onEdited?: (e: { sheet: string; row: number; col: number; value: string }) => void;
  /** Writes one side of a resize step again (undo/redo); true when written. */
  replayResize?: (sheet: string, step: ResizeStep, side: "before" | "after") => Promise<boolean>;
  /** Whether an `invalid` refusal is a binary save's refusal code (`canvas_xls_refused`). */
  isFormatRefusal?: (message: string) => boolean;
  /** Clock and timers (default: `Date.now`, `setTimeout`, `clearTimeout`). */
  clock?: () => number;
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (handle: unknown) => void;
}

export interface EditHistory {
  state(): EditHistoryState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: EditHistoryState) => void): () => void;
  /** Read-only: blocked by the host, or within `BUSY_MS` of a `busy` refusal. */
  readOnly(): boolean;
  /** The version a write is based on: the layout's, or our own last write's until the reload lands. */
  baseVersion(): string | undefined;
  /** Tell the history the layout's version changed (an outside write clears it). */
  fileVersionChanged(version: string | undefined, previous: string | undefined): void;
  /**
   * One owner write of the file: sends the base version, then reloads; null when refused
   * (handled here). `shown` is settled on success and dropped on refusal; `refused` shows its
   * own text for an `invalid` refusal (true when it did).
   */
  send<T extends { fileVersion: string }>(
    call: (baseVersion: string) => Promise<T>,
    shown?: EditPreview,
    refused?: (message: string) => boolean,
  ): Promise<T | null>;
  /** Writes `cells` of `sheet` (previewed when it is the sheet shown); null when refused. */
  write(sheet: string, cells: SpreadsheetCellInput[]): Promise<SpreadsheetCellEditResult | null>;
  /** Reverts the owner edit `revisionId`; null when refused. */
  revert(revisionId: string, shown?: EditPreview): Promise<{ fileVersion: string } | null>;
  /**
   * Marks a host step in flight that nothing may interleave with (planning a long sort before
   * its write): `saving` until set back, so edits wait and undo/redo wait for it like a write.
   */
  setSaving(saving: boolean): void;
  /** Adds a written step (a new step clears redo; at most `UNDO_LIMIT` are kept). */
  record(step: EditStep): void;
  clearHistory(): void;
  /** Undoes the last step (waits for a write in flight); nothing while read-only. */
  undo(): Promise<void>;
  redo(): Promise<void>;
}

export function createEditHistory(o: EditHistoryOptions): EditHistory {
  const clock = o.clock ?? (() => Date.now());
  const setTimer = o.setTimer ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const clearTimer = o.clearTimer ?? ((h: unknown) => clearTimeout(h as ReturnType<typeof setTimeout>));
  let s: EditHistoryState = { undoStack: [], redoStack: [], saving: false, busyUntil: 0, now: clock() };
  const listeners = new Set<(s: EditHistoryState) => void>();
  /** Version after our own last write: newer than the layout's until the reload lands. */
  let ownVersion: { from: string | undefined; to: string } | null = null;
  let busyTimer: unknown = null;

  function set(patch: Partial<EditHistoryState>) {
    s = { ...s, ...patch };
    for (const fn of [...listeners]) fn(s);
  }

  function readOnly(): boolean {
    return !!o.blocked?.() || s.busyUntil > s.now;
  }

  function baseVersion(): string | undefined {
    const layout = o.fileVersion();
    if (ownVersion && ownVersion.from === layout) return ownVersion.to;
    ownVersion = null;
    return layout;
  }

  function fileVersionChanged(v: string | undefined, prev: string | undefined) {
    if (v && prev && v !== prev && v !== ownVersion?.to) clearHistory();
  }

  function setBusy() {
    const now = clock();
    set({ now, busyUntil: now + BUSY_MS });
    if (busyTimer) clearTimer(busyTimer);
    // The event of another writer can lag the refusal by a moment: read-only meanwhile.
    busyTimer = setTimer(() => set({ now: clock() }), BUSY_MS + 10);
  }

  function clearHistory() {
    set({ undoStack: [], redoStack: [] });
  }

  async function send<T extends { fileVersion: string }>(
    call: (baseVersion: string) => Promise<T>,
    shown?: EditPreview,
    refused?: (message: string) => boolean,
  ): Promise<T | null> {
    const ready = o.canWrite?.() ?? true;
    const base = baseVersion();
    if (!ready || !base) {
      shown?.drop();
      o.notify("canvas_edit_failed", { error: "no file version" });
      return null;
    }
    set({ saving: true });
    try {
      const layoutVersion = o.fileVersion();
      const res = await call(base);
      ownVersion = { from: layoutVersion, to: res.fileVersion };
      shown?.settle(res.fileVersion);
      void o.reload();
      return res;
    } catch (e) {
      shown?.drop();
      const err = editErrorOf(e);
      if (err.kind === "conflict") {
        clearHistory();
        ownVersion = null;
        o.notify("canvas_edit_conflict");
        void o.reload();
      } else if (err.kind === "busy") {
        setBusy();
        o.notify("canvas_edit_busy_notice");
      } else if (err.kind === "invalid" && o.isFormatRefusal?.(err.message)) {
        // A binary save that cannot keep this edit yet: the host offers an .xlsx copy.
        o.notify("canvas_xls_refused", { code: err.message });
      } else if (/\bpackage_too_large\b/.test(err.message)) {
        // A sheet past the engine's size limit: a short notice, not the raw limit message.
        o.notify("canvas_edit_too_large");
      } else if (!(err.kind === "invalid" && refused?.(err.message))) {
        o.notify("canvas_edit_failed", { error: err.message });
      }
      return null;
    } finally {
      set({ saving: false });
    }
  }

  function write(sheet: string, cells: SpreadsheetCellInput[]) {
    if (!(o.canWrite?.() ?? true) || !baseVersion()) {
      o.notify("canvas_edit_failed", { error: "no file version" });
      return Promise.resolve(null);
    }
    // The new values show at once and stay until the reloaded tiles hold them.
    const shown = sheet === o.sheetName() ? o.preview?.(cells) : undefined;
    return send((base) => o.transport.writeCells(sheet, cells, base), shown);
  }

  function revert(revisionId: string, shown?: EditPreview) {
    return send((base) => o.transport.revertOwnerEdit(revisionId, base), shown);
  }

  function record(step: EditStep) {
    const undo = [...s.undoStack, step];
    if (undo.length > UNDO_LIMIT) undo.shift();
    set({ undoStack: undo, redoStack: [] });
  }

  /** Resolves true when no write is saving any more, false after `IDLE_WAIT_MS`. */
  function idle(): Promise<boolean> {
    if (!s.saving) return Promise.resolve(true);
    return new Promise((resolve) => {
      const stop = () => {
        listeners.delete(onState);
        clearTimer(timer);
      };
      const onState = (st: EditHistoryState) => {
        if (st.saving) return;
        stop();
        resolve(true);
      };
      const timer = setTimer(() => {
        stop();
        resolve(false);
      }, IDLE_WAIT_MS);
      listeners.add(onState);
    });
  }

  /** Moves `step` from the top of one stack to the other. */
  function shift(from: "undoStack" | "redoStack", step: EditStep) {
    const to = from === "undoStack" ? "redoStack" : "undoStack";
    set({ [from]: s[from].slice(0, -1), [to]: [...s[to], step] } as Partial<EditHistoryState>);
  }

  async function replay(from: "undoStack" | "redoStack", side: "before" | "after", notice: EditNoticeKey) {
    if (readOnly()) return;
    // Undo pressed while the last write is still saving (a long sheet) undoes it once it
    // lands, instead of being dropped.
    while (s.saving) if (!(await idle())) return;
    const stack = s[from];
    const step = stack[stack.length - 1];
    if (!step) return;
    if (step.resize || step.replay) {
      if (!(await (step.replay ? step.replay(side) : o.replayResize?.(step.sheet, step.resize!, side)))) return;
      shift(from, step);
      if (step.cells.length && step.sheet === o.sheetName()) o.selectCells?.(step.cells.map((c) => ({ row: c.row, col: c.col })));
      o.notify(notice);
      return;
    }
    const done = (
      await write(
        step.sheet,
        step.cells.map((c) => ({ row: c.row, col: c.col, value: c[side], ...(side === "before" && c.beforeFormat ? { format: c.beforeFormat } : {}) })),
      )
    )?.cells;
    if (!done) return;
    shift(from, step);
    if (step.sheet === o.sheetName()) o.selectCells?.(step.cells.map((c) => ({ row: c.row, col: c.col })));
    o.notify(notice);
    for (const c of done) o.onEdited?.({ sheet: step.sheet, row: c.row, col: c.col, value: c.value });
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    readOnly,
    baseVersion,
    fileVersionChanged,
    send,
    write,
    revert,
    setSaving: (saving) => set({ saving }),
    record,
    clearHistory,
    undo: () => replay("undoStack", "before", "canvas_edit_undone"),
    redo: () => replay("redoStack", "after", "canvas_edit_redone"),
  };
}
