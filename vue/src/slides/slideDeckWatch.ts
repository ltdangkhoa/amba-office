/**
 * What a new version of the shown deck means for text typed on it: whose it is, and where its slides
 * went. The slide's text (`useSlideTyping`) and the speaker notes (`useSlideNotes`) use it.
 */
import { watch } from "vue";
import type { PptxSlideLayout, SlideEditOp } from "./types";
import { followSlide, slideKeys } from "./slideHeld";
import type { useSlideEdits } from "./useSlideEdits";

/** Where a 0-based slide is in another version of the deck; null when it is not in it. */
export type SlideMap = (slide: number) => number | null;

/** Where `ops` put the slides of a deck of `count`, and where each slide was before (`back`). */
export function arranged(ops: SlideEditOp[], count: number): { to: SlideMap; back: SlideMap } {
  /** The slide that was at each place; -1: a new one. */
  const at = Array.from({ length: count }, (_, i) => i);
  for (const op of ops) {
    if (op.kind === "add") at.splice(op.after, 0, -1);
    else if (op.kind === "duplicate") at.splice(op.slide, 0, -1);
    else {
      const [slide] = at.splice(op.slide - 1, 1);
      if (op.kind === "move") at.splice(op.to - 1, 0, slide);
    }
  }
  const known = (n: number | undefined) => (n === undefined || n < 0 ? null : n);
  return { to: (i) => known(at.indexOf(i)), back: (i) => known(at[i]) };
}

/** Calls `changed` at every version of the deck shown after the first: where its slides went, and whether
 * someone else wrote it. An own edit says exactly what it did to them, someone else's is told from what
 * is on the slides. It goes on when the view is gone, until its last writes have ended. */
export function watchDeck(o: { edits: Pick<ReturnType<typeof useSlideEdits>, "saving" | "isOwn" | "moved" | "lasting">; layout: () => PptxSlideLayout | null }, changed: (to: SlideMap, foreign: boolean) => void) {
  let shown: { version: string; keys: string[] } | null = null;
  function look() {
    const l = o.layout();
    // The answer of a write on its way tells whether the new version is its own.
    if (!l || (shown && o.edits.saving.value && !o.edits.isOwn(l.fileVersion))) return;
    const was = shown;
    const now = (shown = { version: l.fileVersion, keys: slideKeys(l) });
    if (was && was.version !== now.version) changed(o.edits.moved(was.version, now.version) ?? ((i) => followSlide(was.keys, now.keys, i)), !o.edits.isOwn(now.version));
  }
  o.edits.lasting(() => watch([o.layout, o.edits.saving], look, { flush: "sync", immediate: true }));
  /** Another file is shown: its first version is no change. */
  return { forget: () => void (shown = null) };
}
