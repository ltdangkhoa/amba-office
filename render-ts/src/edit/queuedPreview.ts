/**
 * Shows the texts of commits in their cells: of those that wait for the write before them, and of the
 * one being written until the grid has it. A text follows its cell, and goes when it is refused or
 * given up, and while its cell is not known for certain. With no commit nothing is done.
 */
import type { Commit } from "./cellEditorTypes.js";
import type { EditPreview, PendingCell } from "./editHistory.js";

export function createQueuedPreview(o: {
  /** The commits not finished, in order. */
  commits: readonly Commit[];
  preview?: (cells: PendingCell[]) => EditPreview;
  /** Whether a commit is of the file and the sheet shown, and its cell is surely the one at its address. */
  here: (c: Commit) => boolean;
}) {
  const shown = new Map<Commit, { row: number; col: number; preview: EditPreview }>();

  /** Not one whose check has not said yes: it may never be written. */
  const wants = (c: Commit) => (c.waited || c.sent) && !c.answered && !c.refused && !c.dropped && (!c.verdict || !!c.allowed || c.sent) && c.track.theirs === undefined && o.here(c);

  /** `again`: the sheet was read again. */
  function follow(again = false) {
    if (!o.preview || (!o.commits.length && !shown.size)) return;
    // Of several texts of one cell the last one counts.
    const last = new Map(o.commits.filter(wants).map((c) => [`${c.cell.row}:${c.cell.col}`, c]));
    const wanted = [...last.values()];
    for (const [c, at] of shown) {
      if (!again && wanted.includes(c) && at.row === c.cell.row && at.col === c.cell.col) continue;
      shown.delete(c);
      at.preview.drop();
    }
    for (const c of wanted) {
      if (shown.has(c)) continue;
      const { row, col } = c.cell;
      shown.set(c, { row, col, preview: o.preview([{ row, col, value: c.value, ...(c.numbers ? { numbers: c.numbers } : {}) }]) });
    }
  }

  /** The write of a commit begins: what it shows, for `EditHistory.write`. */
  function send(c: Commit): EditPreview | undefined {
    c.sent = true;
    if (!o.preview) return undefined;
    follow();
    const end = (how: (p: EditPreview) => void) => {
      c.answered = true;
      const at = shown.get(c);
      shown.delete(c);
      if (at) how(at.preview);
    };
    return { settle: (version) => end((p) => p.settle(version)), drop: () => end((p) => p.drop()) };
  }

  return { follow, send };
}
