/**
 * What the Word pages are made of, as the host's engine sends them (JSON). Pages and paragraphs
 * are 0-based, rectangles in page points (y down), offsets in code points unless said otherwise.
 */

// The pages

/** A rectangle on a page, points (y down). */
export interface DocxPtRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface DocxPageInfo {
  width: number;
  height: number;
  /** The number a `PAGE` field shows (section restarts and formats applied). */
  label: string;
  /** 0-based section of the page. */
  section?: number;
  /** Which header/footer set the page uses: 0 default, 1 first page, 2 even pages. */
  hfSlot?: number;
  /** The page's section has "different first page" on. */
  titlePage?: boolean;
  /** Where the body's text ends, above the footer and footnotes (points). */
  bodyBottom?: number;
}

export interface DocxHeadingInfo {
  paragraph: number;
  /** 1-based outline level. */
  level: number;
  label: string | null;
  text: string;
  page: number;
  y: number;
}

export interface DocxFragmentInfo {
  paragraph: number;
  page: number;
  rect: DocxPtRect;
  /** Characters `start..end` of the paragraph (Unicode scalar values) on this page. */
  start: number;
  end: number;
  text: string;
  /** The same characters as the text lines count, as an edit names them; only in a layout with
   * text lines. `start` and `end` count what the page shows. */
  textRange?: [number, number];
  /** The text of `textRange`, when it is not `text`. Both have the letters and field numbers of
   * the file; a copy takes those shown from the page's glyph runs. */
  ownText?: string;
  /** The paragraph's alignment; absent when left-aligned. */
  align?: "center" | "right" | "justify" | "distributed";
  /** In a table cell: the cell's box inside its border lines. */
  cell?: DocxPtRect;
  /** A list item's first piece: where its text starts after the label. */
  textX?: number;
  /** Tab stops when not only the default 0.5" ones. */
  tabs?: DocxTabs;
  /** A piece without text: its paragraph mark. */
  mark?: DocxMark;
  /** Space between the paragraph and the one an Enter splits off it, points; absent when 0. */
  splitGap?: number;
  /** All lines of the paragraph stay on one page; absent when they need not. */
  keepLines?: boolean;
  /** The paragraph stays on the page of the next one; absent when it need not. */
  keepNext?: boolean;
  /** A line of the paragraph may stand alone on a page (no widow control); absent when none may. */
  loneLines?: boolean;
  /** Inline pictures of this piece: each is one character of the text (U+FFFC) that the
   * page paints as an image, not a glyph. `at` is its index in the paragraph text; `x0`/`x1` its
   * left and right, `top` its top and `baseline` its line's baseline (its bottom), points. */
  objects?: DocxInlineObject[];
}

/** An inline picture's place on its page (`DocxFragmentInfo.objects`). */
export interface DocxInlineObject {
  at: number;
  /** `at` as the text lines count; only in a layout with text lines. */
  textAt?: number;
  x0: number;
  x1: number;
  top: number;
  baseline: number;
}

/** An empty paragraph's mark on its page: text typed into it is
 * drawn in this font and the caret stands at `x` on this baseline, as the next layout has it. */
export interface DocxMark {
  /** CSS font, as the page's glyph runs name it. */
  font: string;
  size: number;
  x: number;
  baseline: number;
}

/** A paragraph's tab stops on its page, points. */
export interface DocxTabs {
  /** Custom stops, left to right: page x and alignment. */
  stops: Array<[number, "left" | "center" | "right" | "decimal"]>;
  /** Default stops every `interval` points from the box's left, after the custom ones. */
  interval: number;
  /** A hanging indent's implicit stop (first line only). */
  hang?: number;
}

/** What a tracked change does. */
export type DocxRevisionKind =
  | "insert"
  | "delete"
  | "moveFrom"
  | "moveTo"
  | "paragraphInsert"
  | "paragraphDelete"
  | "format"
  | "paragraphFormat"
  | "rowInsert"
  | "rowDelete"
  | "tableFormat";

