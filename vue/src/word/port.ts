/**
 * What the Word page view asks of its host. The view lays out nothing and writes nothing itself:
 * the host's engine reads and writes the file, and the host brings its texts, dialogs and
 * settings. A host makes one port for each view, in the view's setup, and gives it to the parts
 * below with `provideWordPort`.
 *
 * Every read and write goes to the file shown when it starts: the view asks `host()` for each
 * one and keeps none, so a write that waited never lands in the wrong file.
 */
import type { OfficeLocale } from "amba-office-render";
import { inject, provide, type Component, type InjectionKey, type MaybeRefOrGetter, type Ref } from "vue";
import type { ToolbarSetup } from "../tool-tabs";
import type { OfficeViewer } from "../document/viewer";
import type { DocumentClosing, DocumentDialog, DocumentFile, DocumentFonts, DocumentHostMark, DocumentMenuItem, DocumentMenuRequest, DocumentPlaceHistory, DocumentTarget, DocumentTargetResult, OwedText } from "../document/host";
import type {
  DocxBreakDeleteResult,
  DocxCommentResult,
  DocxFillResult,
  DocxFormatChange,
  DocxFormatResult,
  DocxHeaderFooterResult,
  DocxHfType,
  DocxImageResult,
  DocxImageSource,
  DocxLayoutUpdate,
  DocxListAction,
  DocxNewTable,
  DocxNewTableResult,
  DocxNoteDeleteResult,
  DocxNoteResult,
  DocxPageBreakResult,
  DocxPageEditResult,
  DocxPageFieldKind,
  DocxPageFieldResult,
  DocxPageLayout,
  DocxPageReadout,
  DocxPageSetup,
  DocxParagraphCheck,
  DocxParagraphEditResult,
  DocxParagraphMergeResult,
  DocxParagraphSplitResult,
  DocxParaTarget,
  DocxPastedTable,
  DocxPasteResult,
  DocxPasteRun,
  DocxRange,
  DocxRangeDeleteResult,
  DocxReplaceParagraph,
  DocxReplaceResult,
  DocxTypedPlace,
  DocxRevertResult,
  DocxReviewResult,
  DocxRunFormat,
  DocxSelectionEnd,
  DocxTableEdit,
  DocxTableResult,
  DocxTitlePageResult,
  DocxTypedText,
} from "./types";

/** Which text a place is looked for in: the headers and footers while they are edited, else the rest. */
export type WordArea = "text" | "headersAndFooters";

/** A place in the text lines, asked for by its offset. */
export interface WordPlaceRef {
  paragraph: number;
  offset: number;
  side: "before" | "after";
  page: number;
}
export interface WordStep {
  from: WordPlaceRef;
  by: "char" | "word" | "line" | "page" | "lineEdge" | "storyEdge" | "documentEdge" | "wordAt" | "paragraphAt" | "place";
  /** Not needed for `wordAt`, `paragraphAt` and `place`. */
  dir?: "back" | "forward";
  goalX?: number;
  /** By `page`: how far, in points. */
  distance?: number;
  area: WordArea;
}
export interface WordAnswerPlace extends WordPlaceRef {
  piece: number;
  line: number;
  index: number;
  x: number;
}
/** `from` is `to` but for a range (`wordAt`, `paragraphAt`). Not `exact`: an x is an estimate, or the end is the nearer one of text whose places are not known. */
export interface WordAnswer {
  generation: number;
  from: WordAnswerPlace;
  to: WordAnswerPlace;
  exact: boolean;
}

