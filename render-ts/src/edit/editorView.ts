/**
 * The cell editor element's view, headless: the pure parts of the input a host lays over the
 * cell being edited.
 *
 * - **Box** (`editorCellOf`, `editorRectOf`): the active cell or its merge in view coordinates,
 *   unclipped, and the pane it shows in; `editorRect` grows it like Excel while typing.
 * - **Look** (`editorLookOf`): the cell's font, alignment, wrap and colours (`#000` text on
 *   `#fff` without a style).
 * - **Layout** (`editorLayoutOf`): the element's style as plain data. The editor sits on its
 *   cell, not on the cell's visible part, and moves with it; scrolled out of its pane it is
 *   clipped away (`hidden`) but stays mounted and focused, kept inside the view so the browser
 *   never scrolls the grid to show its caret. `clipped` says the cell is (partly) out of view:
 *   a key typed then scrolls the cell back first (`revealsEditorBeforeKey`).
 * - **Sizing** (`editorDom`): the textarea measures itself. Its one-line `scrollWidth` decides
 *   when the editor reaches the visible edge, and its wrapped `scrollHeight` gives the height,
 *   so the editor wraps in WebKit whatever its text metrics. The host applies the style this
 *   module gives for one forced layout and reads the value back. A measurer in the editor's
 *   font is the floor for the width (`editorMeasurer`; all there is where nothing is laid out).
 * - **Scroll lock** (`createEditorScrollLock`): a caret key the browser cannot use, and any key
 *   while an IME composes, falls through to scrolling the grid's scroller in WebKit. While the
 *   editor is open such a scroll is put back; the wheel and the scrollbars always scroll (they
 *   release the lock). A held key whose keyup is lost releases it after a while.
 *
 * Framework-free: the host keeps the element, focus, its watchers and the DOM measurements,
 * and passes the geometry, the view and the cell's style in.
 */
import type { Box, CellRect, ViewState } from "../grid/geometry.js";
import { fontFor, LINE_HEIGHT, MeasureCache, type Measurer } from "../grid/textLayout.js";
import { rgbaToCss } from "../grid/tileCodec.js";
import { CARET_KEYS } from "./editorCaret.js";
import { editorRect, type EditorDom, type EditorRect } from "./editorLayout.js";

/** After the last caret key is released, scrolls of the grid are still put back this long (ms). */
export const EDITOR_KEY_SCROLL_HOLD_MS = 300;
/** A held key keeps the lock this long past its last (repeat) keydown, should its keyup be lost (ms). */
export const EDITOR_KEY_DOWN_HOLD_MS = 1500;
/** Keys that never scroll an editor's cell back into view. */
export const EDITOR_MODIFIER_KEYS: ReadonlySet<string> = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock", "Escape", "Fn"]);
/** Entries the editor's text measurer keeps. */
export const EDITOR_MEASURE_LIMIT = 5_000;
/** The font size, CSS px, when a font names none. */
const DEFAULT_PX = "14.67";

/** The grid geometry the editor's box reads (the grid's `SheetGeometry` fits). */
export interface EditorViewGeometry {
  readonly rows: { offset(index: number): number };
  readonly cols: { offset(index: number): number };
  readonly headerW: number;
  readonly headerH: number;
  readonly frozenRows: number;
  readonly frozenCols: number;
  readonly frozenW: number;
  readonly frozenH: number;
  mergeAt(row: number, col: number): CellRect | null;
  colX(col: number, view: ViewState): number;
  rowY(row: number, view: ViewState): number;
}

/** The edited cell in view coordinates and the room it shows in. */
export interface EditorCell {
  /** The cell (or merge), unclipped. */
  box: Box;
  /** The top-left corner of the pane the cell shows in (after the headers, after the frozen part when it scrolls). */
  pane: { left: number; top: number };
  /** Visible cell area: from `minLeft` (after the row headers) to `maxRight`, down to `maxBottom`. */
  minLeft: number;
  maxRight: number;
  maxBottom: number;
}