/** A tracked change of the body, placed in the layout's paragraph text (code points). */
export interface DocxRevision {
  /** `w:id`: what accept and reject address. */
  id: string;
  kind: DocxRevisionKind;
  author: string;
  date: string | null;
  paragraph: number;
  /** Last paragraph it touches (a table row's last one). */
  lastParagraph: number;
  start: number;
  end: number;
  /** `start` and `end` as the text lines count; only in a layout with text lines. */
  textRange?: [number, number];
  /** The changed text, shortened. */
  text: string;
  /** Author colour index (`REVISION_COLORS`). */
  color: number;
}

/** A comment of the file: `start` / `end` are `[paragraph, offset]` in the layout's text, null without markers. */
export interface DocxComment {
  /** `w:id`: what the actions and `#comment=` refs address. */
  id: string;
  author: string;
  initials: string;
  date: string | null;
  text: string;
  /** The comment this one replies to. */
  parent: string | null;
  /** Resolved (a reply follows its thread). */
  done: boolean;
  start: [number, number] | null;
  end: [number, number] | null;
  /** Both as the text lines count; only in a layout with text lines. */
  textStart?: [number, number];
  textEnd?: [number, number];
}

/** One comment action: the undo token and the comment written. */
export interface DocxCommentResult {
  fileVersion: string;
  revisionId: string | null;
  id: string;
}

/** The paragraph a write addresses besides the body's layout index (headers and footers, text boxes,
 * notes): `paragraph` is then the index inside the part, the text box or the note. */
export type DocxParaTarget = { kind: "part"; part: string } | { kind: "textBox"; host: number; ordinal: number } | { kind: "note"; part: string; note: string };

/** A header, footer, text-box or note paragraph: fragment paragraph id `storyBase + i` is `stories[i]`. */
export interface DocxStoryInfo {
  kind: "header" | "footer" | "textBox" | "footnote" | "endnote";
  /** Header, footer and note: the part name. */
  part?: string;
  /** Footnote and endnote: the note's `w:id`. */
  note?: string;
  host: number;
  ordinal: number;
  /** Index of the paragraph in the part or the text box. */
  index: number;
}

export interface DocxPageLayout {
  /** The version of the file laid out; the read of a page and every write send it back. */
  fileVersion: string;
  /** With text lines: the number of this layout, which its pages say too. */
  generation?: number;
  /** With text lines: the name of this layout. The reads of its pages, its update, questions and edits whose place
   * comes from its lines send it in place of the version. Never read, never compared with a version. */
  seen?: string;
  pageCount: number;
  pages: DocxPageInfo[];
  headings: DocxHeadingInfo[];
  fragments: DocxFragmentInfo[];
  paragraphCount: number;
  /** Header, footer and text-box paragraphs the viewer can type in. */
  stories?: DocxStoryInfo[];
  /** The fragment paragraph id of `stories[0]`. */
  storyBase?: number;
  /** Page and column breaks as `[paragraph, offset]`, the offset in code points of the
   * paragraph's text (Backspace right after one, Delete right before it, removes it). */
  breaks?: [number, number][];
  /** The same as the text lines count; only in a layout with text lines. */
  textBreaks?: [number, number][];
  /** Body paragraphs that end a section: a join across one is refused. */
  sectionEnds?: number[];
  /** The body's tables with their cells' paragraphs (a caret maps to a table edit's address). */
  tables?: DocxTableMap[];
  /** Tables of headers and footers, by part and index in the part. */
  storyTables?: DocxTableMap[];
  truncated: boolean;
  /** Laid out as "All markup" (deleted text shown struck through). */
  markup?: boolean;
  /** Tracked changes of the body. */
  revisions?: DocxRevision[];
  /** Comments of the file with their ranges. */
  comments?: DocxComment[];
  /** Tables of contents (`TOC` fields) of the body; the bar offers to update them. */
  tocCount?: number;
  /** The pages show fresh entries for them (view only; the file still has the old ones). */
  tocFresh?: boolean;
  /** Only the first pages are laid out yet; the rest comes as a layout update (`estimate`: the
   * page count the whole document is likely to have, for placeholders). */
  partial?: { estimate: number };
}

/** Lists of the layout a delta may leave out when they did not change. */
export type DocxLayoutList = "headings" | "stories" | "breaks" | "sectionEnds" | "tables" | "storyTables" | "revisions";

