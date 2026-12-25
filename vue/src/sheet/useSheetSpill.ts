/**
 * Dynamic-array spills of the grid: the spill the active cell is in (`SheetSpillOutline` draws its
 * range), the anchor's formula shown dimmed for a cell it spilled into, and the refusal of Delete
 * on part of a spill. The host answers `readSpills` of its `SheetEditTransport`, once per sheet and
 * file version; without it nothing is outlined.
 *
 *     const spill = useSheetSpill(shell);
 *     shell.attach({ keys: { spill }, spilledFormula: () => spill.spilledFormula.value });
 */
import { computed, shallowRef, watch } from "vue";
import { createSpillGuard, spillAt, spillBoxes, spilledFormulaAt, type SpreadsheetSpillRange } from "amba-office-render";
import type { SheetShell } from "./useSheetShell";

export function useSheetSpill(shell: Pick<SheetShell, "host" | "grid" | "sel" | "editor" | "currentSheet" | "showNotice">) {
  const { host, grid, sel, editor } = shell;
  const sheetName = () => shell.currentSheet.value?.name;
  const fileVersion = () => grid.layout.value?.fileVersion;
  const core = createSpillGuard({
    transport: { readSpills: async (sheet) => (await host.edit.readSpills?.(sheet)) ?? [] },
    readable: () => host.file.has() && !!fileVersion(),
    sheetName,
    clear: {
      selection: () => sel.usedRange.value,
      selections: () => sel.usedRanges.value,
      editable: () => editor.editable.value && !editor.editing.value,
      refuse: () => shell.showNotice(host.text("canvas_spill_part_locked"), "warn", 4000),
    },
  });
  // The core's ranges, mirrored: a new array after every read.
  const ranges = shallowRef<readonly SpreadsheetSpillRange[]>(core.state().ranges);
  core.onChange((s) => (ranges.value = s.ranges));
  watch(
    [() => host.file.key(), sheetName, fileVersion],
    // Another sheet's spills go at once; a new version of the same sheet keeps them until read, so
    // a key pressed meanwhile (a Delete right after an undo) still sees them.
    ([file, sheet], [oldFile, oldSheet]) => void core.load(file === oldFile && sheet === oldSheet),
    { immediate: true },
  );

  /** The spill the active cell is in. */
  const current = computed(() => (ranges.value.length ? spillAt(ranges.value, sel.active.value.row, sel.active.value.col) : null));
  /** Its outline in overlay coordinates; empty outside a spill. */
  const boxes = computed(() => spillBoxes(grid.geometry.value, grid.view.value, current.value));
  /** The anchor's formula (with `=`) when the active cell was spilled into, else null. */
  const spilledFormula = computed(() => spilledFormulaAt(current.value, sel.active.value));
  return { ranges, current, boxes, spilledFormula, handleKey: (e: KeyboardEvent) => core.handleKey(e) };
}

export type SheetSpill = ReturnType<typeof useSheetSpill>;