/** The cell (or its merge) at `at` in view coordinates, unclipped, and the pane it shows in. */
export function editorCellOf(geo: EditorViewGeometry, view: ViewState, at: { row: number; col: number }): EditorCell {
  const m = geo.mergeAt(at.row, at.col) ?? { firstRow: at.row, lastRow: at.row, firstCol: at.col, lastCol: at.col };
  const box: Box = {
    left: geo.colX(m.firstCol, view),
    top: geo.rowY(m.firstRow, view),
    width: geo.cols.offset(m.lastCol + 1) - geo.cols.offset(m.firstCol),
    height: geo.rows.offset(m.lastRow + 1) - geo.rows.offset(m.firstRow),
  };
  const pane = {
    left: geo.headerW + (m.firstCol < geo.frozenCols ? 0 : geo.frozenW),
    top: geo.headerH + (m.firstRow < geo.frozenRows ? 0 : geo.frozenH),
  };
  return { box, pane, minLeft: geo.headerW, maxRight: view.width, maxBottom: view.height };
}

/** The parts of a cell's style the editor reads (a tile style fits). */
export interface EditorCellStyle {
  fontName: string;
  fontSize: number;
  bold: boolean;
  italic: boolean;
  hAlign: string;
  wrap: boolean;
  fontColor: number | null;
  fill: number | null;
}

/** Font, colours and alignment of the cell being edited. */
export interface EditorLook {
  align: "left" | "right" | "center";
  /** CSS font. */
  font: string;
  /** Font size, CSS px. */
  px: number;
  wrapText: boolean;
  /** CSS colours of the text and the background. */
  color: string;
  fill: string;
}

/** The editor's look for a cell's style (none: Calibri 11, black on white, left). */
export function editorLookOf(style: EditorCellStyle | null | undefined): EditorLook {
  const align: EditorLook["align"] = style?.hAlign === "center" || style?.hAlign === "right" ? style.hAlign : "left";
  const font = style ? fontFor(style) : fontFor({ fontName: "Calibri", fontSize: 11, bold: false, italic: false });
  const px = parseFloat(/([\d.]+)px/.exec(font)?.[1] ?? DEFAULT_PX);
  return {
    align,
    font,
    px,
    wrapText: !!style?.wrap,
    color: style?.fontColor != null ? rgbaToCss(style.fontColor) : "#000",
    fill: style?.fill != null ? rgbaToCss(style.fill) : "#fff",
  };
}

/** The editor's line height for a font size, CSS px. */
export function editorLineHeight(px: number): number {
  return Math.ceil(px * LINE_HEIGHT);
}

/** Where the editor sits for `text`: `editorRect` over the cell, with the textarea's own measurements when given. */
export function editorRectOf(cell: EditorCell, look: EditorLook, text: string, measure: Measurer, dom?: EditorDom): EditorRect {
  return editorRect({
    box: cell.box,
    text,
    font: look.font,
    fontPx: look.px,
    align: look.align,
    wrapText: look.wrapText,
    measure,
    dom,
    minLeft: cell.minLeft,
    maxRight: cell.maxRight,
    maxBottom: cell.maxBottom,
  });
}

/** The editor element's style as plain data (CSS property names, CSS values). */
export interface EditorStyle {
  left: string;
  top: string;
  width: string;
  height: string;
  font: string;
  lineHeight: string;
  textAlign: "left" | "right" | "center";
  color: string;
  background: string;
  whiteSpace: "pre-wrap" | "pre";
  overflowWrap: "anywhere" | "normal";
  overflowY: "auto" | "hidden";
  clipPath: string;
  pointerEvents: "none" | undefined;
}

/** The editor's place and style. */
export interface EditorLayout {
  rect: EditorRect;
  style: EditorStyle;
  /** Scrolled out of its pane: clipped away, still mounted (and focused). */
  hidden: boolean;
  /** The cell is (partly) out of view: a typed key brings it back first. */
  clipped: boolean;
}

