/**
 * The text lines of a document page, for an editor: where each drawn line stands, which characters
 * are on it, and every place a caret can take on it. The crate takes them from its own layout
 * (`docx_layout/lines.rs`), so a viewer looks places up and calculates none.
 *
 * {@link splitPageWithLines} reads the answer that holds a page and its lines (`AMBP`),
 * {@link decodeTextLines} the lines (`AMBL` version 1). Both formats are described in
 * `docx_layout/lines/codec.rs`. Anything the crate's decoder refuses throws
 * {@link TextLinesError}: cut or damaged bytes are an error, never a wrong place.
 *
 * Lengths and places are page points. Offsets count the characters (Unicode scalar values) of the
 * paragraph's composed (NFC) text without its list label.
 *
 * Parity: `tests/fixtures/text_lines_v1.json` is the crate's own reading of `text_lines_v1.bin`.
 */
import type { Rect } from "./ambd.js";

export class TextLinesError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "TextLinesError";
  }
}

/** How text looks. */
export interface LineStyle {
  /** The CSS font, one px for a point. */
  font: string;
  size: number;
  /** How far the text stands below the line's baseline (negative: raised). */
  shift: number;
  /** `0xRRGGBBAA`. */
  color: number;
  underline: boolean;
  strike: boolean;
  /** Its letters are drawn as capitals; the line's text has those of the file (`ß` is drawn as
   * `SS`, and no caret stands between them). */
  caps: boolean;
  /** The same in small capitals: `font` and `size` are the smaller ones already. */
  small_caps: boolean;
}

/** Why a line ends: the next word did not fit, a line break (its last character), a page or column
 * break inside the paragraph (no character; the last line ends so when nothing follows it), or the
 * end of the paragraph. */
export type LineEnding = "wrap" | "break" | "pageBreak" | "end";

/** The number or bullet in front of a list item; no part of the paragraph's text. */
export interface LineLabel {
  /** As drawn, with the tab or space after it. */
  text: string;
  x0: number;
  /** Where the paragraph's text starts. */
  x1: number;
  /** An index of {@link PageLines.styles}. */
  style: number;
}

/** Characters `[start, end)` that look alike; `style` is an index of {@link PageLines.styles}. */
export interface StyleRun {
  start: number;
  end: number;
  style: number;
}

export interface TextLine {
  /** The offset of the first character, and the one after the last. */
  start: number;
  end: number;
  ending: LineEnding;
  /** Top and bottom of the line, spacing included. */
  top: number;
  bottom: number;
  baseline: number;
  /** How far the text's fonts reach above and below the baseline. */
  ascent: number;
  descent: number;
  label: LineLabel | null;
  /** The caret places, left to right, at least one: place `i` is before the character at
   * `offsets[i]`, at `xs[i]`. The offsets grow, and the x never gets smaller. */
  offsets: Uint32Array;
  xs: Float32Array;
  /** Places are missing: the line has text drawn from right to left, with a place only at both
   * ends of each part, to which a closing bracket or a percent sign after it can belong. The offset grows from the left end to the right end. */
  gaps: boolean;
  /** In order, without pictures. A line without text has one run of no length: the look of text
   * typed there. */
  styles: StyleRun[];
}

/** The lines of a paragraph, or of the part of it in one column of the page. */
export interface TextPiece {
  paragraph: number;
  rect: Rect;
  /** In a table cell: the cell's box on this page inside its border lines. */
  cell: Rect | null;
  /** In a text box: the box on this page. What reaches out of it is not drawn. */
  clip: Rect | null;
  lines: TextLine[];
}

export interface PageLines {
  styles: LineStyle[];
  /** One for each fragment of the page, in the same order, those of the body first. */
  pieces: TextPiece[];
}

/** A page's drawing and its text lines, still encoded. */
export interface PageWithLines {
  lines: Uint8Array;
  /** For `decodeDisplayList`. */
  page: Uint8Array;
}

const ENDINGS = ["wrap", "break", "pageBreak", "end"] as const;
const STEPS = 128;
const UNDERLINE = 1;
const STRIKE = 2;
const CAPS = 4;
const SMALL_CAPS = 8;
const CELL = 1;
const CLIP = 2;
const LABEL = 4;
const DENSE = 8;
const GAPS = 16;
// A byte order mark at the start of a label is a character, as for the crate.
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

// `isView`, not `instanceof`: buffers may come from another realm (tests, workers).
const bytesOf = (input: ArrayBuffer | Uint8Array): Uint8Array =>
  ArrayBuffer.isView(input) ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength) : new Uint8Array(input);

/** Splits the answer that holds a page and its lines. The parts are views on `input`. */
export function splitPageWithLines(input: ArrayBuffer | Uint8Array): PageWithLines {
  const bytes = bytesOf(input);
  if (bytes.byteLength < 12) throw new TextLinesError("page with lines: shorter than its header");
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (dv.getUint32(0) !== 0x414d4250) throw new TextLinesError("page with lines: another format");
  const lines = 12 + dv.getUint32(4, true);
  const end = lines + dv.getUint32(8, true);
  if (end !== bytes.byteLength) throw new TextLinesError(`page with lines: ${bytes.byteLength} bytes in place of ${end}`);
  return { lines: bytes.subarray(12, lines), page: bytes.subarray(lines, end) };
}

