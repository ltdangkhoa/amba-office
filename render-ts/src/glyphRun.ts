/**
 * Glyph runs on a canvas.
 *
 * A canvas cannot draw glyph ids, so a run's source `text` is drawn with `fillText` in the CSS
 * font of its font record (`cssFont`: points written as px, so one CSS px per point) at the run
 * origin `(x, y)` (pen start, baseline), with `ctx.letterSpacing` for the run's letter spacing.
 * This is the contract of the Rust text engine (`text::GlyphSpan`): a span never holds a
 * justified (stretched) space, a tab or a font change in its middle, so the origin of every
 * span is exact and only the pen inside a span is the browser's.
 *
 * Limits: the browser shapes the text again with its own copy of the font. Inside a run the
 * pen can drift from the engine's glyph positions by the sum of the advance differences of the
 * graphemes before it (zero when the browser draws the same font file, e.g. bundled Noto Sans,
 * with the same features; a fallback font or different kerning accumulates). Glyph ids,
 * per-glyph y offsets, the face index, `wght` axis values and the synthetic bold/italic flags
 * are not used: the browser picks the face by family/weight/style and synthesises bold or
 * italic itself. {@link glyphRunDrift} measures the drift for a run with any measurer.
 */
import type { GlyphRunItem } from "./ambd.js";

interface SegmenterLike {
  segment(text: string): Iterable<{ segment: string }>;
}

let segmenter: SegmenterLike | null | undefined;

/** Extended grapheme clusters (`Intl.Segmenter`, or code points with combining marks attached). */
export function graphemes(text: string): string[] {
  if (segmenter === undefined) {
    const Seg = (Intl as unknown as { Segmenter?: new (l?: string, o?: { granularity: string }) => SegmenterLike }).Segmenter;
    segmenter = Seg ? new Seg(undefined, { granularity: "grapheme" }) : null;
  }
  if (segmenter) return Array.from(segmenter.segment(text), (s) => s.segment);
  const out: string[] = [];
  for (const ch of text) {
    if (out.length > 0 && /^[\p{M}‍️]/u.test(ch)) out[out.length - 1] += ch;
    else out.push(ch);
  }
  return out;
}

/** A character without a width of its own, such as a direction mark. */
const NO_WIDTH = /^[\p{Cf}\p{M}]+$/u;

/**
 * The caret places in a run, from its origin: where each of its graphemes `parts` starts, and the end
 * of the last one. They grow with the text from left to right, also in right-to-left text, whose first
 * letter is drawn at the right: each letter has its own width, as in a laid-out line (`TextLine.xs`).
 * Both ends of such text stand where they are drawn, and no place between them does.
 *
 * `width` is that of the text in the canvas font when known. That font can be another one than the
 * engine's; a width that leaves the rightmost letter no room is not used, but the run's mean advance.
 * Graphemes that do not map one to one onto the glyphs share the run evenly.
 */
export function graphemePlaces(run: Pick<GlyphRunItem, "glyphs" | "size" | "letterSpacing">, parts: string[], width: number | null = null): number[] {
  const n = parts.length;
  const xs = run.glyphs.map((p) => p.x);
  const drawn = xs.map((_, i) => i).sort((a, b) => xs[a] - xs[b]);
  const right = drawn[drawn.length - 1];
  const [lo, hi] = drawn.length ? [xs[drawn[0]], xs[right]] : [0, 0];
  const mean = Math.max(0.2 * run.size, xs.length > 1 ? (hi - lo) / (xs.length - 1) : 0.5 * run.size + run.letterSpacing);
  const estimate = xs.length ? hi + mean : n * mean;
  const even = (end: number) => Array.from({ length: n + 1 }, (_, i) => lo + ((end - lo) * i) / n);
  if (xs.length !== n || n === 0) return even(width ?? estimate);
  const turned = xs.some((x, i) => i > 0 && x < xs[i - 1]);
  const bare = (i: number) => NO_WIDTH.test(parts[i]);
  const room = turned ? 0.1 * run.size : 0;
  const end = width === null || (width <= hi + room && !bare(right)) ? estimate : Math.max(width, hi);
  if (!turned) return [...xs, end];
  const widths = new Array<number>(n);
  drawn.forEach((at, k) => (widths[at] = (k + 1 < n ? xs[drawn[k + 1]] : end) - xs[at]));
  // As many glyphs as graphemes by chance: a sign is one of them, and two letters share another.
  if (widths.some((w, i) => w < 0.02 * run.size && !bare(i))) return even(end);
  let at = lo;
  return [lo, ...widths.map((w) => (at += w))];
}

/**
 * Where a canvas puts each grapheme's pen compared with the engine's glyph positions, for a run
 * whose graphemes map one to one onto its glyphs (null otherwise: ligatures, decomposed marks
 * or complex scripts have no such mapping in the format). `measure` is the canvas text width of
 * a string in the run's font without letter spacing; the canvas pen of grapheme `i` is
 * `measure(prefix) + i · letterSpacing`, the engine's is `glyphs[i].x` (which already includes
 * letter spacing). Returns `canvas − engine` per grapheme, points.
 */