/**
 * A new layout of the file the viewer shows: whole, or the pages changed since
 * `baseVersion` (the viewer patches the layout it holds).
 */
export type DocxLayoutUpdate =
  | { kind: "full"; layout: DocxPageLayout }
  | {
      kind: "delta";
      /** As it was asked for: a version, with text lines the name of the layout. */
      baseVersion: string;
      /** Lists equal to the base's (left out of `layout`). */
      same: DocxLayoutList[];
      /** Changed page indexes, ascending. */
      changed: number[];
      /** With text lines: pages that look the same, but whose lines link to others. */
      relinked?: number[];
      /** Their page info, in the same order. */
      pages: DocxPageInfo[];
      /** Their fragments: body fragments, then story fragments, each in layout order. */
      fragments: DocxFragmentInfo[];
      /** The new layout without `pages`, `fragments` and the `same` lists. */
      layout: DocxPageLayout;
    };

/** A refusal of the page commands; `conflict` means the file changed since the layout. */
export type DocxViewError =
  | { kind: "conflict"; message: string; currentVersion: string | null }
  | { kind: "invalid"; message: string }
  | { kind: "failed"; message: string };

/** An edit of one paragraph's text. */
export interface DocxParagraphEditResult {
  /** Version after the write; the next edit sends it. */
  fileVersion: string;
  revisionId: string | null;
  paragraph: number;
  /** The text before the edit (written back, it undoes the edit). */
  previous: string;
  text: string;
}

/** Why the paragraph could not be changed; `refused.reason` names what it holds. */
export type DocxParagraphRefusal = "field" | "note" | "tracked" | "trackedInside" | "control" | "link" | "object" | "unsupported" | "notFound" | "text" | "noChange" | "noList" | "nestedTable" | "trackedRow" | "cutsMerge" | "tableShape" | "section" | "sharedNote";

export type DocxParagraphEditError =
  | { kind: "conflict"; message: string; currentVersion: string | null }
  | { kind: "busy"; message: string }
  /** `detail`: the engine rule behind an `unsupported` refusal (for logs). */
  | { kind: "refused"; reason: DocxParagraphRefusal; message: string; detail?: string }
  | { kind: "invalid"; message: string }
  | { kind: "failed"; message: string };

/** A paragraph the light editor may change. */
export interface DocxParagraphCheck {
  /** The version checked; the answer holds for it only. */
  fileVersion: string;
  paragraph: number;
  /** Hyperlinks as `[start, end)` in UTF-16 units of the text: an edit across one's edge is refused on save. */
  links: [number, number][];
  /** Fields' results, the same way: text is typed beside a field, never into it. */
  fields?: [number, number][];
}

/** A paragraph split in two at the caret (Enter). */
export interface DocxParagraphSplitResult {
  fileVersion: string;
  revisionId: string | null;
  /** The paragraph split; the second part is `paragraph + 1`. */
  paragraph: number;
  first: string;
  second: string;
}

/** Text typed into the paragraph and not yet written, written by the split in the same edit:
 * `at` and `caret` are then code points of `text`. */
export interface DocxTypedText {
  text: string;
  caret?: number;
}

/** Paragraph `paragraph + 1` joined into `paragraph`. */
export interface DocxParagraphMergeResult {
  fileVersion: string;
  revisionId: string | null;
  paragraph: number;
  text: string;
  /** Where the joined text starts, code points. */
  junction: number;
}

/** Accept or reject of tracked changes. */
export interface DocxReviewResult {
  fileVersion: string;
  /** Undo token: a revert to it undoes the review. */
  revisionId: string | null;
  /** Changes resolved. */
  count: number;
}

export interface DocxRevertResult {
  fileVersion: string;
  revisionId: string;
}

/** A page or column break removed. */
export interface DocxBreakDeleteResult {
  fileVersion: string;
  revisionId: string | null;
  paragraph: number;
  /** The paragraph held only the break and went with it. */
  dropped: boolean;
  /** The text of the paragraph now at `paragraph`. */
  text: string;
}

/** A selection across paragraphs: from code point `fromOffset` of `from` to `toOffset` of `to`. */
export interface DocxRange {
  from: number;
  fromText: string;
  fromOffset: number;
  to: number;
  toText: string;
  toOffset: number;
}

