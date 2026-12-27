/** Somebody else writes an open file, past the editor on the screen: for the shared scenarios that ask for such a writer. */
import type { SheetOp } from "amba-office-render";
import { byTestId } from "amba-office-qa/dom";
import type { QaDocument } from "amba-office-qa/host";
import { commandOf } from "amba-office-qa/ipc";
import { commands, deckCommands } from "amba-office-vue/tauri/internal";
import { language } from "../src/i18n";
import { past } from "./host";

type DeckEdit = Parameters<typeof deckCommands.edit>[1];
type WordEdit = Parameters<typeof commands.wordEdit>[1];
type WordTarget = Parameters<typeof commands.wordEdit>[3];

const inWord = (f: QaDocument, edit: WordEdit, base: string, target?: WordTarget) => past(f, (id) => commands.wordEdit<{ fileVersion: string }>(id, edit, base, target));
const inDeck = (f: QaDocument, edit: DeckEdit, base: string) => past(f, (id) => deckCommands.edit(id, edit, base));

/** The line under the tabs while it says something. It offers what a file did not get. */
export function keptNotice(): HTMLElement | null {
  const notice = byTestId("studio-notice");
  return notice?.querySelector("span")?.textContent?.trim() ? notice : null;
}

export const wordWriter = {
  setText: (f: QaDocument, paragraph: number, expected: string, text: string, base: string) => inWord(f, { kind: "type", paragraph, expected, text }, base),
  remove: (f: QaDocument, paragraph: number, expected: string, next: string, base: string) =>
    inWord(f, { kind: "deleteRange", range: { from: paragraph, fromText: expected, fromOffset: 0, to: paragraph + 1, toText: next, toOffset: 0 } }, base),
  // Typed before the paragraph's text, with an Enter behind it: one write.
  insertBefore: (f: QaDocument, paragraph: number, expected: string, added: string, base: string, part?: string) =>
    inWord(f, { kind: "split", at: { paragraph, expected, offset: Array.from(added).length }, text: added + expected }, base, part ? { kind: "part", part } : undefined),
  insertRow: (f: QaDocument, table: number, at: number, base: string) => inWord(f, { kind: "editTable", edit: { kind: "insertRows", table, at, count: 1, side: "above" } }, base),
  keptNotice,
};

/** Slides count from 1. */
export const deckWriter = {
  setText: (f: QaDocument, slide: number, shapeId: number, para: number, text: string, base: string) => inDeck(f, { kind: "text", at: { slide, shapeId, cell: null, para }, text }, base),
  deleteShape: (f: QaDocument, slide: number, shapeId: number, base: string) => inDeck(f, { kind: "delete", shape: { slide, shapeId } }, base),
  setNotes: (f: QaDocument, slide: number, text: string, base: string) => inDeck(f, { kind: "notes", slide, text }, base),
  /** Behind column `col`, from 0. */
  addColumn: (f: QaDocument, slide: number, shapeId: number, col: number, base: string) => inDeck(f, { kind: "editTable", shape: { slide, shapeId }, action: "col_right", row: 0, col }, base),
  keptNotice,
};

/** Holds the next `command` of the page until `write` has run. */
const beforeNext = (command: string) => (write: () => Promise<unknown>) => {
  const orig = window.fetch;
  let sent = false;
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    if (!sent && commandOf(input) === command) {
      sent = true;
      await write();
    }
    return orig.call(window, input, init);
  };
  return { sent: () => sent, off: () => void (window.fetch = orig) };
};

export const cellWriter = {
  beforeNext: beforeNext("edit_cells"),
  setCell: (f: QaDocument & { sheet: string }, row: number, col: number, value: string, base: string) =>
    past(f, (id) => commands.editCells(id, f.sheet, [{ row, col, value }], base, language.value)),
  keptNotice,
};

export const tabWriter = {
  beforeNext: beforeNext("change_sheets"),
  change: (f: QaDocument, ops: SheetOp[], base: string) => past(f, (id) => commands.changeSheets(id, ops, base)),
  keptNotice,
};
