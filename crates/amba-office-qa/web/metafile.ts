/**
 * Pixel sampling of display lists for `bin-metafile`: the list is painted on a
 * white canvas at one pixel per point, and the pixels inside a frame are counted by hue. A
 * labelled grey stand-in has no coloured pixel; a drawn chart or logo has many.
 */
import { decodeDisplayList, type DisplayList, type GlyphRunItem, paintDisplayList } from "amba-office-render";

export interface Frame {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Hues {
  /** Pixels in the frame. */
  total: number;
  /** Saturated pixels (any hue). */
  coloured: number;
  red: number;
  green: number;
  blue: number;
  orange: number;
}

/** Decodes the base64 `AMBD` bytes of a sheet object. */
export function listOfBase64(b64: string): DisplayList {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return decodeDisplayList(bytes);
}

/** Paints `list` and counts the pixels in `frame` (the whole list when absent) by hue. */
export function huesIn(list: DisplayList, frame?: Frame): Hues {
  const w = Math.max(1, Math.ceil(list.width));
  const h = Math.max(1, Math.ceil(list.height));
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, w, h);
  paintDisplayList(ctx, list);
  const f = frame ?? { x: 0, y: 0, w, h };
  const x0 = Math.max(0, Math.floor(f.x));
  const y0 = Math.max(0, Math.floor(f.y));
  const fw = Math.max(1, Math.min(w - x0, Math.ceil(f.w)));
  const fh = Math.max(1, Math.min(h - y0, Math.ceil(f.h)));
  const d = ctx.getImageData(x0, y0, fw, fh).data;
  const out: Hues = { total: fw * fh, coloured: 0, red: 0, green: 0, blue: 0, orange: 0 };
  for (let i = 0; i < d.length; i += 4) {
    const [r, g, b] = [d[i], d[i + 1], d[i + 2]];
    if (Math.max(r, g, b) - Math.min(r, g, b) > 60) out.coloured++;
    if (r > 200 && g < 70 && b < 70) out.red++;
    if (g > 120 && r < 70 && b < 70) out.green++;
    if (b > 150 && r < 80 && g < 120) out.blue++;
    if (r > 200 && g > 100 && g < 170 && b < 60) out.orange++;
  }
  return out;
}

/** Text of every glyph run of `list`. */
export function textsOf(list: DisplayList): string[] {
  return list.items.filter((i): i is GlyphRunItem => i.kind === "glyphs").map((i) => i.text.normalize("NFC"));
}