/** A place in the texts of a `WordTypedAsk`: the text by its index, and composed characters (NFC) of it. */
export interface WordTypedPlace {
  text: number;
  offset: number;
  /** At the end of a line that goes on in the next one. */
  before?: boolean;
}
export interface WordTypedRange {
  text: number;
  start: number;
  end: number;
}
/** Typed texts in place of `count` paragraphs of the file from `first` on. */
export interface WordTypedAsk {
  first: number;
  count: number;
  /** What the paragraphs say in the version asked about: all of them, or the first and the last one. */
  expected: string[];
  texts: string[];
  /** Behind what was typed: of two equal characters it tells which one is new. */
  caret: WordTypedPlace;
  /** Where in the first of `expected` a selection over several paragraphs began that was typed over: a typed letter can be the first one of the text that went. */
  cut?: number;
  /** A format chosen for text typed next, and the characters that have it. An `end` behind the last character of its text
   * counts on through the texts after it: text typed behind an Enter is like the one before it. */
  format?: { range: WordTypedRange; change: DocxFormatChange };
  /** Still composed by an input method. */
  composing?: WordTypedRange;
  /** Page and column breaks that go: `paragraph` is an index of the paragraphs replaced, `drop`: it holds nothing else and goes too. */
  breaks: { paragraph: number; offset: number; drop?: boolean }[];
  /** The page of a header or footer, whose fields differ from page to page. */
  page?: number;
}

/** The reads of one file. A refusal rejects with a `DocxViewError` or a `DocxParagraphEditError`. */
export interface WordReads {
  /** The page layout; `markup`: with tracked changes shown; `lines`: with text lines, here and in the reads below. */
  layout(markup?: boolean, lines?: boolean): Promise<DocxPageLayout>;
  /** The first `count` pages of a file not laid out yet (`partial` set), else the whole layout. */
  firstPages(count: number, markup?: boolean, lines?: boolean): Promise<DocxPageLayout>;
  /** The layout as an update of the one the view holds (`basePartial`: only its first pages). */
  layoutUpdate(baseVersion: string, basePartial: boolean, markup?: boolean, lines?: boolean): Promise<DocxLayoutUpdate>;
  /** The display list bytes of one page of `version`; `lines`: after its text lines. */
  page(page: number, version: string, markup?: boolean, lines?: boolean): Promise<ArrayBuffer | Uint8Array>;
  /** Asked of the layout that goes by `seen`: the place a point means; null without text there. */
  hit?(seen: string, at: { page: number; x: number; y: number; area: WordArea }, markup?: boolean): Promise<WordAnswer | null>;
  /** Asked of the same: where a step leads that the lines do not tell. */
  step?(seen: string, step: WordStep, markup?: boolean): Promise<WordAnswer | null>;
  /** The lines typed text will have, before the file `version` has it (`AMBT` bytes); nothing is written. Rejects where
   * the engine has none. Without this read typed text stands in the lines of the page until it is written. */
  typedLines?(version: string, ask: WordTypedAsk, markup?: boolean, target?: DocxParaTarget): Promise<ArrayBuffer | Uint8Array>;
  /** The format at a caret or over a selection. */
  runFormat(range: DocxRange, target?: DocxParaTarget): Promise<DocxRunFormat>;
  /** The page of one section (1-based; null: the last). */
  pageSetup(section: number | null, version: string): Promise<DocxPageReadout>;
  /** Whether a paragraph, read as `expected`, may be edited; rejects as the edit would. */
  checkParagraph(paragraph: number, expected: string, base: string, target?: DocxParaTarget): Promise<DocxParagraphCheck>;
  /** Whether a selection may be removed. */
  checkRange(range: DocxRange, base: string): Promise<{ fileVersion: string; text: string }>;
}

/** The calls that write nothing: all that a viewer may make. */
export const WORD_READS: Record<keyof Required<WordReads>, true> = {
  layout: true, firstPages: true, layoutUpdate: true, page: true, hit: true, step: true, typedLines: true, runFormat: true, pageSetup: true, checkParagraph: true, checkRange: true,
};

/**
 * The writes of one file. Each is based on the version `base` the view has seen, is refused when
 * the file has another one by then, and answers with the version it wrote.
 */
