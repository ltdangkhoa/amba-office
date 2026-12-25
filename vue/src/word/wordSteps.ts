/**
 * The undo steps of `useWordEditor` run: each step written again (redo) or its other side written
 * back (undo), through the editor's own writes.
 */
import type { WordHost } from "./port";
import type { DocxFormatChange, DocxHfType, DocxListAction, DocxParagraphEditError, DocxParaTarget, DocxRange, DocxTypedText, DocxNewTable, DocxPastedTable, DocxTableEdit, DocxPageSetup } from "./types";
import type { WordTextKey } from "./wordMessages";
import type { OwnChange, OwnChanges } from "./ownTrail";
import { cpLength } from "./typingModel";
import type { WordEditStep, WordImageEdit, WordSelectionEnd } from "./wordEditStep";

/** A caret (and, with `anchor`, a selection from it to the caret) as paragraph offsets: placed
 * on the new layout, so it covers the same characters whatever moved. */
export interface CaretPlace {
  paragraph: number;
  offset: number;
  anchor?: { paragraph: number; offset: number };
}

/** The place of a selection or caret given as a range. */
export function rangePlace(r: DocxRange): CaretPlace {
  if (r.from === r.to && r.fromOffset === r.toOffset) return { paragraph: r.from, offset: r.fromOffset };
  return { paragraph: r.to, offset: r.toOffset, anchor: { paragraph: r.from, offset: r.fromOffset } };
}

