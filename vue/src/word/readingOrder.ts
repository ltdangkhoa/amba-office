/**
 * What a selection takes in, on lines Rust sent: the text from its first place to its last, by the order of
 * the text. That is not the order the lines lie in: where a table row goes on on the next page, the cell
 * beside comes after text that stands there. Highlight, copied text and edits all go by it.
 */
import type { DocxFragmentInfo, DocxPtRect } from "./types";
import { compareDocCarets, END, type DocCaret } from "./caretNav";
import { placeOfCaret } from "./linedText";
import { OBJECT_CHAR, rangeRects, type Caret, type PageText, type TextLine } from "./pageText";
import { compare, order, type LinkedPiece, type TextPlace } from "./textLines";
import type { DrawnPage } from "./typedPage";

type TextOf = (page: number) => PageText | null;
/** A place a selection ends at; `repeated`: in a row that is drawn again there. */
export type End = TextPlace & { repeated?: boolean };
/** The first and the last place. */
export type Ends = readonly [from: End, to: End];

/** A header row and its copy on another page are one text. */
const sameText = (a: { page: number; paragraph: number; start: number; repeated?: boolean }, b: End) =>
  a.page !== b.page && a.paragraph === b.paragraph && a.start === b.start && !!(a.repeated || b.repeated);
/** Two ends in the order of the text; negative: `a` comes first. */
export const compareEnds = (a: End, b: End) => (sameText(a, b) ? a.index - b.index : compare(a, b));

/** The end a caret stands at; null when its page is not read, or has no such line. */
export function endAt(textOf: TextOf, c: DocCaret): End | null {
  const p = placeOfCaret(textOf, c.page, c);
  return p && { ...p, repeated: textOf(c.page)!.lined!.page.pieces[p.piece].repeated };
}

/** Two carets in the order of the text; without such lines in that of the lines. */
export function byText(textOf: TextOf, a: DocCaret, b: DocCaret): number {
  const [p, q] = [endAt(textOf, a), endAt(textOf, b)];
  return p && q ? compareEnds(p, q) : compareDocCarets(a, b);
}

/** The place of a caret kept for the start or end of a page that is not read, as the layout lists its text. */
export function placeUnread(frags: DocxFragmentInfo[], c: DocCaret): TextPlace | null {
  const f = frags[c.index === END ? frags.length - 1 : 0];
  return f ? { page: c.page, piece: -1, line: -1, index: c.index, paragraph: f.paragraph, offset: c.index === END ? f.end : f.start, start: f.start, side: "after" } : null;
}

const pieceOf = (pt: PageText, l: TextLine): LinkedPiece | undefined => l.laid && pt.lined?.page.pieces[l.laid.piece];

/**
 * What a line has of the selection, as places of it; null for none. `a`, `b`: its order to the ends, 0 on their line;
 * `twins`: whether it is the same text as theirs on another page. Of a row drawn again only the copy counts that has an
 * end; with both ends in two copies of one line it is the text between them, on both.
 */
function partOf([a, b]: readonly number[], twins: readonly boolean[], repeated: boolean, [from, to]: Ends, last: number): [number, number] | null {
  const [atFrom, atTo] = [!a || twins[0], !b || twins[1]];
  if (atFrom && atTo) return [from.index, to.index];
  if (twins[0] || twins[1] || a < 0 || b > 0 || (repeated && a && b)) return null;
  return [a ? 0 : from.index, b ? last : to.index];
}

/** The lines of a page between the ends, with their part of the text; `own`: whether a piece is of that text. */
function partsOn(pt: PageText, ends: Ends, own: (piece: LinkedPiece) => boolean) {
  const { page } = pt.lined!.page;
  return pt.lines.flatMap((l, line) => {
    const piece = pieceOf(pt, l);
    if (!piece || !own(piece)) return [];
    const { offsets, frag } = l.laid!;
    const start = offsets[0];
    const place: TextPlace = { page, piece: l.laid!.piece, line: l.laid!.line, index: 0, paragraph: piece.paragraph, offset: start, start, side: "after" };
    const by = ends.map((e) => order(place, piece.paragraph, start, e));
    const part = partOf(by, ends.map((e) => sameText({ ...place, repeated: piece.repeated }, e)), piece.repeated, ends, offsets.length - 1);
    if (!part) return [];
    // A line break is a character behind the last place of its line.
    const until = part[1] === offsets.length - 1 && by[1] < 0 ? piece.lines[place.line].end : offsets[part[1]];
    const text = Array.from(frag.text).slice(offsets[part[0]] - frag.start, until - frag.start).join("");
    // Not of an item the selection only reaches the start of.
    const label = part[0] === 0 && (part[1] > 0 || offsets.length === 1) ? (l.label?.text.split(OBJECT_CHAR).join("") ?? "") : "";
    return [{ place, line, from: part[0], to: part[1], text, label, breaks: piece.links[place.line].breaks }];
  });
}

export function reaches(pt: PageText, ends: Ends, own: (piece: LinkedPiece) => boolean): boolean {
  return partsOn(pt, ends, own).length > 0;
}

