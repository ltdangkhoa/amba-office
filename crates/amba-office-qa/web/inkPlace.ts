/**
 * How far a letter stands in one picture of the page from where it stands in another, finer than a pixel: the
 * ink of the one is moved in steps of an eighth of a pixel until it covers that of the other best.
 *
 * Pictures of the page as it is on the screen, because it cannot tell it otherwise. A canvas has only its ink;
 * and WebKit gives the letters of an SVG text without the kerning before them, and those of a right-to-left
 * text as if it went to the right.
 */
import { graphemes } from "amba-office-render";

/** Ink of `w` by `h` pixels, 0 to 1. */
export interface Ink {
  w: number;
  h: number;
  of: Float32Array;
}

export interface Apart {
  /** Pixels to the right and down. */
  x: number;
  y: number;
  /** What the best place leaves uncovered, a part of all the ink there: about 0 for the same sign. */
  rest: number;
}

const PARTS = 8;

/** Joined letters: only a whole word can be told from the ones beside it. */
const JOINED = /[\p{Script=Arabic}\p{Script=Syriac}]/u;

/** About where the letters of an SVG text are on the screen (whole pixels in WebKit): enough to know where to look. */
export function lettersOf(text: SVGTextElement): { text: string; box: DOMRect }[] {
  const m = text.getScreenCTM()!;
  return Array.from(text.querySelectorAll("tspan")).flatMap((span) => {
    const node = span.firstChild;
    const said = span.textContent ?? "";
    if (!node) return [];
    // The boxes of its ranges are right from left to right only.
    const baseline = new DOMPoint(0, Number(span.getAttribute("y"))).matrixTransform(m).y;
    let at = 0;
    return (JOINED.test(said) ? said.split(/(\s+)/) : graphemes(said)).flatMap((unit) => {
      const range = document.createRange();
      range.setStart(node, at);
      range.setEnd(node, (at += unit.length));
      const { x, width, height } = range.getBoundingClientRect();
      return unit.trim() ? [{ text: unit, box: new DOMRect(x, baseline - height * 0.85, width, height) }] : [];
    });
  });
}

export function scratch(width: number, height: number): CanvasRenderingContext2D {
  const c = document.createElement("canvas");
  Object.assign(c, { width, height });
  const ctx = c.getContext("2d", { willReadFrequently: true })!;
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, width, height);
  return ctx;
}

export async function pictureOf(png: Uint8Array): Promise<CanvasRenderingContext2D> {
  const image = await createImageBitmap(new Blob([png as BlobPart], { type: "image/png" }));
  const ctx = scratch(image.width, image.height);
  ctx.drawImage(image, 0, 0);
  image.close();
  return ctx;
}

export function inkOf(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number): Ink {
  const { data } = ctx.getImageData(x, y, w, h);
  return { w, h, of: Float32Array.from({ length: w * h }, (_, i) => 1 - data[i * 4 + 1] / 255) };
}

/** What is left where `a`, moved, should cover `b`; the edge of `most` pixels is not looked at. */
function left(a: Ink, b: Ink, dx: number, dy: number, most: number): number {
  const [x0, y0] = [Math.floor(dx), Math.floor(dy)];
  const [fx, fy] = [dx - x0, dy - y0];
  const at = (x: number, y: number) => a.of[y * a.w + x];
  let sum = 0;
  for (let y = most; y < b.h - most; y++) {
    for (let x = most; x < b.w - most; x++) {
      // The pixel the ink here came from lies between four.
      const [sx, sy] = [x - x0 - 1, y - y0 - 1];
      const there = fy * (fx * at(sx, sy) + (1 - fx) * at(sx + 1, sy)) + (1 - fy) * (fx * at(sx, sy + 1) + (1 - fx) * at(sx + 1, sy + 1));
      sum += (there - b.of[y * b.w + x]) ** 2;
    }
  }
  return sum;
}

/** Where `b` has the ink of `a`, looked for up to `most` whole pixels to each side. */
export function apart(a: Ink, b: Ink, most: number): Apart {
  const edge = most + 1;
  const steps = Array.from({ length: 2 * most * PARTS + 1 }, (_, i) => i / PARTS - most);
  const lowest = (off: (d: number) => number) => {
    const all = steps.map(off);
    return steps[all.indexOf(Math.min(...all))];
  };
  let [x, y] = [0, 0];
  for (let round = 0; round < 3; round++) {
    x = lowest((d) => left(a, b, d, y, edge));
    y = lowest((d) => left(a, b, x, d, edge));
  }
  const ink = left({ ...a, of: new Float32Array(a.of.length) }, b, 0, 0, edge);
  return { x, y, rest: left(a, b, x, y, edge) / Math.max(1e-6, ink) };
}

/** The size a CSS font names, pixels. */
function sizeIn(font: string): number {
  const size = Number(/([\d.]+)px/.exec(font)?.[1] ?? "NaN");
  if (!(size > 0)) throw new Error(`no size in pixels in the font "${font}"`);
  return size;
}

/** The font `el` is given in its style. `style.font` itself says nothing once a part it has no word for is set, as the kerning. */
export function fontOf(el: { style: Pick<CSSStyleDeclaration, "fontStyle" | "fontWeight" | "fontSize" | "fontFamily"> }): string {
  const { fontStyle, fontWeight, fontSize, fontFamily } = el.style;
  if (!fontFamily) throw new Error(`no font family in the style (size "${fontSize}")`);
  const font = [fontStyle, fontWeight, fontSize, fontFamily].filter(Boolean).join(" ");
  sizeIn(font);
  return font;
}

/** Gives a canvas `font`. A canvas says nothing about a font it does not take, and goes on with the one before. */
export function useFont(ctx: Pick<CanvasRenderingContext2D, "font">, font: string): void {
  const size = sizeIn(font);
  ctx.font = font;
  if (Math.abs(sizeIn(ctx.font) - size) > 0.01) throw new Error(`the canvas did not take the font "${font}": it has "${ctx.font}"`);
}

/** How exactly `apart` tells the place of `text` in `font` (a size in pixels): the largest error over known moves, drawn large and made small. */
export function toldTo(text: string, font: string, most: number): number {
  const size = sizeIn(font);
  const probe = scratch(1, 1);
  useFont(probe, font);
  const [w, h] = [Math.ceil(probe.measureText(text).width) + 4 * most + 4, Math.ceil(size * 1.6) + 4 * most];
  const large = scratch((w + 2) * PARTS, (h + 2) * PARTS);
  large.fillStyle = "#000";
  useFont(large, font.replace(/[\d.]+px/, `${size * PARTS}px`));
  large.fillText(text, (2 * most + 3) * PARTS, (size * 1.1 + 2 * most + 1) * PARTS);
  const all = inkOf(large, 0, 0, large.canvas.width, large.canvas.height);
  const small = (by: number): Ink => {
    const of = new Float32Array(w * h);
    for (let y = 0; y < h * PARTS; y++) for (let x = 0; x < w * PARTS; x++) of[Math.floor(y / PARTS) * w + Math.floor(x / PARTS)] += all.of[(y + PARTS) * all.w + x + PARTS - by] / (PARTS * PARTS);
    return { w, h, of };
  };
  const still = small(0);
  return Math.max(...[-6, -3, 2, 4, 5].map((by) => Math.abs(apart(still, small(by), most).x - by / PARTS)));
}
