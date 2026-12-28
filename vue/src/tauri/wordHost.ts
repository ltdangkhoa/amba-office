/** The reads and writes of one document for the Word editor, over the commands of the plugin. */
import { isDocRefusal } from "../word/editErrors";
import type { DocxParagraphEditError, WordHost, WordReads, WordWrites } from "../word";
import { commands, type WordEdit } from "./commands";
import type { Office } from "./office";
import { isOfficeError } from "./words";

/** The editor words what it knows by `kind` and `reason`. Any other error it shows as `message`, so that is in the person's language. */
function worded(e: unknown, documentErrorText: Office["documentErrorText"]): unknown {
  // It also knows what a `.doc` cannot hold, by the code at the start of the message.
  if (isOfficeError(e) && (["conflict", "busy", "refused"].includes(e.kind) || isDocRefusal(e))) return e;
  return { kind: isOfficeError(e) ? e.kind : "failed", message: documentErrorText(e) } as DocxParagraphEditError;
}
function withWords<T extends object>(calls: T, documentErrorText: Office["documentErrorText"]): T {
  const call =
    (f: (...args: unknown[]) => Promise<unknown>) =>
    (...args: unknown[]) =>
      f(...args).catch((e: unknown) => {
        throw worded(e, documentErrorText);
      });
  return Object.fromEntries(Object.entries(calls).map(([name, f]) => [name, call(f)])) as T;
}

export function wordReads(id: string): WordReads {
  return {
    layout: (markup, lines) => commands.wordLayout(id, markup, lines),
    firstPages: (count, markup, lines) => commands.wordLayout(id, markup, lines, count),
    layoutUpdate: (base, partial, markup, lines) => commands.wordLayoutUpdate(id, base, partial, markup, lines),
    page: (page, version, markup, lines) => commands.wordPage(id, page, version, markup, lines),
    hit: (seen, at, markup) => commands.wordHit(id, seen, at, markup),
    step: (seen, step, markup) => commands.wordStep(id, seen, step, markup),
    typedLines: (version, ask, markup, target) => commands.wordTypedLines(id, version, ask, markup, target),
    runFormat: (range, target) => commands.wordFormat(id, range, target),
    pageSetup: (section, version) => commands.wordPageSetup(id, section, version),
    checkParagraph: (paragraph, expected, base, target) => commands.wordCheckParagraph(id, paragraph, expected, base, target),
    checkRange: (range, base) => commands.wordCheckRange(id, range, base),
  };
}

type Writer = Pick<Office, "file" | "signature" | "documentErrorText">;

/** `bytesOf`: the picture picked under a name (`usePictures`). */
export function wordWrites({ file: { id }, signature, documentErrorText }: Writer, bytesOf: (picture: string) => Uint8Array): WordWrites {
  const edit = <T>(change: WordEdit, base: string, target?: Parameters<typeof commands.wordEdit>[3]) => commands.wordEdit<T>(id, change, base, target);
  return withWords<WordWrites>({
    editParagraph: (paragraph, expected, text, base, target, caret, burst) => edit({ kind: "type", paragraph, expected, text, caret, burst }, base, target),
    splitParagraph: (paragraph, expected, offset, base, target, typed) => edit({ kind: "split", at: { paragraph, expected, offset }, text: typed?.text, caret: typed?.caret }, base, target),
    mergeParagraphs: (paragraph, expected, expectedNext, base, target) => edit({ kind: "join", paragraph, expected, expectedNext }, base, target),
    pasteParagraphs: (range, lines, base, target) => edit({ kind: "paste", range, lines }, base, target),
    deleteBreak: (paragraph, expected, offset, drop, base) => edit({ kind: "deleteBreak", at: { paragraph, expected, offset }, drop }, base),
    deleteRange: (range, base) => edit({ kind: "deleteRange", range }, base),
    replaceText: (paragraphs, text, base, target, places) => edit({ kind: "replace", paragraphs, with: text, places }, base, target),
    revert: async (revision, base) => {
      const done = await commands.undo(id, revision, base);
      return { ...done, revisionId: done.revisionId ?? "" };
    },
    restoreParagraphs: (revision, paragraph, expected, count, base) => edit({ kind: "restore", revision, paragraph, expected, count }, base),
    format: (range, change, base, target) => edit({ kind: "format", range, change }, base, target),
    list: (range, action, base, target) => edit({ kind: "list", range, action }, base, target),
    reviewChanges: (action, ids, base) => edit({ kind: "review", action, ids }, base),
    addComment: (range, text, base) => edit({ kind: "addComment", range, text, author: signature() }, base),
    replyComment: (comment, text, base) => edit({ kind: "replyComment", id: comment, text, author: signature() }, base),
    resolveComment: (comment, done, base) => edit({ kind: "resolveComment", id: comment, done }, base),
    deleteComment: (comment, base) => edit({ kind: "deleteComment", id: comment }, base),
    insertNote: (paragraph, offset, expected, note, base) => edit({ kind: "insertNote", at: { paragraph, expected, offset }, note }, base),
    deleteNoteRefs: (paragraph, expected, text, base) => edit({ kind: "deleteNoteRefs", paragraph, expected, text }, base),
    insertImage: async (paragraph, offset, expected, source, base, target) => {
      const bytes = "imagePath" in source ? Array.from(bytesOf(source.imagePath)) : source.bytes;
      return commands.wordInsertPicture(id, { paragraph, expected, offset }, bytes, base, target);
    },
    resizeImage: (paragraph, expected, index, widthPt, base, target) => edit({ kind: "resizePicture", picture: { paragraph, expected, index }, widthPt }, base, target),
    removeImage: (paragraph, expected, index, base, target) => edit({ kind: "removePicture", picture: { paragraph, expected, index } }, base, target),
    editTable: (change, base, target) => edit({ kind: "editTable", edit: change }, base, target),
    insertTable: (paragraph, offset, expected, table, base, target, to) => edit({ kind: "insertTable", at: { paragraph, expected, offset }, to, ...table }, base, target),
    pasteCells: (table, row, col, pasted, base, target) => edit({ kind: "pasteCells", table, row, col, pasted }, base, target),
    insertPageBreak: (paragraph, expected, offset, base) => edit({ kind: "insertPageBreak", at: { paragraph, expected, offset } }, base),
    setPageSetup: (setup, base) => edit({ kind: "pageSetup", setup }, base),
    createHeaderFooter: (part, section, base, pages) => edit({ kind: "addHeaderFooter", part, section, pages }, base),
    setTitlePage: (section, on, base) => edit({ kind: "titlePage", section, on }, base),
    insertPageField: (target, paragraph, offset, expected, field, prefix, base) => edit({ kind: "insertPageField", at: { paragraph, expected, offset }, field, prefix }, base, target),
    updateToc: (base) => edit({ kind: "updateToc" }, base),
    insertToc: (paragraph, expected, offset, base) => edit({ kind: "insertToc", at: { paragraph, expected, offset } }, base),
  }, documentErrorText);
}

/** `watch`: counts the writes (`useDocumentClosing`). */
export const wordHost = (office: Writer, watch: (writes: WordWrites) => WordWrites, bytesOf: (picture: string) => Uint8Array): WordHost => ({ ...wordReads(office.file.id), ...watch(wordWrites(office, bytesOf)) });
