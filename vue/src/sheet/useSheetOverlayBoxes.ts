/**
 * The canvas grid's HTML overlay boxes, recomputed with every painted frame through `view`: the
 * active cell, the selected ranges and a highlighted range.
 */
import { computed, type ComputedRef, type Ref, type ShallowRef } from "vue";
import type { CellRect, GridBox as Box, GridCell, SheetGeometry, ViewState } from "amba-office-render";

export const boxStyle = (b: Box) => ({ left: `${b.left}px`, top: `${b.top}px`, width: `${b.width}px`, height: `${b.height}px` });

export function useSheetOverlayBoxes(o: {
  geometry: ShallowRef<SheetGeometry | null>;
  view: Ref<ViewState>;
  active: Ref<GridCell>;
  /** Every selected range (several after ⌘-click), the last one holding the active cell. */
  ranges: ComputedRef<CellRect[]>;
  isRange: ComputedRef<boolean>;
  highlight: () => { sheet: number; rect: CellRect } | null;
  activeSheetIndex: Ref<number>;
}) {
  const activeBoxes = computed<Box[]>(() => {
    const geo = o.geometry.value;
    if (!geo) return [];
    const a = o.active.value;
    return geo.boxes({ firstRow: a.row, lastRow: a.row, firstCol: a.col, lastCol: a.col }, o.view.value);
  });
  const rangeBoxes = computed<Box[]>(() => {
    const geo = o.geometry.value;
    return geo && o.isRange.value ? o.ranges.value.flatMap((r) => geo.boxes(r, o.view.value)) : [];
  });
  const refBoxes = computed<Box[]>(() => {
    const h = o.highlight();
    const geo = o.geometry.value;
    return h && geo && h.sheet === o.activeSheetIndex.value ? geo.boxes(h.rect, o.view.value) : [];
  });
  return { activeBoxes, rangeBoxes, refBoxes };
}
