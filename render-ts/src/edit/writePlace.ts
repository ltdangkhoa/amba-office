import type { CellRect } from "../grid/geometry.js";

/**
 * Where a write goes when something happens between the command and the write: a question that is
 * open, a block being planned, a search that ends first. The command takes the sheet and the file's
 * state then; the write goes to that sheet whatever is shown by now, and is refused
 * (`canvas_edit_conflict`) when it is no longer the same file, or someone else changed it.
 */
export interface WritePlace {
  readonly sheet: string | undefined;
  /** `fileMark` when the command was chosen. */
  readonly mark: string | undefined;
  /** `cellsMoved` of the sheet, for a place that names cells (`cellsPlace`). */
  readonly moved?: number;
  /** The cells themselves, for a place that also lives on what they hold (a cut). */
  readonly cells?: CellRect;
}

export interface WritePlaceOptions {
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /**
   * What the file is now: another value once another file is shown or a writer other than this
   * session changed it (`EditHistory.outsideChanges`). Without it only the sheet is kept.
   */
  fileMark?: () => string;
  /** How often this session moved cells of `sheet`, or wrote into `cells`, so far (`EditHistory.cellsMoved`). */
  cellsMoved?: (sheet: string, cells?: CellRect) => number;
}

/** The place of a command chosen now. */
export const writePlace = (o: WritePlaceOptions): WritePlace => ({ sheet: o.sheetName(), mark: o.fileMark?.() });

/**
 * The place of something that keeps pointing at cells of the sheet shown: a cut, an open sort
 * dialog, an armed painter, a cell's note box. It is lost as well when this session moves the
 * sheet's cells; with `cells`, also when it writes other content into one of them.
 */
export const cellsPlace = (o: WritePlaceOptions, cells?: CellRect): WritePlace => ({
  ...writePlace(o),
  moved: o.cellsMoved?.(o.sheetName() ?? "", cells),
  ...(cells ? { cells } : {}),
});

/**
 * Whether this session moved the cells `at` points at (rows, columns or cells inserted, deleted,
 * sorted or cut) or changed what they hold when the place says so, by a step or by its undo.
 */
export const cellsLeft = (o: WritePlaceOptions, at: WritePlace): boolean => at.moved !== undefined && !!o.cellsMoved && o.cellsMoved(at.sheet ?? "", at.cells) !== at.moved;

/** Whether a write planned for `at` may still go there. */
export const placeHolds = (o: WritePlaceOptions, at: WritePlace): boolean => at.mark === o.fileMark?.() && !cellsLeft(o, at);

/** Why `at` is lost: the file is another one now, or this session moved the cells. */
export const placeLostKey = (o: WritePlaceOptions, at: WritePlace): PlaceLostKey => (at.mark === o.fileMark?.() ? "canvas_cells_moved" : "canvas_edit_conflict");
export type PlaceLostKey = "canvas_edit_conflict" | "canvas_cells_moved";
