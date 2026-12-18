/**
 * A pivot field panel, headless, like Excel's PivotTable Fields pane:
 *
 * - it opens on one pivot (`open`: the host's `transport.pivotPanel`), from the cell menu inside
 *   a pivot (`menu`) or right after a create; it keeps the saved panel and the edited state;
 * - every change (`change`, with a move of `pivotFieldModel`) is written after a short pause
 *   (debounce) as one owner edit through `transport.editPivot` with one undo step, so undo
 *   undoes one change; changes made while a write is in flight are written after it;
 * - "defer layout update" (`setDeferred(true)`) holds changes until `apply` (or until it is
 *   turned off);
 * - a refusal shows the host's reason and puts the panel back on the saved pivot.
 *
 * Undo reverts the revision and redo writes the state again; both read the panel again when it
 * still shows that pivot and report the change (`changed`, the host's pivot list is stale).
 *
 * Framework-free: the panel is plain state announced through `onChange`; labels and notices are
 * keys for the host to translate. The timers are injectable.
 */
import type { PivotFieldsTransport, PivotInfo, PivotPanel } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { sameState, stateOf, toEditInput, type PivotFieldState } from "./pivotFieldModel.js";
import { pivotEditRefusal, type PivotRefusedKey } from "./pivotRefusal.js";

/** Pause after the last change before it is written. */
export const PIVOT_FIELDS_DEBOUNCE_MS = 300;

/** The field panel entry's label key. */
export type PivotFieldsMenuKey = "canvas_pivot_fields";
/** The notices the panel reports: the panel could not be read (a warning), a refusal (`{ reason }`, a warning). */
export type PivotFieldsNoticeKey = "canvas_pivot_fields_unreadable" | PivotRefusedKey;

/** The right-click entry inside a pivot; the host translates `labelKey`. */
export interface PivotFieldsEntry {
  id: "pivot-fields";
  labelKey: PivotFieldsMenuKey;
  icon: string;
  run(): void;
}

export interface PivotFieldsState {
  /** The pivot as the host last read it; null while the panel is closed. */
  readonly saved: PivotPanel | null;
  /** The panel's edited state; null while the panel is closed. */
  readonly state: PivotFieldState | null;
  /** Changes are held until `apply`. */
  readonly deferred: boolean;
  /** A write is in flight. */
  readonly busy: boolean;
}

export interface PivotFieldsOptions {
  transport: PivotFieldsTransport;
  writer: EditWriter;
  /** Whether the host can reach the file now (the panel is read only then). */
  hasFile: () => boolean;
  /** Whether the file may be edited at all (no entry and no change otherwise). */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** The pivot under the active cell, if any. */
  pivotAt: () => PivotInfo | null;
  /** Called after each written change and each undo or redo (the host's pivot list is stale). */
  changed?: () => void;
  /** `warn`: the notice is a warning. */
  notify: (key: PivotFieldsNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
  /** Pause before a change is written; default `PIVOT_FIELDS_DEBOUNCE_MS`. */
  debounceMs?: number;
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (handle: unknown) => void;
}

export interface PivotFields {
  state(): PivotFieldsState;
  /** Calls `fn` after every change; returns the unsubscribe. */
  onChange(fn: (s: PivotFieldsState) => void): () => void;
  /** Opens the panel on the pivot `name` of `sheet` (updates are no longer held). */
  open(sheet: string, name: string): Promise<void>;
  /** Closes the panel; a change still waiting for its pause is dropped. */
  close(): void;
  /** Applies one panel move; written after the pause unless updates are held. */
  change(fn: (s: PivotFieldState) => PivotFieldState): void;
  /** Writes the panel's state as one owner edit with one undo step; true when written. */
  apply(): Promise<boolean>;
  /** Holds changes (true); turning it off writes what is held. */
  setDeferred(on: boolean): void;
  /** The cell menu: the field panel entry on a cell inside a pivot; none elsewhere. */
  menu(): PivotFieldsEntry[];
}

export function createPivotFields(o: PivotFieldsOptions): PivotFields {
  let s: PivotFieldsState = { saved: null, state: null, deferred: false, busy: false };
  const listeners = new Set<(s: PivotFieldsState) => void>();
  function put(patch: Partial<PivotFieldsState>) {
    s = { ...s, ...patch };
    for (const fn of listeners) fn(s);
  }
  const setTimer = o.setTimer ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const clearTimer = o.clearTimer ?? ((h: unknown) => clearTimeout(h as ReturnType<typeof setTimeout>));
  const wait = o.debounceMs ?? PIVOT_FIELDS_DEBOUNCE_MS;
  let timer: unknown = null;
  let again = false;

  function stop() {
    if (timer !== null) clearTimer(timer);
    timer = null;
  }

  async function load(sheet: string, name: string): Promise<boolean> {
    if (!o.hasFile()) return false;
    const r = await o.transport.pivotPanel(sheet, name).catch(() => null);
    if (!r) {
      o.notify("canvas_pivot_fields_unreadable", undefined, true);
      return false;
    }
    put({ saved: r.panel, state: stateOf(r.panel) });
    return true;
  }

  async function open(sheet: string, name: string) {
    stop();
    put({ deferred: false });
    await load(sheet, name);
  }

  function close() {
    stop();
    put({ saved: null, state: null });
  }

  function change(fn: (s: PivotFieldState) => PivotFieldState) {
    if (!s.state || !o.editable() || o.readOnly()) return;
    const next = fn(s.state);
    if (sameState(next, s.state)) return;
    put({ state: next });
    if (s.deferred) return;
    stop();
    timer = setTimer(() => void apply(), wait);
  }

  async function apply(): Promise<boolean> {
    stop();
    const p = s.saved;
    const st = s.state;
    if (!p || !st || sameState(st, stateOf(p))) return false;
    if (s.busy) {
      again = true;
      return false;
    }
    const input = toEditInput(st, p);
    const refused = (message: string) => {
      const notice = pivotEditRefusal(message);
      if (notice) o.notify("canvas_pivot_refused", { reason: notice }, true);
      return !!notice;
    };
    const send = () => o.writer.send((base) => o.transport.editPivot(input, base), undefined, refused);
    put({ busy: true });
    const res = await send().finally(() => put({ busy: false }));
    if (!res) {
      if (s.saved === p) put({ state: stateOf(p) });
      return false;
    }
    // Changes made while the write was in flight: kept over the panel read back, then written.
    const pending = s.state && !sameState(s.state, st) ? s.state : null;
    await load(p.sheet, p.name);
    if (pending && s.saved) put({ state: pending });
    o.changed?.();
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet: p.sheet,
        cells: [],
        replay: async (side) => {
          let ok: boolean;
          if (side === "before") {
            const id = revision;
            ok = !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          } else {
            const r = await send();
            if (r) revision = r.revisionId;
            ok = !!r;
          }
          if (ok && s.saved?.name === p.name) await load(p.sheet, p.name);
          if (ok) o.changed?.();
          return ok;
        },
      });
    }
    if (again || pending) {
      again = false;
      if (!s.deferred) await apply();
    }
    return true;
  }

  function setDeferred(on: boolean) {
    put({ deferred: on });
    if (!on) void apply();
  }

  function menu(): PivotFieldsEntry[] {
    const p = o.pivotAt();
    if (!p || !o.editable()) return [];
    return [{ id: "pivot-fields", labelKey: "canvas_pivot_fields", icon: "mdi:table-cog", run: () => void open(p.sheet, p.name) }];
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    open,
    close,
    change,
    apply,
    setDeferred,
    menu,
  };
}
