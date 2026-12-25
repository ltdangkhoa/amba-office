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
import type { CellRect } from "../grid/geometry.js";
import type { PivotRefusalInfo } from "./pivotRefusal.js";
import type { NumberLocale } from "./numberLocale.js";
import { editErrorOf, type EditTransport, type SpreadsheetCellEditResult, type SpreadsheetCellInput } from "./editTransport.js";

/** Sizes before and after a resize: stored column widths, row heights in points (null: automatic). */
export interface ResizeStep {
  cols: Array<{ col: number; before: number; after: number }>;
  rows: Array<{ row: number; before: number | null; after: number | null }>;
}

/** One undoable write. */
export interface EditStep {
  sheet: string;
  /** `beforeFormat`: the number format undo sets back (a typed date made a General cell a date).
   * `beforePlain`: `before` is a formula that was stored plain, and goes back as one.
   * `numbers`: the signs both texts are written with. */
  cells: Array<{ row: number; col: number; before: string; after: string; beforeFormat?: string; beforePlain?: boolean; numbers?: NumberLocale }>;
  /** A column/row resize (`cells` is then empty): replayed through the host's `replayResize`. */
  resize?: ResizeStep;
  /** The sheet this step renamed. */
  renamed?: { from: string; to: string };
  /** The sheets whose cells lie elsewhere after this step, and after its undo (`cellsMoved`). */
  moves?: readonly string[];
  /**
   * The cells of `sheet` that hold something else after this step, and after its undo, besides
   * `cells`; `"all"`: any cell of the file. A step that only formats has none.
   */
  changes?: readonly CellRect[] | "all";
  /** It is about the whole workbook (its sheets, a new sheet, a clean-up): `onWritten` leaves it out. */
  wide?: boolean;
  /** Any other write (a fill, a paste, a row/column insert or delete): writes one side again; true when written. */
  replay?: (side: "before" | "after") => Promise<boolean>;
}

