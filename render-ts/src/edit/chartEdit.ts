/**
 * Edits of a chart already on a spreadsheet, headless: its title, its type, the ranges of one
 * series, its legend and an axis title. The chart is the drawing at index `anchor` of the
 * sheet's drawing part (`GridChart.anchor`, the index `createDrawingEdit` moves and deletes).
 * Each edit is one owner edit through the host's writer (`transport.editChart`, the crate ops
 * `set_chart_title`, `set_chart_type`, `set_chart_series_range`, `set_chart_legend`,
 * `set_axis_title`) with one undo step: undo reverts the write's revision, redo writes again.
 */
import type { ChartEditRequest, ChartEditTransport, ChartLegendPosition, ChartTypeName } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";

/** The chart types `setType` takes, in Excel's Change Chart Type order. */
export const CHART_TYPE_NAMES: readonly ChartTypeName[] = [
  "column",
  "column_stacked",
  "column_percent",
  "bar",
  "bar_stacked",
  "bar_percent",
  "line",
  "line_stacked",
  "line_percent",
  "pie",
  "doughnut",
  "area",
  "area_stacked",
  "area_percent",
  "scatter",
];

export interface ChartEditOptions {
  transport: ChartEditTransport;
  writer: EditWriter;
  sheetName: () => string | undefined;
  /** Whether a chart may be written now (editable, no editor open, nothing saving). */
  canEdit: () => boolean;
}

export interface ChartEdit {
  /** Sends `edit` to the chart at `anchor`; true when written. */
  edit(anchor: number, edit: ChartEditRequest): Promise<boolean>;
  /** The title, or none (`null`). */
  setTitle(anchor: number, text: string | null): Promise<boolean>;
  setType(anchor: number, type: ChartTypeName): Promise<boolean>;
  /** Series `series` (0-based, in plot order) reads `values` (A1), and `categories` / `name` when given. */
  setSeriesRange(anchor: number, series: number, values: string, categories?: string, name?: string): Promise<boolean>;
  /** The legend's place, or none (`null`). */
  setLegend(anchor: number, position: ChartLegendPosition | null): Promise<boolean>;
  /** The category or value axis title, or none (`null`). */
  setAxisTitle(anchor: number, axis: "category" | "value", text: string | null): Promise<boolean>;
}

export function createChartEdit(o: ChartEditOptions): ChartEdit {
  async function edit(anchor: number, req: ChartEditRequest): Promise<boolean> {
    const sheet = o.sheetName();
    if (!sheet || anchor < 0 || !o.canEdit()) return false;
    const send = () => o.writer.send((base) => o.transport.editChart(sheet, anchor, req, base));
    const res = await send();
    if (!res) return false;
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const r = await send();
          if (r) revision = r.revisionId;
          return !!r;
        },
      });
    }
    return true;
  }
  return {
    edit,
    setTitle: (anchor, text) => edit(anchor, { op: "set_chart_title", text }),
    setType: (anchor, type) => edit(anchor, { op: "set_chart_type", type }),
    setSeriesRange: (anchor, series, values, categories, name) =>
      edit(anchor, {
        op: "set_chart_series_range",
        series,
        values,
        ...(categories !== undefined ? { categories } : {}),
        ...(name !== undefined ? { name } : {}),
      }),
    setLegend: (anchor, position) => edit(anchor, { op: "set_chart_legend", position }),
    setAxisTitle: (anchor, axis, text) => edit(anchor, { op: "set_axis_title", axis, text }),
  };
}
