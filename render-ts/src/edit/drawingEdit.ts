/**
 * Pictures, shapes and charts on a spreadsheet grid as objects, headless:
 *
 * - a press selects the topmost one under the pointer (the host paints its outline and
 *   handles); a press on a handle of the selected one starts a resize, on the object a move;
 * - a drag moves or resizes it (⇧ keeps the aspect ratio on a corner, ⌥ snaps to cell edges);
 *   a travel under 3 px is a click and writes nothing; while the drag is on, `ghost` is the
 *   object at the box the drag gives;
 * - the arrow keys nudge it by 1 px (10 with ⇧); nudges within half a second make one write;
 * - Delete or Backspace removes it, Escape lets it go.
 *
 * Each gesture is one owner edit (`transport.moveDrawing`, `transport.deleteDrawing`) through
 * the host's writer with one undo step: undo reverts the write's revision, redo writes again.
 * An object without an anchor index (negative) can be selected but not edited.
 *
 * Framework-free: the selection is plain state announced through `onChange` (only on a change);
 * the host forwards its pointer positions in view px and its keys, and paints.
 */
import { busyNow } from "./busyNow.js";
import type { ViewState } from "../grid/geometry.js";
import type { DrawingPlacement, DrawingTransport, SpreadsheetStructureResult } from "./editTransport.js";
import type { EndHold, EditWriter } from "./pasteFlow.js";
import type { SheetDrawingLink } from "../grid/sheetDrawings.js";
import { dragBox, drawingAt, drawingLinkAt, handleAt, placedAt, placementOf, sheetBox, type DrawingGeometry, type DrawingObject, type Handle, type SheetBox } from "./drawingMove.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** A pointer travel shorter than this is a click, not a move (px). */
export const DRAWING_DRAG_PX = 3;
/** Arrow-key nudges within this time make one edit (ms). */
export const DRAWING_NUDGE_MS = 500;

/** The arrow keys' nudge direction. */
const ARROWS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

/** The parts of a key event the drawing keys read (a DOM `KeyboardEvent` fits). */
export interface DrawingKey {
  key: string;
  shiftKey: boolean;
  /** The key is held: a refused action says so once, not at every repeat. */
  repeat?: boolean;
}

/** What a key does to the selected drawing: remove it, nudge it by (dx, dy), let it go; null for another key. */
export type DrawingKeyAction = { kind: "remove" } | { kind: "nudge"; dx: number; dy: number } | { kind: "release" };

export function drawingKeyAction(e: DrawingKey): DrawingKeyAction | null {
  if (e.key === "Delete" || e.key === "Backspace") return { kind: "remove" };
  const arrow = ARROWS[e.key];
  if (arrow) {
    const step = e.shiftKey ? 10 : 1;
    return { kind: "nudge", dx: arrow[0] * step, dy: arrow[1] * step };
  }
  if (e.key === "Escape") return { kind: "release" };
  return null;
}

/** Whether a pointer travel of (dx, dy) is a drag (else a click). */
export const isDrawingDrag = (dx: number, dy: number): boolean => Math.hypot(dx, dy) >= DRAWING_DRAG_PX;

/** The name a deleted drawing is reported with: its name, else its kind, else "object". */
export const drawingLabel = (c: Pick<DrawingObject, "name" | "kind">): string => c.name || c.kind || "object";

/** The selection; a new object after every change. */
export interface DrawingEditState<C extends DrawingObject> {
  readonly selected: C | null;
  /** The selected object at the box a drag or nudge gives (its outline); null otherwise. */
  readonly ghost: C | null;
}

/** The notice of a deleted drawing (`{ what }`: its name or kind). */
export type DrawingNoticeKey = "canvas_deleted" | "canvas_edit_conflict" | "canvas_edit_busy_notice";

export interface DrawingEditOptions<C extends DrawingObject> {
  transport: DrawingTransport;
  writer: EditWriter;
  /** The sheet geometry, null before a layout (a `SheetGeometry` fits). */
  geometry: () => DrawingGeometry | null;
  view: () => ViewState;
  /** The shown sheet's drawings, in paint order (the last one is on top). */
  charts: () => readonly C[];
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  /** Whether the file may be edited at all. */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  saving: () => boolean;
  notify: (key: DrawingNoticeKey, params: { what: string }, warn?: boolean) => void;
  /** Timers (default: `setTimeout`, `clearTimeout`). */
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (handle: unknown) => void;
}

