/*
 * Split out of `paintCells.ts` to keep files short.
 * A host may keep its own copy of this module; keep both in step.
 */
/** Cell text of the canvas grid: alignment, wrap, overflow, shrink, `####`, rotation and decoration. */
import { isNumberText, type TileStyle } from "./tileCodec.js";
import { cssColor } from "./borders.js";
import type { CellRef } from "./cellSource.js";
import { baseDirection, fitCellWidth, hasRtl, innerWidth, isShaped, neededWidth, pieces, textLeft } from "./cellFit.js";
import { decimalOf, generalFit } from "./generalFit.js";
import type { Region } from "./geometry.js";
import type { Ctx2D, PaintOptions, PaintStats } from "./paintCells.js";
import type { TilePad } from "./tileCodec.js";
import { CELL_PAD, expandFill, fillCount, fillStep, FIT_EPS, fitsWidth, fontFor, fontPx, hashes, INDENT_PX, LINE_HEIGHT, LONG_LINE, MAX_FILL, overflowSpan, paddedExcelWidth, paddedWidth, shiftPads, validPads, type MeasureCache } from "./textLayout.js";

/** Text of a cell as painted: the formula in formula view, else the display text. */
export function cellText(ref: CellRef, showFormulas = false): string {
  if (showFormulas && ref.cell.formula) return `=${ref.cell.formula}`;
  return ref.cell.text ?? "";
}

/** Effective horizontal alignment of a cell's text. */
export function hAlignOf(ref: CellRef, showFormulas = false): "left" | "right" | "center" | "fill" | "justify" {
  const h = ref.style.hAlign;
  if (h === "general") return showFormulas && ref.cell.formula ? "left" : ref.cell.align;
  if (h === "centerContinuous") return "center";
  if (h === "distributed") return "justify";
  return h;
}

function wraps(s: TileStyle): boolean {
  return s.wrap || s.hAlign === "justify" || s.hAlign === "distributed" || s.vAlign === "justify" || s.vAlign === "distributed";
}

export interface Span {
  row: number;
  col: number;
  lastRow: number;
  lastCol: number;
}

/**
 * The mark of a value the crate computed because the file stored none: a small triangle in
 * the cell's top-left corner, blue when computed, amber when it could not be calculated here
 * (`failed`): no value, or the saved one, which may be out of date.
 */
function paintComputedMark(ctx: Ctx2D, x0: number, y0: number, failed: boolean) {
  paintCorner(ctx, x0, y0, failed ? "#D97706" : "#6B8FD6");
}

function paintCorner(ctx: Ctx2D, x0: number, y0: number, color: string) {
  ctx.fillStyle = color;
  for (let i = 0; i < 5; i++) ctx.fillRect(x0 + 1, y0 + 1 + i, 5 - i, 1);
}

/** Text lower than this many device pixels is a line in its place: nobody reads it, and a sheet zoomed out has 100,000. */
const READABLE_PX = 3.2;

/** The place and about the width of text that is too small to read, without measuring it. */
function paintTinyText(ctx: Ctx2D, ref: CellRef, text: string, span: Span, X: (c: number) => number, Y: (r: number) => number, o: PaintOptions, reg: Region, stats: PaintStats) {
  if (span.lastCol < reg.c0 || span.col > reg.c1) return;
  const s = ref.style;
  const size = fontPx(s.fontSize || 11);
  const x0 = X(span.col) + CELL_PAD;
  const room = X(span.lastCol + 1) - CELL_PAD - x0;
  const y0 = Y(span.row);
  const y1 = Y(span.lastRow + 1);
  if (room <= 0 || y1 - y0 <= 1) return;
  const w = Math.min(room, text.length * size * 0.5);
  const h = hAlignOf(ref, o.showFormulas);
  const x = h === "right" ? x0 + room - w : h === "center" ? x0 + (room - w) / 2 : x0;
  // The low letters of the line: half its height, at half the weight.
  const line = size * LINE_HEIGHT;
  const top = s.vAlign === "top" ? y0 + 1 : s.vAlign === "bottom" ? y1 - 2 - line : (y0 + y1 - line) / 2;
  const color = ref.cell.color ?? s.fontColor;
  ctx.fillStyle = cssColor(((((color ?? 0xff) & 0xffffff00) >>> 0) | 0x80) >>> 0);
  ctx.fillRect(x, Math.max(y0, top + size * 0.3), w, Math.min(size * 0.5, y1 - y0));
  stats.texts++;
}

