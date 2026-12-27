/* Part of amba-office-render, the source of this module. */
/**
 * Horizontal text fit of a grid cell, as Excel and other spreadsheet apps lay it out. Pure and
 * import-free, so a Node script can run the same rules against a reference engine's output.
 *
 * Measured against a reference engine (print layout, 96 dpi):
 * - Padding: `max(ceil(MDW / 4), 1)` px on each side plus the 1 px gridline, so a cell of
 *   W px holds W − 5 px of text with Excel's MDW of 7 px.
 * - Widths: every glyph advances by its width rounded to whole pixels at the rendered size
 *   (hinted, GDI-style layout). Seven Calibri 11 digits take 49 px, not the 52 px of the
 *   unhinted advances, and a number shows exactly when that width ≤ W − 5.
 */

/** Excel's maximum digit width of the default font (Calibri 11), CSS pixels. */
export const MDW_PX = 7;
/** Text inset on each side of a cell, CSS pixels. */
export const CELL_PAD = Math.max(1, Math.ceil(MDW_PX / 4));
/** The gridline at a cell's right edge, CSS pixels. */
export const GRIDLINE_PX = 1;

/** Room for text in a cell `cellW` px wide (gridline, padding and indent taken off). */
export function innerWidth(cellW: number, indent = 0): number {
  return Math.max(0, cellW - 2 * CELL_PAD - GRIDLINE_PX - indent);
}

/** Pixels a text needs to show without overflowing (`innerWidth` turned around). */
export function neededWidth(textW: number, indent = 0): number {
  return textW + 2 * CELL_PAD + GRIDLINE_PX + indent;
}

interface SegmenterLike {
  segment(text: string): Iterable<{ segment: string }>;
}

let segmenter: SegmenterLike | null | undefined;

/** A character with what belongs to it, where the platform has no `Intl.Segmenter`. */
const GRAPHEME = /(?:\p{RI}{2}|[^])(?:[\p{M}\u200C\u200D\uFF9E\uFF9F\u{1F3FB}-\u{1F3FF}\u{E0020}-\u{E007F}]|(?<=\u200D)\p{Extended_Pictographic})*/gu;

/** Extended grapheme clusters (`Intl.Segmenter`, or characters with their marks and joiners). */
export function graphemes(text: string): string[] {
  if (segmenter === undefined) {
    const Seg = (Intl as unknown as { Segmenter?: new (l?: string, o?: { granularity: string }) => SegmenterLike }).Segmenter;
    segmenter = Seg ? new Seg(undefined, { granularity: "grapheme" }) : null;
  }
  if (segmenter) return Array.from(segmenter.segment(text), (s) => s.segment);
  return text.match(GRAPHEME) ?? [];
}

/** Letters written from right to left (Hebrew, Arabic, Syriac, Thaana, N'Ko, Adlam, …) and the marks that ask for it. */
const RTL = /[\u0590-\u08FF\u200F\u202B\u202E\u2067\uFB1D-\uFDFF\uFE70-\uFEFC\u{10800}-\u{10FFF}\u{1E800}-\u{1EFFF}]/u;
/** A strong right-to-left character: a letter of these scripts, a few signs, a digit of N'Ko, or the mark U+200F. */
const STRONG_RTL = /^(?:[\u05BE\u05C0\u05C3\u05C6\u05F3\u05F4\u0608\u060B\u060D\u061B-\u061F\u066D\u06D4\u07C0-\u07C9\u200F]|(?=\p{L})[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFC\u{10800}-\u{10FFF}\u{1E800}-\u{1EFFF}])/u;
/**
 * Scripts written from left to right whose letters take their form from their neighbours: the Indic scripts,
 * Sinhala, Thai, Lao, Tibetan, Myanmar, Khmer, Mongolian and their relatives.
 */
const SHAPED =
  /[\u0900-\u109F\u1700-\u18AF\u1900-\u1C4F\u1CD0-\u1CFF\uA800-\uA8FF\uA900-\uA95F\uA980-\uAAFF\uABC0-\uABFF\u{11000}-\u{11FFF}\u{16100}-\u{1613F}]/u;
/**
 * Text where a cluster can be more than a character and its combining marks, or that has a script of the two
 * above. All other text (Latin, Vietnamese, Greek, Cyrillic, Chinese, Japanese, Hangul) takes the short way.
 */
const NOT_PLAIN = /[\u0590-\u18AF\u1900-\u1C4F\u1CD0-\u1CFF\u200B-\u200F\u202A-\u202E\u2060-\u206F\uA800-\uAAFF\uABC0-\uABFF\uD7B0-\uDFFF\uFB1D-\uFDFF\uFE70-\uFEFF\uFF9E\uFF9F]/;

const ASCII = /^[ -~]*$/;

/** A character and the combining marks after it, for text that is not `NOT_PLAIN`. */
function plainClusters(text: string): string[] {
  return ASCII.test(text) ? text.split("") : (text.match(/\P{M}\p{M}*|\p{M}+/gu) ?? []);
}

/** Whether `text` has right-to-left letters: such a line is measured and drawn as one piece. */
export function hasRtl(text: string): boolean {
  return RTL.test(text);
}