export interface DrawingEdit<C extends DrawingObject> {
  state(): DrawingEditState<C>;
  /** Calls `fn` after every change; returns the unsubscribe. */
  onChange(fn: (s: DrawingEditState<C>) => void): () => void;
  /** Whether a drawing may be written now (editable, writable, no editor open, nothing saving). */
  canEdit(): boolean;
  /**
   * A press at view point (x, y): a handle of the selected object starts a resize, an object is
   * selected and may be dragged; false (and nothing selected) when there is none.
   */
  press(x: number, y: number): boolean;
  /** Selects the object under (x, y) without starting a drag. */
  pick(x: number, y: number): boolean;
  /**
   * The linked object a plain click at view point (x, y) would follow (`drawingLinkAt`), with
   * its link; null over no link, over the selected object (it stays movable once picked with
   * Ctrl/⌘) or over one of its handles. Selects nothing.
   */
  linkAt(x: number, y: number): { drawing: C; link: SheetDrawingLink } | null;
  /** The pointer moved to view point `at` during a press. */
  move(at: { x: number; y: number }, keys?: { shift?: boolean; alt?: boolean }): void;
  /** The pointer went up: a drag writes the new place. */
  up(): void;
  /** A press is on and may drag. */
  dragging(): boolean;
  /** Moves the selected object by (dx, dy) px; nudges in a burst make one write. */
  nudgeBy(dx: number, dy: number): void;
  /** Places `c` at `box` as one owner edit; true when written. */
  place(c: C, box: SheetBox): Promise<boolean>;
  /** Deletes the selected object as one owner edit; true when written. */
  remove(): Promise<boolean>;
  /** Delete/Backspace removes the selected object, arrows nudge it, Esc lets it go; true when handled. */
  handleKey(e: DrawingKey): boolean;
  /** Drops the selection and the ghost (a new answer: another sheet, an edit). */
  clear(): void;
  /** Stops a pending nudge timer without writing it. */
  dispose(): void;
}

interface Gesture<C> {
  /** Pressed while the file was being written: a drag is refused. */
  busy: boolean;
  chart: C;
  handle: Handle | null;
  start: SheetBox;
  x: number;
  y: number;
  box: SheetBox | null;
  at: WritePlace;
  /** The place of `box`, by the sizes of its own sheet. */
  to: DrawingPlacement | null;
}