/** A cell shown optimistically while its write saves. */
export interface PendingCell {
  row: number;
  col: number;
  value: string;
  /** The signs `value` was typed with; absent: those of the grid. */
  numbers?: NumberLocale;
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
/** How long an undo, a redo or a queued cell commit waits for the save before it. */
export const IDLE_WAIT_MS = 30_000;

/** The history's state; a new object (and new stacks when they changed) after every change. */
export interface EditHistoryState {
  readonly undoStack: readonly EditStep[];
  readonly redoStack: readonly EditStep[];
  /** A write is in flight. */
  readonly saving: boolean;
  /** Cell commits running or waiting (`queueCommit`). */
  readonly commits: number;
  /**
   * Commits wait and none runs, for example for a reload. Their cells must not move meanwhile: a
   * host refuses its other edits as it does while `saving`. Typing goes on. True, too, while a
   * commit that runs asks whether it may write (`asking`). False once it writes, so the table
   * writes that belong to it are not refused.
   */
  readonly waiting: boolean;
  /** Read-only until this time (ms) after a `busy` refusal. */
  readonly busyUntil: number;
  /** The clock when the busy state last changed: read-only while `busyUntil > now`. */
  readonly now: number;
}

/** What a commit answers: whether it changed a table, or that its cell was not written. */
export type CommitResult = boolean | "refused";

/** How a queued commit ended: it ran, its turn never came, or a conflict before it stopped the queue. */
export type CommitTurn = "ran" | "late" | "conflict";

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
  /** The grid is closed: `reload` brings no layout any more, so queued commits wait for none. */
  closed?: () => boolean;
  notify: (key: EditNoticeKey, params?: Record<string, string | number>) => void;
  /** Paints values being written until the reloaded tiles hold them. */
  preview?: (cells: PendingCell[]) => EditPreview;
  /** Selects the cells an undo or redo wrote, called only when they are on the sheet shown. */
  selectCells?: (cells: Array<{ row: number; col: number }>) => void;
  /** A cell an undo or redo wrote. */
  onEdited?: (e: { sheet: string; row: number; col: number; value: string }) => void;
  /** A step was written, undone or redone on `sheet`, whatever sheet is shown; an undo's notice follows it. */
  onWritten?: (sheet: string) => void;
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
  /** Whether the layout is older than our own last write: its reload has not landed yet. */
  layoutBehind(): boolean;
  /** Tell the history the layout's version changed (an outside write clears it). */
  fileVersionChanged(version: string | undefined, previous: string | undefined): void;
  /**
   * One owner write of the file: sends the base version, then reloads; null when refused
   * (handled here). A writer records its step as soon as this answers, before it waits for
   * anything else: an undo pressed meanwhile picks its step right after that. `shown` is settled
   * on success and dropped on refusal; `refused` shows its own text for an `invalid` refusal (true
   * when it did); `info` is the refusal's code, when it has one.
   */
  send<T extends { fileVersion: string }>(
    call: (baseVersion: string) => Promise<T>,
    shown?: EditPreview,
    refused?: (message: string, info?: PivotRefusalInfo) => boolean,
  ): Promise<T | null>;
  /** Writes `cells` of `sheet` (previewed when it is the sheet shown); null when refused. */
  write(sheet: string, cells: SpreadsheetCellInput[], shown?: EditPreview): Promise<SpreadsheetCellEditResult | null>;
  /** Reverts the owner edit `revisionId`; null when refused. */
  revert(revisionId: string, shown?: EditPreview): Promise<{ fileVersion: string } | null>;
  /**
   * Marks a host step in flight that nothing may interleave with (planning a long sort before
   * its write): `saving` until set back, so edits wait and undo/redo wait for it like a write.
   */
  setSaving(saving: boolean): void;
  /**
   * A command has begun that will write, before its write is sent (a paste reading the
   * clipboard): an undo pressed from now on waits for it. The answer ends it; with `nothing` it
   * wrote nothing, and such an undo takes no earlier step in its place. It ends by itself, as one
   * that wrote nothing, after `IDLE_WAIT_MS`: a command that may still write then takes a new one.
   */
  hold(): (nothing?: boolean) => void;
  /**
   * Runs a whole cell commit (its write, its undo step and the table writes after it) once the
   * commits before it and any other write are finished: in this turn when nothing is in the way.
   * When the commit before answered true (it changed a table), it also waits for the reloaded
   * layout; one that answered `"refused"` wrote nothing. It never runs when its turn does not come within `IDLE_WAIT_MS` ("late"), nor after a
   * conflict ("conflict", answered once the file is reloaded): another writer may have moved its
   * cell.
   */
  queueCommit(run: () => Promise<CommitResult>): Promise<CommitTurn>;
  /** Waits, inside a commit that has written nothing yet, for the answer whether it may. */
  asking<T>(answer: Promise<T>): Promise<T>;
  /** A conflict stopped the queued commits; they are given back after the reload. */
  stopped(): boolean;
  /** Conflicts so far: a cell opened before the last one may have moved. */
  conflicts(): number;
  /** Versions seen so far that another writer made: grows between two calls when the file changed. */
  outsideChanges(): number;
  /** False while a write is on its way: a version read meanwhile may be its own, or another writer's. */
  versionSure(): boolean;
  /**
   * The name of now of the sheet that was called `sheet` when `cellsMoved()` answered `since`;
   * null when its cells were moved since then.
   */
  sheetNow(sheet: string, since: number): string | null;
  /**
   * How often steps of this session, undone and redone ones included, moved cells of `sheet` or
   * changed what `cells` of it hold. Without `sheet`: every such step, wherever it was.
   */
  cellsMoved(sheet?: string, cells?: CellRect): number;
  /** Adds a written step (a new step clears redo; at most `UNDO_LIMIT` are kept). */
  record(step: EditStep): void;
  clearHistory(): void;
  /**
   * Undoes the last step; nothing while read-only. The step is picked once no write is in flight,
   * no commit is queued and the last write's step is recorded, so it may be that write's.
   * When a write it waited for is refused or changed nothing (it records no step), only a step
   * written after that one is undone.
   */
  undo(): Promise<void>;
  redo(): Promise<void>;
  /** An undo or redo is waiting or running: a cell typed now would mix with it. */
  replaying(): boolean;
}

const meet = (a: CellRect, b: CellRect) => a.firstRow <= b.lastRow && b.firstRow <= a.lastRow && a.firstCol <= b.lastCol && b.firstCol <= a.lastCol;

