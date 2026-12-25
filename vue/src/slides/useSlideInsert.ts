/**
 * The user's inserts on a slide: a picture (the host's pictures, or a file
 * dropped on the view), a table (rows × columns), a chart (column, bar, line, pie with a small
 * default data grid) and the chart's data grid. Each is one write of the port's host
 * through `useSlideEdits.runObject` (one undo step); the new shape is selected so the existing
 * handles move and resize it.
 */
import { ref } from "vue";
import type { SlideTextKey } from "./slideMessages";
import type { SlideChartData, SlideChartKind } from "./types";
import type { SlidePort } from "./port";
import type { useSlideEdits } from "./useSlideEdits";
import type { useSlideObjects } from "./useSlideObjects";

export interface SlideInsertOptions {
  edits: ReturnType<typeof useSlideEdits>;
  objects: ReturnType<typeof useSlideObjects>;
  port: Pick<SlidePort, "drop">;
  /** 0-based current slide. */
  current: () => number;
  t: (key: SlideTextKey, params?: Record<string, string | number>) => string;
}

/** The picker's grid: most rows and columns of an inserted table. */
export const TABLE_ROWS = 10;
export const TABLE_COLS = 8;

/** The data of a new chart: 3 categories by 2 series. */
export function defaultChartData(t: SlideInsertOptions["t"]): SlideChartData {
  return {
    categories: [1, 2, 3].map((n) => t("slides_chart_category", { n })),
    series: [
      { name: t("slides_chart_series", { n: 1 }), values: [4.3, 2.5, 3.5] },
      { name: t("slides_chart_series", { n: 2 }), values: [2.4, 4.4, 1.8] },
    ],
  };
}

export function useSlideInsert(o: SlideInsertOptions) {
  /** The "insert picture" picker is open. */
  const picking = ref(false);

  const select = (res: { shapeId?: number | null }) => {
    if (res.shapeId != null) o.objects.selectNew(res.shapeId);
  };

  function insertPicture(path: string): Promise<boolean> {
    picking.value = false;
    if (!o.edits.canEdit.value) return Promise.resolve(false);
    return o.edits.runObject((host, base, slide) => host.insertPicture(slide, path, base), [o.current()], select);
  }

  function insertTable(rows: number, cols: number): Promise<boolean> {
    if (!o.edits.canEdit.value) return Promise.resolve(false);
    return o.edits.runObject((host, base, slide) => host.insertTable(slide, rows, cols, base), [o.current()], select);
  }

  function insertChart(kind: SlideChartKind): Promise<boolean> {
    if (!o.edits.canEdit.value) return Promise.resolve(false);
    const data = defaultChartData(o.t);
    return o.edits.runObject((host, base, slide) => host.insertChart(slide, kind, data, base), [o.current()], select);
  }

  /** Writes the data grid of the chart being edited; true when written. */
  function saveChartData(data: SlideChartData): Promise<boolean> {
    const c = o.objects.chartEditing.value;
    o.objects.chartEditing.value = null;
    if (!c) return Promise.resolve(false);
    return o.edits.runObject((host, base, slide) => host.setChartData(slide, c.shapeId, data, base), [c.slide - 1], () => o.objects.selectNew(c.shapeId));
  }

  /** Pictures dropped on the view go in like picked ones. */
  const dropped = o.port.drop?.pictures({ editable: () => o.edits.editable.value, insert: insertPicture, failed: () => o.edits.notify("slides_insert_drop_failed", true) });
  const accepts = (payload: unknown) => !!dropped?.accepts(payload);
  const drop = async (payload: unknown) => dropped?.drop(payload);

  return { picking, insertPicture, insertTable, insertChart, saveChartData, accepts, drop };
}
