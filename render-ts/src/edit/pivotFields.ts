/**
 * A pivot field panel, headless, like Excel's PivotTable Fields pane:
 *
 * - it opens on one pivot (`open`: the host's `transport.pivotPanel`), from the cell menu inside
 *   a pivot (`menu`) or right after a create; it keeps the saved panel and the edited state;
 * - every change (`change`, with a move of `pivotFieldModel`) is written after a short pause
 *   (debounce) as one owner edit through `transport.editPivot` with one undo step, so undo
 *   undoes one change; changes made while a write is in flight, this panel's or another tool's,
 *   are written after it, and an undo pressed meanwhile waits for them (`EditWriter.hold`);
 * - "defer layout update" (`setDeferred(true)`) holds changes until `apply` (or until it is
 *   turned off);
 * - a refusal shows the host's reason and puts the panel back on the saved pivot;
 * - a change that waited (the pause, held changes) is not written into a file someone else changed
 *   or another file since: a notice says so and the panel is read again (it closes when its pivot
 *   is not there). Changes that were held stay in the panel, as far as their fields still exist,
 *   and are held again: the next `apply` writes them.
 *
 * Undo reverts the revision and redo writes the state again; both read the panel again when it
 * still shows that pivot and report the change (`changed`, the host's pivot list is stale).
 *
 * Framework-free: the panel is plain state announced through `onChange`; labels and notices are
 * keys for the host to translate. The timers are injectable.
 */
import { editErrorOf, type PivotFieldsTransport, type PivotInfo, type PivotPanel } from "./editTransport.js";
import type { EditWriter, EndHold } from "./pasteFlow.js";
import { rectOf } from "./formulaRefs.js";
import { ALL_CELLS } from "./structureEdit.js";
import { keepFields, keepGroupFields, sameState, stateOf, toEditInput, type PivotFieldState } from "./pivotFieldModel.js";
import { pivotEditRefusal, pivotRefusalText, type PivotRefusalInfo, type PivotRefusalKey, type PivotRefusedKey } from "./pivotRefusal.js";

/** Pause after the last change before it is written. */
export const PIVOT_FIELDS_DEBOUNCE_MS = 300;

/** How long the panel waits for the grid to read a file whose host refused a write as out of date. */
const REREAD_WAIT_MS = 5000;

