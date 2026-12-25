/**
 * Freeze panes of a spreadsheet grid, headless:
 *
 * - the right-click entries freeze above and left of the active cell, the top row or the first
 *   column, and, while a freeze is shown, unfreeze (`freezeMenu`, labels as keys for the host
 *   to translate; "freeze at" is off on A1, which has nothing above or left of it);
 * - each is one owner edit through `transport.freeze` (the file's `<pane state="frozen"/>`, so
 *   Excel opens the file frozen the same way) with one undo step: undo reverts the revision,
 *   redo freezes again;
 * - a file that cannot be written (read-only, a CSV, another writer at work, a `busy` refusal)
 *   gets the freeze in this view only (`createFrozenView`), and the host says so
 *   (`canvas_freeze_view_only`). That choice lasts until the host forgets it (the file is
 *   closed) and is dropped for a sheet once the file itself is frozen there.
 *
 * There are no freeze keys. Framework-free: the view-only choices are plain state announced
 * through `onChange`; the host's grid reads `frozenView()` over the freeze the file has.
 */
import type { FreezeTransport } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";

/** Rows above and columns left of a split (`0, 0`: none). */
export interface FrozenSplit {
  rows: number;
  cols: number;
}

/** The freeze chosen for this view only, per sheet (`null`: unfrozen). A new object after every change. */
export type FrozenViewState = Readonly<Record<string, FrozenSplit | null>>;

/** The view-only choice for `sheet` in `state`; `undefined`: none, the freeze the file has applies. */
export function viewOnlyFreeze(state: FrozenViewState, sheet: string | undefined): FrozenSplit | null | undefined {
  return sheet !== undefined && Object.prototype.hasOwnProperty.call(state, sheet) ? state[sheet] : undefined;
}

/** The freeze shown: the view-only choice over the file's. */
export function shownFreeze(view: FrozenSplit | null | undefined, file: FrozenSplit | null): FrozenSplit | null {
  return view === undefined ? file : view;
}

/** The view-only freeze choices; made before the grid, which reads `frozenView()`. */
export interface FrozenView {
  state(): FrozenViewState;
  /** Calls `fn` after every change; returns the unsubscribe. */
  onChange(fn: (s: FrozenViewState) => void): () => void;
  /** The view-only choice for the shown sheet; `undefined`: the freeze the file has. */
  frozenView(): FrozenSplit | null | undefined;
  /** Freezes `sheet` in this view only (`null`: unfrozen in this view). */
  set(sheet: string, split: FrozenSplit | null): void;
  /** Drops the view-only choice of `sheet` (the file now says it). */
  drop(sheet: string): void;
  /** Drops every view-only choice (another file). */
  forget(): void;
}

export function createFrozenView(sheetName: () => string | undefined): FrozenView {
  let s: FrozenViewState = {};
  const listeners = new Set<(s: FrozenViewState) => void>();
  function put(next: FrozenViewState) {
    s = next;
    for (const fn of listeners) fn(s);
  }
  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    frozenView: () => viewOnlyFreeze(s, sheetName()),
    set: (sheet, split) => put({ ...s, [sheet]: split }),
    drop(sheet) {
      const rest = { ...s };
      delete rest[sheet];
      put(rest);
    },
    forget: () => put({}),
  };
}

/** What a freeze entry does. */
export type FreezeAction = "at" | "row" | "col" | "none";

/** The split of `action` with the active cell at `active`: above and left of it, the top row, the first column, none. */
export function freezeSplitOf(action: FreezeAction, active: { row: number; col: number }): FrozenSplit {
  switch (action) {
    case "at":
      return { rows: active.row, cols: active.col };
    case "row":
      return { rows: 1, cols: 0 };
    case "col":
      return { rows: 0, cols: 1 };
    default:
      return { rows: 0, cols: 0 };
  }
}

/** The menu labels' keys. */
export type FreezeMenuKey = "canvas_freeze_at" | "canvas_freeze_row" | "canvas_freeze_col" | "canvas_unfreeze";

/** One right-click entry; the host translates `labelKey` and runs `action`. */
export interface FreezeMenuEntry {
  id: "freeze-at" | "freeze-row" | "freeze-col" | "unfreeze";
  labelKey: FreezeMenuKey;
  icon: string;
  action: FreezeAction;
  /** Only on "freeze at": true on A1. */
  disabled?: boolean;
}