export function createDrawingEdit<C extends DrawingObject>(o: DrawingEditOptions<C>): DrawingEdit<C> {
  const setTimer = o.setTimer ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const clearTimer = o.clearTimer ?? ((h: unknown) => clearTimeout(h as ReturnType<typeof setTimeout>));
  let s: DrawingEditState<C> = { selected: null, ghost: null };
  const listeners = new Set<(s: DrawingEditState<C>) => void>();
  function set(next: Partial<DrawingEditState<C>>) {
    const n = { ...s, ...next };
    if (n.selected === s.selected && n.ghost === s.ghost) return;
    s = n;
    for (const fn of listeners) fn(s);
  }
  let gesture: Gesture<C> | null = null;
  let nudge: { chart: C; box: SheetBox; to: DrawingPlacement; at: WritePlace; timer: unknown; end?: EndHold } | null = null;

  const canEdit = () => o.editable() && !o.readOnly() && !o.editing() && !o.saving();

  /** Runs `call` as one owner edit with an undo step; true when it was written. */
  async function commit(call: (sheet: string, base: string) => Promise<SpreadsheetStructureResult>, at?: WritePlace): Promise<boolean> {
    const sheet = at ? at.sheet : o.sheetName();
    if (!sheet) return false;
    const send = () => o.writer.send((base) => call(sheet, base));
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
          const r = await send();
          if (r) revision = r.revisionId;
          return !!r;
        },
      });
    }
    return true;
  }

  /** A move or delete that cannot run: a busy file says so. */
  function refused(c: C) {
    if (busyNow(o)) o.notify("canvas_edit_busy_notice", { what: drawingLabel(c) }, true);
  }

  async function place(c: C, box: SheetBox): Promise<boolean> {
    const geo = o.geometry();
    if (!geo || !o.sheetName()) return false;
    return moveTo(c, placementOf(geo, box));
  }

  /** `at`: where a drag or a burst of nudges began. */
  async function moveTo(c: C, to: DrawingPlacement, at?: WritePlace): Promise<boolean> {
    const held = !at || placeHolds(o, at);
    if (!held || !canEdit()) {
      if (!held) o.notify("canvas_edit_conflict", { what: drawingLabel(c) }, true);
      else refused(c);
      set({ ghost: null });
      return false;
    }
    const ok = await commit((sheet, base) => o.transport.moveDrawing(sheet, c.anchor, to, base), at);
    if (!ok) set({ ghost: null });
    return ok;
  }

  function press(x: number, y: number): boolean {
    const geo = o.geometry();
    if (!geo) return false;
    const current = s.selected;
    const view = o.view();
    const handle = current ? handleAt(geo, view, current, x, y) : null;
    const hit = handle ? current : drawingAt(geo, view, o.charts(), x, y);
    set({ selected: hit, ghost: null });
    if (!hit) return false;
    if ((canEdit() || busyNow(o)) && hit.anchor >= 0) gesture = { busy: !canEdit(), chart: hit, handle, start: sheetBox(geo, hit), x, y, box: null, at: writePlace(o), to: null };
    return true;
  }

  /** Whether the arrow keys' move that waits is one of `c`. */
  const nudges = (c: C) => nudge?.chart.anchor === c.anchor && nudge.at.sheet === o.sheetName();
  /** Writes that move, after its pause or without it; an undo pressed since the first key takes it. */
  async function moveNow() {
    const n = nudge;
    if (!n) return;
    clearTimer(n.timer);
    nudge = null;
    let ok = false;
    try {
      ok = await moveTo(n.chart, n.to, n.at);
    } finally {
      n.end?.(!ok);
    }
  }
  /** Drops that move: nothing is written. */
  function dropMove() {
    if (!nudge) return;
    clearTimer(nudge.timer);
    const { end } = nudge;
    nudge = null;
    end?.(true);
  }

  function nudgeBy(dx: number, dy: number) {
    const c = s.selected;
    const geo = o.geometry();
    if (!c || !geo || c.anchor < 0) return;
    if (!canEdit()) return refused(c);
    // The keys moved another drawing: that is written now, not dropped.
    if (nudge && !nudges(c)) void moveNow();
    const from = nudge ? nudge.box : sheetBox(geo, c);
    if (nudge) clearTimer(nudge.timer);
    const box = dragBox(geo, from, null, dx, dy);
    set({ ghost: placedAt(geo, c, box) });
    const to = placementOf(geo, box);
    const at = nudge ? nudge.at : writePlace(o);
    // Held anew at every key, before the last one's ends: a held key may take longer than the limit.
    const end = o.writer.hold?.();
    nudge?.end?.();
    nudge = { chart: c, box, to, at, end, timer: setTimer(() => void moveNow(), DRAWING_NUDGE_MS) };
  }

  async function remove(): Promise<boolean> {
    const c = s.selected;
    if (!c || !o.sheetName()) return false;
    if (!canEdit()) {
      refused(c);
      return false;
    }
    const at = writePlace(o);
    if (nudge && nudges(c)) dropMove();
    else if (nudge) {
      // Another drawing's move is written first, while its index still names it.
      await moveNow();
      if (!placeHolds(o, at) || !canEdit()) {
        refused(c);
        return false;
      }
    }
    const ok = await commit((sheet, base) => o.transport.deleteDrawing(sheet, c.anchor, base), at);
    if (!ok) return false;
    set({ selected: null });
    o.notify("canvas_deleted", { what: drawingLabel(c) });
    return true;
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    canEdit,
    press,
    pick(x, y) {
      const hit = press(x, y);
      gesture = null;
      return hit;
    },
    linkAt(x, y) {
      const geo = o.geometry();
      if (!geo) return null;
      const view = o.view();
      const current = s.selected;
      if (current && handleAt(geo, view, current, x, y)) return null;
      const hit = drawingLinkAt(geo, view, o.charts(), x, y);
      return hit && hit.drawing !== current ? hit : null;
    },
    move(at, keys = {}) {
      const g = gesture;
      const geo = o.geometry();
      // The sizes of another sheet say nothing about the object's place.
      if (!g || !geo || g.at.sheet !== o.sheetName()) return;
      const dx = at.x - g.x;
      const dy = at.y - g.y;
      if (!g.box && !isDrawingDrag(dx, dy)) return;
      // The press only selected: the object is not moved during a write.
      if (g.busy) {
        gesture = null;
        return refused(g.chart);
      }
      g.box = dragBox(geo, g.start, g.handle, dx, dy, keys);
      g.to = placementOf(geo, g.box);
      set({ ghost: placedAt(geo, g.chart, g.box) });
    },
    up() {
      const g = gesture;
      gesture = null;
      if (g?.to) void moveTo(g.chart, g.to, g.at);
    },
    dragging: () => !!gesture && !gesture.busy,
    nudgeBy,
    place,
    remove,
    handleKey(e) {
      if (!s.selected) return false;
      const a = drawingKeyAction(e);
      if (!a) return false;
      if (e.repeat && a.kind !== "release" && busyNow(o)) return true;
      if (a.kind === "remove") void remove();
      else if (a.kind === "nudge") nudgeBy(a.dx, a.dy);
      else set({ selected: null, ghost: null });
      return true;
    },
    clear: () => set({ selected: null, ghost: null }),
    dispose: dropMove,
  };
}
