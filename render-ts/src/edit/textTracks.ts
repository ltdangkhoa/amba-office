/**
 * Keeps each typed text on its cell while the sheet is read again under it: the open cell's, those
 * on their way to the file, and those that wait. Only versions of another writer are compared, and
 * moves of rows and columns by this session. A normal commit asks nothing here but numbers.
 */
import type { CellSource } from "../grid/cellSource.js";
import { cellPlace, type CellPlace } from "./cellPlace.js";
import { inputOf } from "./cellInput.js";
import type { EditHistory } from "./editHistory.js";
import { closeFormula } from "./formulaRefs.js";

/** What happened to a text's cell since it was typed. */
export interface TextTrack {
  /** `EditHistory.outsideChanges`, and `cellsMoved` of its sheet and in all, up to which it is known. */
  outside: number;
  moved: number;
  since: number;
  /** What another writer put into the cell, as an editor shows it. */
  theirs?: string;
  /** What was written there before that. */
  was?: string;
  /** `was` came with a version of this session, so a step of its own may have replaced it. */
  maybe?: boolean;
  /** `EditHistory.cellsMoved` for the cell alone, up to which `was` is known. */
  steps: number;
  /** Begun on cells that may be of another version than the rows they stood in: no reading finds its place. */
  adrift?: boolean;
  /** Another writer moved the cell; the text went with it. */
  shifted?: boolean;
  /** Nobody knows where the cell is now. */
  lost?: boolean;
  /** What the user saw in the cell when it was opened, a value on its way to the file included; not said when the page is older than that. */
  seen?: readonly string[];
  /** The last comparison, until it is known whose version it was. `covered`: the version before held something else than `seen`; `again`: only the version read before, as when another sheet is shown. */
  read?: { version: string | undefined; place: CellPlace | null; ownText?: string; covered: boolean; used: boolean; again?: boolean };
}

/** A text and its cell; `move` puts it on another one. */
export interface TrackedText {
  readonly track: TextTrack;
  readonly sheet: string;
  readonly row: number;
  readonly col: number;
  move(sheet: string, row: number, col: number): void;
}

/** Something stands between the text and a write that nobody asked for. */
export const touched = (t: TextTrack) => t.theirs !== undefined || !!t.shifted || !!t.lost;

/** Whether two typed texts put the same into a cell. In doubt no: `007` is not `7` in a cell of text. */
export function sameInput(a: string, b: string): boolean {
  const formula = (s: string) => s.trim().startsWith("=") && !s.includes('"');
  const plain = (s: string) => (formula(s) ? closeFormula(s.trim()).replace(/\s+/g, "").toUpperCase() : s);
  return a === b || plain(a) === plain(b);
}

/** `TextTrack.was` when the user never saw what was there. */
const UNSEEN = "\0";

