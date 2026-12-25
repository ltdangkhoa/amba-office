/** What stands in a cell, as one text: text typed for a cell is only written when this is still the same. */
import { inputFromLink } from "./cellLink.js";
import type { SpreadsheetCellComment, SpreadsheetSheetNotes } from "./editTransport.js";

/** Each note of the sheet with its thread. Two alike are told apart by nothing, and say so. */
export function signatures(notes: SpreadsheetSheetNotes): Map<SpreadsheetCellComment, string> {
  const plain = notes.comments.map((c) => JSON.stringify([c.author, c.at, c.text, c.replies.map((r) => [r.author, r.at, r.text])]));
  const n = new Map<string, number>();
  for (const p of plain) n.set(p, (n.get(p) ?? 0) + 1);
  return new Map(notes.comments.map((c, i) => [c, `${n.get(plain[i]) === 1 ? "one" : "many"} ${plain[i]}`]));
}

/** The note or link in a cell; null without one. */
export function standing(notes: SpreadsheetSheetNotes, d: { kind: "comment" | "link"; row: number; col: number }): string | null {
  if (d.kind === "link") {
    const l = notes.links.find((x) => d.row >= x.row && d.row <= x.lastRow && d.col >= x.col && d.col <= x.lastCol);
    return l ? inputFromLink(l) : null;
  }
  const c = notes.comments.find((x) => x.row === d.row && x.col === d.col);
  return c ? (signatures(notes).get(c) ?? null) : null;
}