export function glyphRunDrift(run: Pick<GlyphRunItem, "text" | "glyphs" | "letterSpacing">, measure: (text: string) => number): number[] | null {
  const parts = graphemes(run.text);
  if (parts.length !== run.glyphs.length) return null;
  let prefix = "";
  return parts.map((g, i) => {
    const pen = (i === 0 ? 0 : measure(prefix)) + i * run.letterSpacing;
    prefix += g;
    return pen - run.glyphs[i].x;
  });
}

/** Letters a font may draw as one, at the end of a run: the last glyph is then of all of them. */
const ONE_GLYPH = /^[fFtT]\p{L}{1,2}$/u;
/** Makes the letter before it take the form it has with another behind it. */
const JOINER = "\u200d";

/**
 * Whether text as wide as `width` says stands where the layout put the run's glyphs: with `width` that of
 * text drawn with pair kerning, or without it, this tells how the run was laid out. The last glyph is
 * compared, so all that comes before it counts; where it stands elsewhere each word is, by itself: a font may
 * have pairs with the space, which the layout kerns and a browser does not. Of text from right to left it is
 * the first glyph. Null where that tells nothing (one letter).
 */
export function runStandsAs(run: Pick<GlyphRunItem, "text" | "glyphs" | "size" | "letterSpacing">, width: (text: string) => number): boolean | null {
  const [first, last] = [run.glyphs[0]?.x ?? 0, run.glyphs[run.glyphs.length - 1]?.x ?? 0];
  if (run.glyphs.length < 2 || first === last) return null;
  const near = 0.02 + 0.0015 * run.size;
  if (first > last) {
    if (run.letterSpacing) return null;
    const [start] = graphemes(run.text);
    const rest = width(run.text) - (first - last);
    return [start, start + JOINER].some((t) => Math.abs(rest - width(t)) <= near);
  }
  const ends = graphemes(run.text.slice(-12));
  const spaces = run.letterSpacing ? graphemes(run.text).length * run.letterSpacing : 0;
  const whole = width(run.text) + spaces - last;
  for (let n = 1; n <= 3 && n <= ends.length; n++) {
    const tail = ends.slice(-n).join("");
    if (n > 1 && !ONE_GLYPH.test(tail)) continue;
    if (Math.abs(whole - width(tail) - n * run.letterSpacing) <= near) return true;
  }
  return wordsStandAs(run, width, near);
}

/** Whether every word of the run is as wide as `width` says, from its first glyph to its last. */
function wordsStandAs(run: Pick<GlyphRunItem, "text" | "glyphs" | "letterSpacing">, width: (text: string) => number, near: number): boolean {
  const all = graphemes(run.text);
  if (all.length !== run.glyphs.length || !run.text.includes(" ")) return false;
  let told = false;
  for (let from = 0, i = 0; i <= all.length; i++) {
    if (i < all.length && all[i] !== " ") continue;
    if (i - from > 1) {
      const between = width(all.slice(from, i).join("")) - width(all[i - 1]) + (i - 1 - from) * run.letterSpacing;
      if (Math.abs(run.glyphs[i - 1].x - run.glyphs[from].x - between) > near) return false;
      told = true;
    }
    from = i + 1;
  }
  return told;
}

/**
 * The CSS font to draw or measure text in, with pair kerning or without. WebKit keeps the width and the drawing of a
 * text for each list of fonts, whichever the kerning was: text that is not kerned needs a list of its own. The
 * last font again changes nothing else.
 */
export const kernedFont = (font: string, kerned: boolean): string => (kerned ? font : `${font}, sans-serif`);

export interface TextCtx {
  font: string;
  fillText(text: string, x: number, y: number): void;
  measureText(text: string): { width: number };
}

/**
 * Draws a run's text at its origin. With letter spacing, sets `ctx.letterSpacing` where the
 * context supports it; otherwise places each grapheme at `measure(prefix) + i · spacing`.
 */
export function drawRunText(ctx: TextCtx, run: GlyphRunItem): void {
  const ls = run.letterSpacing;
  if (ls === 0) {
    ctx.fillText(run.text, run.x, run.y);
    return;
  }
  const spaced = ctx as TextCtx & { letterSpacing?: string };
  if (typeof spaced.letterSpacing === "string") {
    // Chromium reads "" after `ctx.save()` until a spacing is set, and ignores "" when it is set.
    const prev = spaced.letterSpacing || "0px";
    spaced.letterSpacing = `${ls}px`;
    ctx.fillText(run.text, run.x, run.y);
    spaced.letterSpacing = prev;
    return;
  }
  let prefix = "";
  graphemes(run.text).forEach((g, i) => {
    const pen = (i === 0 ? 0 : ctx.measureText(prefix).width) + i * ls;
    ctx.fillText(g, run.x + pen, run.y);
    prefix += g;
  });
}
