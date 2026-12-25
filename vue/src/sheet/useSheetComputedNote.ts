/**
 * The note on the active cell when its formula's value needs a word: the file stores none and the
 * app computed the one shown, or could not; or the saved one may be out of date. Null for any other
 * cell. `ComputedValueChip` shows it.
 */
import { computed } from "vue";
import type { SheetShell } from "./useSheetShell";

export interface ComputedNote {
  /** The app could not compute a value, or the one shown may be out of date. */
  failed: boolean;
  label: string;
  tip: string;
}

/** Call it after the shell's `attach`. */
export function useSheetComputedNote(shell: Pick<SheetShell, "activeRef" | "host">) {
  const { text } = shell.host;
  return computed<ComputedNote | null>(() => {
    const mark = shell.activeRef.value?.cell.amba;
    if (!mark) return null;
    if (mark.outdated) return { failed: true, label: text("canvas_amba_outdated"), tip: text("canvas_amba_outdated_tip") };
    if (!mark.note) return { failed: false, label: text("canvas_amba_computed"), tip: text("canvas_amba_computed_tip") };
    const fn = /unsupported function (\S+)/.exec(mark.note)?.[1];
    return { failed: true, label: text("canvas_amba_failed"), tip: fn ? text("canvas_amba_failed_fn_tip", { fn }) : text("canvas_amba_failed_tip", { why: mark.note }) };
  });
}