export function paintText(
  ctx: Ctx2D,
  ref: CellRef,
  span: Span,
  X: (c: number) => number,
  Y: (r: number) => number,
  o: PaintOptions,
  inMerge: (r: number, c: number) => boolean,
  reg: Region,
  stats: PaintStats,
) {
  const { geo, measure, palette } = o;
  const s = ref.style;
  // The cell shows its formula instead of its value.
  const asFormula = !!o.showFormulas && !!ref.cell.formula;
  let text = cellText(ref, o.showFormulas);
  if (!text) return;
  if (fontPx(s.fontSize || 11) * (o.scale ?? 1) < READABLE_PX && s.rotation === 0) return paintTinyText(ctx, ref, text, span, X, Y, o, reg, stats);
  // Of the whole cell: each wrapped line and each part between blanks follows it.
  const rtl = baseDirection(text) === "rtl";
  // Blanks of `_x` and `?`: laid out as wide as their characters, drawn as nothing.
  let pads = asFormula ? null : validPads(text, ref.cell.pads);
  let font = fontFor(s);
  let size = fontPx(s.fontSize || 11);
  let lineH = size * LINE_HEIGHT;
  const x0 = X(span.col);
  const x1 = X(span.lastCol + 1);
  const y0 = Y(span.row);
  const y1 = Y(span.lastRow + 1);
  const cellW = x1 - x0;
  const cellH = y1 - y0;
  if (cellW <= 1 || cellH <= 1) return;
  if (o.computedMarks && ref.cell.amba && span.lastCol >= reg.c0 && span.col <= reg.c1) paintComputedMark(ctx, x0, y0, !!ref.cell.amba.note || !!ref.cell.amba.outdated);
  else if (o.numberTextMarks && isNumberText(ref.cell) && span.lastCol >= reg.c0 && span.col <= reg.c1) paintCorner(ctx, x0, y0, "#1E8E4E");
  const color = ref.cell.color ?? s.fontColor;
  const fillStyle = color ? cssColor(color) : palette.text;
  const isNumber = ref.cell.value.kind === "number" && !asFormula;
  let h = hAlignOf(ref, o.showFormulas);
  const indent = s.indent * INDENT_PX;
  // The width text must fit in: a single column's stored width at the screen's precision.
  const fitW = span.col === span.lastCol ? fitCellWidth(cellW, geo.colChars(span.col), measure.dpr, geo.mdw) : cellW;
  const inner = innerWidth(fitW, indent);
  // A cell beside the region shows in it only through overflow: text that is too wide and
  // aligned towards the region, reaching its edge.
  if (span.lastCol < reg.c0 || span.col > reg.c1) {
    if (ref.cell.value.kind !== "text" || wraps(s) || s.shrink || s.rotation !== 0 || h === "fill" || asFormula) return;
    const need = neededWidth(paddedWidth(measure, font, text, pads), indent);
    const left = span.lastCol < reg.c0;
    if (left ? h === "right" : h === "left" || h === "justify") return;
    const reach = h === "center" ? (need - fitW) / 2 : need - fitW;
    if (reach <= 0) return;
    if (left ? x1 + reach < reg.x : x0 - reach > reg.x + reg.w) return;
  }

  if (s.rotation !== 0) {
    paintRotated(ctx, text, s, font, size, fillStyle, x0, y0, cellW, cellH, h, measure, reg, rtl);
    o.state.font = "";
    stats.texts++;
    return;
  }

  let lines: string[];
  let repeat: Repeat | null = null;
  // A number that fits by Excel's whole-pixel layout but not by the screen's snapped one is
  // drawn on Excel's pens, inside its padding (Excel's saved bestFit widths are that tight).
  let excelPens = false;
  let clipL = x0;
  let clipR = x1 - 1;
  if (wraps(s) && !isNumber) {
    pads = null;
    lines = measure.lines(font, text, inner);
    if (h === "fill" || h === "justify") h = "left";
  } else {
    // A `General` number takes as many digits as the cell shows, as in Excel.
    if (isNumber && s.general && ref.cell.value.kind === "number") {
      const fitted = generalFit(ref.cell.value.value, decimalOf(text), (t) => fitsWidth(measure, font, t, inner)) ?? text;
      if (fitted !== text) pads = null;
      text = fitted;
    }
    // `####` is decided on the text without its `*x` fill: the fill is elastic (Excel drops it
    // before it hashes), and expanding it first could overshoot `inner` by float error.
    let w = paddedWidth(measure, font, text, pads);
    // Shrink to fit: a smaller font instead of overflow or ####, as Excel draws it.
    if (s.shrink && w > inner + FIT_EPS && inner > 0) {
      const shrunk = shrinkFont(s, inner / w);
      font = shrunk.font;
      size = shrunk.size;
      lineH = size * LINE_HEIGHT;
      w = paddedWidth(measure, font, text, pads);
    }
    const hashed = isNumber && !s.shrink && !fitsWidth(measure, font, text, inner, w, pads);
    excelPens = isNumber && !s.shrink && !hashed && w > inner + FIT_EPS;
    if (hashed) {
      text = hashes(measure, font, inner);
      pads = null;
    } else if (ref.cell.fill && !o.showFormulas) {
      // On Excel's pens the text already takes the whole cell: no room for the fill.
      if (!excelPens) {
        const { at, ch } = ref.cell.fill;
        repeat = repeatOf(measure, font, text, ch, at, inner - w);
        if (!repeat) {
          const plain = text.length;
          text = expandFill(measure, font, text, ref.cell.fill, inner, pads);
          if (pads) pads = shiftPads(pads, at, text.length - plain);
        }
      }
    } else if (h === "fill") {
      pads = null;
      // The first copy is the text itself; one more for each time it fits beside it.
      const step = fillStep(measure, font, text);
      repeat = repeatOf(measure, font, text, text, text.length, inner - step);
      if (!repeat) text = text.repeat(Math.max(1, fillCount(inner, step)));
      h = "left";
    }
    if (!hashed) w = paddedWidth(measure, font, text, pads) + (repeat ? repeat.n * repeat.step : 0);
    if (!hashed && w > inner + FIT_EPS && !s.shrink && span.row === span.lastRow && span.col === span.lastCol && ref.cell.value.kind === "text") {
      const align = h === "right" ? "right" : h === "center" ? "center" : "left";
      const sp = overflowSpan({ row: span.row, col: span.col, need: neededWidth(w, indent), align, cols: geo.cols, source: o.source, isMerged: inMerge });
      if (sp.c0 !== span.col || sp.c1 !== span.col) {
        clipL = geo.headerW + sp.left - reg.sx;
        clipR = geo.headerW + sp.right - reg.sx - 1;
        // The gridlines under the overflowing text disappear, as in Excel.
        if (geo.showGridLines) {
          ctx.fillStyle = palette.paper;
          for (let c = sp.c0; c < sp.c1; c++) {
            const a = o.source.cellAt(span.row, c)?.style.fill;
            const b = o.source.cellAt(span.row, c + 1)?.style.fill;
            if (a == null && b == null) ctx.fillRect(X(c + 1) - 1, y0, 1, cellH - 1);
          }
        }
      }
    }
    if (h === "justify") h = "left";
    lines = [text];
  }

  // Vertical placement of the block of lines.
  const ascent = size * 0.78;
  const descent = size * 0.22;
  const blockH = lines.length * lineH;
  const v = s.vAlign;
  let top: number;
  if (v === "top") top = y0 + 1;
  else if (v === "center" || v === "justify" || v === "distributed") top = y0 + (cellH - 1 - blockH) / 2;
  else top = y1 - 1 - blockH - 1;
  if (lines.length > 1 && top < y0 + 1 && v !== "bottom") top = y0 + 1;

  const textW = lines.length !== 1 ? 0 : excelPens ? paddedExcelWidth(measure, font, lines[0], pads) : paddedWidth(measure, font, lines[0], pads) + (repeat ? repeat.n * repeat.step : 0);
  const needsClip = lines.length > 1 || textW > clipR - clipL - 2 * CELL_PAD || blockH > cellH;
  // Set before `save` so a `restore` keeps it.
  if (o.state.font !== font) {
    ctx.font = font;
    o.state.font = font;
  }
  if (needsClip) {
    ctx.save();
    ctx.beginPath();
    ctx.rect(clipL, y0, clipR - clipL, cellH - 1);
    ctx.clip();
  }
  ctx.fillStyle = fillStyle;
  ctx.textBaseline = "alphabetic";
  // What can be seen of the text, with room for ink beside a glyph's own box.
  const seen: Seen = { left: Math.max(clipL, reg.x) - 2 * size, right: Math.min(clipR, reg.x + reg.w) + 2 * size, rtl };
  if (rtl) ctx.direction = "rtl";
  let first = 0;
  let last = lines.length - 1;
  if (last > 0) {
    first = Math.max(0, Math.floor((Math.max(y0, reg.y) - top) / lineH) - 1);
    last = Math.min(last, Math.ceil((Math.min(y1, reg.y + reg.h) - top) / lineH) + 1);
  }
  for (let i = first; i <= last; i++) {
    const line = lines[i];
    const lw = lines.length === 1 ? textW : measure.width(font, line);
    const x = h === "right" ? textLeft("right", x0, clipR, lw, indent) : h === "center" ? textLeft("center", x0, x1 - 1, lw) : textLeft("left", x0, clipR, lw, indent);
    const baseline = top + i * lineH + (lineH - (ascent + descent)) / 2 + ascent;
    ctx.textAlign = "left";
    if (excelPens) drawOnExcelPens(ctx, measure, font, line, pads, x, baseline, rtl);
    else if (repeat) drawRepeat(ctx, measure, font, line, pads, repeat, x, baseline, seen);
    else if (pads) drawPadded(ctx, measure, font, line, pads, x, baseline, seen);
    else drawLine(ctx, measure, font, line, x, baseline, seen);
    decorate(ctx, s, x, baseline, lw, size, x0 + CELL_PAD, x1 - 1 - CELL_PAD);
    stats.texts++;
  }
  if (needsClip) ctx.restore();
  if (rtl) ctx.direction = "ltr";
}

