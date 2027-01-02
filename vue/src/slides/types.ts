/**
 * What the slides are made of, as the host's engine sends them (JSON). In a layout slides are
 * 0-based; the edits count slides from 1. Rectangles are in slide points (y down), offsets in
 * code points unless said otherwise.
 */

// The slides

/** A rectangle on a slide, points (y down). */
export interface SlidePtRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface SlideInfo {
  title: string;
  notes: string;
  /** Hidden in a slide show; still shown here. */
  hidden: boolean;
  /** The file has no slide here that can be read; it is shown empty. */
  unreadable?: boolean;
  /** The slide's top-level shapes, in drawing order. */
  shapes: SlideShapeInfo[];
  /** The slide's empty text placeholders; absent in older cached layouts. */
  placeholders?: SlidePlaceholderInfo[];
  /** Digest of the slide as drawn: a slide whose digest did not change keeps its decoded picture
   * across versions (absent in older hosts: then every slide is fetched again). */
  digest?: string;
}

/** How text on a slide looks: what an editor draws typed text with. */
export interface SlideLookInfo {
  /** CSS font, as the slide's glyph runs name it. */
  font: string;
  /** Font size as drawn, points. */
  size: number;
  /** How far the text stands below its line's baseline, points; negative when raised. */
  shift: number;
  /** CSS colour. */
  color: string;
  underline: boolean;
  strike: boolean;
  /** Drawn in capitals, whatever letters the text has. */
  capitals?: boolean;
}

/** Characters of a line that look alike, by their offsets in the paragraph. */
export interface SlideRunInfo extends SlideLookInfo {
  start: number;
  end: number;
}

/** An empty text placeholder: the slide's own shape, or a layout placeholder it has no shape for. */
export interface SlidePlaceholderInfo {
  /** The slide shape's id; null while the slide has none (the first text creates it). */
  shape: string | null;
  /** The layout placeholder's `type` (empty when it has none) and `idx`. */
  phType: string;
  idx: number;
  role: "title" | "subtitle" | "body";
  rect: SlidePtRect;
  /** The layout's own prompt text, when it has one. */
  prompt: string | null;
  /** First-level font size, points. */
  size: number | null;
  /** The look of text typed there. */
  look?: SlideLookInfo | null;
}

/** A top-level shape of a slide: `id` is a text line's `shape`; `name` may be empty or shared. */
export interface SlideShapeInfo {
  id: string;
  name: string;
  /** `picture` for a picture, else `shape`. */
  kind?: "picture" | "shape";
  /** What the shape is (`picture`, `table`, `chart`, `group`, `title`, `placeholder`, `text`, `smartart`, …); absent in older cached layouts. */
  element?: string;
  /** The box that hits and the outline use (around the rotated shape). */
  rect: SlidePtRect;
  /** The unrotated box (what the shape's `a:xfrm` says); absent in older cached layouts. */
  frame?: SlidePtRect | null;
  /** Rotation, degrees clockwise. */
  rot?: number;
}

/** One laid-out line of text on a slide. */
export interface SlideTextInfo {
  slide: number;
  /** Id of the top-level shape holding the text. */
  shape: string;
  paragraph: number;
  /** Paragraph index among the shape's own paragraphs (a text edit's `para`); null where the
   * text cannot be edited. */
  shapePara?: number | null;
  /** Id of the shape whose text body holds the line when it is not `shape` (a group's child);
   * a table's text names its frame here too, with `cell`. */
  editShape?: string | null;
  /** The table cell `[row, column]` of a table's text. */
  cell?: [number, number] | null;
  /** The box of that cell when its text is turned; that of level text is in the layout's `lines`. */
  cellBox?: SlidePtRect | null;
  /** First character of the line in its paragraph (Unicode scalar values). */
  start: number;
  /** In the letters of the file; a run with `capitals` is drawn in capitals. */
  text: string;
  rect: SlidePtRect;
  /** `[char offset in the paragraph, x on the slide]`; empty for rotated text, and where the layout has `lines`. */
  carets: [number, number][];
  /** The looks of the line's characters, in order. */
  runs?: SlideRunInfo[];
}

export interface PptxSlideLayout {
  /** Version of the file drawn; a read of a slide sends it back. */
  fileVersion: string;
  width: number;
  height: number;
  slideCount: number;
  slides: SlideInfo[];
  texts: SlideTextInfo[];
  /** For each slide its text lines and the links between them, base64 (`decodeLinkedPage`); empty
   * without level text. A piece's paragraph is `SlideTextInfo.paragraph`. */
  lines?: string[];
  truncated: boolean;
  /** Only the first slides are here: how many the whole deck is likely to have. */
  partial?: number;
}

/** A refused read; `conflict` means the file changed since it was drawn. */
export type SlideViewError =
  | { kind: "conflict"; message: string; currentVersion: string | null }
  | { kind: "invalid"; message: string }
  | { kind: "failed"; message: string };

// Adding, copying, removing and moving slides

/** One step; slide numbers are 1-based, counted in the deck as it is when the step runs. */
export type SlideEditOp =
  | { kind: "add"; after: number }
  | { kind: "duplicate"; slide: number }
  | { kind: "delete"; slide: number }
  | { kind: "move"; slide: number; to: number };

