/** What an editor says about its file, for the line of an app. */
import { isReadOnly, type OfficeFile, type OpenFile } from "./openFile";
import { isDocument } from "./panes";
import type { Words } from "./words";

/**
 * `opening`: the file is being opened. `unread`: nothing of it is shown, because it waits for its password or cannot be read.
 * `gone`: it was moved or deleted, and what is shown is the last version read.
 */
export type OfficeState = "opening" | "saved" | "saving" | "not-saved" | "read-only" | "gone" | "unread";

export interface OfficeStateDetails {
  /** Null while the file is being opened, or when it could not be. */
  file: OfficeFile | null;
  /** The state in the person's words; empty when there is nothing to say. */
  text: string;
  /** What else there is to know about it. */
  tip?: string;
  warn: boolean;
  /** Nothing of the file is shown, so there is nothing to make a copy of. */
  unread: boolean;
  /** The file has a password, and saving keeps it. */
  password: boolean;
}

export function stateOf(file: OpenFile): OfficeState {
  if (file.gone) return "gone";
  // Nothing of it is shown, so there is nothing to say about its changes. A text that waits is said all the same.
  if (file.unread && !file.unsaved) return "unread";
  if (isReadOnly(file)) return "read-only";
  if (file.unsaved) return "not-saved";
  return file.saving ? "saving" : "saved";
}

function wordsFor(state: OfficeState, file: OpenFile, { t }: Pick<Words, "t">): { text: string; tip?: string } {
  const document = isDocument(file);
  switch (state) {
    case "gone":
      return { text: t("file_missing"), tip: t("file_gone", { name: file.name }) };
    case "read-only":
      return { text: t("read_only"), tip: t(file.viewOnly ? "read_only_app_tip" : file.readOnly === "format" ? "read_only_format_tip" : "read_only_disk_tip") };
    case "not-saved":
      // The document editors show the text itself, with the reason.
      return { text: t("not_saved"), tip: document ? undefined : t("not_saved_tip") };
    case "saving":
      return { text: t("saving"), tip: t("saving_tip") };
    case "saved":
      return { text: t("saved"), tip: t(document ? "saved_typing_tip" : "saved_tip") };
    default:
      return { text: "" };
  }
}

export function detailsOf(state: OfficeState, file: OpenFile | null, words: Pick<Words, "t">): OfficeStateDetails {
  if (!file) return { file: null, text: "", warn: false, unread: true, password: false };
  const { id, name, folder, format, readOnly, password } = file;
  return { file: { id, name, folder, format, readOnly }, ...wordsFor(state, file, words), warn: state === "gone" || state === "not-saved", unread: file.unread, password };
}
