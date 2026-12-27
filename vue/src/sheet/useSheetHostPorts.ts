/**
 * What the canvas grid reports to its host:
 *
 * - `emitPlace`: the settled selection as a `SheetPlace` (sheet set, except for a sheetless
 *   CSV/TSV file), 150 ms after the last change, never while a pointer drag is held; null only
 *   without a sheet layout.
 * - `emitMenu`: a right-click (Excel-like: outside the selection it selects the cell first; a
 *   header selects its whole row or column over the sheet's extent) or Shift+F10 / the
 *   ContextMenu key (at the active cell's bottom-left). It carries the place, the displayed
 *   values as capped TSV and the grid's own items (copy, copy values, find, and edit except for a
 *   CSV/TSV file). The host draws the menu and adds its own actions. While the in-cell editor is
 *   open the right-click belongs to the input (native menu) and nothing is emitted.
 */
import { onBeforeUnmount, watch, type Ref, type ShallowRef } from "vue";
import { gridCellText as cellText, type CellRect, type CellRef, type SheetGeometry, type ViewState } from "amba-office-render";
import { clipboardChanged, clipboardGeneration, clipboardLacksCopy, clipboardTextWanted, clipboardTookCopy, currentCopy, gridCopyIsCurrent, gridHtml, gridWrite, isWholeSheet, SHEET_COLS, SHEET_ROWS } from "amba-office-render";
import { multiCopyBlock, newCopyId, placeOf, rawValue, rectHas, selectionsTsv, shownCell, type OfficeLocale, type PasteBlockCell } from "amba-office-render";
import type { SheetMenuItem, SheetMenuRequest, SheetPlace, SheetTextParams } from "./sheetEditPorts";
import type { useSheetSelection } from "./useSheetSelection";
import { viewToClient } from "amba-office-render";

/** How long the selection must stay still before `emitPlace`. */
export const PLACE_SETTLE_MS = 150;
/** Copy refuses more cells than this (same as Ctrl+C). */
const COPY_MAX_CELLS = 100_000;
/** Longest wait for the clipboard: one that takes longer counts as refused. */
const CLIPBOARD_MS = 3000;

/**
 * Why nothing was copied, only for a paste here (`canvas_copy_here_only`) or not yet (`canvas_paste_copy_unfinished`): the clipboard
 * holds what it held. `canvas_cut_copied_only`: it has the cells, which are not to be moved.
 */
export type CopyRefusal = "canvas_multi_copy_refused" | "canvas_copy_too_big" | "canvas_copy_here_only" | "canvas_paste_copy_unfinished" | "canvas_cut_copied_only" | "office_kept_copy_failed";

/** What a copy puts on the clipboard. */
interface Block {
  text: string;
  cells: number;
  html?: () => string | null;
  /** What a paste in this grid takes in place of the text. */
  own?: { rows: number[]; firstCol: number; refs: Array<Array<CellRef | null>>; valuesOnly: boolean; cells?: PasteBlockCell[][]; id: string };
}

