/**
 * Part of amba-office-render (the source of this module).
 *
 * Where a paste lands in the canvas grid: the block anchored at the selection's
 * top-left cell, or tiled over a selection that is an exact multiple of it (Excel), and the
 * grid's own copy recognised so its formulas move and its formats come from the source cells.
 *
 * The last own copy is module-level state, so it is per JS realm: every grid in one page or
 * webview shares it (a copy in one grid pastes with its formulas into another).
 */
import type { CellRef } from "../grid/cellSource.js";
import type { CellRect } from "../grid/geometry.js";
import { inputOf } from "./cellInput.js";
import { NUMBERS_EN_US, NUMBERS_VI_VN, numbersOf, readTyped, type NumberLocale, type OfficeLocale } from "./numberLocale.js";
import { inputOfText, type PasteBlock, type PasteBlockCell } from "./clipboardParse.js";
import { COPY_ID } from "./gridClipboardHtml.js";
import { clipboardChanged, clipboardGeneration, clipboardLacksCopy, clipboardTextWanted, copyBeatsClipboard, gridCopyIsCurrent, markGridCopy } from "./gridClipboardOwner.js";
import type { SpreadsheetArea, SpreadsheetPasteCell } from "./pasteTypes.js";

/** Cells one paste may write (the command's cap). */
export const MAX_PASTE_CELLS = 200_000;
const MAX_ROW = 1_048_575;
const MAX_COL = 16_383;

/** The grid's last own copy (Ctrl+C or the menu), recognised by its text on paste. */
export interface GridCopy {
  text: string;
  projectId: string;
  filePath: string;
  sheet: string;
  /** Source rows copied (hidden rows are skipped, as in the text). */
  rows: number[];
  firstCol: number;
  /** `refs[i][j]`: the cell at `rows[i]`, `firstCol + j`. */
  refs: Array<Array<CellRef | null>>;
  /** "Copy values only": the copy carries values, not formulas or formats. */
  valuesOnly: boolean;
  /** The values of a copy whose cells are no block of the sheet (several ranges), in place of `refs`. */
  cells?: PasteBlockCell[][];
  /** The name its HTML carries (`GridHtmlInput.copy`, `newCopyId`): HTML with another name, or with none, is of another copy. */
  id?: string;
}

/** A name for a copy that no other one has, in any window. */
export const newCopyId = (): string => `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 12)}`;

let lastCopy: GridCopy | null = null;
/** A text copied out of a field or a bar of the page, with the signs of its numbers and `clipboardGeneration()` of then. */
let lastText: { text: string; numbers: NumberLocale; at: number } | null = null;
const norm = (t: string) => t.replace(/\r\n?/g, "\n").replace(/\n+$/, "");

export function rememberCopy(c: GridCopy | null) {
  lastCopy = c;
  lastText = null;
  if (c) markGridCopy();
  else clipboardChanged();
}

/**
 * A text of the page itself went on the clipboard (from the cell editor, the bar with the sum): a number
 * in it has the signs of the person, so a paste of the very same text guesses nothing.
 */
export function rememberText(text: string, locale: OfficeLocale) {
  rememberCopy(null);
  lastText = { text: norm(text), numbers: numbersOf(locale), at: clipboardGeneration() };
}

/** Whether `text` is one number with a decimal comma and another one with a decimal point. */
function twoNumbers(text: string): boolean {
  const [comma, point] = [readTyped(text, NUMBERS_VI_VN), readTyped(text, NUMBERS_EN_US)];
  return comma !== null && point !== null && comma !== point;
}

/**
 * The cell of a pasted number that is the page's own text (`rememberText`); null for any other text. A
 * table in the clipboard's `html` is of another program. Without one the same text may be too, once the
 * window was left or something else was copied: a text that can be two numbers is then not taken for ours.
 */
