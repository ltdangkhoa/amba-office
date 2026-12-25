/**
 * The undo steps of the Word page view (`useWordEditor`): what each edit recorded so that ⌘Z
 * can write its other side back and ⌘⇧Z write it again.
 */
import type { DocxFormatChange, DocxHfType, DocxListAction, DocxParaTarget, DocxRange, DocxNewTable, DocxPastedTable, DocxTableEdit, DocxPageSetup } from "./types";

/** One picture edit of the page view: the file's `paragraph` read as `expected`, and which of its inline pictures. */
export type WordImageEdit =
  | { op: "insert"; paragraph: number; expected: string; offset: number; path?: string; bytes?: number[] }
  | { op: "resize"; paragraph: number; expected: string; index: number; widthPt: number }
  | { op: "remove"; paragraph: number; expected: string; index: number };

/** The end of a selection a pasted table replaces: layout paragraph, code point offset and the paragraph text the viewer read. */
export interface WordSelectionEnd {
  paragraph: number;
  offset: number;
  expected: string;
}

/** Where the caret was when the step was made: undone, it goes back there. */
export interface StepPlace {
  paragraph: number;
  offset: number;
}

export type WordEditStep =
  /** Text and splits are undone from their write's snapshot while the file is still what it
   * wrote (byte-exact, so the snapshot undo of the step below still matches), else by
   * writing the inverse. */
  | { kind: "text"; paragraph: number; before: string; after: string; revision?: string | null }
  /** `before`: the paragraph's text before what was typed and written with the split. */
  | { kind: "split"; paragraph: number; at: number; first: string; second: string; before?: string; revision?: string | null }
  /** A join: undone from its revision snapshot, so the second paragraph gets its own
   * properties back (a split would copy the first's style, a heading's onto body text). */
  | { kind: "merge"; paragraph: number; first: string; second: string; revision?: string | null }
  | { kind: "review"; action: "accept" | "reject"; ids: string[] | "all"; revisionId: string }
  /** A format bar action: undone from its revision snapshot, redone by running it again. */
  | { kind: "format"; range: DocxRange; action: DocxFormatChange; revisionId: string; keep?: DocxRange }
  /** A list toggle or level change: undone from its revision snapshot, redone by running it again. */
  | { kind: "list"; range: DocxRange; action: DocxListAction; revisionId: string }
  /** A table edit or page break: undone from its revision snapshot, redone by running it again. */
  | { kind: "table"; edit: DocxTableEdit; target?: DocxParaTarget; revisionId: string }
  /** A picture inserted, resized or removed: undone from its revision snapshot, redone by running it again. */
  | { kind: "image"; edit: WordImageEdit; revisionId: string }
  /** A new table at the caret, empty or pasted: undone from its revision snapshot, redone by running it again. */
  | { kind: "newTable"; paragraph: number; expected: string; offset: number; table: DocxNewTable; to?: WordSelectionEnd; revisionId: string }
  /** A range pasted into the cells of a table from the caret cell: undone from its revision snapshot, redone by running it again. */
  | { kind: "fillTable"; table: number; row: number; col: number; pasted: DocxPastedTable; target?: DocxParaTarget; revisionId: string }
  | { kind: "pageBreak"; paragraph: number; expected: string; offset: number; revisionId: string }
  /** Page setup or a table of contents update: undone from the snapshot, redone by running it again. */
  | { kind: "page"; setup: DocxPageSetup; revisionId: string }
  | { kind: "toc"; revisionId: string }
  /** A header or footer created in a file that had none: undone from the snapshot, redone by creating it again. */
  | { kind: "hf"; hfKind: "header" | "footer"; section?: number; hfType?: DocxHfType; revisionId: string; at?: StepPlace }
  /** "Different first page" turned on or off: undone from the snapshot, redone by setting it again. */
  | { kind: "titlePage"; section?: number; on: boolean; revisionId: string }
  /** Another write (a footnote inserted): undone from the snapshot, redone by `again`. */
  | { kind: "owner"; again: () => Promise<{ revisionId: string | null } | null>; revisionId: string; at?: StepPlace }
  /** A page or column break removed at `at` of `text`; `after` is the text then at
   * `paragraph` (the next paragraph's when the break's own paragraph was `dropped`). Undone
   * from the revision snapshot of the edit (`revision`, renewed by each redo). */
  | { kind: "break"; paragraph: number; at: number; text: string; after: string; dropped: boolean; revision: string | null }
  /** A selection across paragraphs removed, joined into `merged`. */
  | { kind: "range"; range: DocxRange; merged: string; revision: string | null };