/** A selection removed and its ends joined. */
export interface DocxRangeDeleteResult {
  fileVersion: string;
  revisionId: string | null;
  paragraph: number;
  text: string;
  junction: number;
}

/** One format bar action: the properties to set, usually one. */
export interface DocxFormatChange {
  font?: string;
  /** Points. */
  size?: number;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  /** `RRGGBB` or `auto`. */
  color?: string;
  /** `RRGGBB` or `none`. */
  highlight?: string;
  align?: "left" | "center" | "right" | "justify";
  /** Multiple of single line spacing. */
  line?: number;
  /** Points. */
  spaceBefore?: number;
  spaceAfter?: number;
  /** Indent steps: 1 more, -1 less. */
  indent?: number;
  /** A paragraph style id. */
  style?: string;
  /** `bullet` / `number` toggle the list; `none` removes it. */
  list?: "bullet" | "number" | "none";
  /** With `list: "number"`: sets that numbering kind (not a toggle). */
  numberKind?: DocxNumberKind;
  /** Left and right indents, twips. */
  leftIndent?: number;
  rightIndent?: number;
  /** Twips: positive a first-line indent, negative a hanging one, 0 neither. */
  firstLine?: number;
}

/** The numbering picker's kinds: 1. 2. 3., 1. / 1.1. / 1.1.1., a) b) c), i) ii) iii), I. II. III. */
export type DocxNumberKind = "decimal" | "legal" | "letterParen" | "romanParen" | "upperRoman";

/** A paragraph style of the document for the picker. */
export interface DocxStyleChoice {
  id: string;
  name: string;
  /** `normal`, `title`, `heading1`…`heading3`: shown translated. */
  builtin: string | null;
}

/** The format at the caret or over a selection, read by the engine; null where mixed. */
export interface DocxRunFormat {
  font: string | null;
  size: number | null;
  bold: boolean | null;
  italic: boolean | null;
  underline: boolean | null;
  strike: boolean | null;
  /** `RRGGBB` or `auto`. */
  color: string | null;
  /** `RRGGBB` or `none`. */
  highlight: string | null;
  align: "left" | "center" | "right" | "justify" | null;
  line: number | null;
  spaceBefore: number | null;
  spaceAfter: number | null;
  indentLeft: number | null;
  /** Points. */
  indentRight?: number | null;
  /** Points: positive a first-line indent, negative a hanging one. */
  indentFirst?: number | null;
  style: string | null;
  list: "bullet" | "number" | "none" | null;
  /** The list level (0–8) of the paragraphs in a list, when they share one. */
  listLevel: number | null;
  /** The numbering kind of the paragraphs' numbered list, when they share one of the picker's. */
  numberKind?: DocxNumberKind | null;
  styles: DocxStyleChoice[];
  canBullet: boolean;
  canNumber: boolean;
}

export interface DocxFormatResult {
  fileVersion: string;
  /** Undo token: a revert to it undoes the format. */
  revisionId: string | null;
}

/** A list action of the page view: bullets or numbering toggled, the list removed, or one level in or out. */
export type DocxListAction = "bullet" | "number" | "clear" | "indent" | "outdent";

/** An inserted picture: the file's new version, the undo token and which inline picture of the paragraph it is. */
export interface DocxImageResult {
  fileVersion: string;
  revisionId: string | null;
  index: number;
  /** The picture's own paragraph (layout index). */
  paragraph: number;
  /** The paragraph after the picture, where the caret goes. */
  caretParagraph: number;
}

/** The picture to insert: a file the host can read, or the bytes of a pasted image. */
export type DocxImageSource = { imagePath: string } | { bytes: number[] };

/** A created header or footer: the file's new version, the undo token and the new part. */
export interface DocxHeaderFooterResult {
  fileVersion: string;
  revisionId: string | null;
  /** `word/header1.xml`: the caret goes into its paragraph. */
  part: string;
}

/** A footnote or endnote inserted at the caret: the undo token and the new note's part and id. */
export interface DocxNoteResult {
  fileVersion: string;
  revisionId: string | null;
  /** `word/footnotes.xml`: with `note`, the story the caret goes into. */
  part: string;
  note: string;
}

