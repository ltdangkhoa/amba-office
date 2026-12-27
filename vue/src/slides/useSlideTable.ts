/**
 * Table rows and columns on a slide: a right-click on a table cell offers "Table" with
 * insert row above / below, insert column left / right, delete row and delete column, as
 * PowerPoint's table menu does. The cell is the one under the pointer ([`tableCellAt`], from
 * the table's grid read when an item runs). Each edit is one undo step
 * (`useSlideEdits.runObject`); a `.ppt` refuses them (save a `.pptx` copy).
 */
import type { SlideTextKey } from "./slideMessages";
import type { DocumentMenuItem } from "../document/host";
import type { PptxSlideLayout, SlideShapeInfo, SlideTableAction } from "./types";
import type { SlidePort } from "./port";
import { tableCellAt } from "./slideTable";
import type { useSlideEdits } from "./useSlideEdits";

export interface SlideTableOptions {
  edits: ReturnType<typeof useSlideEdits>;
  port: Pick<SlidePort, "host">;
  layout: () => PptxSlideLayout | null;
  /** 0-based current slide. */
  current: () => number;
  t: (key: SlideTextKey, params?: Record<string, string | number>) => string;
}

/** The edits of rows and columns. */
export const ACTIONS: { id: SlideTableAction; key: SlideTextKey; icon: string }[] = [
  { id: "row_above", key: "slides_table_row_above", icon: "mdi:table-row-plus-before" },
  { id: "row_below", key: "slides_table_row_below", icon: "mdi:table-row-plus-after" },
  { id: "col_left", key: "slides_table_col_left", icon: "mdi:table-column-plus-before" },
  { id: "col_right", key: "slides_table_col_right", icon: "mdi:table-column-plus-after" },
  { id: "delete_row", key: "slides_table_delete_row", icon: "mdi:table-row-remove" },
  { id: "delete_col", key: "slides_table_delete_col", icon: "mdi:table-column-remove" },
];

export function useSlideTable(o: SlideTableOptions) {
  /** The 0-based cell of table `shape` under slide point `pt` on the current slide. */
  async function cellAt(shape: SlideShapeInfo, pt: { x: number; y: number }): Promise<[number, number] | null> {
    const host = o.port.host();
    const l = o.layout();
    if (!host || !l) return null;
    const slide = o.current();
    const grid = await host.tableGrid(slide + 1, Number(shape.id)).catch(() => null);
    if (!grid) return null;
    const lines = l.texts.filter((t) => t.slide === slide && (t.editShape ?? t.shape) === shape.id && t.cell);
    return tableCellAt(grid, shape.frame ?? shape.rect, lines, pt.x, pt.y);
  }

  /** Runs `action` on table `shapeId` at the 0-based cell; true when written. */
  function edit(shapeId: number, action: SlideTableAction, row: number, col: number): Promise<boolean> {
    if (!o.edits.canEdit.value) return Promise.resolve(false);
    if (o.edits.isPpt.value) {
      o.edits.notify("slides_ppt_insert_off", true);
      return Promise.resolve(false);
    }
    return o.edits.runObject((host, base, slide) => host.editTable(slide, shapeId, action, row, col, base), [o.current()]);
  }

  /** Where the cell of the last edit of table `shapeId` is after `action` there; null when nothing is left of the table. */
  async function cellAfter(shapeId: number, action: SlideTableAction, [row, col]: [number, number]): Promise<[number, number] | null> {
    if (action === "row_above") return [row + 1, col];
    if (action === "col_left") return [row, col + 1];
    if (!action.startsWith("delete")) return [row, col];
    const grid = await o.port.host()?.tableGrid(o.current() + 1, shapeId).catch(() => null);
    return grid?.rows.length && grid.cols.length ? [Math.min(row, grid.rows.length - 1), Math.min(col, grid.cols.length - 1)] : null;
  }

  async function editAt(shape: SlideShapeInfo, pt: { x: number; y: number }, action: SlideTableAction): Promise<boolean> {
    const cell = await cellAt(shape, pt);
    return cell ? edit(Number(shape.id), action, cell[0], cell[1]) : false;
  }

  /** The "Table" submenu of a right-click on a table (none for other shapes). */
  function menuItems(shape: SlideShapeInfo, pt: { x: number; y: number } | null): DocumentMenuItem[] {
    if (shape.element !== "table" || !pt || !o.edits.editable.value || !/^\d+$/.test(shape.id)) return [];
    const off = !o.edits.canEdit.value;
    return [
      {
        id: "shape-table",
        label: o.t("slides_menu_table"),
        icon: "mdi:table-edit",
        disabled: off,
        run: () => {},
        children: ACTIONS.map((a) => ({ id: `shape-table-${a.id.replace("_", "-")}`, label: o.t(a.key), icon: a.icon, disabled: off, run: () => void editAt(shape, pt, a.id) })),
      },
    ];
  }

  return { menuItems, edit, editAt, cellAt, cellAfter };
}
