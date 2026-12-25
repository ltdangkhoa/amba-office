// Pages of lines and links written byte by byte: every character is 6 points wide, every line 18 points high.
import type { LineEnding, Rect } from "amba-office-render";
import type { LinkedPage, TextPlace } from "./lines";
import { decodeLinkedPage } from "./links";

export const [LEFT, TOP, CHAR, LINE] = [72, 72, 6, 18];

type To = [page: number, piece: number, line: number];
/** Letters from right to left: the index of the left end, the offsets of the inner places, and from left to right each letter's width, number and the place at its right edge. */
type Run = [left: number, steps: number[], letters: [width: number, letter: number, place: number][]];

export interface LineSpec {
  text: string;
  start?: number;
  x?: number;
  top?: number;
  /** Its height and that of the caret, when it is not LINE. */
  height?: number;
  ending?: LineEnding;
  /** Offset and x of each place, when there is not one at each character. */
  places?: [offset: number, x: number][];
  gaps?: boolean;
  /** Links other than to the line above and below in the piece; null for none. */
  up?: [To, ...[limit: number, to: To][]] | null;
  down?: [To, ...[limit: number, to: To][]] | null;
  previous?: To | null;
  next?: To | null;
  joinsPrevious?: boolean;
  joinsNext?: boolean;
  breaks?: boolean;
  /** Index and bits. */
  marks?: [number, number][];
  runs?: Run[];
  unknown?: number[];
}

export interface PieceSpec {
  paragraph: number;
  lines: LineSpec[];
  rect?: Rect;
  cell?: Rect;
  clip?: Rect;
  kind?: number;
  id?: number;
  repeated?: boolean;
}

const f32 = (v: number) => [...new Uint8Array(new Float32Array([v]).buffer)];
const u16 = (v: number) => [v & 255, v >> 8];
const u32 = (v: number) => [v & 255, (v >> 8) & 255, (v >> 16) & 255, v >>> 24];
export function varint(v: number): number[] {
  const out: number[] = [];
  for (; v > 127; v = Math.floor(v / 128)) out.push((v % 128) + 128);
  return [...out, v];
}
const zigzag = (v: number) => varint(v < 0 ? -v * 2 - 1 : v * 2);
const rectBytes = (r: Rect) => [r.x, r.y, r.w, r.h].flatMap(f32);
const ascii = (s: string) => [...s].map((c) => c.charCodeAt(0));
export const rect = (x: number, y: number, w: number, h: number): Rect => ({ x, y, w, h });

/** Offsets by default go on from line to line, tops go down. */
function filled(p: PieceSpec) {
  let start = p.lines[0]?.start ?? 0;
  let top = p.lines[0]?.top ?? p.rect?.y ?? TOP;
  return p.lines.map((l, i) => {
    const last = i === p.lines.length - 1;
    const from = l.start ?? start;
    const end = from + [...l.text].length;
    const x = l.x ?? p.rect?.x ?? LEFT;
    const ending = l.ending ?? (last ? "end" : "wrap");
    const stops = [...l.text].length + (ending === "break" ? 0 : 1);
    const places = l.places ?? Array.from({ length: stops }, (_, k): [number, number] => [from + k, x + CHAR * k]);
    const line = { ...l, start: from, end, top: l.top ?? top, ending, places };
    [start, top] = [end, line.top + LINE];
    return line;
  });
}

const ENDINGS = ["wrap", "break", "pageBreak", "end"];

export function linesBlock(pieces: PieceSpec[]): number[] {
  const out = [...ascii("AMBL"), ...u16(1), ...u16(0), ...varint(0), ...varint(pieces.length)];
  for (const p of pieces) {
    const lines = filled(p);
    const [first, last] = [lines[0], lines[lines.length - 1]];
    const box = p.rect ?? rect(LEFT, first.top, 468, last.top + LINE - first.top);
    out.push(...varint(p.paragraph), (p.cell ? 1 : 0) | (p.clip ? 2 : 0), ...rectBytes(box), ...(p.cell ? rectBytes(p.cell) : []), ...(p.clip ? rectBytes(p.clip) : []), ...varint(lines.length));
    for (const l of lines) {
      out.push(ENDINGS.indexOf(l.ending) | (l.gaps ? 16 : 0), ...varint(l.start), ...varint(l.end - l.start), ...(l.height ? [l.top, l.top + l.height, l.top + l.height * 0.75, l.height * 0.75, l.height * 0.25] : [l.top, l.top + LINE, l.top + 13, 10, 3]).flatMap(f32), ...varint(l.places.length));
      l.places.forEach(([offset, x], i) => {
        const [o, before] = l.places[i - 1] ?? [l.start, 0];
        out.push(...varint(offset - o), ...(i ? varint((x - before) * 128) : zigzag(x * 128)));
      });
      out.push(0);
    }
  }
  return out;
}

