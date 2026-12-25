/**
 * The lines of a paragraph somebody types in, as the layout answers them before the file has the text
 * (`AMBT` version 1, see `docx_layout/typed_bytes.rs`). x 0 is the left edge of the paragraph's box, y 0
 * the top of its first line; lengths are points. Offsets count the characters of one text.
 */
import { decodeDisplayList, decodeTextLines, splitPageWithLines, TextLinesError, type DisplayList, type LineStyle, type Rect, type LaidTextLine as TextLine } from "amba-office-render";
import type { LeftToRight } from "./lines";

/** A piece of the lines: a paragraph, or the part of it between two breaks. */
export interface TypedPart {
  /** Its paragraph, an index of the texts asked about. */
  text: number;
  /** It stands after a page or column break: its top is counted on, but nothing above moves it. */
  afterBreak: boolean;
  top: number;
  height: number;
  width: number;
  lines: TextLine[];
  /** Of each line; only where it has text from right to left. */
  leftToRight: (LeftToRight | null)[];
}

export interface TypedCaret {
  text: number;
  piece: number;
  line: number;
  x: number;
  top: number;
  bottom: number;
  baseline: number;
  /** Otherwise it stands inside something without places of its own, and the x is an estimate. */
  exact: boolean;
}

export interface TypedLines {
  styles: LineStyle[];
  parts: TypedPart[];
  /** The written file will have these lines. */
  exact: boolean;
  drawing: DisplayList;
  caret: TypedCaret;
  /** The composed characters, a box on each line. */
  composing: Rect[];
  /** Left out of the drawing: the page has them. */
  pictures: { text: number; offset: number; rect: Rect }[];
  /** From the top of the first line, or the first one after the last break, to the next paragraph's first line. */
  height: number;
  /** The same of the paragraphs replaced, as the version asked about has them. */
  heightBefore: number;
}

interface Turned {
  start: number;
  end: number;
  letters: { offset: number; width: number; rightToLeft: boolean }[];
}

/** Puts the places inside text from right to left into a line. */
export function withTurned(line: TextLine, turned: Turned[]): { line: TextLine; leftToRight: LeftToRight | null } {
  if (!turned.length) return { line, leftToRight: null };
  const at = new Map<number, number>();
  line.offsets.forEach((o, i) => at.set(o, line.xs[i]));
  /** The letter that starts at an offset, and its edges. */
  const letters: { offset: number; x: number }[] = [];
  for (const t of turned) {
    const from = at.get(t.start);
    if (from === undefined || !at.has(t.end) || t.end <= t.start) throw new TextLinesError("typed lines: no such place");
    let x = from;
    for (const l of t.letters) {
      if (l.offset < t.start || l.offset >= t.end) throw new TextLinesError("typed lines: offset out of place");
      letters.push({ offset: l.offset, x });
      // A caret before a letter that reads from right to left stands on its right.
      if (l.offset !== t.start) at.set(l.offset, l.rightToLeft ? x + l.width : x);
      x += l.width;
    }
  }
  const offsets = [...at.keys()].sort((a, b) => a - b);
  const inside = new Set(letters.map((l) => l.offset));
  for (let i = 0; i + 1 < offsets.length; i++) if (!inside.has(offsets[i])) letters.push({ offset: offsets[i], x: at.get(offsets[i])! });
  if (letters.length !== offsets.length - 1) throw new TextLinesError("typed lines: letters without a place");
  letters.sort((a, b) => a.x - b.x || a.offset - b.offset);
  const index = new Map(offsets.map((o, i) => [o, i]));
  // The edges are the places as they stand; those inside turned text go by the letters between them.
  const xs = offsets.map((o) => at.get(o)!);
  const edges = offsets.map((_, i) => i).sort((a, b) => xs[a] - xs[b] || a - b);
  return {
    line: { ...line, offsets: Uint32Array.from(offsets), xs: Float32Array.from(xs), gaps: false },
    leftToRight: { edges: Uint32Array.from(edges), letters: Uint32Array.from(letters, (l) => index.get(l.offset)!) },
  };
}

/** Throws `TextLinesError` on anything the layout does not write. */
export function decodeTypedLines(input: ArrayBuffer | Uint8Array): TypedLines {
  // Buffers may come from another realm (tests, workers).
  const bytes = ArrayBuffer.isView(input) ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength) : new Uint8Array(input);
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 12;
  const error = (what: string) => new TextLinesError(`typed lines: ${what} at byte ${at}`);
  if (bytes.byteLength < 12 || dv.getUint32(0) !== 0x414d4254) throw error("another format");
  if (dv.getUint16(4, true) !== 1) throw error("another version");
  const flags = dv.getUint16(6, true);
  const size = dv.getUint32(8, true);
  if (flags > 3 || size > bytes.byteLength) throw error("cut");
  const next = () => {
    if (at + 4 > size) throw error("cut");
    return (at += 4) - 4;
  };
  const u32 = () => dv.getUint32(next(), true);
  const f32 = () => {
    const v = dv.getFloat32(next(), true);
    if (!Number.isFinite(v)) throw error("not a finite number");
    return v;
  };
  const flag = () => {
    const v = u32();
    if (v > 1) throw error("unknown flags");
    return v === 1;
  };
  const rect = (): Rect => ({ x: f32(), y: f32(), w: f32(), h: f32() });
  /** `n` things of `words` numbers each, at least. */
  const list = <T>(n: number, words: number, read: () => T): T[] => {
    if (n * words * 4 > size - at) throw error("cut");
    return Array.from({ length: n }, read);
  };
  const [height, heightBefore] = [f32(), f32()];
  const caret: TypedCaret = { text: u32(), piece: u32(), line: u32(), x: f32(), top: f32(), bottom: f32(), baseline: f32(), exact: (flags & 2) !== 0 };
  const [nParts, nComposing, nPictures, nTurned] = [u32(), u32(), u32(), u32()];
  const heads = list(nParts, 5, () => ({ text: u32(), afterBreak: flag(), top: f32(), height: f32(), width: f32() }));
  const composing = list(nComposing, 4, rect);
  const pictures = list(nPictures, 6, () => ({ text: u32(), offset: u32(), rect: rect() }));
  const turned = list(nTurned, 5, () => {
    const t = { piece: u32(), line: u32(), start: u32(), end: u32() };
    return { ...t, letters: list(u32(), 3, () => ({ offset: u32(), width: f32(), rightToLeft: flag() })) };
  });
  if (at !== size) throw error("bytes after the end");
  const { lines, page } = splitPageWithLines(bytes.subarray(size));
  const { styles, pieces } = decodeTextLines(lines);
  if (pieces.length !== nParts || !pieces[caret.piece]?.lines[caret.line] || turned.some((t) => !pieces[t.piece]?.lines[t.line])) throw error("no such line");
  const parts = heads.map((h, piece): TypedPart => {
    const own = pieces[piece].lines.map((l, line) => withTurned(l, turned.filter((t) => t.piece === piece && t.line === line)));
    return { ...h, lines: own.map((l) => l.line), leftToRight: own.map((l) => l.leftToRight) };
  });
  return { styles, parts, exact: (flags & 1) !== 0, drawing: decodeDisplayList(page), caret, composing, pictures, height, heightBefore };
}
