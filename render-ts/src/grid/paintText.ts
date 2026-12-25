/*
 * Split out of `paintCells.ts` to keep files short.
 * A host may keep its own copy of this module; keep both in step.
 */
/** Cell text of the canvas grid: alignment, wrap, overflow, shrink, `####`, rotation and decoration. */
import type { TileStyle } from "./tileCodec.js";
import { cssColor } from "./borders.js";
import type { CellRef } from "./cellSource.js";
import { clusters, fitCellWidth, innerWidth, neededWidth, textLeft } from "./cellFit.js";
import { decimalOf, generalFit } from "./generalFit.js";
import type { Region } from "./geometry.js";
import type { Ctx2D, PaintOptions, PaintStats } from "./paintCells.js";
import type { TilePad } from "./tileCodec.js";
import { CELL_PAD, expandFill, FIT_EPS, fitsWidth, fontFor, fontPx, hashes, INDENT_PX, LINE_HEIGHT, overflowSpan, padExtra, paddedWidth, shiftPads, validPads, wrapLines, type MeasureCache } from "./textLayout.js";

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
  ctx.fillStyle = failed ? "#D97706" : "#6B8FD6";
  for (let i = 0; i < 5; i++) ctx.fillRect(x0 + 1, y0 + 1 + i, 5 - i, 1);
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
    paintRotated(ctx, text, s, font, size, fillStyle, x0, y0, cellW, cellH, h, measure);
    o.state.font = "";
    stats.texts++;
    return;
  }

  let lines: string[];
  // A number that fits by Excel's whole-pixel layout but not by the screen's snapped one is
  // drawn on Excel's pens, inside its padding (Excel's saved bestFit widths are that tight).
  let excelPens = false;
  let clipL = x0;
  let clipR = x1 - 1;
  if (wraps(s) && !isNumber) {
    pads = null;
    lines = wrapLines(measure, font, text, inner);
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
        const plain = text.length;
        text = expandFill(measure, font, text, ref.cell.fill, inner, pads);
        if (pads) pads = shiftPads(pads, ref.cell.fill.at, text.length - plain);
      }
    } else if (h === "fill") {
      pads = null;
      const fw = measure.width(font, text) || 1;
      text = text.repeat(Math.max(1, Math.floor(inner / fw + 1e-9)));
      h = "left";
    }
    if (!hashed) w = paddedWidth(measure, font, text, pads);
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

  const textW = lines.length !== 1 ? 0 : excelPens ? measure.excelWidth(font, lines[0]) + padExtra(measure, font, pads, true) : paddedWidth(measure, font, lines[0], pads);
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
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const lw = lines.length === 1 ? textW : measure.width(font, line);
    const x = h === "right" ? textLeft("right", x0, clipR, lw, indent) : h === "center" ? textLeft("center", x0, x1 - 1, lw) : textLeft("left", x0, clipR, lw, indent);
    const baseline = top + i * lineH + (lineH - (ascent + descent)) / 2 + ascent;
    ctx.textAlign = "left";
    if (excelPens) drawOnExcelPens(ctx, measure, font, line, pads, x, baseline);
    else if (pads) drawPadded(ctx, measure, font, line, pads, x, baseline);
    else for (const [run, dx] of measure.runs(font, line)) ctx.fillText(run, x + dx, baseline);
    decorate(ctx, s, x, baseline, lw, size, x0 + CELL_PAD, x1 - 1 - CELL_PAD);
    stats.texts++;
  }
  if (needsClip) ctx.restore();
}

/**
 * Width of `text` for a column AutoFit: the wider of Excel's layout (whole-pixel glyphs) and
 * the grid's own (glyphs snapped to the screen's device pixels), so a fitted column holds the
 * text by the painter's rule too and never shows `####`. Give it `autofitRef`'s text, so `_x`
 * and `?` blanks count at their characters' widths.
 */
export function autofitTextWidth(measure: Pick<MeasureCache, "excelWidth" | "width">, font: string, text: string): number {
  return Math.max(measure.excelWidth(font, text), measure.width(font, text));
}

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

/** `text` drawn glyph by glyph on Excel's whole-pixel pens from `x`; a pad advances the pen
 * by its character's width and draws nothing. */
function drawOnExcelPens(ctx: Ctx2D, measure: MeasureCache, font: string, text: string, pads: readonly TilePad[] | null, x: number, baseline: number) {
  const padAt = new Map(pads?.map((p) => [p.at, p.ch]));
  let pen = 0;
  let at = 0;
  for (const c of clusters(text)) {
    const pad = padAt.get(at);
    if (pad === undefined && c.trim()) ctx.fillText(c, x + pen, baseline);
    pen += measure.excelWidth(font, pad ?? c);
    at += c.length;
  }
}

/** A line whose pads (sorted placeholder spaces) take their characters' widths: the pieces
 * between them are drawn with their snapped runs, each pad leaves a gap. */
function drawPadded(ctx: Ctx2D, measure: MeasureCache, font: string, line: string, pads: readonly TilePad[], x: number, baseline: number) {
  let from = 0;
  let dx = 0;
  const piece = (end: number) => {
    if (end <= from) return;
    const seg = line.slice(from, end);
    for (const [run, rx] of measure.runs(font, seg)) ctx.fillText(run, x + dx + rx, baseline);
    dx += measure.width(font, seg);
  };
  for (const p of pads) {
    piece(p.at);
    dx += measure.width(font, p.ch);
    from = p.at + 1;
  }
  piece(line.length);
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
    const chars = [...text.replace(/\s+/g, " ")];
    const blockH = chars.length * lineH;
    let top = s.vAlign === "top" ? y0 + 2 : s.vAlign === "center" ? y0 + (h - blockH) / 2 : y0 + h - 2 - blockH;
    ctx.textAlign = "center";
    for (const ch of chars) {
      ctx.fillText(ch, x0 + w / 2, top + lineH / 2);
      top += lineH;
    }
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
  ctx.fillText(text, 0, 0);
  ctx.restore();
}
