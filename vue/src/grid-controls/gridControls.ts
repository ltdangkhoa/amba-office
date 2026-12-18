/**
 * The small grid views' contract with their host: plain structural types for a list-validation
 * dropdown, the custom number format dialog, the selection stats bar, the Insert / Delete cells
 * dialog, the zoom control and the resize guide. amba-office-render's `numberCodeProblem`,
 * `statText` / `StatsResult` and `createStructureEdit` (its dialog mirrored into refs) fit them as
 * they are; the views never import it.
 */
import type { ReadonlyValue, WritableValue } from "../find/cellFind";

/** A box in overlay pixels (left/top from the grid's visible area). */
export interface OverlayBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** The host's reading of a number format code on the active cell. */
export interface NumberFormatPreview {
  text: string;
  /** The cell is empty, so a sample number was formatted. */
  sample: boolean;
}

/** Why a typed format code cannot be applied: empty, or a double quote left open. */
export type NumberFormatProblem = "empty" | "quote";

/** The stats the bar can show, in Excel's status bar order. */
export type SelectionStatKey = "sum" | "average" | "count" | "numericCount" | "min" | "max";
export const SELECTION_STAT_KEYS: readonly SelectionStatKey[] = ["sum", "average", "count", "numericCount", "min", "max"];

/** The stats of the selected cells, as the host read them. */
export interface SelectionStats {
  count: number;
  numericCount: number;
  /** Sum, Average, Min and Max already written in the sheet's formats. */
  texts: { sum: string; average: string; min: string; max: string };
  /** Some selected cells were not read: every text gets a "≈". */
  approx: boolean;
}

/** The text of stat `k`, or null when it has nothing to show (no number for Sum and the like). */
export type SelectionStatText<S extends SelectionStats = SelectionStats> = (stats: S, k: SelectionStatKey, locale: string) => string | null;

/** The default `SelectionStatText`: counts in the UI locale, the other stats as the host wrote them. */
export const selectionStatText: SelectionStatText = (s, k, locale) => {
  const mark = s.approx ? "≈" : "";
  const plain = (n: number) => new Intl.NumberFormat(locale, { maximumFractionDigits: 10, useGrouping: true }).format(n);
  if (k === "count") return mark + plain(s.count);
  if (k === "numericCount") return mark + plain(s.numericCount);
  if (!s.numericCount) return null;
  return mark + s.texts[k];
};

/** Insert or delete, the action of the cells dialog. */
export type StructureAction = "insert" | "delete";

/** A choice of the cells dialog: shift the cells, or entire rows / columns. */
export type StructureChoice = "shift-right" | "shift-down" | "shift-left" | "shift-up" | "rows" | "cols";

/**
 * The label key of a dialog option as amba-office-render names it; the view shows the package
 * string of the same name without the `canvas_` prefix (`structure_shift_right`, …).
 */
export type StructureChoiceLabelKey =
  | "canvas_structure_shift_right"
  | "canvas_structure_shift_down"
  | "canvas_structure_shift_left"
  | "canvas_structure_shift_up"
  | "canvas_structure_entire_row"
  | "canvas_structure_entire_col";

/** One option of the dialog, in the order shown. */
export interface StructureDialogOption {
  choice: StructureChoice;
  labelKey: StructureChoiceLabelKey;
}

/** The open dialog: its action and the picked option (the view writes `choice`). */
export interface StructureDialogState {
  action: StructureAction;
  choice: StructureChoice;
}

/** The host's Insert / Delete cells dialog. */
export interface StructureDialogPort {
  /** Set while the dialog is open. */
  dialog: WritableValue<StructureDialogState | null>;
  /** The options of the open dialog. */
  dialogOptions: ReadonlyValue<readonly StructureDialogOption[]>;
  /** OK: run the picked choice. */
  confirm(): unknown;
  cancel(): void;
}

/** A column or row resize in progress: the boundary's position in view pixels and its size text. */
export interface ResizeGuideState {
  axis: "col" | "row";
  pos: number;
  label: string;
}
