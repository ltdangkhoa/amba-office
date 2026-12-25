/** What typing in the Word page view (`useWordTyping`) needs of the view around it. */
import type { Ref } from "vue";
import type { DisplayList } from "amba-office-render";
import type { WordPort } from "./port";
import type { DocxFormatChange, DocxFragmentInfo, DocxPageLayout } from "./types";
import type { DocCaret } from "./caretNav";
import type { LineAnswers } from "./lineAnswers";
import type { Measure, PageText } from "./pageText";
import type { useWordEditor } from "./useWordEditor";
import type { InList, Tried } from "./useWordList";
import type { TakenFormat } from "./typedFormat";
import type { Sel } from "./useWordSelection";

/** A format waiting at the caret: characters `[at, at + len)` of the typed text get `change`. */
export interface TypedFormat {
  at: number;
  len: number;
  change: DocxFormatChange;
}

export interface WordTypingOptions {
  editor: ReturnType<typeof useWordEditor>;
  /** The end of the view: the file typed in stays the same one until its last writes are done (`finish`). */
  port: Pick<WordPort, "closing" | "saveIdleMs"> & Partial<Pick<WordPort, "host" | "isStale" | "setting">>;
  /** Lays the pages out now (while the view goes away, the editor's own reloads do nothing). */
  layOut: () => Promise<unknown>;
  /** The file has a version the pages were not laid out for, as a text was still to be written. */
  owed?: () => boolean;
  layout: Ref<DocxPageLayout | null>;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  measure: Measure;
  /** The page caret as paragraph and offset of the shown layout. */
  caretPosition: () => { paragraph: number | null; offset: number | null; page?: number } | null;
  /** The page selection in document order (null when collapsed). */
  range: () => [DocCaret, DocCaret] | null;
  setCaret: (c: DocCaret) => void;
  /** Applies a caret key to the page caret (false when not a caret key). */
  navKey: (e: KeyboardEvent) => boolean;
  /** What a caret key makes of the selection `s`; the caret stays (`typingAim`). */
  navFrom?: (s: Sel, e: KeyboardEvent) => Sel | null;
  /** The drawing of the pages read so far, and asks for one. */
  lists?: Ref<ReadonlyMap<number, DisplayList>>;
  readPage?: (page: number) => void;
  /** The page is drawn without its lines, so nothing can be typed on it; and whether there is no caret as the user pressed on one. */
  unlined?: (page: number) => boolean;
  onUnlinedPage?: () => boolean;
  /** What the last caret key needs and is not there: a page, or an answer of the layout. The caret did not move. */
  missing?: () => number | "answer" | null;
  /** Counts the layout's answers, and whether one is on its way (`lineAnswers`). */
  answers?: Pick<LineAnswers, "count" | "pending">;
  /** Takes the caret away: where the last key put it is not known. */
  dropCaret?: () => void;
  /** Enter on an empty paragraph and Backspace at a paragraph's start ask the list first:
   * true when the paragraph was in a list and the key was taken, null when it could not be (`useWordList.key`). */
  listKey?: (kind: "enter" | "backspace", tried: Tried, known: boolean) => Promise<boolean | null>;
  /** Whether `paragraph` of the pages is a list item, as far as the caret there tells (`sure`: or the file, at that
   * number); `listKey` is asked unless it is none. */
  inList?: (paragraph: number, sure: boolean) => InList | Promise<InList>;
  /** Text was typed in the session's paragraph: `inserted` code points at `at`, after `removed`
   * were taken out there (the format bar's pending format follows it). */
  afterEdit?: (e: { paragraph: number; at: number; inserted: number; removed: number; text: string }) => void;
  /** The format bar's format waiting at the caret, with its paragraph: drawn on the text typed
   * under it until the layout shows it. */
  typedFormat?: () => (TypedFormat & { paragraph: number }) | null;
  /** Gives that format to the write chain, which writes it behind the text; null when none waits for typed text. */
  takeFormat?: () => TakenFormat | null;
  /** Writes that format now; the text it waits for is in the file and on the pages. */
  writeFormat?: () => Promise<void>;
  /** `change` waits at the page's caret for the text typed next. */
  holdFormat?: (change: DocxFormatChange) => void;
}
