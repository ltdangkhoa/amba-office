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
import { snappedRuns, snappedWidth } from "./cellFit.js";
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
}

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
  return m.width(font, text) + padExtra(m, font, pads);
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
  return m.excelWidth !== undefined && m.excelWidth(font, text) + padExtra(m, font, pads, true) <= max + FIT_EPS;
}

/**
 * Caches `measureText` widths per font and text (cleared when it grows past `limit`). With
 * `snap` (the grid), a text's width is the sum of its glyphs' advances rounded to whole
 * pixels, as common spreadsheet apps lay cell text out, and `runs` places the glyphs on those
 * positions; without it (the cell editor) widths are the browser's.
 */
export class MeasureCache implements Measurer {
  private readonly raws = new Map<string, Map<string, number>>();
  private readonly snapped = new Map<string, Map<string, number>>();
  private readonly runCache = new Map<string, Map<string, Array<[string, number]>>>();
  private count = 0;
  hits = 0;
  misses = 0;
  private step = 1;
  constructor(
    private readonly ctx: { font: string; measureText(t: string): { width: number } },
    private readonly limit = 50_000,
    private readonly snap = false,
  ) {}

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
    this.count++;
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

  get size(): number {
    return this.count;
  }

  private drop(): void {
    this.raws.clear();
    this.snapped.clear();
    this.runCache.clear();
    this.count = 0;
  }

  /** Drops every cached width (a web font arrived, so widths changed). */
  clear(): void {
    this.drop();
  }
}

/** Word wrap within `max` pixels: explicit newlines first, then spaces, then characters for
 * a word longer than a line. */
export function wrapLines(m: Measurer, font: string, text: string, max: number): string[] {
  const out: string[] = [];
  for (const para of text.split(/\r?\n/)) {
    if (para === "") {
      out.push("");
      continue;
    }
    let line = "";
    for (const word of para.split(/(?<= )/)) {
      const next = line + word;
      if (m.width(font, next.trimEnd()) <= max || line === "") {
        if (line === "" && m.width(font, word.trimEnd()) > max) {
          // A word wider than the cell breaks between characters.
          let part = "";
          for (const ch of word) {
            if (part && m.width(font, part + ch) > max) {
              out.push(part);
              part = "";
            }
            part += ch;
          }
          line = part;
        } else line = next;
      } else {
        out.push(line.trimEnd());
        line = word;
      }
    }
    out.push(line.trimEnd());
  }
  return out;
}

/** `########` as wide as fits (at least one `#`). */
export function hashes(m: Measurer, font: string, max: number): string {
  const w = m.width(font, "#") || 1;
  return "#".repeat(Math.max(1, Math.floor(max / w)));
}

/**
 * A `*x` fill: `ch` repeated at `at` until the text is `max` wide. With `pads`, the text's
 * blanks count at their characters' widths (shift them with `shiftPads` afterwards).
 */
export function expandFill(m: Measurer, font: string, text: string, fill: { at: number; ch: string }, max: number, pads?: readonly TilePad[] | null): string {
  const before = text.slice(0, fill.at);
  const after = text.slice(fill.at);
  const w = m.width(font, fill.ch) || 1;
  const extra = padExtra(m, font, pads);
  // `+ 1e-9`: an exact quotient stays whole; the loop drops a character a snapped sum
  // would push past `max` by float error.
  let n = Math.max(0, Math.floor((max - m.width(font, before + after) - extra) / w + 1e-9));
  while (n > 0 && m.width(font, before + fill.ch.repeat(n) + after) + extra > max + FIT_EPS) n--;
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
