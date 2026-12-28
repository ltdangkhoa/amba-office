/**
 * The slide view's side of the thumbnail strip's structure edits: the strip's
 * selection (one slide, or several with ⇧/⌘-click; it follows the current slide), the
 * actions on it (new slide after it, duplicate, delete, move by drag and drop or one step),
 * their keys (⌘D, ⌥↑/⌥↓, ⌘Z/⌘⇧Z; Delete is the strip's own) and the strip's items of the
 * place menu. Writes and undo are `useSlideEdits`.
 */
import { ref, watch } from "vue";
import type { SlideTextKey } from "./slideMessages";
import type { DocumentMenuItem } from "../document/host";
import type { PptxSlideLayout } from "./types";
import { clickSelection, deleteOps, duplicateOps, moveOps, normalized, stepGap } from "./slideStrip";
import { useSlideEdits, type SlideEditsOptions } from "./useSlideEdits";

export interface SlideStripOptions {
  port: SlideEditsOptions["port"];
  locked?: () => boolean;
  layout: () => PptxSlideLayout | null;
  current: () => number;
  go: (slide: number) => void;
  /** Counts the slides that `go` was called for. */
  asked: () => number;
  reload: () => Promise<void>;
  /** More items of a thumbnail's menu (the layout submenu); `single`: one slide selected. */
  extraMenu?: (slide: number, single: boolean) => DocumentMenuItem[];
  t: (key: SlideTextKey, params?: Record<string, string | number>) => string;
}

export function useSlideStrip(o: SlideStripOptions) {
  const count = () => o.layout()?.slideCount ?? 0;
  const selected = ref<number[]>([o.current()]);
  let anchor = o.current();
  /** Slides to select once the deck read again after a write has them. */
  let pending: number[] | null = null;
  /** The calls of `go` for an edit that has ended; the others are the person's. */
  let shown = 0;

  function setSelection(s: number[], focus: number) {
    selected.value = s;
    o.go(focus);
  }

  function flush() {
    if (!pending) return;
    const want = pending;
    const s = normalized(want, count());
    if (s.length !== new Set(want).size) return;
    pending = null;
    if (!s.length) return;
    anchor = s[0];
    const before = o.asked();
    setSelection(s, s[0]);
    shown += o.asked() - before;
  }

  const edits = useSlideEdits({
    port: o.port,
    locked: o.locked,
    layout: o.layout,
    reload: o.reload,
    select: (s) => {
      pending = s;
      flush();
    },
    chosen: () => o.asked() - shown,
  });

  watch(o.current, (c) => {
    if (!selected.value.includes(c)) {
      selected.value = [c];
      anchor = c;
    }
  });
  watch(o.layout, () => {
    flush();
    const n = count();
    if (!n) return;
    const kept = normalized(selected.value, n);
    if (kept.length !== selected.value.length) selected.value = kept.length ? kept : [Math.min(o.current(), n - 1)];
  });

  /** The selection as the edits use it: never empty while the deck has slides. */
  function sel(): number[] {
    const s = normalized(selected.value, count());
    return s.length ? s : count() ? [Math.min(o.current(), count() - 1)] : [];
  }

  /** A click on a thumbnail. */
  function pick(slide: number, mods: { shift: boolean; toggle: boolean }) {
    const next = clickSelection(sel(), slide, anchor, mods);
    if (!mods.shift) anchor = slide;
    setSelection(next, next.includes(slide) ? slide : next[next.length - 1]);
  }

  function add() {
    const s = sel();
    return edits.run([{ kind: "add", after: s.length ? s[s.length - 1] + 1 : 0 }], s);
  }

  function duplicate() {
    const s = sel();
    if (edits.isPpt.value) {
      edits.notify("slides_ppt_insert_off", true);
      return Promise.resolve(false);
    }
    return edits.run(duplicateOps(s), s);
  }

  function remove() {
    const s = sel();
    if (!edits.editable.value || !s.length) return Promise.resolve(false);
    if (s.length >= count()) {
      edits.notify("slides_delete_last", true);
      return Promise.resolve(false);
    }
    return edits.run(deleteOps(s), s);
  }

  function move(slides: number[], gap: number) {
    return edits.run(moveOps(slides, gap, count()), sel());
  }

  function step(dir: -1 | 1) {
    const s = sel();
    const gap = stepGap(s, dir, count());
    return gap === null ? Promise.resolve(false) : move(s, gap);
  }

  /** ⌘Z / ⌘⇧Z / ⌘Y, ⌘D, ⌥↑ / ⌥↓ anywhere in the view; true when handled. */
  function handleKey(e: KeyboardEvent): boolean {
    if (!edits.editable.value) return false;
    const mod = e.metaKey || e.ctrlKey;
    const k = e.key.toLowerCase();
    // A key held down: as many steps as the file takes meanwhile, none left behind.
    if (mod && !e.altKey && (k === "z" || k === "y") && e.repeat && edits.stepping()) return true;
    if (mod && !e.altKey && k === "z") {
      void (e.shiftKey ? edits.redo() : edits.undo());
      return true;
    }
    if (mod && !e.altKey && k === "y") {
      void edits.redo();
      return true;
    }
    if (mod && !e.shiftKey && !e.altKey && k === "d") {
      void duplicate();
      return true;
    }
    if (e.altKey && !mod && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      void step(e.key === "ArrowUp" ? -1 : 1);
      return true;
    }
    return false;
  }

  /** A right-click on thumbnail `slide`: it joins no selection it is outside of. */
  function menuFor(slide: number): DocumentMenuItem[] {
    if (!selected.value.includes(slide)) {
      anchor = slide;
      setSelection([slide], slide);
    }
    if (!edits.editable.value) return [];
    const s = sel();
    const n = s.length;
    const off = !edits.canEdit.value;
    const t = o.t;
    // A .ppt refuses a copied slide whose shapes have a fill, line or rotation (most do), so
    // duplicating is off there with its reason, as inserting is.
    const pptOff = edits.isPpt.value ? t("slides_ppt_insert_off") : undefined;
    return [
      { id: "slide-add", label: t("slides_add"), icon: "mdi:plus", disabled: off, run: () => void add() },
      { id: "slide-duplicate", label: n > 1 ? t("slides_menu_duplicate_n", { n }) : t("slides_menu_duplicate"), icon: "mdi:content-duplicate", disabled: off || edits.isPpt.value, hint: pptOff, run: () => void duplicate() },
      { id: "slide-delete", label: n > 1 ? t("slides_menu_delete_n", { n }) : t("slides_menu_delete"), icon: "mdi:delete-outline", disabled: off || n >= count(), run: () => void remove() },
      { id: "slide-move-up", label: t("slides_menu_move_up"), icon: "mdi:arrow-up", disabled: off || stepGap(s, -1, count()) === null, run: () => void step(-1) },
      { id: "slide-move-down", label: t("slides_menu_move_down"), icon: "mdi:arrow-down", disabled: off || stepGap(s, 1, count()) === null, run: () => void step(1) },
      ...(o.extraMenu?.(slide, n === 1) ?? []),
    ];
  }

  return { selected, edits, pick, add, duplicate, remove, move, step, handleKey, menuFor };
}
