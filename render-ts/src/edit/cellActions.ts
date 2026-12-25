/**
 * A grid's cell actions, headless, as in Google Sheets and Excel:
 *
 * - **Clear contents** (menu, and Delete on a multi-cell selection): the values and formulas of
 *   every selected range go; formats, notes, links and validation stay. One write, one undo step.
 * - **Comment**: a legacy note on the active cell (a red corner, a popover on hover or on the
 *   selected cell), edited in a small box; saved or deleted as one write. The box shows the
 *   note's thread and takes the owner's reply (saved as a threaded comment); it resolves or
 *   reopens the note: a resolved note keeps its text, with a muted corner and its thread collapsed.
 * - **Link** (menu, ⌘K): a web address or a place in the file on the active cell; ⌘-click or
 *   Ctrl-click follows it (web addresses go to the host's `openUrl`, places to its `jump`).
 *
 * Binary formats refuse some edits before anything is written (`refusal`: an `.xls` takes no new
 * note and no link): the menu entry is greyed out with the reason and the box does not open.
 *
 * The sheet's notes and links are read through `transport.readNotes`; the host calls `refresh()`
 * whenever the file, its version or the sheet changes (a late answer for an older read is
 * dropped). Writes go through the host's writer (version, conflict, busy) and record an undo step
 * that reverts the write's revision; redo writes again. Without a revision no step is kept.
 *
 * Framework-free: the notes, the open box and the hovered cell are plain state announced through
 * `onChange`; menu labels and notices are keys for the host to translate. Actions that belong to
 * the host (asking about a note, a cell's history) go through `onAction`.
 */
import { busyNow } from "./busyNow.js";
import type { Box, CellRect, ViewState } from "../grid/geometry.js";
import type {
  BinaryEdit,
  BinaryEditOffKey,
  CellActionsTransport,
  SpreadsheetCellComment,
  SpreadsheetCellLink,
  SpreadsheetNoteEdit,
  SpreadsheetSheetNotes,
  SpreadsheetStructureResult,
} from "./editTransport.js";
import { inputFromLink, linkFromInput, parseLocation } from "./cellLink.js";
import type { EditHistory } from "./editHistory.js";
import type { EditWriter } from "./pasteFlow.js";
import { signatures, standing } from "./cellStanding.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** A 0-based cell. */
export interface CellPos {
  row: number;
  col: number;
}

/** What is typed in the fields of the note or link box. */
export interface CellNoteTyped {
  /** The note's text. */
  text?: string;
  /** The reply that is not sent. */
  reply?: string;
  /** The link's address. */
  address?: string;
}

/** Text typed in the box of a cell that the file does not have. */
export interface CellWaiting {
  kind: "comment" | "link";
  sheet: string;
  row: number;
  col: number;
  typed: CellNoteTyped;
  /** What stood in the cell when the text was typed, for comparing only; null: nothing, absent: not known. */
  was?: string | null;
  /** The version of the file (`CellActionsOptions.fileVersion`) that the cell is of; null: its cell lies elsewhere by now. */
  version?: string | null;
}

/** What the note or link box shows; `typed` is what waits to be saved, in place of the file's own text. */
export type CellNoteDialog =
  | { kind: "comment"; row: number; col: number; text: string; exists: boolean; note: SpreadsheetCellComment | null; typed?: CellNoteTyped }
  | { kind: "link"; row: number; col: number; address: string; exists: boolean; typed?: CellNoteTyped };

/** The cell actions' state; a new object after every change. */
export interface CellActionsState {
  /** The shown sheet's notes and links; null before a read, after a failed one, or off. */
  readonly notes: SpreadsheetSheetNotes | null;
  readonly dialog: CellNoteDialog | null;
  /** The cell under the pointer (its note shows in the popover). */
  readonly hover: CellPos | null;
}

/** Why a binary format refuses a note or link edit: the reason's key and `{ ext }`. */
export interface CellActionRefusal {
  key: BinaryEditOffKey;
  params: { ext: string };
}

/** The notices the cell actions report; `warn` comes with the refusals. */
export type CellActionNoticeKey =
  | "canvas_contents_cleared"
  | "canvas_note_saved"
  | "canvas_note_replied"
  | "canvas_note_resolved"
  | "canvas_note_reopened"
  | "canvas_note_deleted"
  | "canvas_link_saved"
  | "canvas_link_removed"
  | "canvas_link_invalid"
  | "canvas_link_open_failed"
  | "canvas_edit_busy_notice"
  | "canvas_cells_moved"
  | "canvas_notes_unread"
  | BinaryEditOffKey
  | "canvas_edit_conflict";

/** The menu labels' keys. */
export type CellActionMenuKey = "canvas_menu_clear_contents" | "canvas_menu_comment" | "canvas_menu_comment_edit" | "canvas_menu_link" | "canvas_menu_link_edit";

/** One right-click entry; the host translates `labelKey` and the refusal `off` (its hint). */
export interface CellActionMenuEntry {
  id: "clear-contents" | "comment" | "link";
  labelKey: CellActionMenuKey;
  icon: string;
  disabled: boolean;
  /** Why a binary format refuses it (shown as the entry's hint), else null. */
  off: CellActionRefusal | null;
  run(): void;
}

