/**
 * Pivot refresh in a spreadsheet grid, headless:
 *
 * - the host lists the file's pivots (`transport.listPivots`: where each sits, whether it can be
 *   refreshed, and the host's reason when not); `load` reads the list again, and only the
 *   newest answer counts;
 * - right-clicking a cell inside a pivot offers "refresh pivot" (`menu`); a pivot the host
 *   cannot reproduce exactly is never half-refreshed: its entry is off and carries the host's
 *   reason;
 * - the file menu's "refresh all" refreshes every pivot of the sheet (`fileAction`), off while
 *   one of them cannot be refreshed;
 * - each refresh is one owner edit through `transport.refreshPivot` with one undo step: undo
 *   reverts the revision, redo refreshes again. A refusal shows the host's reason.
 *
 * Only `.xlsx` and `.xlsm` files have pivots here. Framework-free: the list is plain state
 * announced through `onChange`; labels and notices are keys for the host to translate.
 */
import { rectOf } from "./formulaRefs.js";
import { ALL_CELLS } from "./structureEdit.js";
import type { PivotInfo, PivotTransport } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { pivotRefusal, pivotRefusalText, type PivotRefusalInfo, type PivotRefusalKey, type PivotRefusedKey } from "./pivotRefusal.js";

/** Whether a file of this name can hold pivots the host reads and writes (`.xlsx`, `.xlsm`). */
export function pivotFormat(fileName: string): boolean {
  return /\.(xlsx|xlsm)$/i.test(fileName);
}

/** The pivot of `sheet` whose location holds the cell `at`, if any. */
export function pivotAt(pivots: readonly PivotInfo[], sheet: string | undefined, at: { row: number; col: number }): PivotInfo | null {
  return (
    pivots.find((p) => {
      if (p.sheet !== sheet) return false;
      const r = rectOf(p.location);
      return !!r && at.row >= r.firstRow && at.row <= r.lastRow && at.col >= r.firstCol && at.col <= r.lastCol;
    }) ?? null
  );
}

/** A menu label with the host's reason after it (`text — reason`); the text alone without one. */
export function pivotMenuLabel(text: string, reason: string | null): string {
  return reason === null ? text : `${text} — ${reason}`;
}

/** The refresh labels' keys. */
export type PivotRefreshMenuKey = "canvas_pivot_refresh";
/** The tip of the file menu's "refresh all". */
export type PivotRefreshTipKey = "canvas_pivot_refresh_all_tip";
/** The notices a refresh reports; a refusal comes with `{ reason }` and `warn`. */
export type PivotRefreshNoticeKey = "canvas_pivot_refreshed" | "canvas_edit_busy_notice" | PivotRefusedKey;

/** The right-click entry inside a pivot; the host shows `pivotMenuLabel(t(labelKey), reason)`. */
export interface PivotRefreshEntry {
  id: "pivot-refresh";
  labelKey: PivotRefreshMenuKey;
  /** The host's reason when the pivot cannot be refreshed; null otherwise. */
  reason: string | null;
  icon: string;
  disabled: boolean;
  run(): void;
}

/** The file menu's "refresh all" for the sheet; the host shows `reason ?? t(tipKey)` as its tip. */
export interface PivotFileAction {
  disabled: boolean;
  /** `name: reason` of the first pivot that cannot be refreshed; null when all can. */
  reason: string | null;
  tipKey: PivotRefreshTipKey;
  run(): void;
}

export interface PivotRefreshState {
  /** The file's pivots, every sheet. */
  readonly pivots: readonly PivotInfo[];
}