/** What an inserted page number shows: the number alone, or the number and the page count. */
export type DocxPageFieldKind = "page" | "pageOfTotal";

/** A page number written in a header or footer: the undo token. */
export interface DocxPageFieldResult {
  fileVersion: string;
  revisionId: string | null;
}

/** Note references deleted with their notes: the undo token and the caret's offset in the paragraph. */
export interface DocxNoteDeleteResult {
  fileVersion: string;
  revisionId: string | null;
  caret: number;
}

/** One paragraph's find matches for a replace: the text the viewer read and `[start, end)` code point ranges of it. */
export interface DocxReplaceParagraph {
  paragraph: number;
  expected: string;
  ranges: Array<[number, number]>;
}

/** A replace: the undo token (null when nothing was written) and what was replaced or skipped. */
export interface DocxReplaceResult {
  fileVersion: string;
  revisionId: string | null;
  replaced: number;
  /** Matches inside tracked changes, left as they are. */
  skippedTracked: number;
  /** Matches the text edit refuses (a field, a hyperlink, a note, a picture). */
  skippedOther: number;
  /** The first of the new texts (`DocxTypedPlace`) that does not fit: nothing was written. */
  refused?: { place: number; paragraph: number; reason: string; detail?: string };
}

/** The new text of one paragraph: a new line break begins a paragraph. `caret`: in `text`, code points. */
export interface DocxTypedPlace {
  paragraph: number;
  expected: string;
  text: string;
  caret?: number;
}

/** Which header/footer of a section: every page, the first page (`w:titlePg`) or even pages. */
export type DocxHfType = "default" | "first" | "even";

/** The "different first page" switch changed. */
export interface DocxTitlePageResult {
  fileVersion: string;
  revisionId: string | null;
  /** First header/footer parts the switch created. */
  parts: string[];
}

/** A piece of pasted text with the character formatting kept from the clipboard. */
export interface DocxPasteRun {
  text: string;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
}

/** Lines pasted at the caret or over a selection: the undo token. */
export interface DocxPasteResult {
  fileVersion: string;
  revisionId: string | null;
  paragraphs: number;
}

// Tables: by their 0-based index among the body's tables (nested ones are not counted), cells by
// 0-based (row, column) in grid columns.

/** A rectangle of grid cells: `rows` x `cols` from (`row`, `col`). */
export interface DocxCellRect {
  row: number;
  col: number;
  rows: number;
  cols: number;
}

export type DocxBorderPreset = "all" | "outer" | "none" | "bottom";

/**
 * One table edit (`kind` tags the variant). `setCellShading`'s
 * `color` is `RRGGBB` (a leading `#` is accepted); `null` removes the shading. `setColumnWidth`'s
 * `width` and `setRowHeight`'s `twips` are twips; `setHeaderRows` repeats the first `count` rows (0: none).
 */
export type DocxTableEdit =
  | { kind: "insertRows"; table: number; at: number; count: number; side: "above" | "below" }
  | { kind: "deleteRows"; table: number; at: number; count: number }
  | { kind: "insertColumns"; table: number; at: number; count: number; side: "left" | "right" }
  | { kind: "deleteColumns"; table: number; at: number; count: number }
  | { kind: "mergeCells"; table: number; rect: DocxCellRect }
  | { kind: "splitCell"; table: number; row: number; col: number }
  | { kind: "setCellShading"; table: number; rect: DocxCellRect; color: string | null }
  | { kind: "setCellBorders"; table: number; rect: DocxCellRect; preset: DocxBorderPreset }
  | { kind: "setColumnWidth"; table: number; col: number; width: number }
  | { kind: "setRowHeight"; table: number; at: number; count: number; rule: DocxHeightRule; twips: number }
  | { kind: "setHeaderRows"; table: number; count: number }
  | { kind: "deleteTable"; table: number };

/** How a row's height is read: at least, exactly, or none (`auto` takes the height off). */
export type DocxHeightRule = "atLeast" | "exact" | "auto";

/** Result of a table edit. */
export interface DocxTableResult {
  /** Version after the write; the next edit sends it. */
  fileVersion: string;
  /** Undo token: a revert to it writes the file back as it was. */
  revisionId: string | null;
  /** The table's size after the edit (rows, grid columns). */
  rows: number;
  cols: number;
}

