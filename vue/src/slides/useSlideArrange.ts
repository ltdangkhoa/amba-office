/**
 * The user arranges shapes on a slide: z-order (Arrange menu, ⌘⇧] ⌘⇧[ ⌘] ⌘[), Tab and Shift+Tab
 * through the stacked shapes, and copy, cut and paste of a shape within a slide or across the
 * slides of one deck (⌘C ⌘X ⌘V). Each write is one call of the port's host through
 * `useSlideEdits.runObject`, so one ⌘Z undoes it. A cut removes the original only when it is
 * pasted, in the same write. Pasting into another deck is not offered.
 */
import { shallowRef } from "vue";
import { modKey } from "../format-bar";
import type { SlideTextKey } from "./slideMessages";
import type { DocumentMenuItem } from "../document/host";
import type { SlideShapeInfo } from "./types";
import type { SlidePort } from "./port";
import { cycleShape, pasteOffset, zMoveBlocked, type ZMove } from "./slideArrange";
import { canDuplicate, numericId, type useSlideObjects } from "./useSlideObjects";
import type { useSlideEdits } from "./useSlideEdits";

/** What ⌘C or ⌘X took: shapes of one slide of one deck. */
export interface ShapeClipboard {
  /** The deck (`port.file.key()`). */
  file: string;
  /** 0-based slide the shapes were taken from. */
  slide: number;
  ids: number[];
  cut: boolean;
  /** Times it was pasted (each paste on the source slide steps further). */
  pastes: number;
}

/** The shape clipboard, shared by every slide view of the session. */
export const shapeClipboard = shallowRef<ShapeClipboard | null>(null);

export interface SlideArrangeOptions {
  edits: ReturnType<typeof useSlideEdits>;
  objects: ReturnType<typeof useSlideObjects>;
  port: Pick<SlidePort, "file">;
  shapes: () => SlideShapeInfo[];
  /** 0-based current slide. */
  current: () => number;
  /** A text range is selected: ⌘C copies that text, not the shape. */
  textSelected: () => boolean;
  t: (key: SlideTextKey, params?: Record<string, string | number>) => string;
}

/** The steps of "Arrange". */
export const MOVES: { to: ZMove; label: SlideTextKey; icon: string }[] = [
  { to: "front", label: "slides_arrange_front", icon: "mdi:arrange-bring-to-front" },
  { to: "forward", label: "slides_arrange_forward", icon: "mdi:arrange-bring-forward" },
  { to: "backward", label: "slides_arrange_backward", icon: "mdi:arrange-send-backward" },
  { to: "back", label: "slides_arrange_back", icon: "mdi:arrange-send-to-back" },
];

/** The z-order step a key asks for (PowerPoint's: ⌘⇧] ⌘⇧[ front and back, ⌘] ⌘[ one step), or null. */
export function zMoveOfKey(e: KeyboardEvent): ZMove | null {
  if (!(e.metaKey || e.ctrlKey) || e.altKey) return null;
  const right = e.code === "BracketRight" || e.key === "]" || e.key === "}";
  const left = e.code === "BracketLeft" || e.key === "[" || e.key === "{";
  if (right) return e.shiftKey ? "front" : "forward";
  if (left) return e.shiftKey ? "back" : "backward";
  return null;
}

