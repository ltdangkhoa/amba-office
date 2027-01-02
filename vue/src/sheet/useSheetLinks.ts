/**
 * Following links on the sheet:
 *
 * - **Links of drawings**: a shape or picture with a link shows the hand cursor and its tooltip; a
 *   plain click follows it. A place in the file jumps to that sheet and cell; a web address is
 *   handed to the host (`openUrl`), which decides whether and where it opens. ⌘-click (Ctrl-click
 *   off the Mac) selects the object instead, so it can be moved or deleted.
 * - **Places in the file** (`jumpTo`, also for links of cells): a hidden sheet is not unhidden, and
 *   one that is gone cannot be shown; a short notice says so.
 *
 * Hit testing is amba-office-render's (`DrawingEdit.linkAt`, `drawingLinkAt`); the sheet list is the
 * tab bar's (`useSheetTabs`).
 */
import { getCurrentInstance, onBeforeUnmount, watch, type Ref } from "vue";
import { lettersToCol, type CellRect, type GridChart, type SheetDrawingLink } from "amba-office-render";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";

type Hit = { drawing: GridChart; link: SheetDrawingLink } | null;

/** The sheet (null: the drawing's own) and 0-based first cell of a drawing link's place. */
export function drawingLinkPlace(link: SheetDrawingLink): { sheet: string | null; row: number; col: number } | null {
  const m = link.place ? /^([A-Za-z]{1,3})(\d+)/.exec(link.place.cell) : null;
  if (!link.place || !m) return null;
  return { sheet: link.place.sheet || null, row: Number(m[2]) - 1, col: lettersToCol(m[1].toUpperCase()) };
}

export interface SheetLinksOptions {
  scroller: Ref<HTMLElement | null>;
  /** Every sheet of the file with its state (`visible`, `hidden`, `veryHidden`). */
  tabs: () => readonly { name: string; state?: string }[];
  activeSheetIndex: Ref<number>;
  /** Resolves once the active sheet's layout is loaded. */
  ready: () => Promise<void>;
  select: (row: number, col: number) => void;
  /** Selects a whole range, for a place of several cells. */
  selectRect?: (cells: CellRect) => void;
  reveal: (row: number, col: number) => void;
  /** Opens a web address. The address comes from the file: the host checks it. */
  openUrl: (url: string) => void | Promise<void>;
  pointAt: (e: { clientX: number; clientY: number }) => { x: number; y: number };
  /** The linked object a plain click at view point (x, y) follows (not the selected one). */
  linkAt: (x: number, y: number) => Hit;
  /** The linked object at (x, y), selected or not (a ⌘-click selects it). */
  linkedAt: (x: number, y: number) => Hit;
  /** Selects the object at (x, y) and may start its drag. */
  pick: (x: number, y: number) => boolean;
  /** Links are followed now (no cell editor open). */
  enabled: () => boolean;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  warn: (text: string) => void;
}

export function useSheetLinks(o: SheetLinksOptions) {
  /** A place in the file: the sheet (null: this one) and the cell, or all of `cells`. */
  async function jumpTo(sheet: string | null, row: number, col: number, cells?: CellRect) {
    if (sheet !== null) {
      const tabs = o.tabs();
      const i = tabs.findIndex((s) => s.name.toLowerCase() === sheet.toLowerCase());
      if (i < 0) return o.warn(o.text("canvas_link_sheet_missing", { sheet }));
      if (tabs[i].state && tabs[i].state !== "visible") return o.warn(o.text("canvas_link_sheet_hidden", { sheet: tabs[i].name }));
      if (i !== o.activeSheetIndex.value) {
        o.activeSheetIndex.value = i;
        await o.ready();
      }
    }
    if (cells && o.selectRect) o.selectRect(cells);
    else o.select(row, col);
    o.reveal(row, col);
  }

  async function follow(link: SheetDrawingLink) {
    if (link.url) {
      try {
        await o.openUrl(link.url);
      } catch {
        o.warn(o.text("canvas_link_open_failed"));
      }
      return;
    }
    const to = drawingLinkPlace(link);
    if (to) await jumpTo(to.sheet, to.row, to.col);
    else o.warn(o.text("canvas_link_open_failed"));
  }

  /**
   * A left press on the cells at view point (x, y): a plain press on a linked object follows its
   * link; with ⌘/Ctrl (`select`) it selects that object. True when the press was taken.
   */
  function press(x: number, y: number, select: boolean): boolean {
    if (!o.enabled()) return false;
    if (select) return !!o.linkedAt(x, y) && o.pick(x, y);
    const hit = o.linkAt(x, y);
    if (!hit) return false;
    void follow(hit.link);
    return true;
  }

  /** Hand cursor and tooltip over a linked object (after the resize hover, which resets the cursor). */
  let titled = false;
  function onHover(e: MouseEvent) {
    const el = o.scroller.value;
    if (!el || e.buttons) return;
    const add = e.metaKey || e.ctrlKey;
    const p = o.enabled() && !add ? o.pointAt(e) : null;
    const hit = p ? o.linkAt(p.x, p.y) : null;
    if (hit) {
      if (!el.style.cursor) el.style.cursor = "pointer";
      el.title = hit.link.tooltip ?? hit.link.url ?? hit.link.location ?? "";
      titled = true;
    } else if (titled) {
      if (el.style.cursor === "pointer") el.style.cursor = "";
      el.removeAttribute("title");
      titled = false;
    }
  }

  let attached: HTMLElement | null = null;
  function attach(el: HTMLElement | null) {
    attached?.removeEventListener("mousemove", onHover);
    attached = el;
    el?.addEventListener("mousemove", onHover, { passive: true });
  }
  watch(o.scroller, attach, { immediate: true });
  if (getCurrentInstance()) onBeforeUnmount(() => attach(null));

  return { jumpTo, follow, press };
}

export type SheetLinks = ReturnType<typeof useSheetLinks>;