export function useSheetHostPorts(o: {
  geometry: ShallowRef<SheetGeometry | null>;
  view: Ref<ViewState>;
  sheetName: () => string | undefined;
  /** The file has no sheets (CSV/TSV): places carry only the range. */
  sheetless?: () => boolean;
  /** How a person reads the numbers that are copied; US English when absent. */
  locale?: () => OfficeLocale;
  /** Which file is shown: a copy still being made when another one is shown is not remembered as that one's. */
  fileKey?: () => string;
  sel: ReturnType<typeof useSheetSelection>;
  scroller: Ref<HTMLElement | null>;
  /** Whether the in-cell editor is open. */
  editing: () => boolean;
  cell: { loaded: (row: number, col: number) => boolean; at: (row: number, col: number) => CellRef | null; load: (row: number, col: number) => Promise<CellRef | null> };
  scrollTo: (left: number, top: number) => void;
  /** The grid zoom: view pixels times it are screen pixels. */
  zoom?: () => number;
  /** Item labels in the UI language. */
  labels: () => { copy: string; copyValues: string; find: string; edit: string; cut?: string };
  /** Regroups the items for a compact menu with submenus (`layout: "grouped"`); absent: a flat menu. */
  groupMenu?: (items: SheetMenuItem[]) => SheetMenuItem[];
  /** The grid's own actions behind the items. */
  actions: { copied: (cells: number) => void; /** Nothing was copied, or not all that was asked for. */ refused?: (why: CopyRefusal, params?: SheetTextParams) => void; /** Absent: the host has a find of its own. */ find?: (text: string) => void; edit: () => void; canEdit: () => boolean; hideEdit?: () => boolean };
  /** The copied block: a paste in this grid recognises its own copy. */
  copiedBlock?: (c: { text: string; sheet?: string; rows: number[]; firstCol: number; refs: Array<Array<CellRef | null>>; valuesOnly: boolean; cells?: PasteBlockCell[][] }) => void;
  /**
   * Cut (⌘X); absent: no Cut item. `begin` is called when it is pressed, and its answer, which shows
   * the cut source, once the copy is made. `end`: any copy ends the cut before it.
   */
  cut?: { can: () => boolean; begin: (r: CellRect) => () => void; end: () => void };
  /** More items after the grid's own (paste, insert/delete rows and columns). */
  extraItems?: () => SheetMenuItem[];
  /**
   * An object's own menu instead of the cell menu (a chart's tools): at view point
   * (x, y) for a right-click, `null` for the selected object (Shift+F10); null when none.
   */
  objectMenu?: (at: { x: number; y: number } | null) => SheetMenuItem[] | null;
  /** One text per place: a place with the last one's text is not reported again. */
  placeKey: (place: SheetPlace) => string;
  emitPlace: (place: SheetPlace | null) => void;
  emitMenu: (req: SheetMenuRequest) => void;
}) {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let held = false;
  let lastKey: string | undefined;

  function currentPlace(): SheetPlace | null {
    const sheet = o.sheetName();
    // Whole columns / rows / the sheet: the place names their used part, as the copy does.
    return o.geometry.value && sheet !== undefined ? placeOf(o.sheetless?.() ? null : sheet, o.sel.usedRanges.value) : null;
  }

  function emitPlaceNow() {
    if (timer) clearTimeout(timer);
    timer = null;
    const place = currentPlace();
    const key = place ? o.placeKey(place) : "";
    if (key === lastKey) return;
    lastKey = key;
    o.emitPlace(place);
  }

  /** The selection changed (or a pointer/key was released): emit once it settles. */
  function settle() {
    if (held) return;
    if (timer) clearTimeout(timer);
    timer = setTimeout(emitPlaceNow, PLACE_SETTLE_MS);
  }

  /** A drag holds the place until the button is released. */
  function hold(on: boolean) {
    held = on;
    if (on && timer) {
      clearTimeout(timer);
      timer = null;
    }
    if (!on) settle();
  }

  watch(() => [o.sel.ranges.value, o.sheetName(), o.geometry.value] as const, settle);
  onBeforeUnmount(() => timer && clearTimeout(timer));

  /**
   * The text on the clipboard, with an HTML table beside it when the WebView takes rich items (Word
   * and other sheets paste it formatted). Rejects when the clipboard refuses or does not answer in time.
   */
  async function writeClipboard(text: string, html?: () => string | null) {
    let late = false;
    const kept = currentCopy();
    const write = async () => {
      const rich = typeof ClipboardItem !== "undefined" && typeof navigator.clipboard.write === "function" ? html?.() : null;
      if (rich) {
        try {
          return await gridWrite(() => navigator.clipboard.write([new ClipboardItem({ "text/plain": new Blob([text], { type: "text/plain" }), "text/html": new Blob([rich], { type: "text/html" }) })]));
        } catch (err) {
          // Refused: plain text, unless the user was told that the clipboard did not get it.
          if (late) throw err;
        }
      }
      await gridWrite(() => navigator.clipboard.writeText(text));
    };
    const written = write().then(() => {
      if (currentCopy()?.text === text) clipboardTookCopy();
      // Another copy was made meanwhile, and this older text came after it.
      else if (currentCopy() !== kept) clipboardLacksCopy(text);
      else {
        // A text the grid keeps no copy of; a copy still being made is newer.
        const alone = before === clipboardGeneration();
        clipboardChanged();
        if (alone) before = clipboardGeneration();
      }
    });
    let timer: ReturnType<typeof setTimeout> | undefined;
    const limit = new Promise<never>((_, reject) => {
      timer = setTimeout(() => {
        late = true;
        reject(new Error("the clipboard did not answer"));
      }, CLIPBOARD_MS);
    });
    await Promise.race([written, limit]).finally(() => clearTimeout(timer));
  }

  // ─── Copies ───
  /** Counts the copies and cuts that were pressed: only the last one goes on. */
  let pressed = 0;
  /** The last one while it is being made: its text, or null when nothing was copied. */
  let making: Promise<string | null> | null = null;
  /** A paste waits for it. */
  let awaited = false;
  /** `clipboardGeneration()` when it was pressed, moved on by the sheet's own writes. */
  let before = 0;

  /** What a paste pressed now waits for. */
  function copying(): Promise<string | null> | null {
    // Something newer may have been copied since: the paste means that, or this copy, and nothing tells which.
    if (making && before !== clipboardGeneration()) return Promise.resolve(refuse("canvas_paste_copy_unfinished"));
    awaited = making !== null;
    return making;
  }

  type ReadCell = (row: number, col: number) => Promise<CellRef | null>;

  /** `read` gives the block, null for ranges that make none; `mark` shows the cut source. */
  function start(cells: number, read: (cell: ReadCell) => Promise<Block | null>, mark?: () => void): Promise<void> {
    const turn = ++pressed;
    before = clipboardGeneration();
    if (!mark) o.cut?.end();
    // Another copy takes its place: the paste that waited for it writes nothing.
    if (awaited) refuse("office_kept_copy_failed");
    awaited = false;
    const now = make(turn, cells, read, mark).then((text) => {
      if (turn !== pressed) return null;
      making = null;
      awaited = false;
      if (text === null) o.cut?.end();
      return text;
    });
    making = now;
    return now.then(() => {});
  }

  async function make(turn: number, cells: number, read: (cell: ReadCell) => Promise<Block | null>, mark?: () => void): Promise<string | null> {
    if (cells > COPY_MAX_CELLS) return refuse("canvas_copy_too_big", { count: cells, max: COPY_MAX_CELLS });
    const [sheet, file] = [o.sheetName(), o.fileKey?.()];
    try {
      const block = await read(async (row, col) => {
        // Read again when the file got another version meanwhile: a cell that is not there reads as an empty one.
        for (let tries = 0; tries < 5; tries++) {
          const ref = await o.cell.load(row, col);
          if (turn !== pressed || sheet !== o.sheetName() || file !== o.fileKey?.()) break;
          if (o.cell.loaded(row, col)) return ref;
        }
        throw new Error("the cells are not there any more");
      });
      if (!block) return refuse("canvas_multi_copy_refused");
      const own = turn === pressed && file === o.fileKey?.() ? block.own : undefined;
      const alone = before === clipboardGeneration();
      // A paste pressed before that change means this copy, a later one what is newer: nothing is to be moved then.
      const sure = alone || awaited;
      if (own) o.copiedBlock?.({ text: block.text, sheet, ...own });
      // Something newer may be on the clipboard since the key was pressed: only its text tells.
      if (!alone) clipboardChanged();
      // The host may not have kept it.
      const kept = sure && !!own && currentCopy()?.refs === own.refs;
      if (kept) clipboardLacksCopy();
      const written = writeClipboard(block.text, block.html);
      if (kept) void written.catch((err) => hereOnly(turn, err));
      else await written;
      if (turn !== pressed) return null;
      if (mark && !sure) {
        o.cut?.end();
        refuse("canvas_cut_copied_only");
        return block.text;
      }
      o.actions.copied(block.cells);
      if (own) mark?.();
      return block.text;
    } catch (err) {
      if (turn !== pressed) return null;
      console.error("Failed to copy cells:", err);
      return refuse("office_kept_copy_failed");
    }
  }

  /** The clipboard did not take a copy the grid has itself: a paste here takes that one, other programs get nothing. */
  async function hereOnly(turn: number, err: unknown) {
    console.error("The clipboard did not take the copied cells:", err);
    if (turn !== pressed) return;
    if (!gridCopyIsCurrent()) {
      // Something newer may be on the clipboard, so a paste here does not take the copy either.
      o.cut?.end();
      refuse("office_kept_copy_failed");
      return;
    }
    refuse("canvas_copy_here_only");
    // Only where no prompt can come up: WebKit has no such permission and would ask the user.
    const name = "clipboard-read" as PermissionName;
    const { state } = (await navigator.permissions?.query({ name }).catch(() => null)) ?? {};
    if (state !== "granted" || !clipboardTextWanted()) return;
    const copy = currentCopy();
    const text = await navigator.clipboard.readText().catch(() => null);
    if (copy === currentCopy() && clipboardTextWanted()) clipboardLacksCopy(text);
  }

  function refuse(why: CopyRefusal, params?: SheetTextParams): null {
    o.actions.refused?.(why, params);
    return null;
  }

  const cellsOf = (r: CellRect) => (r.lastRow - r.firstRow + 1) * (r.lastCol - r.firstCol + 1);
  const shown = (ref: CellRef | null, values: boolean) => (values ? rawValue(ref, o.locale?.()) : ref ? cellText(ref, false).replace(/[\t\r\n]+/g, " ") : "");

  /** Copies the selection. A copy that fails says so and leaves the clipboard as it was. */
  function copy(values: boolean): Promise<void> {
    if (o.sel.ranges.value.length > 1) return copyMulti(values);
    return copyRange(o.sel.usedRange.value, values);
  }

  /** `r` is the used part of whole columns, rows or the sheet. `mark`: a cut, which takes the hidden rows too, so the move loses nothing (Excel moves them). */
  function copyRange(r: CellRect, values: boolean, mark?: () => void): Promise<void> {
    const geo = o.geometry.value;
    const cells = cellsOf(r);
    return start(
      cells,
      async (cell) => {
        const rows: number[] = [];
        const refs: Array<Array<CellRef | null>> = [];
        const texts: string[][] = [];
        for (let row = r.firstRow; row <= r.lastRow; row++) {
          if (!mark && geo?.rows.hidden(row)) continue;
          const rowRefs: Array<CellRef | null> = [];
          for (let col = r.firstCol; col <= r.lastCol; col++) rowRefs.push(await cell(row, col));
          rows.push(row);
          refs.push(rowRefs);
          texts.push(rowRefs.map((ref) => shown(ref, values)));
        }
        const id = newCopyId();
        const html = () => (geo && rows.length ? gridHtml({ copy: id, rows, firstCol: r.firstCol, lastCol: r.lastCol, refs, texts, merges: geo.mergesIn(r.firstRow, r.lastRow, r.firstCol, r.lastCol), colPx: (c) => geo.cols.offset(c + 1) - geo.cols.offset(c) }) : null);
        return { text: texts.map((t) => t.join("\t")).join("\n"), cells, html, own: { rows, firstCol: r.firstCol, refs, valuesOnly: values, id } };
      },
      mark,
    );
  }

  /** Copy of a ⌘-click selection: one block when Excel allows it (same rows or same columns),
   * plain text only (a paste here takes the values, any other reads it as typed); else Excel's refusal. */
  function copyMulti(values: boolean): Promise<void> {
    const rs = o.sel.usedRanges.value;
    const geo = o.geometry.value;
    const cells = rs.reduce((n, r) => n + cellsOf(r), 0);
    return start(cells, async (cell) => {
      const block = multiCopyBlock(rs);
      if (!block) return null;
      const lines: string[] = [];
      const rows: number[] = [];
      const own: PasteBlockCell[][] = [];
      for (const row of block.rows) {
        if (geo?.rows.hidden(row)) continue;
        const parts: string[] = [];
        const kept: PasteBlockCell[] = [];
        for (const col of block.cols) {
          const ref = await cell(row, col);
          parts.push(shown(ref, values));
          kept.push(shownCell(ref, parts[parts.length - 1]));
        }
        lines.push(parts.join("\t"));
        rows.push(row);
        own.push(kept);
      }
      return { text: lines.join("\n"), cells, own: { rows, firstCol: block.cols[0], refs: [], valuesOnly: true, cells: own, id: newCopyId() } };
    });
  }

  /** ⌘X / Cut: copies the selection, and marks it as the cut source once that is done. */
  async function cutSelection() {
    if (!o.cut?.can()) return;
    if (o.sel.ranges.value.length > 1) return start(0, async () => null);
    const r = { ...o.sel.usedRange.value };
    await copyRange(r, false, o.cut.begin(r));
  }

  // ─── Items ───
  function items(): SheetMenuItem[] {
    const a = o.sel.active.value;
    const activeText = () => {
      const ref = o.cell.at(a.row, a.col);
      return ref ? cellText(ref, false) : "";
    };
    const l = o.labels();
    const { find } = o.actions;
    const items: SheetMenuItem[] = [
      ...(o.cut?.can() && l.cut ? [{ id: "cut", label: l.cut, icon: "mdi:content-cut", run: () => void cutSelection() }] : []),
      { id: "copy", label: l.copy, icon: "mdi:content-copy", run: () => void copy(false) },
      { id: "copy-values", label: l.copyValues, icon: "mdi:clipboard-text-outline", run: () => void copy(true) },
      ...(find ? [{ id: "find", label: l.find, icon: "mdi:magnify", run: () => find(activeText()) }] : []),
    ];
    // A file the grid never edits (CSV) shows no edit item; a busy or template workbook shows it disabled.
    if (!o.actions.hideEdit?.()) items.push({ id: "edit-cell", label: l.edit, icon: "mdi:pencil-outline", disabled: !o.actions.canEdit(), run: () => o.actions.edit() });
    items.push(...(o.extraItems?.() ?? []));
    return items;
  }

  /** Opens the cell menu, or `own` (an object's menu, always grouped) at client point (x, y). */
  function openMenu(x: number, y: number, own?: SheetMenuItem[]) {
    const geo = o.geometry.value;
    const place = currentPlace();
    if (!geo || !place) return;
    emitPlaceNow();
    if (own) return o.emitMenu({ x, y, place, items: own, layout: "grouped" });
    const { text, truncated } = selectionsTsv(geo, o.sel.ranges.value, o.cell);
    const { groupMenu } = o;
    o.emitMenu({ x, y, place, text, ...(truncated ? { textTruncated: true } : {}), items: groupMenu ? groupMenu(items()) : items(), ...(groupMenu ? { layout: "grouped" as const } : {}) });
  }

  // ─── Right-click ───
  /** Whether `r` (with its header extent) is whole rows / columns: to the sheet's end, not the used range. */
  function full(r: CellRect, axis: "rows" | "cols"): boolean {
    return axis === "rows" ? r.firstCol === 0 && r.lastCol >= SHEET_COLS - 1 : r.firstRow === 0 && r.lastRow >= SHEET_ROWS - 1;
  }

  /** `contextmenu` on the grid. `point` maps client to view coordinates. */
  function onContextMenu(e: MouseEvent, point: (e: MouseEvent) => { x: number; y: number }) {
    const geo = o.geometry.value;
    if (o.editing() || !geo) return;
    const { x, y } = point(e);
    const v = o.view.value;
    if (x > v.width || y > v.height) return; // scrollbars keep the native menu
    e.preventDefault();
    const hit = geo.hit(x, y, v);
    const r = o.sel.range.value;
    const lastRow = SHEET_ROWS - 1;
    const lastCol = SHEET_COLS - 1;
    const own = hit.area === "cell" ? o.objectMenu?.({ x, y }) : null;
    if (own) return openMenu(e.clientX, e.clientY, own);
    if (hit.area === "cell") {
      if (!o.sel.ranges.value.some((x) => rectHas(x, hit.row, hit.col))) o.sel.select(hit.row, hit.col, false, false);
    } else if (hit.area === "rowHeader") {
      if (!(full(r, "rows") && hit.row >= r.firstRow && hit.row <= r.lastRow)) o.sel.selectRect({ firstRow: hit.row, lastRow: hit.row, firstCol: 0, lastCol });
    } else if (hit.area === "colHeader") {
      if (!(full(r, "cols") && hit.col >= r.firstCol && hit.col <= r.lastCol)) o.sel.selectRect({ firstRow: 0, lastRow, firstCol: hit.col, lastCol: hit.col });
    } else if (!isWholeSheet(r)) {
      o.sel.selectSheet();
    }
    openMenu(e.clientX, e.clientY);
  }

  /** Shift+F10 or the ContextMenu key: the menu at the active cell's bottom-left. */
  function handleMenuKey(e: KeyboardEvent): boolean {
    if (!(e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey))) return false;
    const geo = o.geometry.value;
    const el = o.scroller.value;
    if (o.editing() || !geo || !el) return false;
    e.preventDefault();
    const a = o.sel.active.value;
    const to = geo.reveal(a.row, a.col, o.view.value);
    if (to.scrollLeft !== o.view.value.scrollLeft || to.scrollTop !== o.view.value.scrollTop) o.scrollTo(to.scrollLeft, to.scrollTop);
    const m = geo.mergeAt(a.row, a.col) ?? { firstRow: a.row, lastRow: a.row, firstCol: a.col, lastCol: a.col };
    const box = geo.boxes(m, { ...o.view.value, ...to })[0];
    const rect = el.getBoundingClientRect();
    const left = rect.left + el.clientLeft;
    const top = rect.top + el.clientTop;
    const at = viewToClient({ x: box ? box.left : geo.headerW, y: box ? box.top + box.height : geo.headerH }, { x: left, y: top }, o.zoom?.() ?? 1);
    openMenu(at.x, at.y, o.objectMenu?.(null) ?? undefined);
    return true;
  }

  /** Another file: report its place even when it reads the same as the last one. */
  function forget() {
    lastKey = undefined;
    settle();
  }

  return { settle, hold, forget, onContextMenu, handleMenuKey, copy, cutSelection, /** For a paste: the copy or cut that is still being made (its text, null when it failed), or null when there is none. */ copying, items, currentPlace };
}