export function linksBlock(o: { generation?: number; page?: number; fileVersion?: string }, pieces: PieceSpec[]): number[] {
  const page = o.page ?? 0;
  const version = o.fileVersion ?? "v1";
  const target = ([p, piece, line]: To) => [...zigzag(p - page), ...varint(piece), ...varint(line)];
  const body = [...u32(o.generation ?? 7), ...u32(page), ...varint(version.length), ...ascii(version), ...varint(pieces.length)];
  const gaps = (list: number[]) => list.map((v, i) => v - (list[i - 1] ?? 0));
  for (const p of pieces) {
    body.push((p.kind ?? 0) | (p.repeated ? 8 : 0), ...(p.kind ? varint(p.id ?? 0) : []), ...varint(p.lines.length));
    p.lines.forEach((l, i) => {
      const [above, below] = [i > 0, i + 1 < p.lines.length];
      const how = (own: unknown, there: boolean) => (own === undefined ? +there : own ? 2 : 0);
      const wraps = (line?: LineSpec) => !!line && (line.ending ?? "wrap") === "wrap";
      const joinsPrevious = l.joinsPrevious ?? (above && l.previous === undefined && wraps(p.lines[i - 1]));
      const joinsNext = l.joinsNext ?? (below && l.next === undefined && wraps(l));
      const flags = how(l.up, above) | (how(l.down, below) << 2) | (how(l.previous, above) << 4) | (how(l.next, below) << 6) | (+joinsPrevious << 8) | (+joinsNext << 9);
      const more = (+(l.breaks ?? !below) << 10) | (l.runs ? 1 << 11 : 0) | (l.unknown ? 1 << 12 : 0);
      body.push(...u16(flags | more));
      for (const ways of [l.up, l.down]) {
        if (!ways) continue;
        const [first, ...rest] = ways as [To, ...[number, To][]];
        body.push(...varint(rest.length + 1), ...target(first), ...rest.flatMap(([limit, to]) => [...f32(limit), ...target(to)]));
      }
      if (l.previous) body.push(...target(l.previous));
      if (l.next) body.push(...target(l.next));
      const marks = l.marks ?? [];
      const steps = gaps(marks.map(([k]) => k));
      body.push(...varint(marks.length), ...marks.flatMap(([, bits], k) => varint(steps[k] * 16 + bits)));
      if (l.runs) {
        const lefts = gaps(l.runs.map(([left]) => left));
        body.push(...varint(l.runs.length));
        l.runs.forEach(([, inner, letters], k) => body.push(...varint(lefts[k]), ...varint(letters.length), ...inner.flatMap(varint), ...letters.flatMap(([w, letter, place]) => [...varint(w * 128), letter, place])));
      }
      if (l.unknown) body.push(...varint(l.unknown.length), ...gaps(l.unknown).flatMap(varint));
    });
  }
  return [...ascii("AMBK"), ...u16(1), ...u16(0), ...u32(body.length + 12), ...body];
}

const DRAWING = [1, 2, 3];
export function pageBytes(o: { generation?: number; page?: number; fileVersion?: string }, pieces: PieceSpec[], links = linksBlock(o, pieces)): Uint8Array {
  const lines = linesBlock(pieces);
  return Uint8Array.from([...links, ...ascii("AMBP"), ...u32(lines.length), ...u32(DRAWING.length), ...lines, ...DRAWING]);
}

/** The loaded pages of a document; null is one that is not loaded. */
export function document(...pages: (PieceSpec[] | null)[]) {
  const held = pages.map((p, page): LinkedPage | null => p && decodeLinkedPage(pageBytes({ page }, p)).linked);
  return Object.assign((page: number) => held[page], { held });
}

/** The page, paragraph and offset of an answer, or what it asks for. */
export const short = (a: TextPlace | { ask: string; page?: number } | null) => a && ("ask" in a ? [a.ask, ...(a.page === undefined ? [] : [a.page])].join(" ") : [a.page, a.paragraph, a.offset]);
/** The middle of line `l` of a page of lines from the top. */
export const mid = (l: number) => TOP + LINE * l + LINE / 2;
