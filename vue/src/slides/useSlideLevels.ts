/**
 * Tab / Shift+Tab on a text selection of the slide: every paragraph the selection
 * touches goes one level deeper / shallower (0–8; the bullet follows the level's style), written
 * as one edit so ⌘Z takes the whole change back. While a paragraph is being typed in, Tab
 * is the typing session's (`useSlideTyping`); this is the selection's, outside of it.
 */
import { nextTick } from "vue";
import type { SlidePort } from "./port";
import type { SlideLevelTarget } from "./types";
import type { useSlideEdits } from "./useSlideEdits";
import type { useSlideSelection } from "./useSlideSelection";
import type { SlideCaret, SlideReading } from "./slideSelection";

/** The paragraphs a selection touches as `{shape id of the text body, cell, paragraph in it}`, in
 * reading order; any text the user can edit (a shape's own, a group child's, a table cell's). A
 * selection that ends at the very start of a line does not take that line's paragraph. */
export function levelTargets(rd: SlideReading, from: SlideCaret, to: SlideCaret): SlideLevelTarget[] {
  const out: SlideLevelTarget[] = [];
  for (let i = from.line; i <= to.line && i < rd.lines.length; i++) {
    const info = rd.lines[i]?.info;
    const shape = info?.editShape ?? info?.shape;
    if (!info || info.shapePara == null || !shape || !/^\d+$/.test(shape)) continue;
    if (i === to.line && i !== from.line && to.index === 0) continue;
    const key: SlideLevelTarget = { shapeId: Number(shape), cell: info.cell ?? null, para: info.shapePara };
    if (!out.some((t) => same(t, key))) out.push(key);
  }
  return out;
}

const same = (a: SlideLevelTarget, b: SlideLevelTarget) => a.shapeId === b.shapeId && a.para === b.para && String(a.cell) === String(b.cell);

export interface SlideLevelsOptions {
  edits: ReturnType<typeof useSlideEdits>;
  selection: ReturnType<typeof useSlideSelection>;
  port: Pick<SlidePort, "file">;
  current: () => number;
  /** A paragraph is being typed in (Tab is the session's). */
  typing: () => boolean;
}

/** How long after a level change a deck read again keeps the selection (the write, and the file watcher's own read of it). */
const HOLD_MS = 4000;

export function useSlideLevels(o: SlideLevelsOptions) {
  let held: { targets: SlideLevelTarget[]; at: number } | null = null;
  /** After the write the deck is read again: the same paragraphs stay selected. */
  function reselect(targets: SlideLevelTarget[]) {
    const rd = o.selection.reading();
    if (!rd) return;
    const idx = rd.lines.flatMap((l, i) => (l.info.shapePara != null && targets.some((t) => same(t, { shapeId: Number(l.info.editShape ?? l.info.shape), cell: l.info.cell ?? null, para: l.info.shapePara as number })) ? [i] : []));
    if (!idx.length) return;
    const last = idx[idx.length - 1];
    o.selection.select({ line: idx[0], index: 0 }, { line: last, index: rd.lines[last].chars.length });
  }

  /** Runs one step over the selection; true when something was written. */
  async function shift(delta: 1 | -1): Promise<boolean> {
    const r = o.selection.range.value;
    const rd = o.selection.reading();
    if (!r || !rd || !o.port.file.has() || !o.edits.editable.value) return false;
    const targets = levelTargets(rd, r[0], r[1]);
    if (!targets.length) return false;
    const slide = o.current();
    held = { targets, at: Date.now() };
    const ok = await o.edits.runObject((host, base, at) => host.shiftLevels(at, targets, delta, base), [slide]);
    if (ok) {
      held = { targets, at: Date.now() };
      await nextTick();
      reselect(targets);
    }
    return ok;
  }

  /** The deck was read again: keeps the selection of a paragraph set just shifted (true), so the
   * next Tab acts on the same paragraphs; false when there is nothing to keep. */
  function restore(): boolean {
    if (!held || Date.now() - held.at > HOLD_MS) return false;
    reselect(held.targets);
    return !!o.selection.sel.value;
  }

  /** Tab / Shift+Tab with a selection; true when the key was taken. */
  function handleKey(e: KeyboardEvent): boolean {
    if (e.key !== "Tab" || e.metaKey || e.ctrlKey || e.altKey || o.typing() || !o.edits.editable.value) return false;
    const r = o.selection.range.value;
    const rd = o.selection.reading();
    if (!r || !rd || !levelTargets(rd, r[0], r[1]).length) return false;
    void shift(e.shiftKey ? -1 : 1);
    return true;
  }

  return { shift, handleKey, restore };
}
