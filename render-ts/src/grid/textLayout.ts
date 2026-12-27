/*
 * Part of amba-office-render, the source of this module. A host that bundles the Office
 * stand-in faces can load them lazily: `setFontRequester` is called with each new CSS font
 * on its first use. Without a requester (the default) the host registers faces up front
 * with `registerFonts`.
 */
/**
 * Text layout of the canvas grid: CSS fonts with a Vietnamese-capable fallback
 * chain, a measurement cache, word wrap, `*x` fills, `####` for numbers that do not fit and
 * Excel's overflow rule. Padding and pixel-snapped glyph advances: `cellFit.ts`.
 */
import type { TilePad, TileStyle } from "./tileCodec.js";
import type { Axis } from "./axis.js";
import { clusters, hasRtl, isShaped, pieces, snap as snapTo, snappedRuns, snappedWidth } from "./cellFit.js";
import { hasValue, type CellSource } from "./cellSource.js";

export { CELL_PAD } from "./cellFit.js";
/** One indent level, CSS pixels (3 spaces of the default font, as the DOM grid draws it). */
export const INDENT_PX = 9;
/** Line height as a multiple of the font size (matches the DOM grid). */
export const LINE_HEIGHT = 1.25;
/** Columns a text may overflow into, and columns scanned beside the visible ones. */
export const OVERFLOW_LIMIT = 24;

// Fonts of the system: Segoe UI, Helvetica Neue and Arial all carry Vietnamese. No face a host may load: the
// widths of cells in a font that is not installed would change with it.
const FALLBACK = `"Segoe UI", "Helvetica Neue", Arial, sans-serif`;
const fontCache = new Map<string, string>();

/** Office families (lower case) and their metric-compatible stand-ins. */
const TWINS = new Map<string, string>([
  ["calibri", "Carlito"],
  ["calibri light", "Carlito"],
  ["cambria", "Caladea"],
  ["arial", "Liberation Sans"],
  ["helvetica", "Liberation Sans"],
  ["times new roman", "Liberation Serif"],
  ["times", "Liberation Serif"],
  ["courier new", "Liberation Mono"],
  ["courier", "Liberation Mono"],
]);

/** `"Family", "Twin", ` for a CSS font-family list (the twin only for an Office family). */
export function familyPrefix(family: string): string {
  const twin = TWINS.get(family.trim().toLowerCase());
  return `"${family}", ${twin ? `"${twin}", ` : ""}`;
}
const styleFonts = new WeakMap<object, string>();

let fontRequester: ((cssFont: string) => void) | null = null;

/**
 * Host hook: `fn` is called once per new CSS font `fontFor` builds, so the host can load the
 * faces it names (and repaint when they arrive). `null` (the default) calls nothing.
 */
export function setFontRequester(fn: ((cssFont: string) => void) | null): void {
  fontRequester = fn;
}

export function fontPx(pt: number): number {
  return (pt * 96) / 72;
}

/**
 * CSS font of a style. Office families are followed by their metric-compatible stand-ins
 * (Carlito, Caladea, Liberation), so their text has Excel's widths when the host registered
 * the stand-in (`registerFonts`) and the Office font is not installed. The viewer drops its
 * measurements and repaints when the document's fonts finish loading. A new font is passed to
 * the host's font requester (`setFontRequester`), if any.
 */
