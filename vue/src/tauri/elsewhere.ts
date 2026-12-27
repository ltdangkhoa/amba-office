/**
 * A file that another program has open cannot be written until it is closed there. The editors word
 * a refused write by its `kind` alone, so for such a file they get another text for theirs.
 */
import type { Office } from "./office";
import type { OpenFile } from "./openFile";
import { isOfficeError } from "./words";

/** The editors' texts for a file that somebody writes: notice, tip, the line while keys wait, and the reason beside a text that waits. */
const BUSY = new Set(["canvas_edit_busy_notice", "canvas_edit_busy_tip", "slides_held_busy", "word_agent_waiting", "word_held_busy"]);

/** A write of `file` has failed. */
export function noteFailure(file: Pick<OpenFile, "openElsewhere">, e: unknown) {
  file.openElsewhere = isOfficeError(e) && e.code === "open_elsewhere";
}

/** A write of the file has ended well, with the answer `done`: other editors of the page read it again. */
export function noteWritten({ file, wrote }: Pick<Office, "file" | "wrote">, done: unknown) {
  file.openElsewhere = false;
  const { fileVersion } = (done ?? {}) as { fileVersion?: unknown };
  if (typeof fileVersion === "string") wrote(fileVersion);
}

/** What stands in place of the editors' text `key`, if anything does. */
export const elsewhereText = ({ file, t }: Pick<Office, "file" | "t">, key: string): string | null => (file.openElsewhere && BUSY.has(key) ? t("error_open_elsewhere") : null);
