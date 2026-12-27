/** One open file as the page knows it, and what an editor says about it. */

/** A file that the app has opened. The page knows its id, not where it is. */
export interface OfficeFile {
  id: string;
  name: string;
  /** The name of its folder. */
  folder: string;
  /** The extension in lower case. */
  format: string;
  /** Why it is read-only: its format, or the disk does not allow writing. */
  readOnly: "format" | "disk" | null;
  /** The parts that the plugin was built without; not there when it has them all. */
  leftOut?: ("pdf" | "legacy" | "encryption")[];
}

/** A cell, from 0, on a sheet by its name. */
export interface CellPlace {
  sheet: string;
  row: number;
  col: number;
}

/** A file in its editor. */
export interface OpenFile extends OfficeFile {
  /**
   * Changes when somebody else changed the file. The grid then reads it again and the editor
   * drops its undo steps, so an own write must not change it.
   */
  outside: string | undefined;
  /** Where its first view starts, for a copy that goes on where its original was. */
  startAt?: CellPlace;
  /** The app shows it without a way to change it (`read-only`). */
  viewOnly: boolean;
  /** The file is not on the disk now. */
  gone: boolean;
  /** A change has been on its way to the file for a moment. */
  saving: boolean;
  /** A text that could not be saved is still in its cell; of a document: that, or its last write failed. */
  unsaved: boolean;
  /** The last write was refused because another program has the file open (`elsewhere`). */
  openElsewhere?: boolean;
  /** Its pane shows no content, but why it cannot be read, or asks for the password. */
  unread: boolean;
  /** It was opened with a password, and saving keeps it. */
  password: boolean;
}

/** Whether the file cannot be changed here, whatever the reason. */
export const isReadOnly = (file: Pick<OpenFile, "readOnly" | "viewOnly">): boolean => file.readOnly !== null || file.viewOnly;

/** A sentence for the person about the file, such as "changed by another program". */
export interface OfficeNotice {
  text: string;
  warn: boolean;
  /** What else there is to know about it. */
  tip?: string;
}

/** The window closes. `since`: when it was asked to, or the last write ended (`performance.now()`). */
export interface Closing {
  since: number;
}
/** A change could not be saved, and its editor has let `text` go. */
export interface Dropped {
  text: string;
}
/** The text of a comment that is not sent, or a text not saved in the box of the cell `place`. */
export type Waiting = string | { value: string; place: string } | null;
/** Saves what is typed and waits for its writes; not true when one failed. `copy`: only a copy is made, so a text the file refused may go on waiting in the editor. */
export type Finish = (closing?: Closing, copy?: boolean) => Promise<boolean | Dropped>;
