/**
 * What the formula bar shows for the active cell: its address and the text typing back would
 * reproduce.
 */
import { computed, type Ref } from "vue";
import { colLetters, inputOf } from "amba-office-render";
import type { useSheetGrid } from "./useSheetGrid";
import type { useSheetSelection } from "./useSheetSelection";

export function useSheetFormulaState(o: {
  grid: ReturnType<typeof useSheetGrid>;
  sel: ReturnType<typeof useSheetSelection>;
  /** The cell editor's session (`useSheetEditor`). */
  editor: { editing: Readonly<Ref<unknown>>; draft: Readonly<Ref<string>> };
  /** The anchor's formula while the active cell was spilled into, shown dimmed. */
  spilledFormula?: () => string | null;
}) {
  const { grid, sel, editor } = o;
  const activeRef = computed(() => (void grid.dataVersion.value, grid.cellAt(sel.active.value.row, sel.active.value.col)));
  const coordinate = computed(() => `${colLetters(sel.active.value.col + 1)}${sel.active.value.row + 1}`);
  // Like Excel: what typing back reproduces (raw number, locale date), so a click keeps the caret.
  const activeValue = computed(() => (editor.editing.value ? editor.draft.value : (o.spilledFormula?.() ?? inputOf(activeRef.value))));
  const dimmed = computed(() => !editor.editing.value && !!o.spilledFormula?.());
  return { activeRef, coordinate, activeValue, dimmed };
}
