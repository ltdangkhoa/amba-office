/**
 * Part of amba-office-render (the source of this module).
 *
 * Where the cell editor sits while typing, as in Excel: it covers the cell (or its
 * merge) exactly and widens over the next columns as the text grows (to the right, to the left
 * for right-aligned cells, both ways for centred ones) up to the visible edge of the grid; a
 * cell with wrap text on keeps its own width. Past that width the text wraps and the editor
 * grows downward to the bottom of the view, then scrolls inside.
 *
 * The textarea can measure itself (`EditorDom`): its own one-line width decides when
 * the cap is reached, and its own wrapped `scrollHeight` gives the height, so the result never
 * hangs on a prediction of how the webview (WebKit) lays out the text. The `Measurer` is the
 * fallback when the DOM lays out nothing (tests) and a floor for the width.
 */
import type { Box } from "../grid/geometry.js";
import { CELL_PAD, LINE_HEIGHT, wrapLines, type Measurer } from "../grid/textLayout.js";

export interface EditorRectInput {
  /** The cell's (or merge's) box in view coordinates. */
  box: Box;
  text: string;
  font: string;
  /** Font size in CSS px (the line height follows it). */
  fontPx: number;
  align: "left" | "right" | "center";
  /** The cell's wrap text: the editor keeps the cell's width and wraps inside it. */
  wrapText?: boolean;
  measure: Measurer;
  /** The editor's own layout; values of 0 mean "unknown" (the measurer decides). */
  dom?: EditorDom;
  /** Visible cell area: from `minLeft` (after the row headers) to `maxRight`, down to `maxBottom`. */
  minLeft: number;
  maxRight: number;
  maxBottom: number;
}

/** Measures the textarea with the text it holds (CSS px, padding included). */
export interface EditorDom {
  /** Width the text needs on one line (`white-space: pre`). */
  naturalWidth(): number;
  /** Height of the text wrapped (`white-space: pre-wrap`) in an editor `width` wide. */
  wrappedHeight(width: number): number;
}

export interface EditorRect {
  left: number;
  top: number;
  width: number;
  height: number;
  /** The text no longer fits on one line: the editor wraps (`white-space: pre-wrap`). */
  wrapped: boolean;
  /** The wrapped text is taller than the room below the cell: the editor scrolls inside. */
  scrolls: boolean;
}

/** Room for the caret after the last character. */
const CARET = 2;
/** The editor's top padding plus slack under the last line, CSS px. */
const V_PAD = 2;

/** Pixels of text one line holds in an editor `width` wide. */
export function editorTextWidth(width: number): number {
  return Math.max(1, width - 2 * CELL_PAD - CARET);
}

export function editorRect(o: EditorRectInput): EditorRect {
  const { box } = o;
  const lines = o.text.split(/\r?\n/);
  const widest = Math.max(0, ...lines.map((l) => o.measure.width(o.font, l)));
  const domWidth = o.dom?.naturalWidth() ?? 0;
  // The larger of the two: a measurer that runs short can never keep the editor from wrapping.
  const need = Math.max(Math.ceil(widest + 2 * CELL_PAD + CARET), domWidth > 0 ? Math.ceil(domWidth + CARET) : 0);
  const right = box.left + box.width;
  // Widest the editor may get in its growth direction(s), never narrower than the cell.
  const room = o.wrapText ? box.width : o.align === "right" ? right - o.minLeft : o.align === "center" ? o.maxRight - o.minLeft : o.maxRight - box.left;
  const max = Math.max(box.width, room);
  const width = Math.max(box.width, Math.min(need, max));
  let left = box.left;
  if (o.align === "right") left = right - width;
  else if (o.align === "center") {
    left = box.left - (width - box.width) / 2;
    left = Math.max(o.minLeft, Math.min(left, o.maxRight - width));
    left = Math.min(left, box.left);
  }
  const wrapped = need > max || lines.length > 1;
  if (!wrapped) return { left, top: box.top, width, height: box.height, wrapped, scrolls: false };
  const domHeight = o.dom?.wrappedHeight(width) ?? 0;
  const lineH = Math.ceil(o.fontPx * LINE_HEIGHT);
  const textH = domHeight > 0 ? Math.ceil(domHeight) + V_PAD - 1 : wrapLines(o.measure, o.font, o.text, editorTextWidth(width)).length * lineH + V_PAD;
  const tallest = Math.max(box.height, o.maxBottom - box.top);
  const height = Math.max(box.height, Math.min(textH, tallest));
  return { left, top: box.top, width, height, wrapped, scrolls: textH > height };
}