/** The editor's style for `rect` over `cell`, clipped to the pane the cell shows in. */
export function editorLayoutOf(cell: EditorCell, look: EditorLook, rect: EditorRect): EditorLayout {
  // Clipped to the pane the cell shows in; scrolled out of it, clipped away but mounted.
  const clipLeft = Math.max(0, cell.pane.left - rect.left);
  const clipTop = Math.max(0, cell.pane.top - rect.top);
  const hidden = clipLeft >= rect.width || clipTop >= rect.height || rect.left >= cell.maxRight || rect.top >= cell.maxBottom;
  const style: EditorStyle = {
    left: `${rect.left}px`,
    top: `${rect.top}px`,
    width: `${rect.width}px`,
    height: `${rect.height}px`,
    font: look.font,
    lineHeight: `${editorLineHeight(look.px)}px`,
    textAlign: look.align,
    color: look.color,
    background: look.fill,
    whiteSpace: rect.wrapped ? "pre-wrap" : "pre",
    overflowWrap: rect.wrapped ? "anywhere" : "normal",
    overflowY: rect.scrolls ? "auto" : "hidden",
    clipPath: hidden ? "inset(50%)" : clipLeft || clipTop ? `inset(${clipTop}px 0 0 ${clipLeft}px)` : "none",
    pointerEvents: hidden ? "none" : undefined,
  };
  if (hidden) {
    // Kept inside the view so WebKit never scrolls the grid to show its caret.
    style.left = `${Math.min(Math.max(rect.left, cell.pane.left), Math.max(cell.pane.left, cell.maxRight - rect.width))}px`;
    style.top = `${Math.min(Math.max(rect.top, cell.pane.top), Math.max(cell.pane.top, cell.maxBottom - rect.height))}px`;
  }
  const b = cell.box;
  const clipped = hidden || b.left < cell.pane.left || b.top < cell.pane.top || b.left + b.width > cell.maxRight || b.top + b.height > cell.maxBottom;
  return { rect, style, hidden, clipped };
}

/** The style of the editor's element while no cell is edited. */
export interface EditorStandbyStyle {
  left: string;
  top: string;
  width: string;
  height: string;
  lineHeight: string;
  fontSize: string;
  opacity: "0";
  pointerEvents: "none";
}

/** The tallest line of the waiting field, in px. */
const STANDBY_LINE = 20;

/**
 * The place of the empty, unseen field that waits for text while no cell is edited: on the
 * active cell, where an input method then opens its window, and always wholly inside the cell's
 * pane, so the browser never scrolls the grid to show its caret. Without a cell: the corner.
 * Its one line is never taller than the field, so the field cannot scroll inside itself either:
 * a page that closes its menus on scrolling would take that for its own.
 */
export function editorStandbyStyle(cell: EditorCell | null): EditorStandbyStyle {
  const unseen = (height: number) => {
    const line = Math.min(height, STANDBY_LINE);
    // A font this small stays inside its line, whatever the font is.
    return { height: `${height}px`, lineHeight: `${line}px`, fontSize: `${line * 0.6}px`, opacity: "0", pointerEvents: "none" } as const;
  };
  if (!cell) return { left: "0px", top: "0px", width: "1px", ...unseen(1) };
  const { box, pane } = cell;
  const width = Math.max(1, Math.min(box.width, cell.maxRight - pane.left));
  const height = Math.max(1, Math.min(box.height, cell.maxBottom - pane.top));
  const left = Math.max(pane.left, Math.min(box.left, cell.maxRight - width));
  const top = Math.max(pane.top, Math.min(box.top, cell.maxBottom - height));
  return { left: `${left}px`, top: `${top}px`, width: `${width}px`, ...unseen(height) };
}

/** The style the textarea gets for one measurement (CSS property names, CSS values). */
export interface EditorMeasureStyle {
  overflow: string;
  minWidth: string;
  maxWidth: string;
  minHeight: string;
  maxHeight: string;
  width: string;
  height: string;
  whiteSpace: string;
  overflowWrap: string;
}

/** Which of the textarea's sizes a measurement reads. */
export type EditorMeasureRead = "scrollWidth" | "scrollHeight";

/** What both measurements set: no scrollbars, no size limits. */
const MEASURE_COMMON = { overflow: "hidden", minWidth: "0px", maxWidth: "none", minHeight: "0px", maxHeight: "none" } as const;

/** The one-line measurement: 1 px wide at the cell's height, no wrapping; read `scrollWidth`. */
export function editorNaturalStyle(boxHeight: number): EditorMeasureStyle {
  return { ...MEASURE_COMMON, width: "1px", height: `${boxHeight}px`, whiteSpace: "pre", overflowWrap: "normal" };
}

/** The wrapped measurement: `width` wide, 0 high, wrapping anywhere; read `scrollHeight`. */
export function editorWrappedStyle(width: number): EditorMeasureStyle {
  return { ...MEASURE_COMMON, width: `${width}px`, height: "0px", whiteSpace: "pre-wrap", overflowWrap: "anywhere" };
}