/** The parts of a key event the cell actions read (a DOM `KeyboardEvent` fits). */
export interface CellActionKey {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  /** The key is held: a refused action says so once, not at every repeat. */
  repeat?: boolean;
}

/** The parts of a click the link follow reads (a DOM `MouseEvent` fits). */
export interface CellActionClick {
  ctrlKey: boolean;
  metaKey: boolean;
}

/** The geometry the corners and the popover need (a `SheetGeometry` fits). */
export interface NoteGeometry {
  boxes(rect: CellRect, v: ViewState): Box[];
  mergeAt(row: number, col: number): CellRect | null;
}

/** A note's corner on screen: `agent` when an agent wrote the note or a reply, `done` (muted) when resolved. */
export type NoteCorner = Box & { key: string; agent: boolean; done: boolean };

/** The note shown in a popover: under the pointer (`hovered`: its links take clicks), else on the active cell. */
export interface NotePopover {
  box: Box;
  comment: SpreadsheetCellComment;
  hovered: boolean;
}

/** A host action on a note's cell (`onAction`): the id the host gave, the sheet and the note. */
export interface CellActionTarget {
  sheet: string | undefined;
  row: number;
  col: number;
  comment: SpreadsheetCellComment;
}

/** Where a link goes: a web address for the host to open, or a place to jump to (sheet null: this one). */
export type LinkTarget = { kind: "url"; url: string } | { kind: "place"; sheet: string | null; row: number; col: number };

/** The follow decision for a stored link; null when its place cannot be read. */
export function linkTarget(l: Pick<SpreadsheetCellLink, "url" | "location">): LinkTarget | null {
  if (l.url) return { kind: "url", url: l.url };
  const place = l.location ? parseLocation(l.location) : null;
  return place ? { kind: "place", ...place } : null;
}

/** The note on `row`/`col`, or null. */
export function commentAt(notes: SpreadsheetSheetNotes | null, row: number, col: number): SpreadsheetCellComment | null {
  return notes?.comments.find((c) => c.row === row && c.col === col) ?? null;
}

/** The link whose range holds `row`/`col`, or null. */
export function linkAt(notes: SpreadsheetSheetNotes | null, row: number, col: number): SpreadsheetCellLink | null {
  return notes?.links.find((l) => row >= l.row && row <= l.lastRow && col >= l.col && col <= l.lastCol) ?? null;
}

/** The note's thread as quoted lines: "author: text", one per comment ("?" without an author). */
export function threadText(c: Pick<SpreadsheetCellComment, "author" | "text" | "replies">): string {
  return [c, ...c.replies].map((e) => `${e.author || "?"}: ${e.text}`).join("\n");
}

/** The red corners of the notes on screen. */
export function noteCorners(geo: NoteGeometry | null, view: ViewState, notes: SpreadsheetSheetNotes | null): NoteCorner[] {
  const list = notes?.comments;
  if (!geo || !list?.length) return [];
  const out: NoteCorner[] = [];
  for (const c of list) {
    const b = geo.boxes({ firstRow: c.row, lastRow: c.row, firstCol: c.col, lastCol: c.col }, view)[0];
    if (b) out.push({ ...b, key: `${c.row}:${c.col}`, agent: c.byAgent || c.replies.some((r) => r.byAgent), done: c.done });
  }
  return out;
}

/**
 * The popover's note: under the pointer, else on the active cell; none while a box or a cell
 * editor is open. Its box covers the note cell's merge.
 */
export function notePopover(
  geo: NoteGeometry | null,
  view: ViewState,
  s: Pick<CellActionsState, "notes" | "dialog" | "hover">,
  editing: boolean,
  active: CellPos,
): NotePopover | null {
  if (!geo || s.dialog || editing) return null;
  const at = s.hover ?? active;
  const comment = commentAt(s.notes, at.row, at.col);
  if (!comment) return null;
  const m = geo.mergeAt(comment.row, comment.col) ?? { firstRow: comment.row, lastRow: comment.row, firstCol: comment.col, lastCol: comment.col };
  const box = geo.boxes(m, view)[0];
  return box ? { box, comment, hovered: !!s.hover } : null;
}

/** The cell action a key asks for: ⌘K / Ctrl+K opens the link box; Delete clears a multi-cell
 * selection (one range of several cells, or several ranges). */
export function cellActionKey(e: CellActionKey, selection: CellRect | readonly CellRect[]): "link" | "clear" | null {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "k") return "link";
  if (mod || e.altKey || e.key !== "Delete") return null;
  const ranges = Array.isArray(selection) ? (selection as readonly CellRect[]) : [selection as CellRect];
  return ranges.length > 1 || ranges.some((r) => r.firstRow !== r.lastRow || r.firstCol !== r.lastCol) ? "clear" : null;
}

