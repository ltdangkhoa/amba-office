/**
 * A new chart from the selected cells, headless: where it lies (`chartPlace`) and the write (`createChartCreate`), one
 * owner edit with one undo step. What its series and their names are is the host's to read from the cells
 * (`EditTransport.addChart`).
 */
import type { CellRect, SheetGeometry, ViewState } from "../grid/geometry.js";
import type { ChartTypeName, EditTransport, NewChart, SheetRange } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";

/** Excel's size of a new chart, in pixels. */
const WIDTH = 480;
const HEIGHT = 288;
const GAP = 16;

/**
 * The cells a new chart of `range` lies over: beside the cells when there is room in the view, else in the middle of
 * the view.
 */
export function chartPlace(geo: SheetGeometry, view: ViewState, range: CellRect): CellRect {
  const main = geo.regions(view).find((r) => r.key === "main");
  const at = { x: geo.headerW, y: geo.headerH, w: view.width - geo.headerW, h: view.height - geo.headerH };
  const area = main ?? at;
  const scale = Math.min(1, (area.w - 2 * GAP) / WIDTH, (area.h - 2 * GAP) / HEIGHT);
  const w = Math.max(120, WIDTH * scale);
  const h = Math.max(80, HEIGHT * scale);
  // In pixels of the sheet.
  const left = area.x - geo.headerW + view.scrollLeft;
  const top = area.y - geo.headerH + view.scrollTop;
  const beside = geo.cols.offset(Math.min(range.lastCol, geo.cols.count - 1) + 1) + GAP;
  const fits = beside >= left && beside + w <= left + area.w;
  const x = fits ? beside : left + Math.max(0, (area.w - w) / 2);
  const y = fits ? Math.max(top + GAP, Math.min(geo.rows.offset(range.firstRow), top + area.h - h)) : top + Math.max(0, (area.h - h) / 2);
  const firstCol = geo.cols.indexAt(x);
  const firstRow = geo.rows.indexAt(y);
  return { firstRow, firstCol, lastRow: Math.max(firstRow, geo.rows.indexAt(y + h)), lastCol: Math.max(firstCol, geo.cols.indexAt(x + w)) };
}

const plain = ({ firstRow, firstCol, lastRow, lastCol }: CellRect): SheetRange => ({ firstRow, firstCol, lastRow, lastCol });

export interface ChartCreateOptions {
  transport: Required<Pick<EditTransport, "addChart" | "revertOwnerEdit">>;
  writer: EditWriter;
  sheetName: () => string | undefined;
  /** The cells selected now. */
  ranges: () => readonly CellRect[];
  /** The filled cells around a cell: a chart of one cell shows them, and lies beside them. */
  region?: (row: number, col: number) => Promise<CellRect | null>;
  geometry: () => SheetGeometry | null;
  view: () => ViewState;
  canEdit: () => boolean;
  notify?: (key: "canvas_edit_busy_notice") => void;
}

export interface ChartCreate {
  /** Draws a chart of this type of the selected cells; true when written. */
  add(type: ChartTypeName): Promise<boolean>;
}

export function createChartCreate(o: ChartCreateOptions): ChartCreate {
  return {
    async add(type) {
      const sheet = o.sheetName();
      const geo = o.geometry();
      const ranges = o.ranges().map(plain);
      const last = ranges.at(-1);
      if (!sheet || !geo || !last) return false;
      if (!o.canEdit()) {
        o.notify?.("canvas_edit_busy_notice");
        return false;
      }
      const view = { ...o.view() };
      /** The cells that it shows; without an answer a chart of one cell lies beside that cell. */
      async function shown(): Promise<SheetRange[]> {
        const [one, more] = ranges;
        if (more || one.firstRow !== one.lastRow || one.firstCol !== one.lastCol) return ranges;
        const around = await o.region?.(one.firstRow, one.firstCol).catch(() => null);
        return around ? [plain(around)] : ranges;
      }
      let chart: NewChart | null = null;
      // The cells are read as a part of the write: the file is not closed in between.
      const send = () =>
        o.writer.send(async (base) => {
          if (!chart) {
            const cells = await shown();
            chart = { ranges: cells, type, place: chartPlace(geo, view, { ...cells[cells.length - 1], lastCol: Math.max(...cells.map((r) => r.lastCol)) }) };
          }
          return o.transport.addChart(sheet, chart, base);
        });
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
            const again = await send();
            if (again) revision = again.revisionId;
            return !!again;
          },
        });
      }
      return true;
    },
  };
}