/**
 * Width of `text` for a column AutoFit: the wider of Excel's layout (whole-pixel glyphs) and
 * the grid's own (glyphs snapped to the screen's device pixels), so a fitted column holds the
 * text by the painter's rule too and never shows `####`. Give it `autofitRef`'s text, so `_x`
 * and `?` blanks count at their characters' widths.
 */
export function autofitTextWidth(measure: Pick<MeasureCache, "excelWidth" | "width">, font: string, text: string): number {
  const w = Math.max(measure.excelWidth(font, text), measure.width(font, text));
  // The painter rounds the parts between the pads of such text one by one, this the whole line.
  return hasRtl(text) ? w + RTL_SLACK : w;
}

const RTL_SLACK = 2;

/**
 * `ref` as AutoFit measures it: each pad's placeholder space replaced by its character. Both
 * widths of the grid's measurer are sums of per-glyph advances, so this text is exactly as wide
 * as the painter lays the padded text out (`paddedWidth`, `fitsWidth` with `pads`).
 */
export function autofitRef(ref: CellRef | null): CellRef | null {
  const text = ref?.cell.text;
  const pads = text ? validPads(text, ref.cell.pads) : null;
  if (!ref || !text || !pads) return ref;
  const chars = text.split("");
  for (const p of pads) chars[p.at] = p.ch;
  return { ...ref, cell: { ...ref.cell, text: chars.join("") } };
}

