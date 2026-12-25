/**
 * Pure logic of arranging shapes on a slide: where a z-order step can go, which shape Tab selects
 * next, which shape lies under the top one (Alt-click) and where a pasted copy lands. The
 * layout lists a slide's shapes bottom to top, as the file draws them.
 */
import type { SlidePtRect, SlideShapeInfo } from "./types";

export type ZMove = "front" | "back" | "forward" | "backward";

/** A quarter inch in EMU: the offset of a copy pasted on the slide it came from. */
export const PASTE_OFFSET_EMU = 228_600;

const selectable = (s: SlideShapeInfo) => Number.isInteger(Number(s.id)) && Number(s.id) > 0 && s.id.trim() !== "";

function inside(r: SlidePtRect, x: number, y: number): boolean {
  return x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
}

/** Whether `move` would change nothing for shape `id` (it is already on top or at the bottom). */
export function zMoveBlocked(shapes: SlideShapeInfo[], id: string, move: ZMove): boolean {
  const i = shapes.findIndex((s) => s.id === id);
  if (i < 0) return true;
  return move === "front" || move === "forward" ? i === shapes.length - 1 : i === 0;
}

/** The shape Tab (`dir` 1) or Shift+Tab (-1) selects after `current`, in z-order and wrapping. */
export function cycleShape(shapes: SlideShapeInfo[], current: string | null, dir: 1 | -1): string | null {
  const list = shapes.filter(selectable);
  if (!list.length) return null;
  const i = list.findIndex((s) => s.id === current);
  if (i < 0) return (dir === 1 ? list[0] : list[list.length - 1]).id;
  return list[(i + dir + list.length) % list.length].id;
}

/**
 * The shape an Alt-click at slide point (x, y) selects: the one under the selected shape at that
 * point (wrapping to the top one), or the top one when the selection is not under the point.
 */
export function shapeBeneath(shapes: SlideShapeInfo[], current: string | null, x: number, y: number): string | null {
  const stack = shapes.filter((s) => selectable(s) && inside(s.rect, x, y)).reverse();
  if (!stack.length) return null;
  const i = stack.findIndex((s) => s.id === current);
  return stack[i < 0 ? 0 : (i + 1) % stack.length].id;
}

/** The offset of the `n`th (0-based) paste of one copy: on its own slide it steps down and right; a cut keeps its place. */
export function pasteOffset(sameSlide: boolean, cut: boolean, n: number): { dx: number; dy: number } | null {
  if (!sameSlide) return null;
  const step = cut ? 0 : PASTE_OFFSET_EMU * (n + 1);
  return { dx: step, dy: step };
}
