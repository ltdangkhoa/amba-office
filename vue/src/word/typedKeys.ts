/**
 * Keys no paragraph has taken yet, as the text they typed (`typingClose`, `typingHeld`): what is offered
 * to be copied reads as it would on the page. Keys pressed at one place make one text, in their order,
 * with what Backspace took back; each other place is a line of its own.
 */
import type { DocxPageLayout } from "./types";
import type { Aim } from "./caretAim";
import { allTables, cellOfParagraph } from "./tableTarget";
import type { TypedOrigin } from "./typedWrite";
import { cpLength, deleteAt, type DeleteKind } from "./typingModel";

/** Where a key was pressed: the caret as the user put it (`aim`), and how often a caret key moved it since. */
export interface KeySpot {
  aim: Aim;
  moved: number;
}

/** The table cell a text was typed in, in the pages of `version`. */
export interface CellSpot {
  version: string;
  table: number;
  row: number;
  col: number;
  colSpan: number;
}

export function cellSpot(l: DocxPageLayout | null | undefined, paragraph: number): CellSpot | undefined {
  const at = l && cellOfParagraph(allTables(l), paragraph);
  return at ? { version: l.fileVersion, table: at.table, row: at.cell.row, col: at.cell.col, colSpan: at.cell.colSpan } : undefined;
}

export interface TypedKey {
  /** "\n" for an Enter, nothing for a deletion. */
  text: string;
  /** None: a text of its own. */
  at?: KeySpot;
  /** Backspace (−1) or Delete (1), and how much it takes. */
  takes?: { dir: 1 | -1; kind: DeleteKind };
  cell?: CellSpot;
  origin?: TypedOrigin;
  /** When it was pressed. */
  time?: number;
}

/** What was typed at one place. */
export interface TypedPlace {
  text: string;
  at?: KeySpot;
  cell?: CellSpot;
  origin?: TypedOrigin;
  /** `text` with its Enters at the ends; none when a deletion took something else than typed text, or may have. */
  typed?: string;
}

export const sameSpot = (a?: KeySpot, b?: KeySpot) => !!a && !!b && a.aim === b.aim && a.moved === b.moved;

/** `text` after `key` at its end; what stood in the file before it is not in it, so nothing of that goes. */
function after(text: string, key: TypedKey): string {
  if (!key.takes) return text + key.text;
  return deleteAt({ text, caret: cpLength(text) }, key.takes.dir, key.takes.kind)?.text ?? text;
}

/** Joins the character in front of it: the file has the rest of what the user sees as one. */
const JOINS_BEFORE = /^[\p{M}\p{EMod}\u200d]/u;

/** Whether the deletion `k`, which left `text` of `was`, may have taken something of the file. How far a word or a
 * line goes is told by all of its text, and the page has only what was typed. */
const takesMore = (k: TypedKey, was: string, text: string) => !!k.takes && (k.takes.kind !== "char" || text === was || (!text && JOINS_BEFORE.test(was)));

/** The texts of `keys`, one for each place, in the order typed; an Enter alone is no text. A place without a text is
 * there only for an Enter or a deletion of what the file has: it is owed, though not certain (`typed`). */
export function typedPlaces(keys: Iterable<TypedKey>): TypedPlace[] {
  const places: TypedPlace[] = [];
  for (const k of keys) {
    let place = places.find((p) => sameSpot(p.at, k.at));
    if (!place) places.push((place = { at: k.at, cell: k.cell, origin: k.origin, text: "", typed: "" }));
    const text = after(place.text, k);
    if (takesMore(k, place.text, text)) place.typed = undefined;
    else if (place.typed !== undefined) place.typed = text;
    place.text = text;
  }
  const all = places.map((p): TypedPlace => ({ ...p, text: p.text.replace(/^\n+|\n+$/g, "") }));
  // An Enter alone; and what was typed over a selection and taken back leaves the selection taken out. Without an
  // `origin` nobody can tell whether there was one: over two paragraphs it has none.
  for (const p of all) if (!p.text && (p.typed || !p.origin || p.origin.to > p.origin.from)) p.typed = undefined;
  return all.filter((p) => p.text || p.typed === undefined);
}

/** `places` as one text: tabs between the cells of a row, so that it is pasted into as many cells, else a line each. */
export function joinPlaces(all: TypedPlace[]): string {
  const places = all.filter((p) => p.text);
  const between = (a?: CellSpot, b?: CellSpot) => (a && b && a.version === b.version && a.table === b.table && a.row === b.row && b.col > a.col ? "\t".repeat(b.col - a.col) : "\n");
  return places.map((p, i) => (i ? between(places[i - 1].cell, p.cell) : "") + p.text).join("");
}

export const typedText = (keys: Iterable<TypedKey>): string => joinPlaces(typedPlaces(keys));