/** The x range in which text can be seen, and whether the cell reads from right to left. */
interface Seen {
  left: number;
  right: number;
  rtl: boolean;
}

/** A line from `x`. Of a long one, only the parts that can be seen are measured as drawn, and drawn. */
function drawLine(ctx: Ctx2D, measure: MeasureCache, font: string, line: string, x: number, baseline: number, seen: Seen) {
  if (line.length <= LONG_LINE) {
    // In a cell that reads from right to left the browser orders numbers and signs, so it gets the line whole.
    if (seen.rtl) ctx.fillText(line, x, baseline);
    else for (const [run, dx] of measure.runs(font, line)) ctx.fillText(run, x + dx, baseline);
    return;
  }
  for (const p of measure.parts(font, line)) {
    if (x + p.x > seen.right) break;
    if (x + p.x + p.w < seen.left) continue;
    for (const [run, dx] of measure.runs(font, p.text)) ctx.fillText(run, x + p.x + dx, baseline);
  }
}

/** `n` copies of `ch`, each `step` wide, put into a line at `at`. */
interface Repeat {
  at: number;
  ch: string;
  n: number;
  step: number;
}

/**
 * A fill that is drawn apart from its line, in `room` pixels: a long one, of which only the visible copies are
 * drawn, and one whose copies are not as wide side by side as alone. Null for all others: they are
 * written into the line.
 */