export interface WordWrites {
  /** `caret`: where typed text ends, for the format it takes; `burst`: writes of one id are one revision. */
  editParagraph(paragraph: number, expected: string, text: string, base: string, target?: DocxParaTarget, caret?: number, burst?: string): Promise<DocxParagraphEditResult>;
  splitParagraph(paragraph: number, expected: string, at: number, base: string, target?: DocxParaTarget, typed?: DocxTypedText): Promise<DocxParagraphSplitResult>;
  mergeParagraphs(paragraph: number, expected: string, expectedNext: string, base: string, target?: DocxParaTarget): Promise<DocxParagraphMergeResult>;
  pasteParagraphs(span: DocxRange, lines: DocxPasteRun[][], base: string, target?: DocxParaTarget): Promise<DocxPasteResult>;
  deleteBreak(paragraph: number, expected: string, at: number, drop: boolean, base: string): Promise<DocxBreakDeleteResult>;
  deleteRange(range: DocxRange, base: string): Promise<DocxRangeDeleteResult>;
  /** `places`: new texts of several paragraphs in place of matches, all of them or none. */
  replaceText(paragraphs: DocxReplaceParagraph[], text: string, base: string, target?: DocxParaTarget, places?: DocxTypedPlace[]): Promise<DocxReplaceResult>;
  /** Puts the file back as it was before the write `revisionId`; a conflict once it was changed since. */
  revert(revisionId: string, base: string): Promise<DocxRevertResult>;
  /** Puts `count` paragraphs back as they were before the write `revisionId`. */
  restoreParagraphs(revisionId: string, paragraph: number, expected: string, count: number, base: string): Promise<{ fileVersion: string; revisionId: string | null; text: string }>;
  format(range: DocxRange, action: DocxFormatChange, base: string, target?: DocxParaTarget): Promise<DocxFormatResult>;
  list(range: DocxRange, action: DocxListAction, base: string, target?: DocxParaTarget): Promise<DocxFormatResult>;
  reviewChanges(action: "accept" | "reject", ids: string[] | "all", base: string): Promise<DocxReviewResult>;
  addComment(range: DocxRange, text: string, base: string): Promise<DocxCommentResult>;
  replyComment(id: string, text: string, base: string): Promise<DocxCommentResult>;
  resolveComment(id: string, done: boolean, base: string): Promise<DocxCommentResult>;
  deleteComment(id: string, base: string): Promise<DocxCommentResult>;
  insertNote(paragraph: number, offset: number, expected: string, kind: "footnote" | "endnote", base: string): Promise<DocxNoteResult>;
  deleteNoteRefs(paragraph: number, expected: string, text: string, base: string): Promise<DocxNoteDeleteResult>;
  insertImage(paragraph: number, offset: number, expected: string, source: DocxImageSource, base: string, target?: DocxParaTarget): Promise<DocxImageResult>;
  resizeImage(paragraph: number, expected: string, index: number, widthPt: number, base: string, target?: DocxParaTarget): Promise<DocxFormatResult>;
  removeImage(paragraph: number, expected: string, index: number, base: string, target?: DocxParaTarget): Promise<DocxFormatResult>;
  editTable(edit: DocxTableEdit, base: string, target?: DocxParaTarget): Promise<DocxTableResult>;
  insertTable(paragraph: number, offset: number, expected: string, table: DocxNewTable, base: string, target?: DocxParaTarget, to?: DocxSelectionEnd): Promise<DocxNewTableResult>;
  pasteCells(table: number, row: number, col: number, pasted: DocxPastedTable, base: string, target?: DocxParaTarget): Promise<DocxFillResult>;
  insertPageBreak(paragraph: number, expected: string, offset: number, base: string): Promise<DocxPageBreakResult>;
  setPageSetup(setup: DocxPageSetup, base: string): Promise<DocxPageEditResult>;
  createHeaderFooter(kind: "header" | "footer", section: number | undefined, base: string, type?: DocxHfType): Promise<DocxHeaderFooterResult>;
  setTitlePage(section: number | undefined, on: boolean, base: string): Promise<DocxTitlePageResult>;
  insertPageField(target: DocxParaTarget, paragraph: number, offset: number, expected: string, kind: DocxPageFieldKind, prefix: string, base: string): Promise<DocxPageFieldResult>;
  updateToc(base: string): Promise<DocxPageEditResult>;
  insertToc(paragraph: number, expected: string, offset: number, base: string): Promise<DocxPageEditResult>;
}

/** The reads and writes of the file shown when the host was asked for them. */
export interface WordHost extends WordReads, WordWrites {}

export type WordFile = DocumentFile;
export type WordOwedText = OwedText;
export type WordClosing = DocumentClosing;
export type WordMenuItem = DocumentMenuItem;
/** A mark of the host's on a page. Its look is the host's: the class `word-page-mark--<kind>`. */
export type WordHostMark = Omit<DocumentHostMark, "kind"> & { kind: string };