export interface CellActionsOptions {
  transport: CellActionsTransport;
  writer: EditWriter;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses every Save of an open box. */
  fileMark?: () => string;
  /**
   * The editor's `cellsMoved` and `sheetNow`: an open box follows its sheet when that is renamed,
   * and is not written once its cell has moved.
   */
  names?: Pick<EditHistory, "cellsMoved" | "sheetNow">;
  /** The version of the file shown: `waiting` names it, and `restore` compares it. */
  fileVersion?: () => string | undefined;
  /** The selection's range (a multi-cell one clears on Delete). */
  selection: () => CellRect;
  /** Every selected range (⌘-click): Clear contents and Delete empty all of them. Default: `selection()`. */
  selections?: () => CellRect[];
  /** The active cell (the note and link boxes open on it). */
  active: () => CellPos;
  /** Whether the file shows and saves notes at all (a read is made only then). Default: always. */
  notesOn?: () => boolean;
  /** Whether the file may be edited at all (no entries or keys otherwise). */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  /** A write is saving. */
  saving: () => boolean;
  /** Why a binary format refuses a note or link edit, or null (a host may use `binaryEditOff`). Default: never. */
  refusal?: (edit: Extract<BinaryEdit, "note" | "link">) => CellActionRefusal | null;
  /** Selects a cell, on another sheet when `sheet` is given (a link to a place in the file). */
  jump: (sheet: string | null, row: number, col: number) => void | Promise<void>;
  /** Opens a web or mail address outside the grid. */
  openUrl: (url: string) => void | Promise<void>;
  /** `warn`: the notice is a refusal. */
  notify: (key: CellActionNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
  /** A host action on a note's cell (`action(id, comment)`), such as asking about it or its history. */
  onAction?: (id: string, target: CellActionTarget) => void;
}

export interface CellActions {
  state(): CellActionsState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: CellActionsState) => void): () => void;
  /** Reads the shown sheet's notes and links again (call it when the file, its version or the sheet changes). */
  refresh(): Promise<void>;
  commentAt(row: number, col: number): SpreadsheetCellComment | null;
  linkAt(row: number, col: number): SpreadsheetCellLink | null;
  /** Whether a write may run now (editable, not read-only, no editor open, no write saving). */
  canEdit(): boolean;
  /** Empties every selected range; true when written. */
  clearContents(): Promise<boolean>;
  /**
   * Opens the note box on the active cell (nothing when it cannot be edited or is refused). What waits
   * in the box of another cell stays with that cell and is in its box again (`dialog.typed`), as long as
   * its cell and the note or link in it are those that it was typed for. When the notes have to be read
   * for that first, the box opens after it.
   */
  openComment(): void;
  /** Opens the link box on the active cell. */
  openLinkBox(): void;
  /**
   * The box's fields after every input. A host that does not report them loses them once the box opens
   * on another cell, or closes after a write of one of its fields.
   */
  typing(typed: CellNoteTyped): void;
  /** What is typed in the open box and in those of other cells, for a host that keeps it when the view closes. */
  waiting(): CellWaiting[];
  /** Calls `fn` when `waiting` may have changed, not on `forget`; returns the unsubscribe. */
  onWaiting(fn: (list: CellWaiting[]) => void): () => void;
  /**
   * Text that has no box any more: another writer or this session moved its cell, or something else
   * stands in it now. It is no longer in `waiting`; the host offers it to be copied. Without a listener
   * the box shows it at its old cell and refuses to save it. Returns the unsubscribe.
   */
  onLost(fn: (list: CellWaiting[]) => void): () => void;
  /** Puts text back into the boxes of its cells: it shows when they open, by the rule of `openComment`. */
  restore(list: readonly CellWaiting[]): void;
  /** Looks at the waiting text again: call it when the file, its version or its cells changed. */
  check(): void;
  /** Saves the box's note (empty text deletes an existing note, or just closes). The box stays open while a typed reply waits. */
  saveComment(text: string): Promise<boolean>;
  /** The owner's reply to the note in the box (the note becomes a thread). The box stays open while a changed note waits. */
  sendReply(text: string): Promise<boolean>;
  /** Resolves (`done`) or reopens the note in the box; it stays in the file, shown muted. The box stays open while typed text waits. */
  setResolved(done: boolean): Promise<boolean>;
  /** Deletes the note in the box; a reply typed for it goes to `onLost`. */
  deleteComment(): Promise<boolean>;
  /** Saves the link; false (the box stays open, a notice says why) when the address is neither a web address nor a place. */
  saveLink(address: string): Promise<boolean>;
  removeLink(): Promise<boolean>;
  /** Closes the box without a write; what is typed in it is gone. */
  close(): void;
  /** Closes the box and drops what waits for every cell: another file is shown. */
  forget(): void;
  /** Follows a link: a web address through `openUrl`, a place through `jump`. */
  follow(l: SpreadsheetCellLink): Promise<void>;
  /** ⌘-click / Ctrl-click on the cell `at`: follows its link; true when it did (the host then prevents the default). */
  click(e: CellActionClick, at: CellPos | null): boolean;
  /** The cell under the pointer (null: none). */
  setHover(at: CellPos | null): void;
  /** Runs the host action `id` on the note's cell (through `onAction`). */
  action(id: string, comment: SpreadsheetCellComment): void;
  /** The right-click entries; none when the file is not editable. */
  menu(): CellActionMenuEntry[];
  /** ⌘K opens the link box; Delete on a multi-cell selection clears it; true when handled (the host then prevents the default). */
  handleKey(e: CellActionKey): boolean;
  /** Stops a read in flight from landing (the host is going away). */
  dispose(): void;
}