function repeatOf(measure: MeasureCache, font: string, text: string, ch: string, at: number, room: number): Repeat | null {
  const step = fillStep(measure, font, ch);
  const n = fillCount(room + FIT_EPS, step);
  const inLine = measure.width(font, ch) > 0 && !isShaped(ch) && !hasRtl(text) && text.length + n * ch.length <= LONG_LINE;
  return inLine ? null : { at, ch, n, step };
}

/** A line with a repeated part: what is before it, the copies that can be seen, what is after it. */
function drawRepeat(ctx: Ctx2D, measure: MeasureCache, font: string, line: string, pads: readonly TilePad[] | null, r: Repeat, x: number, baseline: number, seen: Seen) {
  const head = line.slice(0, r.at);
  const headPads = pads?.filter((p) => p.at < r.at) ?? [];
  const rest = line.slice(r.at);
  const restPads = pads?.filter((p) => p.at >= r.at).map((p) => ({ at: p.at - r.at, ch: p.ch })) ?? [];
  const headW = paddedWidth(measure, font, head, headPads);
  const restW = paddedWidth(measure, font, rest, restPads);
  const wide = r.n * r.step;
  // From right to left the head stands at the right end and the rest at the left one.
  const [headX, from, restX] = seen.rtl ? [x + restW + wide, x + restW, x] : [x, x + headW, x + headW + wide];
  if (head) drawPadded(ctx, measure, font, head, headPads, headX, baseline, seen);
  drawCopies(ctx, measure, font, r, from, baseline, seen);
  if (rest) drawPadded(ctx, measure, font, rest, restPads, restX, baseline, seen);
}

/** The copies of a fill that can be seen, the first at `from`. */
function drawCopies(ctx: Ctx2D, measure: MeasureCache, font: string, r: Repeat, from: number, baseline: number, seen: Seen) {
  if (r.n === 0 || r.ch.trim() === "") return;
  // Several copies to a call, but one at a time where they would change each other.
  const snapped = measure.width(font, r.ch) > 0;
  const each = isShaped(r.ch) ? 1 : Math.max(1, Math.floor(LONG_LINE / 2 / r.ch.length));
  // Counted from the first copy, so that they stay in their places while the sheet scrolls.
  let i = Math.max(0, Math.floor((seen.left - from) / (each * r.step))) * each;
  let left = MAX_FILL;
  for (; i < r.n && from + i * r.step <= seen.right && left > 0; i += each) {
    const copies = r.ch.repeat(Math.min(each, r.n - i));
    left -= copies.length;
    if (snapped) drawLine(ctx, measure, font, copies, from + i * r.step, baseline, seen);
    else ctx.fillText(copies, from + i * r.step, baseline);
  }
}

/** `text` drawn piece by piece on Excel's whole-pixel pens from `x`; a pad advances the pen
 * by its character's width and draws nothing. */
function drawOnExcelPens(ctx: Ctx2D, measure: MeasureCache, font: string, text: string, pads: readonly TilePad[] | null, x: number, baseline: number, rtl: boolean) {
  const width = (t: string) => measure.excelWidth(font, t);
  placeParts(text, pads ?? [], width, rtl, (seg, dx) => {
    let pen = x + dx;
    for (const c of pieces(seg)) {
      if (c.trim()) ctx.fillText(c, pen, baseline);
      pen += width(c);
    }
  });
}

/** A line whose pads (sorted placeholder spaces) take their characters' widths: the pieces
 * between them are drawn with their snapped runs, each pad leaves a gap. */
function drawPadded(ctx: Ctx2D, measure: MeasureCache, font: string, line: string, pads: readonly TilePad[], x: number, baseline: number, seen: Seen) {
  placeParts(line, pads, (t) => measure.width(font, t), seen.rtl, (seg, dx) => drawLine(ctx, measure, font, seg, x + dx, baseline, seen));
}

