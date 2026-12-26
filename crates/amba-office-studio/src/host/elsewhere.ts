/**
 * A file that another program has open cannot be written until it is closed there. The editors word
 * a refused write by its `kind` alone, so for such a file the studio gives another text for theirs.
 */
import { isStudioError, t } from "../i18n";
import type { OpenFile } from "./files";

/** The editors' texts for a file that somebody writes: notice, tip, the line while keys wait, and the reason beside a text that waits. */
const BUSY = new Set(["canvas_edit_busy_notice", "canvas_edit_busy_tip", "slides_held_busy", "word_agent_waiting", "word_held_busy"]);

/** A write of `file` has ended, with `e` when it was refused. */
export function noteWrite(file: Pick<OpenFile, "openElsewhere">, e?: unknown) {
  file.openElsewhere = isStudioError(e) && e.code === "open_elsewhere";
}

/** What stands in place of the editors' text `key`, if anything does. */
export const elsewhereText = (file: Pick<OpenFile, "openElsewhere">, key: string): string | null => (file.openElsewhere && BUSY.has(key) ? t("error_open_elsewhere") : null);
