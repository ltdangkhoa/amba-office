/**
 * The user moves, resizes and rotates the selected shape of the slide view. The selection box (`SlideTransformBox`) starts a drag; while it lasts the
 * box is the live preview, and the file is written once on pointer-up through
 * `useSlideObjects.transformShape` (one undo step). Arrow keys nudge (Shift: ten times); the
 * presses within a moment are one write. A move is a distance from where the file has the shape once the
 * edits before it are done, so keys pressed meanwhile end where slow ones would. It belongs to the shape, the slide and the deck it was
 * begun on: it is written there before another one is shown or selected, and before the view goes
 * away (`flush`). The math is in `slideXfrm.ts`.
 */
import { computed, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import type { SlideShapeInfo } from "./types";
import type { MovedShape } from "./useSlideObjects";
import {
  frameOf,
  moveFrame,
  nudgeDelta,
  resizeFrame,
  rotateFrame,
  sameFrame,
  type Pt,
  type ResizeHandle,
  type XfrmFrame,
} from "./slideXfrm";

export type TransformKind = "move" | "resize" | "rotate";

export interface SlideTransformOptions {
  /** The selected shape of the current slide. */
  shape: () => SlideShapeInfo | null;
  /** Some text of the slide is selected: the arrow keys are the selection's, not a nudge. */
  textSelected: () => boolean;
  /** The host can write the deck (the user may edit it at all). */
  editable: () => boolean;
  /** Whether the user may write now (a deck the host can write, not busy, no write in flight). */
  canEdit: () => boolean;
  /** The same while a write of the view's own is in flight: an arrow key's move waits for it. */
  canNudge: () => boolean;
  /** Edit mode of typing is on: the box is hidden and presses are the text's. */
  typing: () => boolean;
  /** CSS px per point of the main slide. */
  scale: () => number;
  /** The main slide's element (its top-left is the slide's origin). */
  slideEl: () => HTMLElement | null;
  focusRoot: () => void;
  /** 0-based slide shown. */
  current: () => number;
  /** Holds on to the shape of the shown slide while it is moved; `drop`: it is not after all. */
  take: (shape: SlideShapeInfo) => MovedShape;
  drop: (moved: MovedShape) => void;
  /** Writes `change` of the frame the file has by then as one undo step; true when written. */
  write: (moved: MovedShape, change: (now: XfrmFrame) => XfrmFrame) => Promise<boolean>;
}

/** A press that moves less than this (CSS px) is a click, not a drag. */
const DRAG_PX = 3;
/** Arrow-key presses closer together than this (ms) are one write. */
const NUDGE_MS = 350;

/** A move that the file does not have yet, points. */
interface Move {
  moved: MovedShape;
  dx: number;
  dy: number;
}

export function useSlideTransform(o: SlideTransformOptions) {
  /** The preview of a drag, and of a resize or a turn until its write has been read back. */
  const live = ref<XfrmFrame | null>(null);
  /** The slide and the shape `live` is of. */
  const liveOf = ref("");
  const shown = () => `${o.current()}:${o.shape()?.id ?? ""}`;
  const dragging = ref<TransformKind | null>(null);
  const base = computed(() => frameOf(o.shape()));
  /** The box is shown for the selected shape while the user can edit. */
  const visible = computed(() => !!base.value && o.editable() && !o.typing());
  /** The moves that wait or are being written. */
  const moves = shallowRef<Move[]>([]);
  /** The shape where the moves leave it. */
  const rest = computed(() => {
    const mine = moves.value.filter((m) => m.moved.slide === o.current() && m.moved.shape.id === o.shape()?.id);
    return base.value && mine.reduce((f, m) => moveFrame(f, m.dx, m.dy), base.value);
  });
  const frame = computed(() => (liveOf.value === shown() ? live.value : null) ?? rest.value);

  function pointOf(e: { clientX: number; clientY: number }): Pt | null {
    const el = o.slideEl();
    if (!el) return null;
    const r = el.getBoundingClientRect();
    const s = o.scale() || 1;
    return { x: (e.clientX - r.left) / s, y: (e.clientY - r.top) / s };
  }

  const forget = (m: Move) => void (moves.value = moves.value.filter((x) => x !== m));

  async function writeMove(m: Move) {
    if (!moves.value.includes(m)) moves.value = [...moves.value, m];
    try {
      if (m.dx || m.dy) await o.write(m.moved, (now) => moveFrame(now, m.dx, m.dy));
      else o.drop(m.moved);
    } finally {
      forget(m);
    }
  }

  /** A resize or a turn, which ends at `f`. */
  async function writeFrame(moved: MovedShape, f: XfrmFrame) {
    try {
      await o.write(moved, () => f);
    } finally {
      if (live.value === f) live.value = null;
    }
  }

  /** `nudge`: a move with the arrow keys that it goes on from. */
  let drag: { moved: MovedShape; nudge: Move | null; kind: TransformKind; handle: ResizeHandle | null; start: XfrmFrame; from: Pt; far: boolean; px: Pt } | null = null;

  function onMove(e: PointerEvent) {
    const d = drag;
    const pt = pointOf(e);
    if (!d || !pt) return;
    const dx = pt.x - d.from.x;
    const dy = pt.y - d.from.y;
    if (!d.far && Math.hypot(e.clientX - d.px.x, e.clientY - d.px.y) < DRAG_PX) return;
    d.far = true;
    live.value =
      d.kind === "move"
        ? moveFrame(d.start, dx, dy)
        : d.kind === "resize" && d.handle
          ? resizeFrame(d.start, d.handle, dx, dy, e.shiftKey)
          : rotateFrame(d.start, d.from, pt, e.shiftKey);
  }

  function stop() {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", cancel);
  }

  function onUp() {
    const d = drag;
    drag = null;
    dragging.value = null;
    stop();
    const [f, start] = [live.value, d?.start];
    if (!d?.far || !f || !start || sameFrame(f, start)) return giveUp(d);
    // The drag began where the arrow keys had left the shape: its write has their move too.
    if (d.nudge) forget(d.nudge);
    if (d.kind !== "move") return void writeFrame(d.moved, f);
    live.value = null;
    void writeMove({ moved: d.moved, dx: f.x - start.x + (d.nudge?.dx ?? 0), dy: f.y - start.y + (d.nudge?.dy ?? 0) });
  }

  /** Nothing was dragged: what the arrow keys did before stays. */
  function giveUp(d: typeof drag) {
    live.value = null;
    if (d?.nudge) void writeMove(d.nudge);
    else if (d) o.drop(d.moved);
  }

  function cancel() {
    const d = drag;
    drag = null;
    dragging.value = null;
    stop();
    giveUp(d);
  }

  /** A press on the box (`move`), a resize handle or the rotate handle. */
  function begin(kind: TransformKind, handle: ResizeHandle | null, e: PointerEvent) {
    const shape = o.shape();
    const start = rest.value;
    const from = pointOf(e);
    if (e.button !== 0 || !shape || !start || !from || drag) return;
    o.focusRoot();
    e.preventDefault();
    if (!o.canEdit()) return;
    // It goes on from a move with the arrow keys that is not written yet.
    const nudge = takeNudge();
    liveOf.value = shown();
    drag = { moved: nudge?.moved ?? o.take(shape), nudge, kind, handle, start, from, far: false, px: { x: e.clientX, y: e.clientY } };
    dragging.value = kind;
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp, { once: true });
    window.addEventListener("pointercancel", cancel, { once: true });
  }

  // ─── Arrow keys ───
  let nudgeTimer: ReturnType<typeof setTimeout> | null = null;
  /** The move that is not written yet. */
  let nudged: Move | null = null;
  function takeNudge() {
    if (nudgeTimer) clearTimeout(nudgeTimer);
    nudgeTimer = null;
    const n = nudged;
    nudged = null;
    return n;
  }
  /** Writes it now. */
  function flush() {
    const n = takeNudge();
    if (n) void writeMove(n);
  }
  /** Takes back the move that is not written, and the drag; true when there was one. */
  function takeBack(): boolean {
    const m = drag?.nudge ?? takeNudge();
    const moved = drag?.moved ?? m?.moved;
    if (!moved) return false;
    if (m) forget(m);
    if (drag) {
      drag.nudge = null;
      cancel();
    } else o.drop(moved);
    return true;
  }
  watch(shown, flush, { flush: "sync" });

  /** Arrow keys with a shape selected, Escape during a drag; true when handled. */
  function handleKey(e: KeyboardEvent): boolean {
    if (drag && e.key === "Escape") {
      cancel();
      return true;
    }
    if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "z" && takeBack()) return true;
    if (e.metaKey || e.ctrlKey || e.altKey || !visible.value || o.textSelected()) return false;
    const delta = nudgeDelta(e.key, e.shiftKey);
    const shape = o.shape();
    if (!delta || !shape || !base.value) return false;
    if (drag) return true;
    if (!o.canNudge() && !nudged) return true;
    const before = nudged;
    nudged = { moved: before?.moved ?? o.take(shape), dx: (before?.dx ?? 0) + delta.x, dy: (before?.dy ?? 0) + delta.y };
    moves.value = [...moves.value.filter((m) => m !== before), nudged];
    if (nudgeTimer) clearTimeout(nudgeTimer);
    nudgeTimer = setTimeout(flush, NUDGE_MS);
    return true;
  }

  /** Another file is shown, or none: a drag that has not ended is none of it. */
  function leave() {
    flush();
    if (drag) cancel();
  }
  onBeforeUnmount(leave);

  return {
    frame,
    visible,
    dragging,
    begin,
    handleKey,
    flush,
    leave,
    takeBack,
    /** Some move is not in the file yet. */
    pending: computed(() => moves.value.length > 0),
  };
}