export function fontFor(s: Pick<TileStyle, "fontName" | "fontSize" | "bold" | "italic">): string {
  const known = styleFonts.get(s);
  if (known) return known;
  const key = `${s.fontName}|${s.fontSize}|${s.bold ? 1 : 0}${s.italic ? 1 : 0}`;
  let f = fontCache.get(key);
  if (!f) {
    const name = s.fontName.replace(/["\\;{}<>]/g, "").trim();
    const fam = name ? `${familyPrefix(name)}${FALLBACK}` : FALLBACK;
    f = `${s.italic ? "italic " : ""}${s.bold ? "bold " : ""}${+fontPx(s.fontSize || 11).toFixed(2)}px ${fam}`;
    fontCache.set(key, f);
    fontRequester?.(f);
  }
  styleFonts.set(s, f);
  return f;
}

export interface Measurer {
  width(font: string, text: string): number;
  /** Device pixels per CSS pixel the widths are snapped to (the grid's measurer). */
  readonly dpr?: number;
  /** Width of `text` laid out as Excel does (glyph advances snapped to whole CSS pixels at
   * any screen density). When given, a number fits a cell if this width or `width` does. */
  excelWidth?(font: string, text: string): number;
  /** Width of `text` as the browser draws it, not snapped. Used where the snapped width is 0. */
  naturalWidth?(font: string, text: string): number;
  /** When given, the width of a text is the sum of this over its `pieces`: a line can then be
   * measured by adding, without measuring its beginning again. */
  readonly advance?: (font: string, piece: string) => number;
}

/** Most characters a fill (`*x`, or a cell aligned `fill`) draws in one cell. */
export const MAX_FILL = 16_384;
/** A line longer than this is measured and drawn in parts, and only the visible ones. */
export const LONG_LINE = 1024;

/** Slack for float error when comparing a text's width with the room for it. */
export const FIT_EPS = 1e-6;

/**
 * What the `_x` and `?` blanks of a text add to its plain width: each placeholder space is
 * laid out as wide as its pad's character. Widths of the grid's measurer are sums of glyph
 * advances, so `m.width(font, text) + padExtra(…)` is the text's width as Excel lays it out.
 * `excel` measures with `m.excelWidth` (0 when the measurer has none). 0 without pads.
 */
export function padExtra(m: Measurer, font: string, pads: readonly TilePad[] | null | undefined, excel = false): number {
  if (!pads || pads.length === 0) return 0;
  const w = excel ? m.excelWidth?.bind(m) : m.width.bind(m);
  if (!w) return 0;
  const space = w(font, " ");
  let extra = 0;
  for (const p of pads) extra += w(font, p.ch) - space;
  return extra;
}

/** Width of `text` with its pads laid out (`padExtra`). */
export function paddedWidth(m: Measurer, font: string, text: string, pads?: readonly TilePad[] | null): number {
  if (pads?.length && hasRtl(text)) return partsWidth((t) => m.width(font, t), text, pads);
  return m.width(font, text) + padExtra(m, font, pads);
}

/** Width of `text` with its pads laid out, in Excel's whole pixels (`Measurer.excelWidth`). */
export function paddedExcelWidth(m: Measurer, font: string, text: string, pads?: readonly TilePad[] | null): number {
  const w = (t: string) => m.excelWidth!(font, t);
  if (pads?.length && hasRtl(text)) return partsWidth(w, text, pads);
  return w(text) + padExtra(m, font, pads, true);
}

/** Text from right to left is not the sum of its letters: the parts between the pads count as they are drawn. */
function partsWidth(width: (t: string) => number, text: string, pads: readonly TilePad[]): number {
  let w = 0;
  let from = 0;
  for (const p of pads) {
    if (p.at > from) w += width(text.slice(from, p.at));
    w += width(p.ch);
    from = p.at + 1;
  }
  return from < text.length ? w + width(text.slice(from)) : w;
}

/**
 * The pads of `text` that sit on a U+0020 placeholder, in order (`null` when none): a stale
 * or out-of-range pad is dropped instead of widening the wrong character.
 */
export function validPads(text: string, pads: readonly TilePad[] | null | undefined): TilePad[] | null {
  if (!pads || pads.length === 0) return null;
  const out: TilePad[] = [];
  let last = -1;
  for (const p of pads) if (p.at > last && text.charCodeAt(p.at) === 32) out.push(p), (last = p.at);
  return out.length ? out : null;
}

/** `pads` after `inserted` UTF-16 units were inserted at `at` (a `*x` fill expanded there). */
export function shiftPads(pads: readonly TilePad[], at: number, inserted: number): TilePad[] {
  return pads.map((p) => (p.at >= at ? { at: p.at + inserted, ch: p.ch } : p));
}

/**
 * Whether `text` fits in `max` pixels by Excel's rule: its width at the screen's precision or,
 * when the measurer has one, its Excel width (whole pixels), whichever is smaller. `w` is
 * the text's width with its `pads` (`paddedWidth`) when the caller has it.
 */
export function fitsWidth(m: Measurer, font: string, text: string, max: number, w?: number, pads?: readonly TilePad[] | null): boolean {
  if ((w ?? paddedWidth(m, font, text, pads)) <= max + FIT_EPS) return true;
  return m.excelWidth !== undefined && paddedExcelWidth(m, font, text, pads) <= max + FIT_EPS;
}

/** A part of a long line: its text, its place from the start of the line and its width. */
export interface LinePart {
  text: string;
  x: number;
  w: number;
}

/**
 * Caches `measureText` widths per font and text (cleared when it grows past `limit`; a long text
 * counts for more than one). With `snap` (the grid), a text's width is the sum of the advances of its
 * `pieces` rounded to whole pixels, as common spreadsheet apps lay cell text out, and `runs` places the glyphs on those
 * positions; without it (the cell editor) widths are the browser's.
 */
export class MeasureCache implements Measurer {
  private readonly raws = new Map<string, Map<string, number>>();
  private readonly snapped = new Map<string, Map<string, number>>();
  private readonly runCache = new Map<string, Map<string, Array<[string, number]>>>();
  private readonly partCache = new Map<string, Map<string, LinePart[]>>();
  private readonly lineCache = new Map<string, Map<string, string[]>>();
  private readonly clusterCache = new Map<string, Map<string, string[]>>();
  private count = 0;
  hits = 0;
  misses = 0;
  private step = 1;
  constructor(
    private readonly ctx: { font: string; measureText(t: string): { width: number } },
    private readonly limit = 50_000,
    private readonly snap = false,
  ) {
    if (snap) this.advance = (font, piece) => snapTo(this.raw(font, piece), this.step);
  }
  readonly advance?: (font: string, piece: string) => number;

  private lookup<T>(maps: Map<string, Map<string, T>>, font: string, text: string, make: () => T): T {
    const known = maps.get(font)?.get(text);
    if (known !== undefined) {
      this.hits++;
      return known;
    }
    this.misses++;
    const v = make();
    if (this.count >= this.limit) this.drop();
    let map = maps.get(font);
    if (!map) {
      map = new Map();
      maps.set(font, map);
    }
    map.set(text, v);
    this.count += 1 + (text.length >> 6);
    return v;
  }

  /** The browser's advance width of `text`. */
  private raw(font: string, text: string): number {
    return this.lookup(this.raws, font, text, () => this.measureNow(font, text));
  }

  /**
   * Measures `text` in `font` on the context, uncached. The font is set on every call and the
   * context's own font put back: the painter sets `ctx.font` too and `save`/`restore` reset
   * it, so a font remembered from an earlier call may no longer be the context's, and a width
   * measured in another font (the headers', a previous cell's) would place the glyphs of a
   * run apart from where the browser draws them.
   */
  private measureNow(font: string, text: string): number {
    const prev = this.ctx.font;
    this.ctx.font = font;
    const w = this.ctx.measureText(text).width;
    this.ctx.font = prev;
    return w;
  }

  /** Device pixels per CSS pixel widths snap to (1 without `snap`). */
  get dpr(): number {
    return this.snap ? this.step : 1;
  }

  /** Snaps to `dpr` device pixels from now on (the grid's canvas ratio). */
  setDpr(dpr: number): void {
    const d = dpr > 0 && Number.isFinite(dpr) ? dpr : 1;
    if (d === this.step) return;
    this.step = d;
    this.snapped.clear();
    this.runCache.clear();
    this.partCache.clear();
    this.lineCache.clear();
  }

  width(font: string, text: string): number {
    if (!this.snap) return this.raw(font, text);
    return this.lookup(this.snapped, font, text, () => snappedWidth((c) => this.raw(font, c), text, this.step));
  }

  /** Width of `text` with each glyph's advance snapped to whole CSS pixels at any screen
   * density: Excel's GDI layout, which its column AutoFit measures. */
  excelWidth(font: string, text: string): number {
    return snappedWidth((c) => this.raw(font, c), text, 1);
  }

  /** Pieces of `text` to draw with one `fillText` each and their x offsets, so that every
   * glyph lands within half a device pixel of its snapped position. A piece's pens are measured
   * as the browser draws it (kerning and ligatures included), not summed from single glyphs. */
  runs(font: string, text: string): Array<[string, number]> {
    if (!this.snap) return [[text, 0]];
    return this.lookup(this.runCache, font, text, () =>
      snappedRuns((c) => this.raw(font, c), text, 0.5 / this.step, this.step, (run) => this.measureNow(font, run)),
    );
  }

  naturalWidth(font: string, text: string): number {
    return this.raw(font, text);
  }

  /** `text` in parts of about `LONG_LINE` characters, each at its snapped place in the line. */
  parts(font: string, text: string): LinePart[] {
    return this.lookup(this.partCache, font, text, () => {
      if (!this.snap || text.length <= LONG_LINE) return [{ text, x: 0, w: this.width(font, text) }];
      const out: LinePart[] = [];
      let part = "";
      let x = 0;
      let w = 0;
      const flush = () => {
        if (part) out.push({ text: part, x, w });
        x += w;
        part = "";
        w = 0;
      };
      for (const c of pieces(text)) {
        if (part.length + c.length > LONG_LINE) flush();
        part += c;
        w += this.advance!(font, c);
      }
      flush();
      return out;
    });
  }

  /** `wrapLines` of `text`, cached. */
  lines(font: string, text: string, max: number): string[] {
    return this.lookup(this.lineCache, `${max}|${font}`, text, () => wrapLines(this, font, text, max));
  }

  /** `clusters` of `text`, cached. */
  letters(text: string): string[] {
    return this.lookup(this.clusterCache, "", text, () => clusters(text));
  }

  get size(): number {
    return this.count;
  }

  private drop(): void {
    this.raws.clear();
    this.snapped.clear();
    this.runCache.clear();
    this.partCache.clear();
    this.lineCache.clear();
    this.clusterCache.clear();
    this.count = 0;
  }

  /** Drops every cached width (a web font arrived, so widths changed). */
  clear(): void {
    this.drop();
  }
}

/** Word wrap within `max` pixels: explicit newlines first, then spaces, then clusters for
 * a word longer than a line. The work grows with the text, not with the length of its lines. */
export function wrapLines(m: Measurer, font: string, text: string, max: number): string[] {
  const out: string[] = [];
  for (const para of text.split(/\r?\n/)) {
    if (para === "") out.push("");
    else if (m.advance && !hasRtl(para)) wrapAdding(m.advance, font, para, max, out);
    else wrapMeasuring(m, font, para, max, out);
  }
  return out;
}

const words = (para: string) => para.split(/(?<= )/);

/** Wraps a paragraph whose width is the sum of its pieces' advances. */
function wrapAdding(advance: (font: string, piece: string) => number, font: string, para: string, max: number, out: string[]) {
  let line = "";
  // Width of the line, and of the line without the blanks at its end.
  let w = 0;
  let inked = 0;
  for (const word of words(para)) {
    const parts = pieces(word);
    const add = (from: number, ink: number): [number, number] => {
      let sum = from;
      for (const c of parts) {
        sum += advance(font, c);
        if (c.trim() !== "") ink = sum;
      }
      return [sum, ink];
    };
    const [w1, ink1] = add(w, inked);
    if (ink1 <= max) {
      line += word;
      [w, inked] = [w1, ink1];
    } else if (line !== "") {
      out.push(line.trimEnd());
      line = word;
      [w, inked] = add(0, 0);
    } else {
      // A word wider than the cell breaks between clusters.
      let part = "";
      const flush = () => {
        if (part) out.push(part);
        part = "";
        w = inked = 0;
      };
      const put = (t: string, a: number) => {
        if (w + a > max) flush();
        part += t;
        w += a;
        if (t.trim() !== "") inked = w;
      };
      for (const c of parts) {
        const a = advance(font, c);
        if (w + a <= max || !isShaped(c)) {
          put(c, a);
          continue;
        }
        // A stretch that is drawn whole: as much of it as fits, then the rest on the next lines.
        const letters = clusters(c);
        for (let i = 0; i < letters.length; ) {
          let [n, head] = longestHead(letters, i, (t) => w + advance(font, t) <= max);
          if (n === 0) {
            flush();
            [n, head] = longestHead(letters, i, (t) => advance(font, t) <= max);
            if (n === 0) [n, head] = [1, letters[i]];
          }
          put(head, advance(font, head));
          i += n;
          if (i < letters.length) flush();
        }
      }
      line = part;
    }
  }
  out.push(line.trimEnd());
}

/** Wraps a paragraph by the width of whole lines. Of a long line only the end is measured with each new word. */
function wrapMeasuring(m: Measurer, font: string, para: string, max: number, out: string[]) {
  let line = "";
  // The end of the line that is still measured, the width before it, and that of the line without its last blanks.
  let tail = "";
  let before = 0;
  let inked = 0;
  const start = (t: string) => {
    line = tail = t;
    before = 0;
    inked = t.trim() === "" ? 0 : m.width(font, t.trimEnd());
  };
  for (const word of words(para)) {
    if (tail.length > RUN_TAIL) {
      before += m.width(font, tail);
      tail = "";
    }
    const w = word.trim() === "" ? inked : before + m.width(font, (tail + word).trimEnd());
    if (w <= max) {
      line += word;
      tail += word;
      inked = w;
    } else if (line !== "") {
      out.push(line.trimEnd());
      start(word);
    } else {
      const letters = clusters(word);
      let i = 0;
      let part = "";
      while (i < letters.length) {
        const [n, head] = longestHead(letters, i, (t) => m.width(font, t) <= max);
        part = n ? head : letters[i];
        i += Math.max(1, n);
        if (i < letters.length) out.push(part);
      }
      start(part);
    }
  }
  out.push(line.trimEnd());
}

/** Characters at the end of a line that are measured again with each new word. */
const RUN_TAIL = 256;

/**
 * How many of `letters` from `from` on fit together, and their text. Looks at texts of growing length and then
 * between the last two, so that a wide line is measured a few times and not once per letter.
 */
function longestHead(letters: string[], from: number, fits: (text: string) => boolean): [number, string] {
  const head = (n: number) => letters.slice(from, from + n).join("");
  const most = letters.length - from;
  let lo = 0;
  let hi = 1;
  while (hi <= most && fits(head(hi))) {
    lo = hi;
    hi = Math.min(most, hi * 2);
    if (lo === most) return [most, head(most)];
  }
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (fits(head(mid))) lo = mid;
    else hi = mid;
  }
  return [lo, head(lo)];
}

/** `########` as wide as fits (at least one `#`). */
export function hashes(m: Measurer, font: string, max: number): string {
  const w = fillStep(m, font, "#") || 1;
  return "#".repeat(Math.min(MAX_FILL, Math.max(1, Math.floor(max / w))));
}

/** Width of one repeat of a fill: snapped, or as drawn where that rounds to 0 (a small zoom); 0 for text without width. */
export function fillStep(m: Measurer, font: string, text: string): number {
  const w = m.width(font, text);
  if (w > 0) return w;
  const natural = m.naturalWidth?.(font, text) ?? 0;
  return natural > 0 ? natural : 0;
}

/** How many repeats of `step` pixels fit in `room`. `+ 1e-9`: an exact quotient stays whole. */
export function fillCount(room: number, step: number): number {
  return step > 0 && room > 0 ? Math.floor(room / step + 1e-9) : 0;
}

/**
 * A `*x` fill: `ch` repeated at `at` until the text is `max` wide, `MAX_FILL` characters at most. With `pads`, the text's
 * blanks count at their characters' widths (shift them with `shiftPads` afterwards).
 */
export function expandFill(m: Measurer, font: string, text: string, fill: { at: number; ch: string }, max: number, pads?: readonly TilePad[] | null): string {
  const before = text.slice(0, fill.at);
  const after = text.slice(fill.at);
  const w = fillStep(m, font, fill.ch);
  const extra = padExtra(m, font, pads);
  const plain = m.width(font, before + after) + extra;
  let n = Math.min(fillCount(max - plain, w), Math.floor(MAX_FILL / fill.ch.length));
  // A character that a snapped sum would push past `max` by float error, or more where
  // characters side by side are wider than alone, goes.
  while (n > 0) {
    const wide = m.width(font, before + fill.ch.repeat(n) + after) + extra;
    if (wide <= max + FIT_EPS) break;
    const each = Math.max(w, (wide - plain) / n);
    n = Math.max(0, n - Math.max(1, Math.ceil((wide - max) / each - 1e-6)));
  }
  return before + fill.ch.repeat(n) + after;
}

/**
 * Excel's overflow rule: text that does not fit spills into empty neighbours (no value, not
 * merged, tile loaded) — to the right when left-aligned, to the left when right-aligned, both
 * ways when centred — and stops at the first non-empty one. Returns the first and last
 * column of the span and its left and right pixel edges (content pixels).
 */
export function overflowSpan(o: {
  row: number;
  col: number;
  need: number;
  align: "left" | "right" | "center";
  cols: Axis;
  source: CellSource;
  isMerged: (row: number, col: number) => boolean;
}): { c0: number; c1: number; left: number; right: number } {
  const { row, col, cols, source } = o;
  let c0 = col;
  let c1 = col;
  let left = cols.offset(col);
  let right = cols.offset(col + 1);
  const free = (c: number) => c >= 0 && c < cols.count && source.loaded(row, c) && !hasValue(source.cellAt(row, c)) && !o.isMerged(row, c);
  const width = () => right - left;
  if (width() >= o.need) return { c0, c1, left, right };
  if (o.align === "left") {
    while (width() < o.need && c1 - col < OVERFLOW_LIMIT && free(c1 + 1)) right = cols.offset(++c1 + 1);
  } else if (o.align === "right") {
    while (width() < o.need && col - c0 < OVERFLOW_LIMIT && free(c0 - 1)) left = cols.offset(--c0);
  } else {
    const centre = (cols.offset(col) + cols.offset(col + 1)) / 2;
    const half = o.need / 2;
    while (centre + half > right && c1 - col < OVERFLOW_LIMIT && free(c1 + 1)) right = cols.offset(++c1 + 1);
    while (centre - half < left && col - c0 < OVERFLOW_LIMIT && free(c0 - 1)) left = cols.offset(--c0);
  }
  return { c0, c1, left, right };
}