/**
 * The base direction of a cell whose reading order is "context dependent" (0 in the file, and the default): right to
 * left when the first character that is not a blank is a strong right-to-left one, else left to right.
 * So `1,234 \u0631.\u0633` reads from left to right.
 */
export function baseDirection(text: string): "ltr" | "rtl" {
  const at = text.search(/\S/);
  return at >= 0 && STRONG_RTL.test(String.fromCodePoint(text.codePointAt(at)!)) ? "rtl" : "ltr";
}

/** Layout clusters: what a reader takes for one character (a letter with its marks, an emoji with its parts). */
export function clusters(text: string): string[] {
  return NOT_PLAIN.test(text) ? graphemes(text) : plainClusters(text);
}

/**
 * The pieces a line can be cut into without a change of what is drawn: its clusters, but a stretch of a script
 * whose letters join or change with their neighbours is one piece, and so is a whole line with
 * right-to-left letters (their order depends on all of the line).
 */
export function pieces(text: string): string[] {
  if (!NOT_PLAIN.test(text)) return plainClusters(text);
  if (RTL.test(text)) return [text];
  const out: string[] = [];
  let stretch = "";
  for (const c of graphemes(text)) {
    if (SHAPED.test(c)) stretch += c;
    else {
      if (stretch) out.push(stretch);
      stretch = "";
      out.push(c);
    }
  }
  if (stretch) out.push(stretch);
  return out;
}

/** Whether `piece` (of `pieces`) is a stretch that is as wide as it is drawn, not as the sum of its clusters. */
export function isShaped(piece: string): boolean {
  return SHAPED.test(piece) || RTL.test(piece);
}

/**
 * A glyph's advance on the device pixel grid, in CSS pixels: whole pixels at `dpr` 1 (print layout),
 * half pixels on a Retina screen (a desktop spreadsheet app at 2x).
 */
export function snap(advance: number, dpr = 1): number {
  return Math.round(advance * dpr) / dpr;
}

/** Width of `text` with the advance of each of its `pieces` snapped to device pixels. */
export function snappedWidth(raw: (cluster: string) => number, text: string, dpr = 1): number {
  let w = 0;
  for (const c of pieces(text)) w += snap(raw(c), dpr);
  return w;
}

/**
 * The cell width text has to fit in. At `dpr` 1 the column's pixel width (Excel's rule,
 * as in print layout). On a denser screen the reference app keeps the stored width in characters at
 * device precision, `round(chars × MDW × dpr) / dpr`: its auto-fit widths of the tested
 * Times New Roman and Calibri columns hold their text exactly by this rule, while
 * Excel's truncated pixel width is up to half a pixel narrower and made such text overflow.
 */
export function fitCellWidth(cellPx: number, chars: number | undefined, dpr = 1, mdw = MDW_PX): number {
  if (dpr <= 1 || chars === undefined || !(chars > 0)) return cellPx;
  return Math.round(chars * mdw * dpr) / dpr;
}

/**
 * Pen x of a single text line in a cell whose pixels run from `x0` to `right` (the gridline
 * pixel, exclusive): left-aligned after the padding and indent, right-aligned against the
 * padding before the gridline, centred on the cell including its gridline and rounded to a
 * whole pixel (half up), as spreadsheet apps place it.
 */
export function textLeft(align: "left" | "right" | "center", x0: number, right: number, w: number, indent = 0): number {
  if (align === "right") return right - CELL_PAD - indent - w;
  if (align === "center") return Math.round((x0 + right + GRIDLINE_PX - w) / 2);
  return x0 + CELL_PAD + indent;
}

/** UTF-16 units of a run measured again with each new piece; what comes before them is not. */
const RUN_TAIL = 128;

/**
 * Runs of `pieces` that can be drawn with one `fillText` and still land within `tol` px of
 * their snapped positions: `[text, x offset from the line's start]`.
 *
 * `whole`, when given, measures a run as `fillText` draws it. A browser kerns pairs (`To`,
 * `Te`) and may form ligatures inside one `fillText`, so a cluster's pen in a run is
 * `whole(run + cluster) − raw(cluster)`, not the sum of single advances; without `whole` the
 * sum is trusted, and a run that kerns ends short of where the next run starts (a gap inside
 * a word). Of a long run only the last part is measured with each new piece, so the work grows
 * with the text and not with its square.
 */
export function snappedRuns(
  raw: (cluster: string) => number,
  text: string,
  tol = 0.5,
  dpr = 1,
  whole?: (run: string) => number,
): Array<[string, number]> {
  const out: Array<[string, number]> = [];
  let runX = 0;
  let natural = 0;
  let snapped = 0;
  // The run is `head + tail`: only its end is still measured, from the pen `tailX`.
  let head = "";
  let tail = "";
  let tailX = 0;
  for (const c of pieces(text)) {
    const a = raw(c);
    let next = tail + c;
    if (tail) {
      const pen = whole ? tailX + whole(next) - a : natural;
      if (Math.abs(pen - snapped) > tol) {
        out.push([head + tail, runX]);
        head = "";
        next = c;
        runX = tailX = natural = snapped;
      } else if (tail.length >= RUN_TAIL) {
        head += tail;
        next = c;
        tailX = pen;
      }
    }
    tail = next;
    natural += a;
    snapped += snap(a, dpr);
  }
  if (tail) out.push([head + tail, runX]);
  return out;
}