/** Result of an inserted page break. */
export interface DocxPageBreakResult {
  fileVersion: string;
  revisionId: string | null;
  /** Layout index of the paragraph after the break (the caret goes there). */
  caretParagraph: number;
}

/** One cell of a body table in the page layout (`tables` of `DocxPageLayout`). */
export interface DocxTableCell {
  /** Row, 0-based. */
  row: number;
  /** First grid column, 0-based. */
  col: number;
  colSpan: number;
  /** 0 plain, 1 `vMerge restart`, 2 `vMerge continue`. */
  vMerge: 0 | 1 | 2;
  /** The cell's body paragraphs: `first..=last` (layout paragraph indexes). */
  first: number;
  last: number;
}

/** A body table, in the order the table edits count them (nested ones are not counted). A table
 * of a header or footer (`storyTables` of the layout) names its `part` and its `index` among that
 * part's tables; its cells' `first..=last` are story paragraph ids. */
export interface DocxTableMap {
  cells: DocxTableCell[];
  /** `w:tblGrid` column widths, twips. */
  grid?: number[];
  /** Leading rows marked as the repeated header. */
  headerRows?: number;
  part?: string;
  index?: number;
}

/** One cell of a pasted spreadsheet range. */
export interface DocxPasteCell {
  /** The shown text; a line break starts a new paragraph in the cell. */
  text: string;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  /** Font colour, `RRGGBB`. */
  color?: string;
  /** Fill colour, `RRGGBB`. */
  fill?: string;
  align?: "left" | "center" | "right" | "justify";
  /** Columns / rows the cell spans (merged cells); the cells it covers are not listed. */
  colSpan?: number;
  rowSpan?: number;
}

/** A pasted range: the source rows (merged cells once, as spans) and the relative column widths. */
export interface DocxPastedTable {
  rows: DocxPasteCell[][];
  colWidths?: number[];
}

/** What an inserted table puts at the caret: an empty `rows` x `cols` table or the pasted cells. */
export type DocxNewTable = { rows: number; cols: number } | { pasted: DocxPastedTable };

/** Result of an inserted table. */
export interface DocxNewTableResult {
  fileVersion: string;
  revisionId: string | null;
  /** Layout index of the paragraph in the first cell (the caret goes there). */
  caretParagraph: number;
}

/** The end of the selection a pasted table replaces: paragraph, code point offset, and the text the viewer read. */
export interface DocxSelectionEnd {
  para: number;
  offset: number;
  expected: string;
}

/** Result of cells pasted into a table. */
export interface DocxFillResult {
  fileVersion: string;
  revisionId: string | null;
  /** The table's size after the paste (rows, grid columns). */
  rows: number;
  cols: number;
  /** Rows added at the bottom. */
  addedRows: number;
  /** Source columns that did not fit and were left out. */
  clippedCols: number;
  /** Source rows left out by the 500 row limit. */
  clippedRows: number;
}

// Page setup: sections are 1-based here (the layout's `pages[].section` is 0-based).

export type DocxPaperName = "A4" | "A5" | "Letter" | "Legal";

export type DocxPaperSize = DocxPaperName | { custom: { wMm: number; hMm: number } };

export interface DocxMarginsMm {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

/** A change of the page setup; `section` is `"all"` (default) or the section number. */
export interface DocxPageSetup {
  size?: DocxPaperSize;
  orientation?: "portrait" | "landscape";
  marginsMm?: DocxMarginsMm;
  headerMm?: number;
  footerMm?: number;
  section?: "all" | { current: number };
}

/** Result of a page setup or an update of the table of contents. */
export interface DocxPageEditResult {
  fileVersion: string;
  /** Undo token: a revert to it writes the file back as it was. */
  revisionId: string | null;
  /** Sections changed, or tables of contents updated. */
  count: number;
}

/** The page of one section (sizes in mm). */
export interface DocxPageReadout {
  section: number;
  sections: number;
  page: {
    size: string;
    orientation: "portrait" | "landscape";
    w_mm: number;
    h_mm: number;
    margins_mm: { top: number; right: number; bottom: number; left: number; header: number; footer: number; gutter: number };
  };
}