export function blockFromOwnText(text: string | null, html?: string | null): PasteBlock | null {
  if (!lastText || text === null || norm(text) !== lastText.text || /<table[\s>]/i.test(html ?? "")) return null;
  if (lastText.at !== clipboardGeneration() && twoNumbers(text)) return null;
  // A code such as `0912` is a text: it is pasted as any other one.
  const raw = inputOfText(text, "en") === text ? readTyped(text, lastText.numbers) : null;
  return raw === null ? null : { rows: 1, cols: 1, cells: [[{ value: text, raw }]], merges: [], styled: false };
}

/** The grid's last own copy, whatever the clipboard holds now (a cut remembers which copy it made). */
export function currentCopy(): GridCopy | null {
  return lastCopy;
}

/**
 * Whether the clipboard's `html` is that of `copy`, by the name it carries. Where it has none, the
 * clipboard may have dropped it: ours as long as nothing else can have been copied.
 */
function isHtmlOf(copy: GridCopy, html: string): boolean {
  const id = COPY_ID.exec(html)?.[1];
  return id === undefined ? gridCopyIsCurrent() : id === copy.id;
}

/** The grid's own copy when the clipboard still holds its text, and no `html` of another copy. */
export function recallCopy(text: string | null | undefined, html?: string | null): GridCopy | null {
  if (!lastCopy || text == null || norm(text) !== norm(lastCopy.text)) return null;
  // A copy without a name is known by its text alone.
  return !html || lastCopy.id === undefined || isHtmlOf(lastCopy, html) ? lastCopy : null;
}

/**
 * The grid's own copy when it is what a paste of `text`, the clipboard's, means: the clipboard has it,
 * or refused it and still holds what it held then. `html`: what the clipboard has beside the text.
 */
export function ownCopyFor(text: string | null, html?: string | null): GridCopy | null {
  const own = recallCopy(text, html);
  if (own || !lastCopy) return own;
  if (text && clipboardTextWanted()) clipboardLacksCopy(text);
  return copyBeatsClipboard(text, (a, b) => norm(a) === norm(b)) ? lastCopy : null;
}

/** Excel's `'Sheet'!A1` for a style source. */
function sheetCell(sheet: string, row: number, col: number): string {
  let letters = "";
  for (let n = col + 1; n > 0; n = Math.floor((n - 1) / 26)) letters = String.fromCharCode(65 + ((n - 1) % 26)) + letters;
  return `'${sheet.replace(/'/g, "''")}'!${letters}${row + 1}`;
}

/** A formula cell's value as typed text (Paste values): its cached result. */
function resultInput(ref: CellRef): string {
  const v = ref.cell.value;
  switch (v.kind) {
    case "number":
      return String(v.value);
    case "bool":
      return v.value ? "TRUE" : "FALSE";
    case "empty":
      return "";
    // An error stays one: `#N/A` typed is the value, not its text.
    case "error":
      return v.value;
    default:
      return `'${v.value}`;
  }
}

/** A cell of the grid's own copy as it is pasted: a number as the file has it, not as its text reads. */
function copiedCell(ref: CellRef, values: boolean): PasteBlockCell {
  const { formula, value: v } = ref.cell;
  if (formula && !values) return { value: inputOf(ref) };
  // Text stays text (`'`), whatever it reads like; a formula is pasted as its result for values.
  const value = formula || v.kind === "text" || v.kind === "error" ? resultInput(ref) : inputOf(ref);
  return v.kind === "number" ? { value, raw: v.value } : { value };
}

const PLAIN_NUMBER = /^-?\d*[.,]?\d*(?:e[+-]?\d+)?%?$/i;
/** A cell that is copied for its value alone: as `text` shows it, but a number as the file has it. */
export function shownCell(ref: CellRef | null, text: string): PasteBlockCell {
  const v = ref?.cell.value;
  if (!ref || !v || v.kind === "empty") return { value: "" };
  if (v.kind !== "number") return { value: resultInput(ref) };
  // A date in words is read by nobody; the editor's text of it is.
  const input = inputOf(ref);
  return { value: ref.cell.formula || PLAIN_NUMBER.test(input) ? text : input, raw: v.value };
}