/** Code-point offset just after the changed part of `after` (common prefix/suffix of both). */
export function caretAfterEdit(before: string, after: string): number {
  const a = Array.from(before);
  const b = Array.from(after);
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  let s = 0;
  while (s < a.length - p && s < b.length - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++;
  return b.length - s;
}

/** A list action adds or takes away the item's marker, which moves the caret's place in its
 * line: a caret stays at the same place of the text (by offset), not at the same line position. */
export const staysAt = (r: DocxRange) => (r.from === r.to && r.fromOffset === r.toOffset ? { paragraph: r.from, offset: r.fromOffset } : null);

/** What undoing the removal of `range` does to the paragraphs. */
const putBack = (r: DocxRange): OwnChange => ({ kind: "lines", paragraph: r.from, last: r.from, count: r.to - r.from + 1, first: r.fromText, end: r.toText, head: r.fromOffset, tail: cpLength(r.toText) - r.toOffset });

/** What a write answers here: its undo token, null without one. */
type Written = Promise<{ revisionId: string | null } | null>;

/** The writes of `useWordEditor` the steps use. */
export interface StepWrites {
  run: <T extends { fileVersion: string }>(
    call: (host: WordHost, base: string) => Promise<T>,
    caret: (r: T) => CaretPlace | null,
    join?: boolean,
    deferLayout?: boolean,
    quiet?: (err: DocxParagraphEditError) => boolean,
    change?: (r: T) => OwnChanges,
    undoes?: string,
  ) => Promise<T | null>;
  /** Runs the write that makes the one with this undo token again. */
  again: <T>(revision: string, write: () => T) => T;
  notify: (text: WordTextKey, warn?: boolean) => void;
  writeText: (paragraph: number, expected: string, text: string) => Written;
  writeSplit: (paragraph: number, expected: string, at: number, typed?: DocxTypedText) => Written;
  writeMerge: (paragraph: number, first: string, second: string) => Written;
  writeReview: (action: "accept" | "reject", ids: string[] | "all") => Written;
  writeRevert: (revisionId: string, caret?: CaretPlace | null, change?: OwnChanges) => Written;
  writeFormat: (range: DocxRange, action: DocxFormatChange, keep?: DocxRange) => Written;
  writeList: (range: DocxRange, action: DocxListAction) => Written;
  writeHeaderFooter: (hfKind: "header" | "footer", section?: number, hfType?: DocxHfType) => Written;
  writeTitlePage: (section: number | undefined, on: boolean) => Written;
  writeImage: (edit: WordImageEdit) => Written;
  writeTable: (edit: DocxTableEdit, target?: DocxParaTarget) => Written;
  writePageSetup: (setup: DocxPageSetup) => Written;
  writeUpdateToc: () => Written;
  writeNewTable: (paragraph: number, expected: string, offset: number, table: DocxNewTable, to?: WordSelectionEnd) => Written;
  writeFillTable: (table: number, row: number, col: number, pasted: DocxPastedTable, target?: DocxParaTarget) => Written;
  writePageBreak: (paragraph: number, expected: string, offset: number) => Written;
  writeBreak: (paragraph: number, expected: string, at: number, drop: boolean) => Written;
  writeRange: (range: DocxRange) => Written;
}

/** The function that writes one side of a step. */
export function wordSteps(w: StepWrites) {
  const { run, again, notify, writeText, writeSplit, writeMerge, writeReview, writeRevert, writeFormat, writeList, writeHeaderFooter, writeTitlePage, writeImage, writeTable, writePageSetup, writeUpdateToc, writeNewTable, writeFillTable, writePageBreak, writeBreak, writeRange } = w;

  /** Undo of a break or range deletion. While the file is still exactly what the edit wrote,
   * its snapshot is written back whole (`docx_revert_owner_edit`: byte for byte the file
   * before it); once later writes changed the file (keys typed after it), that is a conflict
   * and only its paragraphs are put back from the snapshot (`docx_restore_paragraphs`). */
  async function restore(revision: string | null, paragraph: number, expected: string, count: number, offset: number, change: OwnChanges) {
    if (!revision) {
      notify("word_type_undo_unavailable", true);
      return null;
    }
    const inverse = () => run((host, base) => host.restoreParagraphs(revision, paragraph, expected, count, base), () => ({ paragraph, offset }), false, false, undefined, () => change);
    return revertOr(revision, { paragraph, offset }, change, inverse);
  }

  /** Writes the snapshot of our write `revision` back while the file is exactly what it wrote;
   * once later writes changed it, `inverse` undoes the edit instead. */
  async function revertOr<T>(revision: string | null | undefined, caret: { paragraph: number; offset: number } | null, change: OwnChanges, inverse: () => Promise<T | null>) {
    if (!revision) return inverse();
    let changed = false;
    const reverted = await run(
      (host, base) => host.revert(revision, base),
      () => caret,
      false,
      false,
      (err) => (changed = err.kind === "conflict"),
      () => change,
      revision,
    );
    return reverted || !changed ? reverted : inverse();
  }

  /** Writes one side of a step; true when it went through. */
  async function apply(step: WordEditStep, forward: boolean): Promise<boolean> {
    if (step.kind === "format") {
      // `keep`: the selection the format was made with, selected again.
      if (!forward) return !!(await writeRevert(step.revisionId, step.keep ? rangePlace(step.keep) : step.action.list ? staysAt(step.range) : null, []));
      const r = await writeFormat(step.range, step.action, step.keep);
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "list") {
      // The label changes width: the caret stays at its place in the text.
      if (!forward) return !!(await writeRevert(step.revisionId, staysAt(step.range), []));
      const r = await writeList(step.range, step.action);
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    // Undone, what was put in leaves the caret where it was put in.
    if (step.kind === "image") {
      if (!forward) return !!(await writeRevert(step.revisionId, step.edit.op === "insert" ? { paragraph: step.edit.paragraph, offset: step.edit.offset } : null));
      const r = await again(step.revisionId, () => writeImage(step.edit));
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "table" || step.kind === "pageBreak") {
      if (!forward) return !!(await writeRevert(step.revisionId, step.kind === "pageBreak" ? { paragraph: step.paragraph, offset: step.offset } : null));
      const r = await again(step.revisionId, () => (step.kind === "table" ? writeTable(step.edit, step.target) : writePageBreak(step.paragraph, step.expected, step.offset)));
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "newTable") {
      if (!forward) return !!(await writeRevert(step.revisionId, { paragraph: step.paragraph, offset: step.offset }));
      const r = await again(step.revisionId, () => writeNewTable(step.paragraph, step.expected, step.offset, step.table, step.to));
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "fillTable") {
      if (!forward) return !!(await writeRevert(step.revisionId));
      const r = await again(step.revisionId, () => writeFillTable(step.table, step.row, step.col, step.pasted, step.target));
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "hf") {
      if (!forward) return !!(await writeRevert(step.revisionId, step.at));
      const r = await again(step.revisionId, () => writeHeaderFooter(step.hfKind, step.section, step.hfType));
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "owner") {
      if (!forward) return !!(await writeRevert(step.revisionId, step.at));
      const r = await again(step.revisionId, step.again);
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "titlePage") {
      if (!forward) return !!(await writeRevert(step.revisionId));
      const r = await writeTitlePage(step.section, step.on);
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "page" || step.kind === "toc") {
      if (!forward) return !!(await writeRevert(step.revisionId, null, step.kind === "page" ? [] : null));
      const r = await again(step.revisionId, () => (step.kind === "page" ? writePageSetup(step.setup) : writeUpdateToc()));
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "review") {
      if (!forward) return !!(await writeRevert(step.revisionId));
      const r = await again(step.revisionId, () => writeReview(step.action, step.ids));
      if (r?.revisionId) step.revisionId = r.revisionId;
      return !!r;
    }
    if (step.kind === "break") {
      if (!forward) return !!(await restore(step.revision, step.paragraph, step.after, step.dropped ? 2 : 1, step.at, step.dropped ? { kind: "split", paragraph: step.paragraph, first: "", second: step.after } : []));
      const res = await writeBreak(step.paragraph, step.text, step.at, step.dropped);
      if (res) step.revision = res.revisionId;
      return !!res;
    }
    if (step.kind === "range") {
      const r = step.range;
      if (!forward) return !!(await restore(step.revision, r.from, step.merged, r.to - r.from + 1, r.fromOffset, putBack(r)));
      const res = await writeRange(r);
      if (res) step.revision = res.revisionId;
      return !!res;
    }
    if (step.kind === "text") {
      if (!forward) return !!(await revertOr(step.revision, { paragraph: step.paragraph, offset: caretAfterEdit(step.after, step.before) }, { kind: "text", paragraph: step.paragraph, text: step.before }, () => writeText(step.paragraph, step.after, step.before)));
      const res = await writeText(step.paragraph, step.before, step.after);
      if (res) step.revision = res.revisionId;
      return !!res;
    }
    const split = (step.kind === "split") === forward;
    const at = step.kind === "split" ? step.at : Array.from(step.first).length;
    if (step.kind === "merge" && !forward && step.revision) return !!(await restore(step.revision, step.paragraph, step.first + step.second, 2, at, { kind: "split", paragraph: step.paragraph, first: step.first, second: step.second }));
    if (step.kind === "split" && !forward) {
      const { paragraph, first, second, before } = step;
      // Typed text written with the split goes back with it.
      const inverse = async () => {
        const merged = await writeMerge(paragraph, first, second);
        return merged && before !== undefined ? writeText(paragraph, first + second, before) : merged;
      };
      const joined: OwnChange = { kind: "merge", paragraph, text: first + second, junction: at };
      const change: OwnChanges = before === undefined ? joined : [joined, { kind: "text", paragraph, text: before }];
      return !!(await revertOr(step.revision, { paragraph, offset: before === undefined ? at : caretAfterEdit(first + second, before) }, change, inverse));
    }
    if (split) {
      const text = step.first + step.second;
      const before = step.kind === "split" ? step.before : undefined;
      const res = before === undefined ? await writeSplit(step.paragraph, text, at) : await writeSplit(step.paragraph, before, at, { text });
      if (res && step.kind === "split") step.revision = res.revisionId;
      return !!res;
    }
    const res = await writeMerge(step.paragraph, step.first, step.second);
    if (res && step.kind === "merge") step.revision = res.revisionId;
    return !!res;
  }

  return apply;
}