/** The field panel entry's label key. */
export type PivotFieldsMenuKey = "canvas_pivot_fields";
/** The notices the panel reports: the panel could not be read (a warning), a refusal (`{ reason }`, a warning). */
export type PivotFieldsNoticeKey = "canvas_pivot_fields_unreadable" | "canvas_edit_conflict" | "canvas_edit_busy_notice" | PivotRefusedKey;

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
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  /** Another write of the file is in flight: a change waits for it. */
  saving?: () => boolean;
  /** The pivot under the active cell, if any. */
  pivotAt: () => PivotInfo | null;
  /** Called after each written change and each undo or redo (the host's pivot list is stale). */
  changed?: () => void;
  /** Words a refusal that has a code (`pivotRefusalText`), instead of the host's own text. */
  refusalText?: (key: PivotRefusalKey, params?: Record<string, string>) => string;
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
  /** The file at the first change not yet written, and whether any was held back; null without one. */
  let since: { mark: string | undefined; held: boolean } | null = null;
  /** Ends the hold of an undo pressed while a change waits to be written. */
  let endHold: EndHold | undefined;

  function stop() {
    if (timer !== null) clearTimer(timer);
    timer = null;
  }
  /** Writes after the pause; an undo pressed from now on waits for that. */
  function later() {
    stop();
    // Held anew every time, before the last one ends: a hold has a time limit.
    const end = endHold;
    endHold = o.writer.hold?.();
    end?.();
    timer = setTimer(() => void apply(), wait);
  }
  /** Nothing waits any more; `nothing`: and nothing was written. */
  function release(nothing: boolean) {
    endHold?.(nothing);
    endHold = undefined;
  }

  /** `keep`: the panel's own state stays over what is read, held back. */
  async function load(sheet: string, name: string, quiet = false, keep = false): Promise<boolean> {
    if (!o.hasFile()) return false;
    const r = await o.transport.pivotPanel(sheet, name).catch(() => null);
    if (!r) {
      if (!quiet) o.notify("canvas_pivot_fields_unreadable", undefined, true);
      return false;
    }
    const saved = stateOf(r.panel);
    const state = keep && s.state && s.saved && !r.panel.notice ? keepFields(s.state, s.saved, r.panel) : saved;
    const kept = !sameState(state, saved);
    if (kept) since = { mark: o.fileMark?.(), held: true };
    put({ saved: r.panel, state, ...(kept ? { deferred: true } : {}) });
    return true;
  }

  async function open(sheet: string, name: string) {
    stop();
    release(true);
    since = null;
    put({ deferred: false });
    await load(sheet, name);
  }

  function close() {
    stop();
    release(true);
    since = null;
    put({ saved: null, state: null });
  }

  function change(fn: (s: PivotFieldState) => PivotFieldState) {
    if (!s.state || !s.saved || !o.editable()) return;
    if (o.readOnly()) return o.notify("canvas_edit_busy_notice", undefined, true);
    const next = keepGroupFields(fn(s.state), s.saved);
    if (sameState(next, s.state)) return;
    since ??= { mark: o.fileMark?.(), held: false };
    put({ state: next });
    if (s.deferred) since.held = true;
    else later();
  }

  /**
   * Someone else changed the file: reads the panel again. What was held back (`held`) is laid over
   * the pivot as it is now and stays held; other changes are dropped.
   */
  async function reread(p: PivotPanel, held: boolean) {
    since = null;
    again = false;
    const there = await load(p.sheet, p.name, true, held);
    if (!there && s.saved === p) close();
  }

  /** A write that was not made: what was held back stays, other changes go back to the saved pivot. */
  function drop(p: PivotPanel) {
    if (s.saved !== p || since?.held) return;
    since = null;
    put({ state: stateOf(p) });
  }

  /** Resolves once the grid has read the changed file, so that its change is not met a second time. */
  async function reloaded(mark: string | undefined) {
    if (!o.fileMark) return;
    for (let left = REREAD_WAIT_MS; left > 0 && o.fileMark() === mark; left -= wait || 50) await new Promise<void>((r) => setTimer(r, wait || 50));
  }

  /** Writes what the panel shows; an undo that waited for it goes on. */
  async function apply(): Promise<boolean> {
    stop();
    const p = s.saved;
    const st = s.state;
    if (!p || !st) return false;
    if (s.busy) {
      if (!sameState(st, stateOf(p))) again = true;
      return false;
    }
    if (sameState(st, stateOf(p))) {
      since = null;
      release(true);
      return false;
    }
    if (o.saving?.()) {
      // Another tool's write: this one is based on the version it brings.
      later();
      return false;
    }
    if (o.readOnly()) {
      o.notify("canvas_edit_busy_notice", undefined, true);
      release(true);
      drop(p);
      return false;
    }
    const from = since;
    if (from && from.mark !== o.fileMark?.()) {
      o.notify("canvas_edit_conflict", undefined, true);
      release(true);
      put({ busy: true });
      await reread(p, from.held).finally(() => put({ busy: false }));
      return false;
    }
    since = null;
    const input = toEditInput(st, p);
    const refused = (message: string, info?: PivotRefusalInfo) => {
      const notice = pivotEditRefusal(message);
      if (notice) o.notify("canvas_pivot_refused", { reason: o.refusalText ? pivotRefusalText("edit", notice, info, o.refusalText) : notice }, true);
      return !!notice;
    };
    /** Why the host refused it; the writer has said so. `conflict`: it was the first to see someone else's change. */
    let why = "";
    const write = (base: string) =>
      o.transport.editPivot(input, base).catch((e: unknown) => {
        why = editErrorOf(e).kind;
        throw e;
      });
    const send = () => o.writer.send(write, undefined, refused);
    const mark = o.fileMark?.();
    const end = endHold;
    endHold = undefined;
    put({ busy: true });
    const res = await send().finally(() => why === "conflict" || put({ busy: false }));
    if (!res) {
      end?.(true);
      release(true);
      stop();
      if (why === "conflict") {
        await reloaded(mark);
        if (s.saved === p) await reread(p, !!from?.held);
        put({ busy: false });
      } else if (s.saved === p) {
        // While someone else writes, what was held waits for the next `apply`.
        since = why === "busy" ? from : null;
        drop(p);
      }
      // Another pivot was opened meanwhile, and changed.
      if (again && s.saved !== p) {
        again = false;
        void apply();
      }
      return false;
    }
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet: p.sheet,
        cells: [],
        changes: [rectOf(p.location) ?? ALL_CELLS],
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
          if (ok && s.saved?.name === p.name) await load(p.sheet, p.name, false, !!since?.held);
          if (ok) o.changed?.();
          return ok;
        },
      });
    }
    end?.();
    // Changes made while the write was in flight: kept over the panel read back, then written.
    const pending = s.state && !sameState(s.state, st) ? s.state : null;
    await load(p.sheet, p.name);
    if (pending && s.saved) put({ state: pending });
    o.changed?.();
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
