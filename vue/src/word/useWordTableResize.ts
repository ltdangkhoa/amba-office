/**
 * Dragging a table's column border in the Word page view: the pointer over a border
 * gets the resize cursor, a press on it starts the drag, a guide line follows the pointer, and the
 * release writes the new width of the column on the left of the border (`setColumnWidth`, one
 * write and one undo step, run in the typing queue). Nothing is written while dragging.
 *
 * A press that is released where it began is a click like any other: the caret goes there and the old
 * selection with it. Where the press is on the text of a cell it is the text's: on a small page the text
 * begins within reach of the border.
 */
import { onBeforeUnmount, shallowRef } from "vue";
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import { tellParagraph } from "./caretAim";
import type { PageText } from "./pageText";
import { allTables, tableTarget } from "./tableTarget";
import type { useWordEditor } from "./useWordEditor";
import type { useWordTable } from "./useWordTable";
import { borderAt, columnWidthEdit, draggedWidth, onText, type ColumnBorder } from "./wordTableSize";

/** How close the pointer must be to a border to grab it, CSS px. */
const GRAB_PX = 4;
/** How far the pointer goes to a side before a press on a border drags it, CSS px. Up and down it moves nothing. */
const DRAG_PX = 3;
/** How close to its text a press is on the text, CSS px. */
const TEXT_PX = 1;

export interface WordTableResizeOptions {
  editor: ReturnType<typeof useWordEditor>;
  table: ReturnType<typeof useWordTable>;
  layout: () => DocxPageLayout | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  textOf: (page: number) => PageText | null;
  /** The painted page element (for pointer positions). */
  pageEl: (page: number) => HTMLElement | null;
  scale: () => number;
  /** Writes what was typed before the press moves things. */
  release: () => void;
  /** A press on a border that did not drag it: a click on the page. */
  click: (e: PointerEvent, page: number) => void;
}

export function useWordTableResize(o: WordTableResizeOptions) {
  /** The guide while a border is dragged: its page x and extent, page points. */
  const guide = shallowRef<{ page: number; x: number; y0: number; y1: number } | null>(null);
  let stopDrag: (() => void) | null = null;

  const usable = () => o.editor.editable.value && !o.editor.locked.value;

  function borderUnder(e: PointerEvent | MouseEvent, page: number): ColumnBorder | null {
    const el = o.pageEl(page);
    const tables = allTables(o.layout());
    if (!el || !tables?.length) return null;
    const r = el.getBoundingClientRect();
    const s = o.scale();
    const [x, y] = [(e.clientX - r.left) / s, (e.clientY - r.top) / s];
    return onText(o.textOf(page), x, y, TEXT_PX / s) ? null : borderAt(tables, o.fragmentsOf(page), page, x, y, GRAB_PX / s);
  }

  /** The pointer moved over page `page`: the resize cursor on a border. */
  function hover(e: PointerEvent, page: number) {
    if (stopDrag) return;
    const el = e.currentTarget as HTMLElement | null;
    if (el) el.style.cursor = usable() && borderUnder(e, page) ? "col-resize" : "";
  }

  /** A press on page `page`; true when it grabbed a column border (the caller then skips the click). */
  function pointerDown(e: PointerEvent, page: number): boolean {
    const el = o.pageEl(page);
    if (!el || e.button !== 0 || !usable()) return false;
    const b = borderUnder(e, page);
    if (!b) return false;
    const was = o.layout();
    o.release();
    e.preventDefault();
    const x0 = (e.clientX - el.getBoundingClientRect().left) / o.scale();
    const dxOf = (ev: PointerEvent) => (ev.clientX - el.getBoundingClientRect().left) / o.scale() - x0;
    let dragged = false;
    const onMove = (ev: PointerEvent) => {
      dragged ||= Math.abs(ev.clientX - e.clientX) >= DRAG_PX;
      if (!dragged) return;
      // The guide shows where the border lands after the width limits.
      guide.value = { page, x: b.x + (draggedWidth(b.twips, dxOf(ev)) - b.twips) / 20, y0: b.y0, y1: b.y1 };
    };
    const onUp = (ev: PointerEvent) => {
      onMove(ev);
      stop();
      if (!dragged) return o.click(e, page);
      const width = draggedWidth(b.twips, dxOf(ev));
      if (width !== b.twips) void write(b, width, was);
    };
    const stop = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", cancel);
      guide.value = null;
      stopDrag = null;
    };
    const cancel = () => stop();
    stopDrag = stop;
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp, { once: true });
    window.addEventListener("pointercancel", cancel, { once: true });
    return true;
  }

  /** Writes `width` twips for the column of `border` in the pages `was`. */
  function write(border: ColumnBorder, width: number, was: DocxPageLayout | null): Promise<boolean> {
    return o.table.write(() => {
      const paragraph = tellParagraph(o.editor, was, border.paragraph, o.layout());
      const target = paragraph === null ? null : tableTarget(allTables(o.layout()), paragraph);
      return target ? [target, columnWidthEdit({ table: target.table, col: border.col }, width)] : null;
    });
  }

  onBeforeUnmount(() => stopDrag?.());

  return { guide, hover, pointerDown };
}