export type WordTarget = DocumentTarget;
export type WordTargetResult = DocumentTargetResult;
export type WordMenuRequest = DocumentMenuRequest;

/** What the host's own features see of the view. */
export interface WordExtrasView<K extends string = string> {
  layout: Ref<DocxPageLayout | null>;
  root(): HTMLElement | null;
  /** Scrolls so point `yPt` of `page` sits a third down the view. */
  reveal(page: number, yPt: number): void;
  /** The user types now. */
  userBusy(): boolean;
  /** The file is shown read-only. */
  locked(): boolean;
  /** Shows a warning in the view's bar. */
  notice(key: K): void;
}

/** The host's own features in the view: marks on the pages, menu entries and a paragraph's history. */
export interface WordExtras {
  marksFor(page: number): WordHostMark[];
  /** Entries for a right-clicked paragraph (1-based; null off a paragraph). */
  menuItems(paragraph: number | null): WordMenuItem[];
  history: DocumentPlaceHistory;
}

/** What the view remembers for every file; `copiedList`: the mark of the list copied last, which has none of its text. */
export type WordSetting = "markup" | "comments" | "copiedList";

/** The box of a new comment on the paragraph that `key` names, or of a reply to the comment that it names. */
export interface WordCommentBox {
  kind: "comment" | "reply";
  key: string;
  /** Whom the reply answers, for the host's own words. */
  author?: string;
  /** The words that the new comment is on, for the same. */
  words?: string;
}

/** What is typed in the comment boxes of one file and not sent. Nothing here sends it. */
export interface WordUnsent {
  /** The text of `box`, "" without one; reactive. */
  read(box: WordCommentBox): string;
  /** After every input. "" takes the text away: the file has it, or it was cancelled. */
  keep(box: WordCommentBox, text: string): void;
  /** The paragraph of a new comment reads otherwise now, by the user's own typing: its text goes on in the box `to`.
   * Other text that waited there is offered to be copied. */
  move(from: WordCommentBox, to: WordCommentBox): void;
  /** Whether the file still has the paragraph or the comment that a key names: text of any other one has no box and is offered to be copied. */
  only(kind: WordCommentBox["kind"], stands: (key: string) => boolean): void;
  /** Whom the file names for a comment of this user; null: not known now. */
  author?(): string | null;
  /** The text of `box` is on its way to the file (undefined: refused); returns what was on its way before. Kept with
   * the text: the answer may never come. */
  sent?(box: WordCommentBox, now: WordSent | undefined): WordSent | undefined;
  /** The file was read; `count`: how often the place that a key names has `text` by `author`, null when that is not
   * certain. Sent text that the file has by now for certain goes from its box, so that nobody sends it twice. */
  landed?(kind: WordCommentBox["kind"], count: (key: string, text: string, author: string) => number | null): void;
}

/** A sent comment or reply: its text, whom the file names for it, and how often its place had it from them before.
 * Null: not known for certain, so nothing says later that it landed. */
export interface WordSent {
  text: string;
  author: string | null;
  before: number | null;
}

