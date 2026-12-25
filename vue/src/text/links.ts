/** Decodes the answer that holds a page's links (`AMBK` version 1) before its lines and its drawing. */
import { decodeTextLines, splitPageWithLines, TextLinesError, type LaidTextLine as TextLine } from "amba-office-render";
import { MARK, type LineLinks, type LinkedPage, type LinkedPiece, type Target } from "./lines";

const [HEADER, FOOTER, TEXT_BOX, FOOTNOTE] = [1, 2, 3, 4];
const [JOINS_PREVIOUS, JOINS_NEXT, BREAKS, RIGHT_TO_LEFT, UNKNOWN] = [1 << 8, 1 << 9, 1 << 10, 1 << 11, 1 << 12];
/** Widths are in 1/128 points. */
const STEPS = 128;
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/** `page` is the drawing, for `decodeDisplayList`: a view on `input`. Throws `TextLinesError` on anything the layout does not write. */
export function decodeLinkedPage(input: ArrayBuffer | Uint8Array): { linked: LinkedPage; page: Uint8Array } {
  // Buffers may come from another realm (tests, workers).
  const bytes = ArrayBuffer.isView(input) ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength) : new Uint8Array(input);
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 12;
  const error = (what: string) => new TextLinesError(`line links: ${what} at byte ${at}`);
  if (bytes.byteLength < 20 || dv.getUint32(0) !== 0x414d424b) throw error("another format");
  if (dv.getUint16(4, true) !== 1 || dv.getUint16(6, true) !== 0) throw error("another version");
  const size = dv.getUint32(8, true);
  if (size < 20 || size > bytes.byteLength) throw error("cut");
  const take = (n: number) => {
    if (n > size - at) throw error("cut");
    at += n;
    return at - n;
  };
  const varint = () => {
    for (let v = 0, k = 0; k < 5; k++) {
      const b = bytes[take(1)];
      v += (b & 0x7f) * 2 ** (7 * k);
      if (v > 0xffffffff) break;
      if (b < 0x80) return v;
    }
    throw error("number too large");
  };
  /** A count of things that take at least `least` bytes each. */
  const count = (least = 1) => {
    const n = varint();
    if (n * least > size - at) throw error("cut");
    return n;
  };
  const generation = dv.getUint32(take(4), true);
  const page = dv.getUint32(take(4), true);
  const name = count();
  const fileVersion = utf8.decode(bytes.subarray(take(name), at));
  const { lines, page: drawing } = splitPageWithLines(bytes.subarray(size));
  const { styles, pieces } = decodeTextLines(lines);

  const target = (from = -Infinity): Target => {
    const z = varint();
    const to = { page: page + (z % 2 ? -(z + 1) / 2 : z / 2), piece: varint(), line: varint(), from };
    if (to.page < 0 || (to.page === page && !pieces[to.piece]?.lines[to.line])) throw error("no such line");
    return to;
  };
  const targets = () => {
    const out: Target[] = [];
    for (let n = count(3); n > 0; n--) out.push(out.length ? target(dv.getFloat32(take(4), true)) : target());
    if (!out.length || out.some((t, i) => i > 0 && !(t.from >= out[i - 1].from))) throw error("limits out of order");
    return out;
  };

  /** Puts the places inside text from right to left into the line. */
  const turned = (line: TextLine): Pick<LineLinks, "leftToRight"> & { line: TextLine } => {
    const [offsets, xs, edges, letters]: number[][] = [[], [], [], []];
    /** The places the line has of itself, up to the one that then has index `index`. */
    let own = 0;
    const upTo = (index: number) => {
      while (offsets.length <= index) {
        if (own >= line.offsets.length) throw error("no such place");
        if (edges.length < offsets.length + 1) {
          if (offsets.length) letters.push(offsets.length - 1);
          edges.push(offsets.length);
        }
        offsets.push(line.offsets[own]);
        xs.push(line.xs[own++]);
      }
    };
    for (let n = count(9), left = 0; n > 0; n--) {
      left += varint();
      const run = count(3);
      if (run < 2 || left < offsets.length - 1) throw error("places out of order");
      upTo(left);
      if (own >= line.offsets.length) throw error("no such place");
      for (let k = 1; k < run; k++) {
        offsets.push(offsets[left + k - 1] + varint());
        if (offsets[left + k] <= offsets[left + k - 1] || offsets[left + k] >= line.offsets[own]) throw error("offset out of place");
        xs.push(0);
      }
      const seen = new Set<number>();
      for (let k = 1, x = xs[left]; k <= run; k++) {
        x += varint() / STEPS;
        const [letter, place] = [varint(), varint()];
        if (letter >= run || seen.has(letter) || (k < run ? !place || place >= run || edges.includes(left + place) : place !== run)) throw error("no such place");
        seen.add(letter);
        letters.push(left + letter);
        edges.push(left + place);
        if (k < run) xs[left + place] = x;
      }
      upTo(left + run);
    }
    upTo(offsets.length + line.offsets.length - own - 1);
    return { line: { ...line, offsets: Uint32Array.from(offsets), xs: Float32Array.from(xs) }, leftToRight: { edges: Uint32Array.from(edges), letters: Uint32Array.from(letters) } };
  };

  const readLine = (piece: number, index: number): { line: TextLine; links: LineLinks } => {
    const flags = dv.getUint16(take(2), true);
    if (flags >> 13) throw error("unknown flags");
    const own = pieces[piece].lines;
    const read = (shift: number, to: number, written: () => Target[]): Target[] => {
      const how = (flags >> shift) & 3;
      if (how === 3 || (how === 1 && !own[to])) throw error("no such line");
      return how === 2 ? written() : how ? [{ page, piece, line: to, from: -Infinity }] : [];
    };
    const up = read(0, index - 1, targets);
    const down = read(2, index + 1, targets);
    const [previous = null] = read(4, index - 1, () => [target()]);
    const [next = null] = read(6, index + 1, () => [target()]);
    if ((flags & JOINS_PREVIOUS && !previous) || (flags & JOINS_NEXT && !next)) throw error("joined to nothing");
    const bits: [index: number, bits: number][] = [];
    for (let n = count(), k = 0; n > 0; n--) {
      const v = varint();
      bits.push([(k += Math.floor(v / 16)), v % 16]);
    }
    const { line, leftToRight } = flags & RIGHT_TO_LEFT ? turned(own[index]) : { line: own[index], leftToRight: null };
    if (flags & UNKNOWN) for (let n = count(), k = 0; n > 0; n--) bits.push([(k += varint()), MARK.unknown]);
    const marks = new Uint8Array(line.offsets.length);
    for (const [k, b] of bits) {
      if (k >= marks.length) throw error("no such place");
      marks[k] |= b;
    }
    return { line, links: { up, down, previous, next, joinsPrevious: !!(flags & JOINS_PREVIOUS), joinsNext: !!(flags & JOINS_NEXT), breaks: !!(flags & BREAKS), marks, leftToRight } };
  };

  if (count(2) !== pieces.length) throw error("other pieces");
  const linked = pieces.map((p, piece): LinkedPiece => {
    const f = bytes[take(1)];
    const kind = f & 7;
    if (f > 15 || kind > 5) throw error("unknown flags");
    const id = kind ? varint() : 0;
    if (count(3) !== p.lines.length) throw error("other lines");
    const read = p.lines.map((_, line) => readLine(piece, line));
    // One of these is drawn whole on each page that has it, and is a text of its own there.
    const wholeOnPage = kind >= HEADER && kind <= TEXT_BOX;
    // All footnotes are one text, and all endnotes.
    const story = kind >= FOOTNOTE ? `${kind}` : `${kind} ${id}${wholeOnPage ? ` ${page}` : ""}`;
    return { ...p, lines: read.map((r) => r.line), links: read.map((r) => r.links), band: kind === HEADER || kind === FOOTER, story, wholeOnPage, repeated: f > 7 };
  });
  if (at !== size) throw error("bytes after the end");
  return { linked: { generation, fileVersion, page, styles, pieces: linked }, page: drawing };
}
