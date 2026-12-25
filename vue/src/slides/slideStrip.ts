/**
 * Pure helpers of the thumbnail strip's structure edits: the op batches the host
 * runs (`pptx_edit_slides`, 1-based numbers counted in the deck as it is when each op runs)
 * for a selection of 0-based slides, and the multi-selection rules of a click.
 */
import type { SlideEditOp } from "./types";

/** Ascending, distinct, inside `0..count`. */
export function normalized(slides: Iterable<number>, count: number): number[] {
  return [...new Set(slides)].filter((s) => Number.isInteger(s) && s >= 0 && s < count).sort((a, b) => a - b);
}

/** Copies of each selected slide right after it (highest first, so numbers stay valid). */
export function duplicateOps(selected: number[]): SlideEditOp[] {
  return [...selected].sort((a, b) => b - a).map((s) => ({ kind: "duplicate", slide: s + 1 }));
}

/** Deletes the selected slides (highest first). */
export function deleteOps(selected: number[]): SlideEditOp[] {
  return [...selected].sort((a, b) => b - a).map((s) => ({ kind: "delete", slide: s + 1 }));
}

/**
 * Moves that put `selected` (0-based, in this order) together before the slide at original
 * index `gap` (`count`: at the end); slides not selected keep their order. Empty when nothing
 * would change. Each move is placed relative to a slide's identity, so earlier moves never
 * shift a later target.
 */
export function moveOps(selected: number[], gap: number, count: number): SlideEditOp[] {
  const sel = normalized(selected, count);
  if (!sel.length) return [];
  const chosen = new Set(sel);
  const cur = Array.from({ length: count }, (_, i) => i);
  // The first slide not moved at or after the gap: the block goes right before it.
  const anchor = cur.find((i) => i >= gap && !chosen.has(i));
  const ops: SlideEditOp[] = [];
  sel.forEach((id, k) => {
    const from = cur.indexOf(id);
    cur.splice(from, 1);
    const to = k === 0 ? (anchor === undefined ? cur.length : cur.indexOf(anchor)) : cur.indexOf(sel[k - 1]) + 1;
    cur.splice(to, 0, id);
    if (to !== from) ops.push({ kind: "move", slide: from + 1, to: to + 1 });
  });
  return ops;
}

/** The gap a one-step move of the selection goes to (⌥↑ / ⌥↓); null at the edge. */
export function stepGap(selected: number[], dir: -1 | 1, count: number): number | null {
  const sel = normalized(selected, count);
  if (!sel.length) return null;
  if (dir < 0) return sel[0] > 0 ? sel[0] - 1 : null;
  const last = sel[sel.length - 1];
  return last < count - 1 ? last + 2 : null;
}

/**
 * The selection after a click on `slide`: alone; with ⌘/Ctrl toggled (the last one stays);
 * with ⇧ the range from `anchor`.
 */
export function clickSelection(current: number[], slide: number, anchor: number, mods: { shift: boolean; toggle: boolean }): number[] {
  if (mods.shift) {
    const [a, b] = anchor <= slide ? [anchor, slide] : [slide, anchor];
    return Array.from({ length: b - a + 1 }, (_, i) => a + i);
  }
  if (mods.toggle) {
    if (!current.includes(slide)) return [...current, slide].sort((x, y) => x - y);
    const rest = current.filter((s) => s !== slide);
    return rest.length ? rest : current;
  }
  return [slide];
}