export function createTextTracks(o: {
  history: EditHistory;
  sheetName: () => string | undefined;
  /** The texts to follow, whatever sheet they are on. */
  texts: () => TrackedText[];
  /** The text this session wrote last into a cell, when no version read so far has it. */
  ownText: (sheet: string, row: number, col: number) => string | undefined;
  /** Whether the cell shown at a place is surely the layout's. Absent: always. */
  grounded?: (row: number, col: number) => boolean;
  spillAnchor?: (row: number, col: number) => { row: number; col: number } | null;
  /** Texts were moved or `touched`. */
  changed: () => void;
}) {
  const h = o.history;

  /** The cells read last: a text opened since is on them. */
  let last: { cells: CellSource | null; version: string | undefined } | null = null;

  const steps = (sheet: string, { row, col }: { row: number; col: number }) => h.cellsMoved(sheet, { firstRow: row, firstCol: col, lastRow: row, lastCol: col });
  const start = (sheet: string, cell: { row: number; col: number }, seen?: readonly string[]): TextTrack => ({ steps: steps(sheet, cell), outside: h.outsideChanges(), moved: h.cellsMoved(sheet), since: h.cellsMoved(), seen: h.layoutBehind() ? undefined : seen, adrift: o.grounded?.(cell.row, cell.col) === false });
  /** The same text once the user has decided on all that is known about its cell. */
  const accepted = (t: TextTrack): TextTrack => ({ outside: t.outside, moved: t.moved, since: t.since, steps: t.steps, read: t.read, adrift: t.adrift });
  /** Another writer's version is shown, and not yet compared. */
  const open = (t: TextTrack) => !!last && h.versionSure() && h.outsideChanges() !== t.outside;

  /** Its address is its cell's now. */
  const sure = (t: TextTrack, sheet: string) => !t.lost && h.outsideChanges() === t.outside && h.cellsMoved(sheet) === t.moved;

  /** The cell shown at its address is its own, also by what was read and is not judged yet. */
  function steady({ track, sheet, row, col }: Pick<TrackedText, "track" | "sheet" | "row" | "col">): boolean {
    const read = track.read && !track.read.used ? track.read : null;
    return sure(track, sheet) && (!read || !!read.again || (read.place?.row === row && read.place.col === col && read.place.now === read.place.was));
  }

  /** Whether the cell holds something else than the user saw in it: a value on its way covered it. */
  const covered = (t: TrackedText, cells: CellSource | null) => !!t.track.seen && !!cells?.loaded(t.row, t.col) && !t.track.seen.some((s) => sameInput(s, inputOf(cells.cellAt(t.row, t.col))));

  /** The version shown when its cell was opened was another writer's, as it turned out: nothing was read since. */
  function standing(t: TrackedText): TextTrack["read"] {
    const cells = t.sheet === o.sheetName() ? last!.cells : null;
    if (t.track.adrift || !cells?.loaded(t.row, t.col)) return { version: last!.version, place: null, covered: false, used: false };
    const place = cellPlace(cells, cells, t.row, t.col);
    return { version: last!.version, place, covered: covered(t, cells), used: false };
  }

  /** This session wrote over their value: the user knows what the cell holds. */
  function replaced(track: TextTrack, place: CellPlace | null | undefined): boolean {
    if (!place || track.theirs === undefined || sameInput(place.input, track.theirs)) return false;
    track.was = track.theirs = undefined;
    return true;
  }

  function apply(t: TrackedText, { place, ownText, covered }: NonNullable<TextTrack["read"]>, theirs: boolean) {
    const { track } = t;
    track.adrift = undefined;
    if (!place) return void (track.lost = true);
    if (place.row !== t.row || place.col !== t.col) {
      t.move(t.sheet, place.row, place.col);
      if (theirs) track.shifted = true;
    }
    if (!theirs) return void replaced(track, place);
    // This session pasted, filled or undid something here: the user knows that value.
    if (track.maybe && steps(t.sheet, t) !== track.steps) track.was = undefined;
    track.maybe = undefined;
    const was = track.was ?? (covered ? UNSEEN : place.was);
    const known = was === UNSEEN ? (track.seen ?? []) : track.was === undefined && ownText !== undefined ? [ownText] : [];
    // The version compared with may be older than a text of this session's own.
    if (place.now === was || known.some((s) => sameInput(s, place.input))) {
      track.was = track.theirs = undefined;
    } else {
      track.was = was;
      track.theirs = place.input;
    }
  }

  /** Judges what was read, once it is known whose version it is. */
  function settle() {
    if (!h.versionSure()) return;
    const texts = o.texts();
    if (!texts.length) return;
    const outside = h.outsideChanges();
    let any = false;
    for (const t of texts) {
      const { track } = t;
      const theirs = outside !== track.outside;
      const own = h.cellsMoved(t.sheet) !== track.moved;
      let read = track.read;
      if (!theirs && !own) {
        if (!read || read.used) continue;
        read.used = true;
        track.seen = undefined;
        any = replaced(track, read.place) || any;
        // Another writer may have come between the layout and the cells: then this is not from here.
        if (read.place && track.was === undefined && read.place.now !== read.place.was && !(read.ownText !== undefined && sameInput(read.ownText, read.place.input))) {
          track.was = read.place.was;
          track.maybe = read.ownText === undefined;
        }
        continue;
      }
      if (theirs && last && (!read || read.used)) {
        // Not before its cells are here.
        if (last.version !== h.baseVersion()) continue;
        read = standing(t);
      }
      const name = own ? h.sheetNow(t.sheet, track.since) : t.sheet;
      const renamed = name !== null && name !== t.sheet;
      if (theirs || !renamed) {
        // Theirs is judged by its own version, a move of this session by the one it wrote.
        if (!read || (theirs ? read.used : read.version !== h.baseVersion())) continue;
        apply(t, read, theirs);
        track.read = undefined;
      }
      if (renamed) t.move(name, t.row, t.col);
      track.steps = steps(renamed ? name : t.sheet, (!renamed && read?.place) || t);
      track.outside = outside;
      track.moved = h.cellsMoved(t.sheet);
      track.since = h.cellsMoved();
      any = true;
    }
    if (any) o.changed();
  }

  /** The sheet shown was read again: `old` is what it was before, null when that is not at hand. */
  function read(old: CellSource | null, next: CellSource | null, version: string | undefined) {
    const again = version !== undefined && last?.version === version;
    last = { cells: next, version };
    for (const t of o.texts()) {
      const { track } = t;
      // Two versions in a row before anything is known: the first change is the one that counts.
      const before = track.read && !track.read.used ? track.read : null;
      const from = before?.place ?? t;
      let place = !track.adrift && t.sheet === o.sheetName() && before?.place !== null ? cellPlace(old, next, from.row, from.col, o.spillAnchor) : null;
      if (place && before?.place) place = { ...place, was: before.place.was };
      track.read = { version, place, ownText: before?.ownText ?? o.ownText(t.sheet, t.row, t.col), covered: before ? before.covered : covered(t, old), used: false, again: again && (!before || before.again) };
    }
    settle();
  }

  return { start, accepted, open, sure, steady, read, settle };
}