/** What a paste writes for one source cell. */
export interface PasteSource {
  block: PasteBlock;
  /** Per block cell (r, c): the source cell `[row, col]` of the grid's own copy. */
  from?: (r: number, c: number) => [number, number];
  /** Per block cell: the source cell whose format it takes (same file only). */
  styleFrom?: (r: number, c: number) => string;
}

/** The grid's own copy as a paste source; formats from the source cells when in the same file. */
export function sourceFromCopy(copy: GridCopy, sameFile: boolean, valuesOnly: boolean): PasteSource {
  if (copy.cells) return { block: { rows: copy.cells.length, cols: Math.max(0, ...copy.cells.map((r) => r.length)), cells: copy.cells, merges: [], styled: false } };
  const values = valuesOnly || copy.valuesOnly;
  const cols = Math.max(0, ...copy.refs.map((r) => r.length));
  const cells = copy.refs.map((row) =>
    Array.from({ length: cols }, (_, c) => {
      const ref = row[c] ?? null;
      return ref ? copiedCell(ref, values) : { value: "" };
    }),
  );
  const block: PasteBlock = { rows: copy.refs.length, cols, cells, merges: [], styled: false };
  if (values) return { block };
  return {
    block,
    from: (r, c) => [copy.rows[r], copy.firstCol + c],
    ...(sameFile ? { styleFrom: (r: number, c: number) => sheetCell(copy.sheet, copy.rows[r], copy.firstCol + c) } : {}),
  };
}

export type PastePlan =
  | { kind: "ok"; cells: SpreadsheetPasteCell[]; merges: SpreadsheetArea[]; area: SpreadsheetArea }
  | { kind: "tooBig"; cells: number }
  | { kind: "outside" };

/**
 * The cells of pasting `src` into `sel`: tiled when `sel` is an exact multiple of the block
 * (and larger), else once at its top-left. Values only drops formats, merges and shifts.
 */
export function planPaste(src: PasteSource, sel: CellRect, valuesOnly: boolean): PastePlan {
  const { block } = src;
  const selRows = sel.lastRow - sel.firstRow + 1;
  const selCols = sel.lastCol - sel.firstCol + 1;
  const tile = selRows % block.rows === 0 && selCols % block.cols === 0 && (selRows > block.rows || selCols > block.cols);
  const tr = tile ? selRows / block.rows : 1;
  const tc = tile ? selCols / block.cols : 1;
  const total = tr * tc * block.rows * block.cols;
  if (total > MAX_PASTE_CELLS) return { kind: "tooBig", cells: total };
  const area = { firstRow: sel.firstRow, firstCol: sel.firstCol, lastRow: sel.firstRow + tr * block.rows - 1, lastCol: sel.firstCol + tc * block.cols - 1 };
  if (area.lastRow > MAX_ROW || area.lastCol > MAX_COL) return { kind: "outside" };
  const cells: SpreadsheetPasteCell[] = [];
  const merges: SpreadsheetArea[] = [];
  for (let i = 0; i < tr; i++) {
    for (let j = 0; j < tc; j++) {
      const r0 = sel.firstRow + i * block.rows;
      const c0 = sel.firstCol + j * block.cols;
      for (let r = 0; r < block.rows; r++) {
        for (let c = 0; c < block.cols; c++) {
          const b = block.cells[r][c];
          if (!b) continue;
          const cell: SpreadsheetPasteCell = { row: r0 + r, col: c0 + c, value: b.value, ...(b.raw === undefined ? {} : { raw: b.raw }) };
          if (!valuesOnly) {
            if (b.style) cell.style = b.style;
            const from = src.from?.(r, c);
            if (from && b.value.startsWith("=")) cell.from = from;
            const styleFrom = src.styleFrom?.(r, c);
            if (styleFrom) cell.styleFrom = styleFrom;
          }
          cells.push(cell);
        }
      }
      if (!valuesOnly) for (const m of block.merges) merges.push({ firstRow: r0 + m.firstRow, firstCol: c0 + m.firstCol, lastRow: r0 + m.lastRow, lastCol: c0 + m.lastCol });
    }
  }
  return { kind: "ok", cells, merges, area };
}