/** Calls `draw` with each part of `line` between its pads and its place from the line's left end. */
function placeParts(line: string, pads: readonly TilePad[], width: (t: string) => number, rtl: boolean, draw: (seg: string, dx: number) => void) {
  const parts: Array<[string, number, number]> = [];
  let from = 0;
  let dx = 0;
  const part = (end: number) => {
    if (end <= from) return;
    const seg = line.slice(from, end);
    const w = width(seg);
    parts.push([seg, dx, w]);
    dx += w;
  };
  for (const p of pads) {
    part(p.at);
    dx += width(p.ch);
    from = p.at + 1;
  }
  part(line.length);
  for (const [seg, at, w] of parts) draw(seg, rtl ? dx - at - w : at);
}

/** The font of `s` scaled by `k` (< 1), at least 1 pt. */
function shrinkFont(s: TileStyle, k: number): { font: string; size: number } {
  const pt = Math.max(1, Math.floor((s.fontSize || 11) * k * 4) / 4);
  return { font: fontFor({ fontName: s.fontName, fontSize: pt, bold: s.bold, italic: s.italic }), size: fontPx(pt) };
}

function decorate(ctx: Ctx2D, s: TileStyle, x: number, baseline: number, w: number, size: number, cellL: number, cellR: number) {
  const t = Math.max(1, Math.round(size / 14));
  if (s.underline !== "none") {
    const accounting = s.underline === "singleAccounting" || s.underline === "doubleAccounting";
    const ux = accounting ? cellL : x;
    const uw = accounting ? cellR - cellL : w;
    ctx.fillRect(ux, baseline + 1.5, uw, t);
    if (s.underline === "double" || s.underline === "doubleAccounting") ctx.fillRect(ux, baseline + 1.5 + 2 * t, uw, t);
  }
  if (s.strike) ctx.fillRect(x, baseline - size * 0.3, w, t);
}

/** Rotated text, basic: angles 1–90 counter-clockwise, 91–180 clockwise (`rotation - 90`),
 * 255 stacked letters; the rotated box is aligned like the cell's text. */
function paintRotated(
  ctx: Ctx2D,
  text: string,
  s: TileStyle,
  font: string,
  size: number,
  fill: string,
  x0: number,
  y0: number,
  w: number,
  h: number,
  hAlign: string,
  measure: MeasureCache,
  reg: Region,
  rtl: boolean,
) {
  ctx.save();
  ctx.beginPath();
  ctx.rect(x0, y0, w - 1, h - 1);
  ctx.clip();
  ctx.font = font;
  ctx.fillStyle = fill;
  ctx.textBaseline = "middle";
  const lineH = size * LINE_HEIGHT;
  if (s.rotation === 255) {
    const chars = measure.letters(text.replace(/\s+/g, " "));
    const blockH = chars.length * lineH;
    const top = s.vAlign === "top" ? y0 + 2 : s.vAlign === "center" ? y0 + (h - blockH) / 2 : y0 + h - 2 - blockH;
    ctx.textAlign = "center";
    const above = Math.max(y0, reg.y) - top;
    const below = Math.min(y0 + h, reg.y + reg.h) - top;
    const last = Math.min(chars.length - 1, Math.ceil(below / lineH) + 1);
    for (let i = Math.max(0, Math.floor(above / lineH) - 1); i <= last; i++) ctx.fillText(chars[i], x0 + w / 2, top + lineH / 2 + i * lineH);
    ctx.restore();
    return;
  }
  const deg = s.rotation <= 90 ? s.rotation : -(s.rotation - 90);
  const a = (deg * Math.PI) / 180;
  const tw = measure.width(font, text);
  const bw = Math.abs(tw * Math.cos(a)) + Math.abs(lineH * Math.sin(a));
  const bh = Math.abs(tw * Math.sin(a)) + Math.abs(lineH * Math.cos(a));
  const cx = hAlign === "right" ? x0 + w - CELL_PAD - bw / 2 : hAlign === "center" ? x0 + w / 2 : x0 + CELL_PAD + bw / 2;
  const cy = s.vAlign === "top" ? y0 + 2 + bh / 2 : s.vAlign === "center" ? y0 + h / 2 : y0 + h - 2 - bh / 2;
  ctx.translate(cx, cy);
  ctx.rotate(-a);
  ctx.textAlign = "center";
  if (rtl) ctx.direction = "rtl";
  ctx.fillText(text, 0, 0);
  ctx.direction = "ltr";
  ctx.restore();
}