export interface WordPort<K extends string = string> {
  file: WordFile;
  /** The reads and writes of the file shown now; null without one. */
  host(): WordHost | null;
  /** A read's error as text. */
  errorText(e: unknown): string;
  /** The read was refused because the file has changed. */
  isStale(e: unknown): boolean;
  /** The host's texts. */
  t: (key: K, params?: Record<string, string | number>) => string;
  /**
   * How a person writes numbers: the sizes in the bar and in the dialogs are shown and read so. Without it the
   * bar shows a point, and the dialogs have the browser's number fields.
   */
  locale?(): OfficeLocale;
  /** Whether another writer holds the file now. Call it in setup. */
  useBusy(): { busy: Ref<boolean> };
  closing: WordClosing;
  /**
   * The unsent comments of the file shown now. What it returns stays with that file while a comment is
   * being sent and another file is opened. Without it they live as long as the window.
   */
  unsent?(): WordUnsent;
  /** Null when nothing is remembered, or it cannot be read. */
  setting: { load(name: WordSetting): string | null; save(name: WordSetting, value: string): void };
  /** Puts the entries of the right-click menu into the host's groups. */
  groupMenu(items: WordMenuItem[]): WordMenuItem[];
  /** Clears a shown place on Escape or a click elsewhere, while `active`. Call it in setup. */
  useHighlightDismiss(active: Ref<boolean>, clear: () => void): void;
  dialog: DocumentDialog;
  /** Picks a picture the host can read. Props: `title`; events: `pick` (its path), `close`. Null: the view does not offer one. */
  PicturePicker: Component | null;
  /** The zoom buttons. Props: `prefix`, `percent`, `fit`, `fitLabel`; events: `step`, `fit`; slot: the page number. */
  ZoomCluster: Component;
  /** Where page number and zoom go when the host shows them outside the view; null: in the view's bar. */
  barEnd: Ref<HTMLElement | null> | null;
  /** Commands the host hides, moves and adds in the toolbar; absent: the editor's own order. */
  toolbar?: MaybeRefOrGetter<ToolbarSetup | undefined>;
  /** The file is only shown, without any bar of the editor: the host drives it with the handle `view`. */
  viewer?: MaybeRefOrGetter<OfficeViewer | undefined>;
  /** The host's own features. Call it once, in setup. */
  extras(view: WordExtrasView<K>): WordExtras;
  /** Classes of the host's own on the place it asked for: on the marks over a quote, on a whole page. */
  placeClass?: { mark?: string; page?: string };
  /** Milliseconds without a key before typed text is written; absent: the editor's own. */
  saveIdleMs?: number;
  /** Counts what a leak check watches. */
  live?: { layout(l: DocxPageLayout): void; page(list: object): void };
  /** Shows the mounted view to tests in the running app; returns what hides it again. Development builds only. */
  debug?(view: WordDebugView): () => void;
}

/** The mounted view as the tests see it. */
export interface WordDebugView {
  el: HTMLElement | null;
  layout: Ref<DocxPageLayout | null>;
  [part: string]: unknown;
}

/** A place in the text: the paragraph's layout index and code points into its text. */
export interface WordProbePlace {
  paragraph: number;
  offset: number;
}

/** An end of the selection and where it is drawn: `line` counts in the probe's `lines(page)`. */
export interface WordProbeEnd extends WordProbePlace {
  page: number;
  line: number;
}

/** A line as it is drawn, points. */
export interface WordProbeLine {
  paragraph: number | null;
  /** The number or bullet in front of a list item, "" for none; no part of `text` and `chars`. */
  label: string;
  /** Where the label is drawn: from its left edge to where the item's text starts; null for none. */
  labelBox: { x0: number; x1: number } | null;
  text: string;
  x0: number;
  x1: number;
  top: number;
  bottom: number;
  /** Every character of `text` as it is drawn. */
  chars: Array<{ ch: string; x0: number; x1: number }>;
}

/** What tests in the running app read of a view, without knowing its parts. */
export interface WordProbe {
  /** The text of every paragraph of the layout, by its index. */
  paragraphs(): Map<number, string>;
  /** The lines of a page as they are drawn; null while the page is not decoded. */
  lines(page: number): WordProbeLine[] | null;
  /** Where a click puts the caret at `offset`, client px; null while that page is not drawn. */
  point(paragraph: number, offset: number): { page: number; x: number; y: number } | null;
  caret(): WordProbePlace | null;
  /** The selection in document order; null when there is none. */
  selection(): { from: WordProbeEnd; to: WordProbeEnd } | null;
  /** The edits refused so far, newest last. */
  refusals(): Array<{ at: number; key?: string; reason?: string; detail?: string }>;
}

const KEY: InjectionKey<WordPort> = Symbol("wordPort");

/** Gives the port to the components below. */
export function provideWordPort<K extends string>(port: WordPort<K>): void {
  provide(KEY, port as unknown as WordPort);
}

/** The view's port; `K`: the host's text keys. */
export function useWordPort<K extends string = string>(): WordPort<K> {
  const port = inject(KEY, null);
  if (!port) throw new Error("No Word port is provided.");
  return port as unknown as WordPort<K>;
}

export type WordFonts = DocumentFonts;

export { documentFonts as wordFonts, installDocumentFonts as installWordFonts } from "../document/fonts";
