/**
 * The typed text the file did not take, for the bar under the grid: the one that is back in its
 * cell, else the first that waits for its own. It is read against the cell of now, so another
 * writer's value is seen before Enter replaces it.
 */
import { computed, nextTick, watch, type Ref } from "vue";
import { cellA1, inputOf, rememberText, type KeptText, type NumberLocale, type OfficeLocale } from "amba-office-render";
import type { SheetEditor } from "./useSheetEditor";
import type { useSheetGrid } from "./useSheetGrid";

/** How long what another writer did is on screen before Enter replaces it: a second Enter in a row is meant for the next row. */
const READ_MS = 700;

export interface SheetKeptText {
  /** Its cell, with the sheet's name when another one is shown. */
  at: string;
  value: string;
  /** The signs its numbers are written with, when they are not today's. */
  numbers?: NumberLocale;
  /** Back in its cell: Enter writes it. */
  open: boolean;
  /** What another writer put into the cell since; null when nothing did. With `lost`, what the cell holds. */
  theirs: string | null;
  /** Another writer moved its cell: `at` is where that is now. */
  moved: boolean;
  /** Rows or columns may have moved, so `at` may be another cell. `asked`: the user went there all the same, and Enter writes it. */
  lost: boolean;
  asked: boolean;
  /** Its sheet is still there. */
  reachable: boolean;
  /** Further texts behind it. */
  more: number;
}

export function useSheetKept(o: {
  locale: () => OfficeLocale;
  editor: SheetEditor;
  grid: Pick<ReturnType<typeof useSheetGrid>, "cellAt" | "cellLoaded" | "isLoaded" | "dataVersion">;
  sheetName: () => string | undefined;
  sheetNames: () => readonly string[];
  activeSheetIndex: Ref<number>;
  focusGrid: () => void;
}) {
  const { editor, grid } = o;

  function holds(row: number, col: number): string | null {
    void grid.dataVersion.value;
    return grid.isLoaded(row, col) ? inputOf(grid.cellAt(row, col)) : null;
  }
  /** The text itself is there already: nothing to say, and Enter writes nothing. */
  const others = (theirs: string | null) => (theirs !== null && (void editor.draft.value, editor.writes(theirs)) ? null : theirs);

  const shown = computed<SheetKeptText | null>(() => {
    const e = editor.editing.value;
    const kept = editor.kept.value;
    // Another writer typed the same: nothing is shown, and nothing will be written.
    if (e?.kept && !e.lost && e.theirs !== undefined && others(e.theirs) === null) return null;
    // Refused by an input rule, which has said why: Enter would only ask it again.
    if (e?.kept && e.byRule && e.theirs === undefined && !e.moved && !e.lost) return null;
    if (e?.kept) {
      const here = !e.sheet || e.sheet === o.sheetName();
      return { at: here ? cellA1(e.row, e.col) : `${e.sheet}!${cellA1(e.row, e.col)}`, value: editor.draft.value, open: true, theirs: e.lost ? (here ? holds(e.row, e.col) : null) : others(e.theirs ?? null), moved: !!e.moved, lost: !!e.lost, asked: !!e.asked, reachable: true, more: kept.length };
    }
    const [k] = kept;
    if (!k) return null;
    const at = cellA1(k.row, k.col);
    return { at: k.sheet === o.sheetName() ? at : `${k.sheet}!${at}`, value: k.value, ...(k.numbers ? { numbers: k.numbers } : {}), open: false, theirs: null, moved: false, lost: k.lost, asked: false, reachable: o.sheetNames().includes(k.sheet), more: kept.length - 1 };
  });

  /** What the bar says another writer did, and since when. */
  let read: { of: string; since: number } | null = null;
  const ofBar = () => {
    const k = shown.value;
    return k?.open && (k.theirs !== null || k.moved || k.lost) ? JSON.stringify([k.at, k.theirs, k.moved, k.lost]) : null;
  };
  watch(ofBar, (of) => (read = of === null ? null : { of, since: Date.now() }), { immediate: true });
  /** The open text whose cell was read, whatever came of it: a cell that cannot be read must not stop Enter for good. */
  let asked: object | null = null;
  watch(
    () => (editor.editing.value?.kept ? editor.editing.value : null),
    (e) => void (e && grid.cellLoaded(e.row, e.col).catch(() => null).then(() => (asked = e))),
    { immediate: true },
  );

  /** Whether Enter may write the text that came back: not before the user could see what it replaces. */
  function mayReplace(): boolean {
    const e = editor.editing.value;
    // A formula that points at another sheet: its own cell was compared before the user went there.
    if (!e || (e.sheet && e.sheet !== o.sheetName())) return true;
    if (!grid.isLoaded(e.row, e.col) && asked !== e) return false;
    const of = ofBar();
    return of === null || (read?.of === of && Date.now() - read.since >= READ_MS);
  }

  /** Shows a waiting text in its cell. A cell open meanwhile is committed first, as by a press on another one. */
  async function back(text: KeptText | undefined = editor.kept.value[0]) {
    if (!text) return;
    if (editor.editing.value && !editor.leaveCheck() && !editor.setAside()) await editor.commit(null);
    const i = o.sheetNames().indexOf(text.sheet);
    if (i < 0) return;
    if (text.sheet !== o.sheetName()) {
      o.activeSheetIndex.value = i;
      // The change of sheet selects its first cell.
      await nextTick();
    }
    editor.bringBack(text);
  }

  function discard() {
    if (editor.editing.value?.kept) return editor.cancel();
    const [k] = editor.kept.value;
    if (k) editor.discard(k);
    if (!editor.editing.value) o.focusGrid();
  }

  /** The clipboard may refuse: then the text is still in the bar. */
  const copy = () => {
    if (!shown.value) return;
    const { value, numbers } = shown.value;
    const locale = numbers ? { language: "", numbers } : o.locale();
    return navigator.clipboard.writeText(value).then(() => rememberText(value, locale)).catch(() => {});
  };

  return { shown, mayReplace, back, discard, copy };
}

export type SheetKept = ReturnType<typeof useSheetKept>;
