/**
 * The Word paragraph dialog's indents: the readout in points shown in centimetres, and
 * the form turned back into twips (1.27 cm = 720 twips exactly). Only the values the user
 * changed are sent, so a list paragraph's level indent is not written over by accident.
 */
import type { DocxFormatChange, DocxRunFormat } from "./types";

export type SpecialIndent = "none" | "firstLine" | "hanging";

export interface IndentForm {
  /** Centimetres. */
  left: number;
  right: number;
  special: SpecialIndent;
  /** Centimetres, the special indent's size. */
  by: number;
}

/** Word's own indent limit, twips. */
export const MAX_INDENT_TWIPS = 31_680;

export const cmToTwips = (cm: number) => Math.round((cm / 2.54) * 1440);
const ptToCm = (pt: number) => Math.round((pt / 72) * 2.54 * 100) / 100;

/** The form for the readout `f` (a mixed or unread value shows as 0). */
export function indentForm(f: DocxRunFormat | null): IndentForm {
  const first = f?.indentFirst ?? 0;
  return {
    left: ptToCm(f?.indentLeft ?? 0),
    right: ptToCm(f?.indentRight ?? 0),
    special: first > 0 ? "firstLine" : first < 0 ? "hanging" : "none",
    by: ptToCm(Math.abs(first)),
  };
}

/** The signed first-line value of `f`, twips. */
function firstTwips(f: IndentForm): number {
  if (f.special === "none") return 0;
  const v = cmToTwips(f.by);
  return f.special === "hanging" ? -v : v;
}

/** Whether every value of `f` is a number Word accepts. */
export function indentValid(f: IndentForm): boolean {
  return [f.left, f.right, f.by].every((v) => Number.isFinite(v) && Math.abs(cmToTwips(v)) <= MAX_INDENT_TWIPS) && f.by >= 0;
}

/** The format action for the values changed from `before` to `after`; null when nothing changed. */
export function indentChange(before: IndentForm, after: IndentForm): DocxFormatChange | null {
  const out: DocxFormatChange = {};
  if (cmToTwips(after.left) !== cmToTwips(before.left)) out.leftIndent = cmToTwips(after.left);
  if (cmToTwips(after.right) !== cmToTwips(before.right)) out.rightIndent = cmToTwips(after.right);
  if (firstTwips(after) !== firstTwips(before)) out.firstLine = firstTwips(after);
  return Object.keys(out).length ? out : null;
}