/**
 * The textarea's own measurements (`EditorDom`) for a cell `boxHeight` high. `measure` applies
 * the style for one forced layout, reads the size and puts the element's style back (0: unknown).
 */
export function editorDom(boxHeight: number, measure: (style: EditorMeasureStyle, read: EditorMeasureRead) => number): EditorDom {
  return {
    naturalWidth: () => measure(editorNaturalStyle(boxHeight), "scrollWidth"),
    wrappedHeight: (width) => measure(editorWrappedStyle(width), "scrollHeight"),
  };
}

/** A text metrics source in the editor's font (a canvas context, or a hidden span). */
export interface EditorTextMetrics {
  font: string;
  measureText(text: string): { width: number };
}

/** The editor's width floor: a cache over `ctx`; without one, 7 px a character. */
export function editorMeasurer(ctx: EditorTextMetrics | null): Measurer {
  return ctx ? new MeasureCache(ctx, EDITOR_MEASURE_LIMIT) : { width: (_font: string, text: string) => text.length * 7 };
}

/** The parts of a key event the editor view reads (a DOM `KeyboardEvent` fits). */
export interface EditorViewKey {
  key: string;
  isComposing: boolean;
  keyCode: number;
}

/** A key typed into an editor whose cell is (partly) out of view scrolls the cell back first; modifiers do not. */
export function revealsEditorBeforeKey(key: string, clipped: boolean): boolean {
  return clipped && !EDITOR_MODIFIER_KEYS.has(key);
}

/** A caret key, or any key while an IME composes: the grid's scroller must not move for it. */
export function holdsEditorScroll(e: EditorViewKey): boolean {
  return CARET_KEYS.has(e.key) || e.isComposing || e.keyCode === 229;
}

/** A scroll position, CSS px. */
export interface ScrollPosition {
  left: number;
  top: number;
}

/** The position a caret key must not change, and until when (ms on the lock's clock; Infinity while the key is down). */
export interface EditorScrollHold extends ScrollPosition {
  until: number;
}

export interface EditorScrollLock {
  /** The position held, or null. */
  held(): Readonly<EditorScrollHold> | null;
  /** The cell was scrolled back into view: a hold moves to the new position. */
  moved(at: ScrollPosition): void;
  /** A key went down in the editor at the scroller's position `at`: a caret or IME key holds it. */
  keyDown(e: EditorViewKey, at: ScrollPosition): void;
  /** The editor handled the key: a hold lasts `EDITOR_KEY_DOWN_HOLD_MS` past it, should its keyup be lost. */
  keyHandled(): void;
  /** A key came up: the hold ends `EDITOR_KEY_SCROLL_HOLD_MS` from now at the latest. */
  keyUp(): void;
  /** The wheel or a scrollbar (the owner scrolls), or the editor opened or closed: nothing is held. */
  release(): void;
  /** The scroller scrolled: the position to put back, or null (the hold ends when the editor is closed or it ran out). */
  scrolled(editing: boolean): ScrollPosition | null;
}

const clock = () => (typeof performance !== "undefined" ? performance.now() : Date.now());

/** The scroll lock of an open editor. `now` (ms) defaults to `performance.now()`, read on every call. */
export function createEditorScrollLock(options: { now?: () => number } = {}): EditorScrollLock {
  const now = options.now ?? clock;
  let hold: EditorScrollHold | null = null;
  return {
    held: () => hold,
    moved(at) {
      if (hold) hold = { ...hold, left: at.left, top: at.top };
    },
    keyDown(e, at) {
      if (holdsEditorScroll(e)) hold = { left: at.left, top: at.top, until: Infinity };
    },
    keyHandled() {
      if (hold && hold.until === Infinity) hold.until = now() + EDITOR_KEY_DOWN_HOLD_MS;
    },
    keyUp() {
      if (hold) hold.until = Math.min(hold.until, now() + EDITOR_KEY_SCROLL_HOLD_MS);
    },
    release() {
      hold = null;
    },
    scrolled(editing) {
      if (!hold) return null;
      if (!editing || now() > hold.until) {
        hold = null;
        return null;
      }
      return { left: hold.left, top: hold.top };
    },
  };
}

/** A secondary press (the right button, or Ctrl+click on a Mac): the browser may select the word under it first. */
export function isSecondaryPress(e: { button: number; ctrlKey: boolean }): boolean {
  return e.button === 2 || (e.button === 0 && e.ctrlKey);
}