export function createCellActions(o: CellActionsOptions): CellActions {
  let s: CellActionsState = { notes: null, dialog: null, hover: null };
  type BoxPlace = WritePlace & { since: number };
  /** A box: what it shows, where its cell is, and what is typed in it and not in the file. */
  interface Box {
    d: CellNoteDialog;
    at: BoxPlace;
    typed: CellNoteTyped | null;
    /** What stood in the cell (`standing`) when the box opened; undefined: the notes were not read. */
    was: string | null | undefined;
    /** `was` is from notes read at `at`. */
    sure: boolean;
    /** Its place or its note is another one now, whatever `at` says: nothing is written from here. */
    old?: boolean;
    version?: string | null;
    /** The reply that is on its way: no longer in its field, and not known to be in the file. */
    sending?: string;
    /** After a write of its own its note is read again. */
    busy?: Promise<void>;
  }
  let box: Box | null = null;
  /** The boxes of other cells that have typed text. */
  let waiting: Box[] = [];
  const boxPlace = () => ({ ...writePlace(o), since: o.names?.cellsMoved() ?? 0 });
  /** A box's sheet by its name of now; null when its cell lies elsewhere. */
  const sheetOf = (at: BoxPlace | undefined) => (at?.sheet !== undefined && o.names ? o.names.sheetNow(at.sheet, at.since) : at?.sheet);
  const boxSheet = () => sheetOf(box?.at);
  /** Nobody else wrote the file since the box opened, and its cell was not moved here. */
  const holds = (b: Box) => !b.old && placeHolds(o, b.at) && typeof sheetOf(b.at) === "string";
  const listeners = new Set<(s: CellActionsState) => void>();
  function set(patch: Partial<CellActionsState>) {
    s = { ...s, ...patch };
    for (const fn of listeners) fn(s);
  }

  const notesOn = () => o.notesOn?.() ?? true;
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing() && !o.saving();

  // ─── Notes of the sheet ───
  let seq = 0;
  /** Where and when the notes of now were read; null: never, or in vain. */
  let readAt: BoxPlace | null = null;
  /** A host that never reads the notes opens its boxes without them. */
  let asked = false;
  let reading: Promise<void> | null = null;
  function refresh(): Promise<void> {
    const mine: Promise<void> = read().finally(() => {
      if (reading === mine) reading = null;
    });
    return (reading = mine);
  }

  async function read() {
    const sheet = o.sheetName();
    const mine = ++seq;
    if (!sheet || !notesOn()) {
      readAt = null;
      if (s.notes !== null) set({ notes: null });
      return;
    }
    asked = true;
    const at = boxPlace();
    let notes: SpreadsheetSheetNotes | null;
    try {
      notes = await o.transport.readNotes(sheet);
    } catch {
      notes = null;
    }
    if (mine === seq) landed(notes, at);
  }

  function landed(notes: SpreadsheetSheetNotes | null, at: BoxPlace) {
    readAt = notes && at;
    set({ notes });
    confirmOpen();
    judge();
  }

  /** The notes are those of the sheet and of the file as they are now. */
  const fresh = () => !!s.notes && !!readAt && placeHolds(o, readAt) && sheetOf(readAt) === readAt.sheet && o.sheetName() === readAt.sheet;

  /**
   * Whether the text of `b` goes back into its box: the cell, the file and what stood there are the
   * same. In a file that was changed, a note that is there exactly once names its cell for certain, and
   * `b` follows it. Undefined: the notes have to be read for the answer.
   */
  function fits(b: Box): boolean | undefined {
    if (b.old && b.was === undefined) return false;
    const here = holds(b);
    if (!asked) return here;
    if (!here && (b.d.kind === "link" || typeof b.was !== "string")) return false;
    if (b.busy || !fresh() || (sheetOf(b.at) ?? b.at.sheet) !== readAt!.sheet) return undefined;
    const notes = s.notes!;
    if (here) {
      if (standing(notes, b.d) !== (b.was ?? null)) return false;
      b.was ??= null;
      return (b.sure = true);
    }
    const like = [...signatures(notes)].filter(([, text]) => text === b.was);
    if (like.length !== 1) return false;
    const { row, col } = like[0][0];
    b.d = { ...b.d, row, col };
    b.at = boxPlace();
    b.old = false;
    return (b.sure = true);
  }

  /** The open box was shown before the notes of its sheet were read: nothing typed yet, so it shows them now. */
  function confirmOpen() {
    const b = box;
    if (!b || b.sure || b.busy || !holds(b) || !fresh() || sheetOf(b.at) !== readAt!.sheet) return;
    const now = standing(s.notes!, b.d);
    if (now === (b.was ?? null)) b.was = now;
    else if (b.typed || b.sending) return void (b.old = true);
    else {
      b.was = now;
      b.d = dialogAt(b.d.kind, b.d.row, b.d.col);
      set({ dialog: b.d });
    }
    b.sure = true;
  }

  // ─── Writes ───
  async function write(call: (base: string) => Promise<SpreadsheetStructureResult>, done: CellActionNoticeKey, at?: WritePlace, changes?: CellRect[]): Promise<boolean> {
    if (at && !placeHolds(o, at)) {
      o.notify("canvas_edit_conflict", undefined, true);
      return false;
    }
    const sheet = at ? at.sheet : o.sheetName();
    if (!sheet || !canEdit()) {
      if (at || busyNow(o)) o.notify("canvas_edit_busy_notice", undefined, true);
      return false;
    }
    const send = () => o.writer.send(call);
    const res = await send();
    if (!res) return false;
    o.notify(done);
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        ...(changes ? { changes } : {}),
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const again = await send();
          if (again) revision = again.revisionId;
          return !!again;
        },
      });
    }
    return true;
  }

  const selected = () => o.selections?.() ?? [o.selection()];

  async function clearContents(): Promise<boolean> {
    const sheet = o.sheetName();
    if (!sheet) return false;
    const areas = selected().map((r) => ({ firstRow: r.firstRow, firstCol: r.firstCol, lastRow: r.lastRow, lastCol: r.lastCol }));
    return write((base) => o.transport.clearContents(sheet, areas, base), "canvas_contents_cleared", undefined, areas);
  }

  // ─── Note and link boxes ───
  /** True (after its reason shows) when the format cannot save a note or link (the save would refuse). */
  function refusedOn(e: "note" | "link"): boolean {
    const off = o.refusal?.(e) ?? null;
    if (off) o.notify(off.key, off.params, true);
    return !!off;
  }

  const waitingFns = new Set<(list: CellWaiting[]) => void>();
  const lostFns = new Set<(list: CellWaiting[]) => void>();
  /** What the user typed in `b`, with the reply that may still come back. */
  const textOf = (b: Box): CellNoteTyped | null => (b.sending === undefined ? b.typed : { ...b.typed, reply: b.sending + (b.typed?.reply ?? "") });

  function entry(b: Box): CellWaiting[] {
    const typed = textOf(b);
    if (!typed) return [];
    if (!holds(b)) b.version = null;
    else if (!o.saving()) {
      // By its name of now. While a write runs, the version shown may be another writer's.
      b.at = { ...b.at, sheet: sheetOf(b.at)!, since: boxPlace().since };
      b.version = o.fileVersion?.() ?? b.version;
    }
    return [{ kind: b.d.kind, sheet: sheetOf(b.at) ?? b.at.sheet ?? "", row: b.d.row, col: b.d.col, typed: { ...typed }, was: b.was, version: b.version }];
  }
  const waitingNow = (): CellWaiting[] => [...waiting, ...(box ? [box] : [])].flatMap(entry);
  function tellWaiting() {
    for (const fn of waitingFns) fn(waitingNow());
  }

  /** Text without a box: the host offers it. False without one that does. */
  function giveUp(list: CellWaiting[]): boolean {
    if (list.length) for (const fn of lostFns) fn(list);
    return lostFns.size > 0;
  }

  type BoxCell = Pick<CellNoteDialog, "kind" | "row" | "col"> & { sheet: string | undefined };
  const cellOf = (b: Box): BoxCell => ({ kind: b.d.kind, row: b.d.row, col: b.d.col, sheet: sheetOf(b.at) ?? b.at.sheet });
  function sameCell(b: Box, c: BoxCell): boolean {
    const a = cellOf(b);
    return a.kind === c.kind && a.row === c.row && a.col === c.col && a.sheet === c.sheet;
  }

  /** `b` waits. A cell has one text for each field: an older one is given up. A box whose place is not that of now says nothing about its cell. */
  function park(b: Box) {
    const older = holds(b) ? waiting.find((x) => x !== b && holds(x) && sameCell(x, cellOf(b))) : undefined;
    if (older) {
      const typed: CellNoteTyped = {};
      for (const f of ["text", "reply", "address"] as const) {
        if (older.typed?.[f] === undefined) continue;
        if (b.typed?.[f] === undefined) b.typed = { ...b.typed, [f]: older.typed[f] };
        else if (b.typed[f] !== older.typed[f]) typed[f] = older.typed[f];
      }
      if (Object.keys(typed).length) giveUp(entry(older).map((w) => ({ ...w, typed })));
      waiting = waiting.filter((x) => x !== older);
    }
    if (!waiting.includes(b)) waiting.push(b);
  }

  /** Only text that belongs where it is goes on waiting. */
  function judge() {
    const lost: CellWaiting[] = [];
    const moved: Box[] = [];
    for (const b of [...waiting]) {
      const here = holds(b);
      const fit = fits(b);
      if (fit === false) {
        b.old = true;
        if (!lostFns.size) continue;
        lost.push(...entry(b));
        waiting = waiting.filter((x) => x !== b);
      } else if (fit && !here) moved.push(b);
    }
    // All of them are at their new cells now: before, one would meet the next one's old address there.
    for (const b of moved) if (waiting.includes(b)) park(b);
    // Given to the host before `waiting` says that it is gone.
    giveUp(lost);
    tellWaiting();
  }

  function check() {
    if (!box && !waiting.length) return;
    judge();
    // The notes of now are not read yet, and no new version of the file may come to ask for them.
    if (asked && !reading && !fresh() && waiting.some((b) => !b.busy && fits(b) === undefined)) void refresh();
  }

  function shut() {
    box = null;
    if (s.dialog) set({ dialog: null });
  }
  const close = () => {
    shut();
    tellWaiting();
  };

  /** Counts the files shown: a write that ends in another one gives nothing back. */
  let files = 0;
  function forget() {
    files++;
    waiting = [];
    shut();
  }

  function restore(list: readonly CellWaiting[]) {
    for (const w of list) {
      const { row, col, was } = w;
      const old = w.version === null || w.version !== o.fileVersion?.();
      const has = waiting.find((b) => sameCell(b, w) && !!b.old === old && b.was === was);
      if (has) {
        has.typed = { ...w.typed, ...has.typed };
        continue;
      }
      const d: CellNoteDialog = w.kind === "link" ? { kind: "link", row, col, address: "", exists: false } : { kind: "comment", row, col, text: "", exists: false, note: null };
      waiting.push({ d, at: { ...boxPlace(), sheet: w.sheet }, typed: { ...w.typed }, was, sure: false, old, version: w.version });
    }
    judge();
    check();
  }

  /** The fields that differ from what the box showed; null when none does. */
  function unsaved(d: CellNoteDialog, now: CellNoteTyped | null): CellNoteTyped | null {
    const left: CellNoteTyped = {};
    if (d.kind === "link") {
      if (now?.address !== undefined && now.address !== d.address) left.address = now.address;
    } else {
      if (now?.text !== undefined && now.text !== d.text) left.text = now.text;
      if (now?.reply?.trim()) left.reply = now.reply;
    }
    return Object.keys(left).length ? left : null;
  }

  function typing(typed: CellNoteTyped) {
    if (!box) return;
    box.typed = unsaved(box.d, typed);
    tellWaiting();
  }

  /** What the box of a cell shows by the notes of now. */
  function dialogAt(kind: CellNoteDialog["kind"], row: number, col: number): CellNoteDialog {
    if (kind === "link") {
      const l = linkAt(s.notes, row, col);
      return { kind, row, col, address: l ? inputFromLink(l) : "", exists: !!l };
    }
    const c = commentAt(s.notes, row, col);
    return { kind, row, col, text: c?.text ?? "", exists: !!c, note: c };
  }

  /** Opens the box on the active cell. What is typed in the open one stays with its own cell. */
  function openBox(kind: CellNoteDialog["kind"], again = false) {
    if (box && textOf(box)) park(box);
    box = null;
    judge();
    const { row, col } = o.active();
    const at = boxPlace();
    let mine = waiting.find((b) => sameCell(b, { kind, row, col, sheet: at.sheet }));
    if (mine && fits(mine) === undefined) {
      if (!again) {
        // Whether the text belongs here is known once the notes are read.
        const file = files;
        shut();
        return void Promise.all([refresh(), mine.busy]).then(async () => {
          while (reading) await reading;
          const a = o.active();
          if (file === files && !box && a.row === row && a.col === col && o.sheetName() === at.sheet && !refusedNow()) openBox(kind, true);
        });
      }
      const unread = mine;
      waiting = waiting.filter((b) => b !== unread);
      unread.old = true;
      o.notify("canvas_notes_unread", undefined, true);
      if (giveUp(entry(unread))) mine = undefined;
    }
    waiting = waiting.filter((b) => b !== mine);
    const d = dialogAt(kind, row, col);
    let typed = mine?.typed ?? null;
    // Text that no host takes is shown at its old cell to be copied, and never written: a reply there may have no field.
    if (typed?.reply && !d.exists) typed = { text: [typed.text, typed.reply].filter(Boolean).join("\n") };
    // The file may have the text by now.
    typed = unsaved(d, typed);
    const shown = typed ? { ...d, typed } : d;
    const known = !asked || fresh();
    box = { d: shown, at: typed && mine?.old ? mine.at : at, typed, was: asked && !s.notes ? undefined : s.notes && standing(s.notes, d), sure: known, old: !!typed && !!mine?.old };
    set({ dialog: shown });
    tellWaiting();
  }

  /** True when no box may open now; a busy file says so. */
  function refusedNow(): boolean {
    if (busyNow(o)) o.notify("canvas_edit_busy_notice", undefined, true);
    return !canEdit();
  }

  function openComment() {
    if (refusedNow() || refusedOn("note")) return;
    openBox("comment");
  }

  function openLinkBox() {
    if (refusedNow() || refusedOn("link")) return;
    openBox("link");
  }

  /** The box after `change` is in the file: gone, or open with the text that is still to be saved. */
  async function written(b: Box, sheet: string, change: SpreadsheetNoteEdit) {
    const d = b.d;
    let left: CellNoteTyped | null = null;
    if (d.kind === "comment" && change.kind !== "deleteComment") {
      const text = change.kind === "setComment" ? change.text : d.text;
      const done = change.kind === "resolve" ? change.done : !!d.note?.done;
      const after = { ...d, text, exists: true, note: d.note && { ...d.note, text, done } };
      left = unsaved(after, b.typed);
      // An emptied text asks for nothing by itself: the next Save would delete the reply just sent.
      if (change.kind === "reply" && left?.text !== undefined && !left.text.trim()) left = left.reply === undefined ? null : { reply: left.reply };
      b.typed = left;
      if (left) b.d = { ...after, typed: left };
    }
    if (change.kind === "deleteComment" && b.typed?.reply) giveUp(entry(b).map((w) => ({ ...w, typed: { reply: b.typed!.reply } })));
    if (!left) {
      b.typed = null;
      waiting = waiting.filter((x) => x !== b);
      if (box === b) close();
      else tellWaiting();
      return;
    }
    // Until its note is read again, nobody knows what stands there now.
    b.busy = reread(b, sheet).finally(() => (b.busy = undefined));
    b.sure = false;
    b.was = undefined;
    tellWaiting();
    if (box === b) set({ dialog: b.d });
    await b.busy;
    judge();
  }

  /** The thread of `b` as the file has it now, and what stands there for its text. */
  async function reread(b: Box, sheet: string) {
    const at = boxPlace();
    // A read that began before the write knows the note of before.
    const mine = sheet === at.sheet ? ++seq : null;
    const notes = await o.transport.readNotes(sheet).catch(() => null);
    if (!notes) {
      if (mine === seq) readAt = null;
      return;
    }
    if (holds(b)) {
      b.was = standing(notes, b.d);
      b.sure = true;
    }
    const note = commentAt(notes, b.d.row, b.d.col);
    if (note && b.d.kind === "comment") {
      b.d = { ...b.d, note, typed: b.typed ?? undefined };
      if (box === b) set({ dialog: b.d });
    }
    if (mine !== null && mine === seq) {
      readAt = at;
      set({ notes });
    }
  }

  /** Reads what stands in the cell of the open box, which is `old` when that is not what it showed. False, with the reason said, when it cannot be read. */
  async function seen(b: Box, sheet: string): Promise<boolean> {
    if (b.busy) await b.busy;
    if (b.sure) return true;
    let notes: SpreadsheetSheetNotes;
    try {
      notes = await o.transport.readNotes(sheet);
    } catch {
      o.notify("canvas_notes_unread", undefined, true);
      return false;
    }
    if (box !== b) return false;
    const now = standing(notes, b.d);
    if (now === (b.was ?? null)) {
      b.was = now;
      return (b.sure = true);
    }
    // Said by the caller.
    b.old = true;
    return true;
  }

  /** Writes `change` on the box's cell, where it was opened; the box closes when nothing else is typed in it. */
  async function editBox(d: CellNoteDialog, change: SpreadsheetNoteEdit, done: CellActionNoticeKey): Promise<boolean> {
    const b = box;
    if (!b) return false;
    const first = sheetOf(b.at);
    if (first && !b.old && !b.sure && holds(b) && !(await seen(b, first))) return false;
    const sheet = sheetOf(b.at);
    // Its cell moved, or something else stands in it: the box stays open, so that the text can be copied, and never writes.
    if (sheet === null || b.old) {
      o.notify(sheet === null ? "canvas_cells_moved" : "canvas_edit_conflict", undefined, true);
      return false;
    }
    if (!sheet) return false;
    const reply = change.kind === "reply" ? change.text : undefined;
    if (reply !== undefined) leaveField(b, reply);
    const file = files;
    // Someone else changed the file: the cell may lie elsewhere, so every Save is refused; the text stays.
    const ok = await write((base) => o.transport.editNote(sheet, d.row, d.col, change, base), done, { sheet, mark: b.at.mark });
    if (reply !== undefined) b.sending = undefined;
    if (ok) await written(b, sheet, change);
    else if (reply !== undefined) comeBack(b, reply, file);
    return ok;
  }

  /** What is sent leaves its field: what is typed from here on is another reply. */
  function leaveField(b: Box, reply: string) {
    b.sending = reply;
    const { reply: _sent, ...rest } = b.typed ?? {};
    showTyped(b, rest);
  }

  /** The reply was refused: it is in its field again, before what was typed since. */
  function comeBack(b: Box, reply: string, file: number) {
    b.typed = { ...b.typed, reply: reply + (b.typed?.reply ?? "") };
    if (box === b) showTyped(b, b.typed);
    else if (waiting.includes(b)) tellWaiting();
    // The box was closed while the reply was on its way.
    else if (file === files) giveUp(entry(b).map((w) => ({ ...w, typed: { reply: b.typed!.reply } })));
  }

  function showTyped(b: Box, typed: CellNoteTyped) {
    b.typed = Object.keys(typed).length ? typed : null;
    b.d = { ...b.d, typed: b.typed ?? undefined };
    if (box === b) set({ dialog: b.d });
    tellWaiting();
  }

  async function deleteComment(): Promise<boolean> {
    const d = s.dialog;
    if (!d || d.kind !== "comment" || !d.exists) return false;
    return editBox(d, { kind: "deleteComment" }, "canvas_note_deleted");
  }

  async function saveComment(text: string): Promise<boolean> {
    const d = s.dialog;
    if (!d || d.kind !== "comment") return false;
    if (!text.trim()) {
      if (d.exists) return deleteComment();
      close();
      return false;
    }
    return editBox(d, { kind: "setComment", text }, "canvas_note_saved");
  }

  async function sendReply(text: string): Promise<boolean> {
    const d = s.dialog;
    if (!d || d.kind !== "comment" || !d.exists || !text.trim()) return false;
    return editBox(d, { kind: "reply", text }, "canvas_note_replied");
  }

  async function setResolved(done: boolean): Promise<boolean> {
    const d = s.dialog;
    if (!d || d.kind !== "comment" || !d.exists) return false;
    return editBox(d, { kind: "resolve", done }, done ? "canvas_note_resolved" : "canvas_note_reopened");
  }

  async function saveLink(address: string): Promise<boolean> {
    const d = s.dialog;
    if (!d || d.kind !== "link") return false;
    const link = linkFromInput(address, boxSheet() ?? "");
    if (!link) {
      o.notify("canvas_link_invalid", undefined, true);
      return false;
    }
    return editBox(d, { kind: "setLink", ...link }, "canvas_link_saved");
  }

  async function removeLink(): Promise<boolean> {
    const d = s.dialog;
    if (!d || d.kind !== "link" || !d.exists) return false;
    return editBox(d, { kind: "removeLink" }, "canvas_link_removed");
  }

  // ─── Using a link ───
  async function follow(l: SpreadsheetCellLink) {
    const to = linkTarget(l);
    if (to?.kind === "url") {
      try {
        await o.openUrl(to.url);
      } catch {
        o.notify("canvas_link_open_failed", undefined, true);
      }
      return;
    }
    if (to) await o.jump(to.sheet, to.row, to.col);
    else o.notify("canvas_link_open_failed", undefined, true);
  }

  function click(e: CellActionClick, at: CellPos | null): boolean {
    if (!(e.metaKey || e.ctrlKey) || !at) return false;
    const l = linkAt(s.notes, at.row, at.col);
    if (!l) return false;
    void follow(l);
    return true;
  }

  function setHover(at: CellPos | null) {
    const a = s.hover;
    if (a?.row === at?.row && a?.col === at?.col) return;
    set({ hover: at ? { row: at.row, col: at.col } : null });
  }

  // ─── Entries and keys ───
  function menu(): CellActionMenuEntry[] {
    if (!o.editable()) return [];
    const disabled = o.readOnly();
    const { row, col } = o.active();
    const hasNote = !!commentAt(s.notes, row, col);
    const hasLink = !!linkAt(s.notes, row, col);
    const noteOff = o.refusal?.("note") ?? null;
    const linkOff = o.refusal?.("link") ?? null;
    return [
      { id: "clear-contents", labelKey: "canvas_menu_clear_contents", icon: "mdi:eraser", disabled, off: null, run: () => void clearContents() },
      {
        id: "comment",
        labelKey: hasNote ? "canvas_menu_comment_edit" : "canvas_menu_comment",
        icon: hasNote ? "mdi:comment-edit-outline" : "mdi:comment-plus-outline",
        disabled: disabled || !!noteOff,
        off: noteOff,
        run: () => openComment(),
      },
      { id: "link", labelKey: hasLink ? "canvas_menu_link_edit" : "canvas_menu_link", icon: "mdi:link-variant", disabled: disabled || !!linkOff, off: linkOff, run: () => openLinkBox() },
    ];
  }

  function handleKey(e: CellActionKey): boolean {
    if (!o.editable() || o.editing() || s.dialog) return false;
    const what = cellActionKey(e, selected());
    if (what && e.repeat && busyNow(o)) return true;
    if (what === "link") openLinkBox();
    else if (what === "clear") void clearContents();
    return what !== null;
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    refresh,
    commentAt: (row, col) => commentAt(s.notes, row, col),
    linkAt: (row, col) => linkAt(s.notes, row, col),
    canEdit,
    clearContents,
    openComment,
    openLinkBox,
    typing,
    waiting: waitingNow,
    onWaiting(fn) {
      waitingFns.add(fn);
      return () => waitingFns.delete(fn);
    },
    onLost(fn) {
      lostFns.add(fn);
      return () => lostFns.delete(fn);
    },
    restore,
    check,
    saveComment,
    sendReply,
    setResolved,
    deleteComment,
    saveLink,
    removeLink,
    close,
    forget,
    follow,
    click,
    setHover,
    action(id, comment) {
      o.onAction?.(id, { sheet: o.sheetName(), row: comment.row, col: comment.col, comment });
    },
    menu,
    handleKey,
    dispose() {
      seq++;
    },
  };
}