export function createEditHistory(o: EditHistoryOptions): EditHistory {
  const clock = o.clock ?? (() => Date.now());
  const setTimer = o.setTimer ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const clearTimer = o.clearTimer ?? ((h: unknown) => clearTimeout(h as ReturnType<typeof setTimeout>));
  let s: EditHistoryState = { undoStack: [], redoStack: [], saving: false, commits: 0, waiting: false, busyUntil: 0, now: clock() };
  const listeners = new Set<(s: EditHistoryState) => void>();
  /**
   * Version after our own last write (`to`), and the ones before it the layout may still show:
   * with quick writes a reload can land on any of them.
   */
  let own: { older: Set<string | undefined>; to: string } | null = null;
  let sending = 0;
  /** The version seen last by `outsideChanges`, and how often another writer's took its place. */
  let seen: string | undefined;
  let outside = 0;
  /** A version the layout showed during a write: the write's own, or an outside one. */
  let unsure: string | null = null;
  let replays = 0;
  /** An undo or redo is under way: its step leaves its stack only after its write. */
  let replaying = false;
  let busyTimer: unknown = null;

  function set(patch: Partial<EditHistoryState>) {
    s = { ...s, ...patch, waiting: asks || (!running && queue.length > 0) };
    for (const fn of [...listeners]) fn(s);
  }

  function readOnly(): boolean {
    return !!o.blocked?.() || s.busyUntil > s.now;
  }

  function baseVersion(): string | undefined {
    const layout = o.fileVersion();
    if (own && (layout === own.to || own.older.has(layout))) return own.to;
    own = null;
    return layout;
  }

  function outsideChanges(): number {
    // During a write the layout may show its version before the answer names it: judged after it.
    const v = sending ? undefined : baseVersion();
    if (v && v !== seen) {
      if (seen) outside++;
      seen = v;
    }
    return outside;
  }

  const layoutBehind = () => !!own?.older.has(o.fileVersion());

  function fileVersionChanged(v: string | undefined, prev: string | undefined) {
    if (v && prev && v !== prev) {
      if (v === own?.to) own.older.clear();
      else if (sending && !own?.older.has(v)) unsure = v;
      else if (!own?.older.has(v)) clearHistory();
    }
    // Queued commits may be waiting for this layout.
    if (landed) set({});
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
    refused?: (message: string, info?: PivotRefusalInfo) => boolean,
  ): Promise<T | null> {
    const ready = o.canWrite?.() ?? true;
    const base = baseVersion();
    if (!ready || !base) {
      shown?.drop();
      o.notify("canvas_edit_failed", { error: "no file version" });
      return null;
    }
    const layoutVersion = o.fileVersion();
    outsideChanges();
    let refusal = false;
    sending++;
    set({ saving: true });
    try {
      const res = await call(base);
      const older = new Set(own?.older).add(base).add(layoutVersion);
      older.delete(res.fileVersion);
      own = { older, to: res.fileVersion };
      if (unsure !== null && unsure !== res.fileVersion) {
        clearHistory();
        outside++;
      }
      seen = res.fileVersion;
      unsure = null;
      shown?.settle(res.fileVersion);
      void o.reload();
      return res;
    } catch (e) {
      shown?.drop();
      refusal = true;
      // A commit answers for its own writes: a table that does not grow after it is no refusal.
      if (!running) noteRefusal();
      if (unsure !== null) clearHistory();
      unsure = null;
      const err = editErrorOf(e);
      if (err.kind === "conflict") {
        clearHistory();
        own = null;
        conflicts++;
        if (queue.length) {
          stopped = true;
          landed = () => o.fileVersion() !== layoutVersion;
        }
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
      } else if (!(err.kind === "invalid" && refused?.(err.message, err as PivotRefusalInfo))) {
        o.notify("canvas_edit_failed", { error: err.message });
      }
      return null;
    } finally {
      sending--;
      // A queued commit records its step before it ends.
      if (!running) turn(recorded, refusal || replaying);
      set({ saving: false });
    }
  }

  function write(sheet: string, cells: SpreadsheetCellInput[], own?: EditPreview) {
    if (!(o.canWrite?.() ?? true) || !baseVersion()) {
      own?.drop();
      o.notify("canvas_edit_failed", { error: "no file version" });
      return Promise.resolve(null);
    }
    // The new values show at once and stay until the reloaded tiles hold them.
    const shown = own ?? (sheet === o.sheetName() ? o.preview?.(cells) : undefined);
    return send((base) => o.transport.writeCells(sheet, cells, base), shown);
  }

  function revert(revisionId: string, shown?: EditPreview) {
    return send((base) => o.transport.revertOwnerEdit(revisionId, base), shown);
  }

  /**
   * What steps did to cells, undone and redone ones included, in order: moved those of a sheet, or
   * changed what an area holds (no sheet: any cell). A rename counts as a move under both names.
   */
  const touched: Array<{ sheet?: string; area?: CellRect; renamed?: { from: string; to: string } }> = [];
  /** The one place that hears of it: whatever points at cells asks `cellsMoved` whether its own are still there. */
  function noteCells(step: EditStep, side: "before" | "after") {
    const { sheet, changes = [], renamed: r } = step;
    const renamed = r && (side === "after" ? r : { from: r.to, to: r.from });
    if (renamed) for (const s of [renamed.from, renamed.to]) touched.push({ sheet: s, renamed });
    else for (const m of step.moves ?? []) touched.push({ sheet: m });
    if (changes === "all") touched.push({});
    else for (const area of changes) touched.push({ sheet, area });
    for (const c of step.cells) touched.push({ sheet, area: { firstRow: c.row, firstCol: c.col, lastRow: c.row, lastCol: c.col } });
  }
  function sheetNow(sheet: string, since: number): string | null {
    let name = sheet;
    for (const t of touched.slice(since)) {
      if (t.renamed) name = t.sheet === t.renamed.from && name === t.sheet ? t.renamed.to : name;
      else if (!t.area && t.sheet === name) return null;
    }
    return name;
  }
  function cellsMoved(sheet?: string, cells?: CellRect): number {
    if (sheet === undefined) return touched.length;
    const mine = (t: (typeof touched)[number]) => (t.sheet && !t.area ? t.sheet === sheet : !!cells && (!t.area || (t.sheet === sheet && meet(t.area, cells))));
    return touched.filter(mine).length;
  }

  function record(step: EditStep) {
    recorded++;
    noteCells(step, "after");
    const undo = [...s.undoStack, step];
    if (undo.length > UNDO_LIMIT) undo.shift();
    set({ undoStack: undo, redoStack: [] });
    written(step);
  }

  function written(step: EditStep) {
    if (!step.wide) o.onWritten?.(step.sheet);
  }

  /** Resolves true once `ok` holds, false when the state did not change for `IDLE_WAIT_MS`. */
  function until(ok: () => boolean): Promise<boolean> {
    if (ok()) return Promise.resolve(true);
    return new Promise((resolve) => {
      const end = (held: boolean) => {
        listeners.delete(onState);
        clearTimer(timer);
        resolve(held);
      };
      const wait = () => setTimer(() => end(false), IDLE_WAIT_MS);
      const onState = () => {
        if (ok()) return end(true);
        clearTimer(timer);
        timer = wait();
      };
      let timer = wait();
      listeners.add(onState);
    });
  }

  // ─── Cell commits, one after the other ───
  const queue: Array<{ run: () => Promise<CommitResult>; resolve: (turn: CommitTurn) => void; reject: (e: unknown) => void }> = [];
  let running = false;
  /** The commit that runs waits for a yes before its write. */
  let asks = false;
  let pumping = false;
  /** The queued commits wait for a reload: whether it has landed. */
  let landed: (() => boolean) | null = null;
  let stopped = false;
  let conflicts = 0;
  const next = () => !running && !s.saving && (!landed || !!o.closed?.() || landed());

  function queueCommit(run: () => Promise<CommitResult>): Promise<CommitTurn> {
    return new Promise((resolve, reject) => {
      set({ commits: s.commits + 1 });
      queue.push({ run, resolve, reject });
      void pump();
      // It did not start at once.
      if (!running) set({});
    });
  }

  async function pump() {
    if (pumping) return;
    pumping = true;
    while (queue.length) {
      // Checked again after the wait: another write may have started first.
      let inTime = true;
      while (inTime && !next()) inTime = await until(next);
      landed = null;
      if (inTime && !stopped) {
        void runCommit(queue.shift()!);
        continue;
      }
      const turn = stopped ? "conflict" : "late";
      stopped = false;
      const back = queue.splice(0);
      noteRefusal();
      set({ commits: s.commits - back.length });
      for (const c of back) c.resolve(turn);
    }
    pumping = false;
  }

  async function runCommit(c: (typeof queue)[number]) {
    running = true;
    if (s.waiting) set({});
    try {
      const reloads = await c.run();
      if (reloads === "refused") noteRefusal();
      else if (reloads && queue.length && !stopped) landed = () => !layoutBehind();
      c.resolve("ran");
    } catch (e) {
      c.reject(e);
    } finally {
      running = false;
      set({ commits: s.commits - 1 });
    }
  }

  async function asking<T>(answer: Promise<T>): Promise<T> {
    asks = true;
    set({});
    try {
      return await answer;
    } finally {
      asks = false;
      set({});
    }
  }

  /** Writes refused so far, and how many undo steps there were at the last one. */
  let refusals = 0;
  let floor = 0;
  function noteRefusal() {
    refusals++;
    floor = s.undoStack.length;
  }

  /** Commands under way: no step is picked before they have recorded theirs. */
  let held = 0;
  function open() {
    let on = true;
    held++;
    return (nothing = false) => {
      if (!on) return;
      on = false;
      if (nothing) noteRefusal();
      held--;
      // Wakes a waiting undo.
      if (replays) set({});
    };
  }
  /** One that never ends (a clipboard that does not answer) must not stop undo for good. */
  function hold() {
    const end = open();
    const timer = setTimer(() => end(true), IDLE_WAIT_MS);
    return (nothing?: boolean) => {
      clearTimer(timer);
      end(nothing);
    };
  }
  /** Steps recorded so far, and how many at the start of the command that has `setSaving` on. */
  let recorded = 0;
  let recordedThen = 0;
  /**
   * A write was answered: its writer records the step in the rest of this turn. None since `from`:
   * nothing had changed, and an undo pressed for it takes no earlier step. (A refusal is noted
   * already, the write of an undo records none, and while another write runs, a sort after its
   * plan for example, that one's answer decides.)
   */
  function turn(from = recorded, counted = replaying) {
    const end = open();
    setTimer(() => end(!counted && !sending && recorded === from), 0);
  }

  /** How often the host ended the history (another file is shown): an undo waiting then is over. */
  let ended = 0;

  const quiet = () => !s.saving && !sending && !held && !s.commits;

  /** Moves `step` from the top of one stack to the other. */
  function shift(from: "undoStack" | "redoStack", step: EditStep) {
    const to = from === "undoStack" ? "redoStack" : "undoStack";
    set({ [from]: s[from].slice(0, -1), [to]: [...s[to], step] } as Partial<EditHistoryState>);
  }

  async function replay(from: "undoStack" | "redoStack", side: "before" | "after", notice: EditNoticeKey) {
    if (readOnly()) return;
    replays++;
    try {
      await replayStep(from, side, notice);
    } finally {
      replays--;
    }
  }

  async function replayStep(from: "undoStack" | "redoStack", side: "before" | "after", notice: EditNoticeKey) {
    // Undo pressed while the last write is still saving (a long sheet) undoes it once it
    // lands, instead of being dropped.
    const free = () => quiet() && !replaying;
    const before = refusals;
    const file = ended;
    while (!free()) if (!(await until(free))) return;
    if (file !== ended || o.closed?.()) return;
    // What it was pressed for may be the write that was refused meanwhile: only a step written
    // after that one is taken, never an earlier one in its place.
    if (refusals !== before && (from === "redoStack" || s.undoStack.length <= floor)) return;
    replaying = true;
    try {
      await replayTop(from, side, notice);
    } finally {
      replaying = false;
      // Wakes the undo pressed after this one.
      if (replays > 1) set({});
    }
  }

  async function replayTop(from: "undoStack" | "redoStack", side: "before" | "after", notice: EditNoticeKey) {
    const stack = s[from];
    const step = stack[stack.length - 1];
    if (!step) return;
    if (step.resize || step.replay) {
      if (!(await (step.replay ? step.replay(side) : o.replayResize?.(step.sheet, step.resize!, side)))) return;
      noteCells(step, side);
      shift(from, step);
      if (step.cells.length && step.sheet === o.sheetName()) o.selectCells?.(step.cells.map((c) => ({ row: c.row, col: c.col })));
      written(step);
      o.notify(notice);
      return;
    }
    const done = (
      await write(
        step.sheet,
        step.cells.map((c) => {
          const back = side === "before" ? c : null;
          return { row: c.row, col: c.col, value: c[side], ...(back?.beforeFormat ? { format: back.beforeFormat } : {}), ...(back?.beforePlain ? { plain: true } : {}), ...(c.numbers ? { numbers: c.numbers } : {}) };
        }),
      )
    )?.cells;
    if (!done) return;
    noteCells(step, side);
    shift(from, step);
    if (step.sheet === o.sheetName()) o.selectCells?.(step.cells.map((c) => ({ row: c.row, col: c.col })));
    written(step);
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
    layoutBehind,
    fileVersionChanged,
    send,
    write,
    revert,
    setSaving(saving) {
      if (saving && !s.saving) recordedThen = recorded;
      if (!saving && s.saving) turn(recordedThen);
      set({ saving });
    },
    hold,
    queueCommit,
    asking,
    stopped: () => stopped,
    conflicts: () => conflicts,
    outsideChanges,
    versionSure: () => !sending,
    cellsMoved,
    sheetNow,
    record,
    clearHistory() {
      ended++;
      clearHistory();
    },
    undo: () => replay("undoStack", "before", "canvas_edit_undone"),
    redo: () => replay("redoStack", "after", "canvas_edit_redone"),
    replaying: () => replays > 0,
  };
}