/** The boxes of the selection on a page. */
export function selectedRects(pt: PageText, ends: Ends, own: (piece: LinkedPiece) => boolean): DocxPtRect[] {
  return partsOn(pt, ends, own).flatMap(({ line, from, to }) => rangeRects(pt, { line, index: from }, { line, index: to }));
}

/** The same on a page as it is drawn with typed text: `on` tells where on it an end stands, null for one that is on another page. */
export function drawnRects(pt: PageText, d: DrawnPage, ends: Ends, on: readonly [Caret | null, Caret | null], own: (piece: LinkedPiece) => boolean): DocxPtRect[] {
  const typed = pt.lines[d.own];
  const { page } = pt.lined!.page;
  const lineAt = (line: number) => {
    const from = d.from[line];
    const l = "line" in from ? pt.lines[from.line] : typed;
    const piece = l && pieceOf(pt, l);
    return piece && own(piece) ? { page, line, paragraph: piece.paragraph, start: "line" in from ? l.laid!.offsets[0] : from.at[0], repeated: piece.repeated } : null;
  };
  type Row = NonNullable<ReturnType<typeof lineAt>>;
  const rows = ends.map((e, i): (Row & { index: number }) | null => {
    const c = on[i];
    const at = c && lineAt(c.line);
    return c ? at && { ...at, index: c.index } : { page: e.page, line: -1, paragraph: e.paragraph, start: e.start, repeated: !!e.repeated, index: e.index };
  });
  if (!rows[0] || !rows[1]) return [];
  const less = (a: Row, b: Row) => a.paragraph - b.paragraph || a.start - b.start || a.page - b.page || a.line - b.line;
  const at = rows.map((r, i): End => ({ ...ends[i], ...r! }));
  const back = (sameText(at[0], at[1]) ? 0 : less(rows[0], rows[1])) || at[0].index - at[1].index;
  const [first, last] = back > 0 ? [at[1], at[0]] : at;
  return d.pt.lines.flatMap((l, line) => {
    const row = lineAt(line);
    const part = row && partOf([less(row, first as Row & End), less(row, last as Row & End)], [sameText(row, first), sameText(row, last)], row.repeated, [first, last], l.chars.length);
    return part ? rangeRects(d.pt, { line, index: part[0] }, { line, index: part[1] }) : [];
  });
}

export interface SelectedText {
  textOf: TextOf;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  pageCount: number;
  own: (piece: LinkedPiece) => boolean;
  /** The same for a paragraph of a page that is not read. */
  ownParagraph: (paragraph: number) => boolean;
}

/** The text of the selection, letter by letter, blanks at its ends too. A page that is not read says what the layout has of it. */
export const selectedText = (o: SelectedText, ends: Ends): string => textFor(o, ends, false).text;

/** The same with the number or dot of every list item that begins in it, when it goes over more than one paragraph; a page
 * that is not read has none to give. `numbers`: what stands before the text of each line. */
export const numberedText = (o: SelectedText, ends: Ends): { text: string; numbers: string[] } => textFor(o, ends, ends[0].paragraph !== ends[1].paragraph);

function textFor(o: SelectedText, ends: Ends, numbered: boolean): { text: string; numbers: string[] } {
  const [from, to] = ends;
  const parts: { place: TextPlace; text: string; number?: string; breaks: boolean; read: boolean; repeated: boolean }[] = [];
  for (let p = 0; p < o.pageCount; p++) {
    const pt = o.textOf(p);
    if (pt?.lined) {
      for (const { place, text, label, breaks } of partsOn(pt, ends, o.own)) parts.push({ place, text, number: numbered && label ? label + (text && " ") : "", breaks, read: true, repeated: pt.lined.page.pieces[place.piece].repeated });
      continue;
    }
    o.fragmentsOf(p).forEach((f, piece) => {
      if (f.paragraph < from.paragraph || f.paragraph > to.paragraph || !o.ownParagraph(f.paragraph)) return;
      const start = f.paragraph === from.paragraph ? Math.max(f.start, from.offset) : f.start;
      const end = f.paragraph === to.paragraph ? Math.min(f.end, to.offset) : f.end;
      if (start > end) return;
      const place: TextPlace = { page: p, piece, line: 0, index: 0, paragraph: f.paragraph, offset: start, start: f.start, side: "after" };
      parts.push({ place, text: Array.from(f.text).slice(start - f.start, end - f.start).join(""), breaks: false, read: false, repeated: false });
    });
  }
  parts.sort((a, b) => compare(a.place, b.place));
  let out = "";
  const numbers = [""];
  let last: (typeof parts)[number] | null = null;
  for (const q of parts) {
    // A row drawn again.
    if ((!q.read || q.repeated || last?.repeated) && last && last.place.paragraph === q.place.paragraph && last.place.start === q.place.start) continue;
    if (last && (last.breaks || last.place.paragraph !== q.place.paragraph)) out += "\n";
    const line = out.split(/\r\n?|\n/).length - 1;
    while (numbers.length <= line) numbers.push("");
    if (q.number) numbers[line] = q.number;
    out += (q.number ?? "") + q.text.split(OBJECT_CHAR).join("");
    last = q;
  }
  return { text: out, numbers };
}