/** Decodes the lines of a page; throws {@link TextLinesError} on anything the crate refuses. */
export function decodeTextLines(input: ArrayBuffer | Uint8Array): PageLines {
  const bytes = bytesOf(input);
  const len = bytes.byteLength;
  const dv = new DataView(bytes.buffer, bytes.byteOffset, len);
  let at = 0;
  const error = (what: string) => new TextLinesError(`text lines: ${what} at byte ${at}`);
  const take = (n: number) => {
    if (n > len - at) throw error("cut");
    at += n;
    return at - n;
  };
  const u8 = () => bytes[take(1)];
  const flags = (known: number) => {
    const v = u8();
    if (v & ~known) throw error("unknown flags");
    return v;
  };
  const f32 = () => {
    const v = dv.getFloat32(take(4), true);
    if (!Number.isFinite(v)) throw error("not a finite number");
    return v;
  };
  const rect = (): Rect => ({ x: f32(), y: f32(), w: f32(), h: f32() });
  const varint = () => {
    let v = 0;
    for (let shift = 0; shift < 35; shift += 7) {
      const b = u8();
      if (shift === 28 && (b & 0x7f) > 0x0f) break;
      v += (b & 0x7f) * 2 ** shift;
      if (b < 0x80) return v;
    }
    throw error("number too large");
  };
  /** A count of things that take at least `size` bytes each. */
  const count = (size: number) => {
    const n = varint();
    if (n > Math.floor((len - at) / size)) throw error("cut");
    return n;
  };
  const str = () => {
    const n = varint();
    const from = take(n);
    try {
      return utf8.decode(bytes.subarray(from, from + n));
    } catch {
      throw error("not UTF-8");
    }
  };
  /** `from` and a step of at least `least`, at most `end`. */
  const step = (from: number, least: number, end: number) => {
    const n = varint();
    if (n < least || from + n > end) throw error("offset out of place");
    return from + n;
  };

  if (dv.getUint32(take(4)) !== 0x414d424c) throw error("another format");
  if (dv.getUint16(take(2), true) !== 1 || dv.getUint16(take(2), true) !== 0) throw error("another version");
  const styles: LineStyle[] = [];
  for (let n = count(14); n > 0; n--) {
    const [font, size, shift] = [str(), f32(), f32()];
    const color = dv.getUint32(take(4), true);
    const f = flags(UNDERLINE | STRIKE | CAPS | SMALL_CAPS);
    const looks = { underline: (f & UNDERLINE) !== 0, strike: (f & STRIKE) !== 0, caps: (f & CAPS) !== 0, small_caps: (f & SMALL_CAPS) !== 0 };
    styles.push({ font, size, shift, color, ...looks });
  }
  const style = () => {
    const i = varint();
    if (i >= styles.length) throw error("no such style");
    return i;
  };

  const line = (): TextLine => {
    const f = flags(3 | LABEL | DENSE | GAPS);
    const start = varint();
    const end = step(start, 0, 0xffffffff);
    const [top, bottom, baseline, ascent, descent] = [f32(), f32(), f32(), f32(), f32()];
    const label = f & LABEL ? { text: str(), x0: f32(), x1: f32(), style: style() } : null;
    const n = count(1);
    if (n === 0) throw error("a line without a place");
    const offsets = new Uint32Array(n);
    const xs = new Float32Array(n);
    let offset = step(start, 0, end);
    const zigzag = varint();
    let x = zigzag % 2 ? -(zigzag + 1) / 2 : zigzag / 2;
    for (let i = 0; i < n; i++) {
      if (i > 0) {
        offset = f & DENSE ? offset + 1 : step(offset, 1, end);
        if (offset > end) throw error("offset out of place");
        x += varint();
        if (x > 0x7fffffff) throw error("number too large");
      }
      offsets[i] = offset;
      xs[i] = x / STEPS;
    }
    const runs: StyleRun[] = [];
    let from = start;
    for (let k = count(3); k > 0; k--) {
      const s = step(from, 0, end);
      from = step(s, 0, end);
      runs.push({ start: s, end: from, style: style() });
    }
    return { start, end, ending: ENDINGS[f & 3], top, bottom, baseline, ascent, descent, label, offsets, xs, gaps: (f & GAPS) !== 0, styles: runs };
  };

  const pieces: TextPiece[] = [];
  for (let n = count(19); n > 0; n--) {
    const paragraph = varint();
    const f = flags(CELL | CLIP);
    const box = rect();
    const cell = f & CELL ? rect() : null;
    const clip = f & CLIP ? rect() : null;
    const lines: TextLine[] = [];
    for (let k = count(27); k > 0; k--) lines.push(line());
    pieces.push({ paragraph, rect: box, cell, clip, lines });
  }
  if (at !== len) throw error("bytes after the end");
  return { styles, pieces };
}