/** The entries for the active cell: the three freezes, then unfreeze while a freeze is shown. */
export function freezeMenu(active: { row: number; col: number }, current: FrozenSplit | null): FreezeMenuEntry[] {
  const out: FreezeMenuEntry[] = [
    { id: "freeze-at", labelKey: "canvas_freeze_at", icon: "mdi:snowflake", action: "at", disabled: active.row === 0 && active.col === 0 },
    { id: "freeze-row", labelKey: "canvas_freeze_row", icon: "mdi:table-row", action: "row" },
    { id: "freeze-col", labelKey: "canvas_freeze_col", icon: "mdi:table-column", action: "col" },
  ];
  if (current) out.push({ id: "unfreeze", labelKey: "canvas_unfreeze", icon: "mdi:snowflake-off", action: "none" });
  return out;
}

/** The notice of a freeze kept in this view only (a warning). */
export type FreezeNoticeKey = "canvas_freeze_view_only" | "canvas_edit_busy_notice";

/** The view-only choices a freeze writes (a `FrozenView` fits). */
export type FrozenViewPort = Pick<FrozenView, "frozenView" | "set" | "drop">;

export interface FreezePanesOptions {
  transport: FreezeTransport;
  writer: EditWriter;
  view: FrozenViewPort;
  sheetName: () => string | undefined;
  active: () => { row: number; col: number };
  /** The freeze the file has (the shown layout's), or null. */
  fileFrozen: () => FrozenSplit | null;
  /** Whether the file may be written at all (not a CSV, not a read-only file). */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  saving: () => boolean;
  /** `warn`: the notice is a warning. */
  notify: (key: FreezeNoticeKey, warn: boolean) => void;
}

export interface FreezePanes {
  /** The freeze shown (the view-only choice over the file's), or null. */
  current(): FrozenSplit | null;
  /**
   * Freezes `rows` × `cols` (`0, 0` unfreezes) on the shown sheet: written to the file when it
   * can be, else in this view only. False when nothing happened (no sheet, a write in flight,
   * an editor open, or a write that failed for another reason than a busy file).
   */
  apply(rows: number, cols: number): Promise<boolean>;
  /** Runs an entry's action with the active cell now. */
  run(action: FreezeAction): Promise<boolean>;
  freezeAtActive(): Promise<boolean>;
  freezeFirstRow(): Promise<boolean>;
  freezeFirstCol(): Promise<boolean>;
  unfreeze(): Promise<boolean>;
  /** The right-click entries for the active cell. */
  menu(): FreezeMenuEntry[];
}

export function createFreezePanes(o: FreezePanesOptions): FreezePanes {
  const current = () => shownFreeze(o.view.frozenView(), o.fileFrozen());

  /** Writes the split to the file with an undo step; false when it could not be written. */
  async function write(sheet: string, split: FrozenSplit): Promise<boolean> {
    const send = () => o.writer.send((base) => o.transport.freeze(sheet, split.rows, split.cols, base));
    const res = await send();
    if (!res) return false;
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const again = await send();
          if (again) revision = again.revisionId;
          return !!again;
        },
      });
    }
    return true;
  }

  async function apply(rows: number, cols: number): Promise<boolean> {
    const sheet = o.sheetName();
    if (!sheet || o.editing()) return false;
    if (o.saving()) {
      o.notify("canvas_edit_busy_notice", true);
      return false;
    }
    const split = { rows, cols };
    const writable = o.editable() && !o.readOnly();
    if (writable && (await write(sheet, split))) {
      // The file now says it; a view-only choice for this sheet is obsolete.
      o.view.drop(sheet);
      return true;
    }
    // Read-only, a CSV, or the host just reported the file busy: this view only.
    if (!writable || o.readOnly()) {
      o.view.set(sheet, rows || cols ? split : null);
      o.notify("canvas_freeze_view_only", true);
      return true;
    }
    return false;
  }

  const run = (action: FreezeAction) => {
    const s = freezeSplitOf(action, o.active());
    return apply(s.rows, s.cols);
  };

  return {
    current,
    apply,
    run,
    freezeAtActive: () => run("at"),
    freezeFirstRow: () => run("row"),
    freezeFirstCol: () => run("col"),
    unfreeze: () => run("none"),
    menu: () => freezeMenu(o.active(), current()),
  };
}