export function useSlideArrange(o: SlideArrangeOptions) {
  async function move(shape: SlideShapeInfo | null, to: ZMove): Promise<boolean> {
    const id = shape ? numericId(shape) : null;
    if (id === null || !shape || !o.edits.canEdit.value || zMoveBlocked(o.shapes(), shape.id, to)) return false;
    return o.edits.runObject(
      (host, base, slide) => host.reorderShape(slide, id, to, base),
      [o.current()],
      () => o.objects.selectNew(id),
    );
  }

  /** ⌘C / ⌘X: remembers `shape` (nothing is written until it is pasted). */
  function copy(shape: SlideShapeInfo | null, cut: boolean): boolean {
    const id = shape ? numericId(shape) : null;
    if (id === null || !o.port.file.has() || !canDuplicate(shape) || (cut && !o.edits.canEdit.value)) return false;
    shapeClipboard.value = { file: o.port.file.key(), slide: o.current(), ids: [id], cut, pastes: 0 };
    return true;
  }

  /** ⌘V: puts the copied shapes on the current slide and selects the last one. */
  async function paste(): Promise<boolean> {
    const clip = shapeClipboard.value;
    if (!clip || clip.file !== o.port.file.key() || !o.edits.canEdit.value) return false;
    const slide = o.current();
    const offset = pasteOffset(clip.slide === slide, clip.cut, clip.pastes);
    const ok = await o.edits.runObject(
      (host, base) => host.pasteShapes(slide + 1, clip.slide + 1, clip.ids, clip.cut, offset, base),
      clip.cut && clip.slide !== slide ? [clip.slide, slide] : [slide],
      (res) => res.shapeId != null && o.objects.selectNew(res.shapeId),
    );
    if (ok) shapeClipboard.value = clip.cut ? null : { ...clip, pastes: clip.pastes + 1 };
    return ok;
  }

  /** Tab / Shift+Tab: the next or previous shape in z-order. */
  function cycle(dir: 1 | -1) {
    const id = cycleShape(o.shapes(), o.objects.selectedShape.value, dir);
    if (id !== null) o.objects.selectNew(Number(id));
  }

  /** The keys of this module on the slide view (no text being edited); true when handled. */
  function handleKey(e: KeyboardEvent): boolean {
    if (!o.edits.editable.value) return false;
    const shape = o.objects.shapeById(o.objects.selectedShape.value);
    const mod = e.metaKey || e.ctrlKey;
    if (e.key === "Tab" && !mod && !e.altKey && shape && !o.textSelected()) {
      cycle(e.shiftKey ? -1 : 1);
      return true;
    }
    const to = zMoveOfKey(e);
    if (to && shape) {
      void move(shape, to);
      return true;
    }
    if (!mod || e.altKey || e.shiftKey) return false;
    const k = e.key.toLowerCase();
    if ((k === "c" || k === "x") && shape && !o.textSelected()) return copy(shape, k === "x");
    if (k === "v" && shapeClipboard.value) {
      void paste();
      return true;
    }
    return false;
  }

  /** Copy, cut, paste and Arrange for the right-click menu of `shape`, listed before Delete. */
  function menuItems(shape: SlideShapeInfo): DocumentMenuItem[] {
    const off = !o.edits.canEdit.value;
    const mod = modKey();
    const items: DocumentMenuItem[] = [];
    if (canDuplicate(shape)) {
      items.push({ id: "shape-copy", label: o.t("slides_menu_copy_shape"), icon: "mdi:content-copy", shortcut: `${mod}C`, disabled: off, run: () => void copy(shape, false) });
      items.push({ id: "shape-cut", label: o.t("slides_menu_cut_shape"), icon: "mdi:content-cut", shortcut: `${mod}X`, disabled: off, run: () => void copy(shape, true) });
    }
    if (shapeClipboard.value) {
      items.push({ id: "shape-paste", label: o.t("slides_menu_paste_shape"), icon: "mdi:content-paste", shortcut: `${mod}V`, disabled: off, run: () => void paste() });
    }
    items.push({
      id: "shape-arrange",
      label: o.t("slides_menu_arrange"),
      icon: "mdi:arrange-bring-forward",
      disabled: off,
      run: () => {},
      children: MOVES.map((m) => ({
        id: `shape-arrange-${m.to}`,
        label: o.t(m.label),
        icon: m.icon,
        disabled: off || zMoveBlocked(o.shapes(), shape.id, m.to),
        run: () => void move(shape, m.to),
      })),
    });
    return items;
  }

  return { move, copy, paste, cycle, handleKey, menuItems };
}