export interface PivotRefreshOptions {
  transport: PivotTransport;
  writer: EditWriter;
  /** Whether the host can reach the file now (the list is read only then). */
  hasFile: () => boolean;
  /** The file's name or path: its extension says whether it has pivots. */
  fileName: () => string;
  sheetName: () => string | undefined;
  active: () => { row: number; col: number };
  /** Whether the file may be edited at all. */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  saving: () => boolean;
  /** Words a refusal that has a code (`pivotRefusalText`), instead of the host's own text. */
  refusalText?: (key: PivotRefusalKey, params?: Record<string, string>) => string;
  /** `warn`: the notice is a refusal. */
  notify: (key: PivotRefreshNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
}

export interface PivotRefresh {
  state(): PivotRefreshState;
  /** Calls `fn` after every change; returns the unsubscribe. */
  onChange(fn: (s: PivotRefreshState) => void): () => void;
  /** Reads the list again (a new file, path or version); an older answer that comes later is dropped. */
  load(): Promise<void>;
  /** The pivot whose location holds the active cell, if any. */
  atActive(): PivotInfo | null;
  /** Refreshes one pivot (`name`) or every pivot of the sheet (null); false when nothing was written. */
  refresh(name: string | null): Promise<boolean>;
  /** The cell menu: "refresh pivot" on a cell inside a pivot; none elsewhere. */
  menu(): PivotRefreshEntry[];
  /** The file menu's "refresh all" for the sheet, or null when it has no pivot. */
  fileAction(): PivotFileAction | null;
}

export function createPivotRefresh(o: PivotRefreshOptions): PivotRefresh {
  let s: PivotRefreshState = { pivots: [] };
  const listeners = new Set<(s: PivotRefreshState) => void>();
  function setPivots(pivots: readonly PivotInfo[]) {
    s = { pivots };
    for (const fn of listeners) fn(s);
  }
  let asked = 0;

  const listable = () => o.hasFile() && pivotFormat(o.fileName());
  const writable = () => o.editable() && !o.readOnly();
  const onSheet = () => s.pivots.filter((p) => p.sheet === o.sheetName());

  async function load() {
    const mine = ++asked;
    if (!listable()) return setPivots([]);
    try {
      const got = await o.transport.listPivots();
      if (mine === asked) setPivots(got.pivots);
    } catch {
      if (mine === asked) setPivots([]);
    }
  }

  const worded = (reason: string, info?: PivotRefusalInfo) => (o.refusalText ? pivotRefusalText("refresh", reason, info, o.refusalText) : reason);

  const atActive = () => pivotAt(s.pivots, o.sheetName(), o.active());

  async function refresh(name: string | null): Promise<boolean> {
    const sheet = o.sheetName();
    if (!sheet || !writable() || o.editing()) return false;
    if (o.saving()) {
      o.notify("canvas_edit_busy_notice", undefined, true);
      return false;
    }
    const refused = (message: string, info?: PivotRefusalInfo) => {
      const notice = pivotRefusal(message);
      if (notice) o.notify("canvas_pivot_refused", { reason: worded(notice, info) }, true);
      return !!notice;
    };
    const areas = onSheet().filter((p) => name === null || p.name === name).map((p) => rectOf(p.location) ?? ALL_CELLS);
    const send = () => o.writer.send((base) => o.transport.refreshPivot(sheet, name, base), undefined, refused);
    const res = await send();
    if (!res) return false;
    o.notify("canvas_pivot_refreshed");
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        changes: areas,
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

  function menu(): PivotRefreshEntry[] {
    const p = atActive();
    if (!p) return [];
    return [
      {
        id: "pivot-refresh",
        labelKey: "canvas_pivot_refresh",
        reason: p.refreshable ? null : worded(p.notice ?? "", p),
        icon: "mdi:table-refresh",
        disabled: !p.refreshable || !writable(),
        run: () => void refresh(p.name),
      },
    ];
  }

  function fileAction(): PivotFileAction | null {
    const list = onSheet();
    if (!list.length) return null;
    const blocked = list.find((p) => !p.refreshable);
    return {
      disabled: !!blocked || !writable() || o.saving(),
      reason: blocked ? `${blocked.name}: ${worded(blocked.notice ?? "", blocked)}` : null,
      tipKey: "canvas_pivot_refresh_all_tip",
      run: () => void refresh(null),
    };
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    load,
    atActive,
    refresh,
    menu,
    fileAction,
  };
}
