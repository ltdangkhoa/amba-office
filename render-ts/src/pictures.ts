/**
 * How pictures of a file are decoded: a picture of 100 KB can be a billion pixels, and a page can have
 * hundreds of large ones. Their size is read from their first bytes before anything is decoded.
 *
 * - One of more than {@link PICTURE_MAX_PIXELS} is not decoded; it is missing from the page like one that is damaged.
 * - One of more than {@link PICTURE_KEPT_PIXELS} is kept smaller, and all of a page together when they have more than
 *   {@link PAGE_KEPT_PIXELS}. Crops are fractions of a picture, so nothing moves.
 * - Pictures wait for each other while {@link PICTURE_MAX_PIXELS} are being decoded.
 */
export interface PictureSize {
  width: number;
  height: number;
}

/** The largest photographs have 200 million pixels. */
export const PICTURE_MAX_PIXELS = 210_000_000;
/** A page at 400 % on a screen of double density. */
export const PICTURE_KEPT_PIXELS = 32_000_000;
export const PAGE_KEPT_PIXELS = 64_000_000;

/** The size a PNG, JPEG, GIF, BMP or WebP says it has; null for other data, or when it does not say. */
export function pictureSize(d: Uint8Array): PictureSize | null {
  const v = new DataView(d.buffer, d.byteOffset, d.byteLength);
  const tag = (at: number, s: string) => d.length >= at + s.length && [...s].every((c, i) => d[at + i] === c.charCodeAt(0));
  const size = (width: number, height: number) => (width > 0 && height > 0 ? { width, height } : null);
  if (tag(0, "\x89PNG") && d.length >= 24) return size(v.getUint32(16), v.getUint32(20));
  if (tag(0, "GIF8") && d.length >= 10) return size(v.getUint16(6, true), v.getUint16(8, true));
  if (tag(0, "BM") && d.length >= 26) {
    // The oldest header has sizes of 16 bits; a height below zero is of rows from the top.
    return v.getUint32(14, true) === 12 ? size(v.getUint16(18, true), v.getUint16(20, true)) : size(Math.abs(v.getInt32(18, true)), Math.abs(v.getInt32(22, true)));
  }
  if (tag(0, "RIFF") && tag(8, "WEBP") && d.length >= 30) {
    const u24 = (at: number) => d[at] | (d[at + 1] << 8) | (d[at + 2] << 16);
    if (tag(12, "VP8X")) return size(u24(24) + 1, u24(27) + 1);
    if (tag(12, "VP8L")) {
      const bits = v.getUint32(21, true);
      return size((bits & 0x3fff) + 1, ((bits >>> 14) & 0x3fff) + 1);
    }
    if (tag(12, "VP8 ")) return size(v.getUint16(26, true) & 0x3fff, v.getUint16(28, true) & 0x3fff);
    return null;
  }
  if (d[0] === 0xff && d[1] === 0xd8) return jpegSize(d, v);
  return null;
}

function jpegSize(d: Uint8Array, v: DataView): PictureSize | null {
  for (let at = 2; at + 9 < d.length; ) {
    if (d[at] !== 0xff) return null;
    const marker = d[at + 1];
    if (marker === 0xff) {
      at++;
      continue;
    }
    // The start of a frame: of every kind but the tables that share their numbers.
    if (marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc) {
      const [height, width] = [v.getUint16(at + 5), v.getUint16(at + 7)];
      return width && height ? { width, height } : null;
    }
    if (marker === 0xda || marker === 0xd9) return null;
    at += marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8) ? 2 : 2 + v.getUint16(at + 2);
  }
  return null;
}

/** The sizes the pictures of one page are kept at; null for those that keep their own. */
export function keptSizes(sizes: ReadonlyArray<PictureSize | null>): Array<PictureSize | null> {
  const pixels = (s: PictureSize) => s.width * s.height;
  // One that is not decoded takes no room.
  const shares = sizes.map((s) => (s && pixels(s) <= PICTURE_MAX_PIXELS ? Math.min(1, PICTURE_KEPT_PIXELS / pixels(s)) : 0));
  const all = sizes.reduce((n, s, i) => n + (s ? pixels(s) * shares[i] : 0), 0);
  const fit = Math.min(1, PAGE_KEPT_PIXELS / Math.max(1, all));
  return sizes.map((s, i) => {
    const side = Math.sqrt(shares[i] * fit);
    return s && side > 0 && side < 1 ? { width: Math.max(1, Math.floor(s.width * side)), height: Math.max(1, Math.floor(s.height * side)) } : null;
  });
}

let decoding = 0;
const waiting: Array<() => void> = [];

/** Decodes one picture, at the size `kept` when it is given. Rejects for one that is too large. */
export async function decodePicture(data: Uint8Array, mime: string, kept?: PictureSize | null): Promise<ImageBitmap> {
  const own = pictureSize(data);
  const pixels = own ? own.width * own.height : 0;
  if (pixels > PICTURE_MAX_PIXELS) throw new Error("The picture is too large to be shown");
  while (decoding > 0 && decoding + pixels > PICTURE_MAX_PIXELS) await new Promise<void>((go) => waiting.push(go));
  decoding += pixels;
  try {
    const blob = new Blob([data as BlobPart], { type: mime });
    return await (kept ? createImageBitmap(blob, { resizeWidth: kept.width, resizeHeight: kept.height, resizeQuality: "high" }) : createImageBitmap(blob));
  } finally {
    decoding -= pixels;
    for (const go of waiting.splice(0)) go();
  }
}
