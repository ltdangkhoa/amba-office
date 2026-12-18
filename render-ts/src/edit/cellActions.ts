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
import type { EditWriter } from "./pasteFlow.js";

/** A 0-based cell. */
export interface CellPos {
  row: number;
  col: number;
}

/** What the note or link box shows. */
export type CellNoteDialog =
  | { kind: "comment"; row: number; col: number; text: string; exists: boolean; note: SpreadsheetCellComment | null }
  | { kind: "link"; row: number; col: number; address: string; exists: boolean };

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
  | BinaryEditOffKey;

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

/** The cell action a key asks for: ⌘K / Ctrl+K opens the link box; Delete clears a multi-cell selection. */
export function cellActionKey(e: CellActionKey, selection: CellRect): "link" | "clear" | null {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "k") return "link";
  if (!mod && !e.altKey && e.key === "Delete" && (selection.firstRow !== selection.lastRow || selection.firstCol !== selection.lastCol)) return "clear";
  return null;
}

export interface CellActionsOptions {
  transport: CellActionsTransport;
  writer: EditWriter;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** The selection's range (a multi-cell one clears on Delete). */
  selection: () => CellRect;
  /** Every selected range (⌘-click): Clear contents empties all of them. Default: `selection()`. */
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
  /** Opens the note box on the active cell (nothing when it cannot be edited or is refused). */
  openComment(): void;
  /** Opens the link box on the active cell. */
  openLinkBox(): void;
  /** Saves the box's note (empty text deletes an existing note, or just closes). */
  saveComment(text: string): Promise<boolean>;
  /** The owner's reply to the note in the box (the note becomes a thread). */
  sendReply(text: string): Promise<boolean>;
  /** Resolves (`done`) or reopens the note in the box; it stays in the file, shown muted. */
  setResolved(done: boolean): Promise<boolean>;
  deleteComment(): Promise<boolean>;
  /** Saves the link; false (the box stays open, a notice says why) when the address is neither a web address nor a place. */
  saveLink(address: string): Promise<boolean>;
  removeLink(): Promise<boolean>;
  /** Closes the box without a write. */
  close(): void;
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
  const listeners = new Set<(s: CellActionsState) => void>();
  function set(patch: Partial<CellActionsState>) {
    s = { ...s, ...patch };
    for (const fn of listeners) fn(s);
  }

  const notesOn = () => o.notesOn?.() ?? true;
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing() && !o.saving();

  // ─── Notes of the sheet ───
  let seq = 0;
  async function refresh() {
    const sheet = o.sheetName();
    const mine = ++seq;
    if (!sheet || !notesOn()) {
      if (s.notes !== null) set({ notes: null });
      return;
    }
    let notes: SpreadsheetSheetNotes | null;
    try {
      notes = await o.transport.readNotes(sheet);
    } catch {
      notes = null;
    }
    if (mine === seq) set({ notes });
  }

  // ─── Writes ───
  async function write(call: (base: string) => Promise<SpreadsheetStructureResult>, done: CellActionNoticeKey): Promise<boolean> {
    const sheet = o.sheetName();
    if (!sheet || !canEdit()) {
      if (o.readOnly()) o.notify("canvas_edit_busy_notice", undefined, true);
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

  async function clearContents(): Promise<boolean> {
    const sheet = o.sheetName();
    if (!sheet) return false;
    const areas = (o.selections?.() ?? [o.selection()]).map((r) => ({ firstRow: r.firstRow, firstCol: r.firstCol, lastRow: r.lastRow, lastCol: r.lastCol }));
    return write((base) => o.transport.clearContents(sheet, areas, base), "canvas_contents_cleared");
  }

  async function edit(row: number, col: number, change: SpreadsheetNoteEdit, done: CellActionNoticeKey): Promise<boolean> {
    const sheet = o.sheetName();
    if (!sheet) return false;
    return write((base) => o.transport.editNote(sheet, row, col, change, base), done);
  }

  // ─── Note and link boxes ───
  /** True (after its reason shows) when the format cannot save a note or link (the save would refuse). */
  function refusedOn(e: "note" | "link"): boolean {
    const off = o.refusal?.(e) ?? null;
    if (off) o.notify(off.key, off.params, true);
    return !!off;
  }

  const close = () => {
    if (s.dialog) set({ dialog: null });
  };

  function openComment() {
    if (!canEdit() || refusedOn("note")) return;
    const { row, col } = o.active();
    const c = commentAt(s.notes, row, col);
    set({ dialog: { kind: "comment", row, col, text: c?.text ?? "", exists: !!c, note: c } });
  }

  function openLinkBox() {
    if (!canEdit() || refusedOn("link")) return;
    const { row, col } = o.active();
    const l = linkAt(s.notes, row, col);
    set({ dialog: { kind: "link", row, col, address: l ? inputFromLink(l) : "", exists: !!l } });
  }

  /** Writes `change` on the box's cell and closes the box when written. */
  async function editBox(d: CellNoteDialog, change: SpreadsheetNoteEdit, done: CellActionNoticeKey): Promise<boolean> {
    const ok = await edit(d.row, d.col, change, done);
    if (ok) close();
    return ok;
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
    const link = linkFromInput(address, o.sheetName() ?? "");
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
    const what = cellActionKey(e, o.selection());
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
    saveComment,
    sendReply,
    setResolved,
    deleteComment,
    saveLink,
    removeLink,
    close,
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