export interface SlideEditResult {
  fileVersion: string;
  revisionId: string | null;
  slideCount: number;
  /** 1-based slides to select after the edit. */
  selected: number[];
}

export interface SlideRevertResult {
  fileVersion: string;
  revisionId: string;
}

export type SlideEditError =
  | { kind: "conflict"; message: string; currentVersion?: string | null }
  | { kind: "busy"; message: string }
  | { kind: "invalid"; message: string }
  | { kind: "failed"; message: string };

// Text

/** Why a paragraph is not changed (`SlideTextError`'s `reason`). */
export type SlideTextRefusal = "notFound" | "frame" | "noText" | "field" | "math" | "unsupported" | "text" | "noChange" | "format";

export interface SlideTextResult {
  /** Version of the file after the write; the next edit sends it. */
  fileVersion: string;
  /** Names the write for `SlideWrites.revert`. */
  revisionId: string | null;
  /** The paragraph's text before the edit (written back, it undoes the edit). */
  previous: string;
  /** The text as written (newlines normalised to `\n`). */
  text: string;
  /** Paragraphs the edit produced in place of the one paragraph (more than 1 after `\n`). */
  paragraphs: number;
}

export type SlideTextError =
  | { kind: "conflict"; message: string; currentVersion?: string | null }
  | { kind: "busy"; message: string }
  | { kind: "refused"; reason: SlideTextRefusal; message: string }
  | { kind: "invalid"; message: string }
  | { kind: "failed"; message: string };

/** Where else a text write lands and what it does: `cell` is a table cell `[row, column]` of the
 * graphic frame named as the shape; `join` merges the next paragraph into this one (the text is
 * ignored). */
export interface SlideTextAt {
  cell?: [number, number] | null;
  join?: boolean;
}

/** A shape made with its first text (EMU for a text box): the slide's shape for a layout
 * placeholder, or a text box. */
export type NewTextSpec = { kind: "placeholder"; phType: string | null; idx: number } | { kind: "textBox"; x: number; y: number; cx: number; cy: number };

/** A created text shape. */
export interface SlideNewTextResult {
  /** Version of the file after the write; the next edit sends it. */
  fileVersion: string;
  /** Names the write for `SlideWrites.revert`. */
  revisionId: string | null;
  /** The new shape's `cNvPr` id; its text is paragraph 0. */
  shapeId: number;
  text: string;
  paragraphs: number;
}

// The format of text

/** What to change in a paragraph; an absent property is left as it is. */
export interface SlideFormatChange {
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  /** Hundredths of a point (`a:rPr sz`), 100..400000. */
  size?: number;
  /** `RRGGBB`. */
  color?: string;
  font?: string;
  align?: "left" | "center" | "right" | "justify";
  bullet?: boolean;
  /** 0..8. */
  level?: number;
}

/** The format at a caret or over a selection; `null` where the range is mixed or unknown. */
export interface SlideFormatReadout {
  bold: boolean | null;
  italic: boolean | null;
  underline: boolean | null;
  strike: boolean | null;
  /** Points. */
  size: number | null;
  color: string | null;
  font: string | null;
  align: "left" | "center" | "right" | "justify" | null;
  bullet: boolean | null;
  level: number | null;
  /** `major` or `minor` where the font is the theme's (`+mj-lt`, `+mn-lt`). */
  themeFont?: "major" | "minor" | null;
  /** The theme's heading and body families (offered first in the font list). */
  themeMajor?: string | null;
  themeMinor?: string | null;
}

export interface SlideFormatResult {
  /** Version of the file after the write; the next edit sends it. */
  fileVersion: string;
  /** Names the write for `SlideWrites.revert`. */
  revisionId: string | null;
}

/** A paragraph a level shift addresses: the shape whose text body holds it, its table cell and the paragraph in that body. */
export interface SlideLevelTarget {
  shapeId: number;
  cell: [number, number] | null;
  para: number;
}

// Shapes, notes and layouts

export interface SlideObjectResult {
  /** Version of the file after the write; the next edit sends it. */
  fileVersion: string;
  /** Names the write for `SlideWrites.revert`. */
  revisionId: string | null;
  /** The shape an insert, a duplicate or a paste added (the view selects it); null for other edits. */
  shapeId?: number | null;
}

/** The chart kinds that can be inserted. */
export type SlideChartKind = "column" | "bar" | "line" | "pie";

/** A chart's data: category labels and series with one value per category (null: none). */
export interface SlideChartData {
  categories: string[];
  series: { name: string; values: (number | null)[] }[];
}

/** The data of a chart on a slide and whether it can be edited. */
export interface SlideChartRead {
  data: SlideChartData;
  editable: boolean;
}

/** One layout of the deck. */
export interface SlideLayoutEntry {
  /** 1-based number across all masters (what `SlideWrites.changeLayout` takes). */
  number: number;
  name: string;
  kind: string;
  /** 1-based master number. */
  master: number;
}

/** The deck's layouts and the layout number of each slide (0: none found). */
export interface SlideLayouts {
  layouts: SlideLayoutEntry[];
  slideLayouts: number[];
}

/** What a table cell's menu does. */
export type SlideTableAction = "row_above" | "row_below" | "col_left" | "col_right" | "delete_row" | "delete_col";

/** A table's column widths and row heights as stored, EMU. */
export interface SlideTableGrid {
  cols: number[];
  rows: number[];
}
