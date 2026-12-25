/**
 * The cell notes views' contract with their host: plain structural types for a note with its
 * thread of replies, the corners and popover drawn over the grid, and the note or link box.
 * amba-office-render's `noteCorners`, `notePopover` and `CellNoteDialog` fit them as they are.
 */
import type { OverlayBox } from "../grid-controls/gridControls";
import type { HostAction } from "../lib/hostAction";

/** One entry of a note's thread. */
export interface NoteReply {
  author: string;
  text: string;
  /** Written by an agent: the entry gets the host's agent badge. */
  byAgent: boolean;
}

/** A note and its replies. */
export interface NoteThread extends NoteReply {
  /** The thread is resolved: muted, and collapsed to its first entry. */
  done: boolean;
  replies: NoteReply[];
}

/** A note's corner on screen: `agent` adds a dot when an agent wrote the note or a reply, `done` mutes it. */
export type NoteCorner = OverlayBox & { key: string; agent?: boolean; done?: boolean };

/** The note shown in the popover, next to `box`; `hovered` when it is under the pointer (its actions take clicks). */
export interface NotePopover<N extends NoteThread = NoteThread> {
  box: OverlayBox;
  comment: N;
  hovered?: boolean;
}

/** An action on the popover's note (for example "show this cell's history"), run with the note. */
export type NoteAction<N extends NoteThread = NoteThread> = HostAction<N>;

/** What is typed in the box's fields: the note's text, a reply that is not sent, a link's address. */
export interface NoteTyped {
  text?: string;
  reply?: string;
  address?: string;
}

/**
 * What the note or link box edits: a note (its text, and the saved thread when it exists) or a link's
 * address. `typed` waits to be saved and is shown in place of the file's own text.
 */
export type NoteDialogState<N extends NoteThread = NoteThread> =
  | { kind: "comment"; text: string; exists: boolean; note: N | null; typed?: NoteTyped }
  | { kind: "link"; address: string; exists: boolean; typed?: NoteTyped };
