/**
 * Answers of the caret model in Rust, laid beside the lookups for the same pages. A case is
 * `<name>.json` ({@link Case}) and the bytes of its pages as they are sent, `<name>.<page>.bin`.
 *
 * An answer is `[page, piece, line, index]`, `"hit"` or `"step"` where the page has to ask, or null
 * for no text there. Lengths are page points.
 */
import { lineEdge, stepChar, stepLine, stepWord, wordUnder } from "./follow";
import { decodeLinkedPage } from "./links";
import { caretBar, hit, isAsk, selectionRects, spotOf, type Answer, type LinkedPages, type TextPlace } from "./lines";
import { placeOf } from "./place";

type At = [page: number, piece: number, line: number, index: number];
type Said = At | "hit" | "step" | null;
type Box = [x: number, y: number, w: number, h: number];

export interface PlaceCase {
  at: At;
  paragraph: number;
  offset: number;
  side: "before" | "after";
  /** x, top and height of the caret's bar. */
  bar: [x: number, y: number, h: number];
  left: Said;
  right: Said;
  wordLeft: Said;
  wordRight: Said;
  home: Said;
  end: Said;
  /** One for each column tried: its x, and where the step goes. */
  up: [goalX: number, to: Said][];
  down: [goalX: number, to: Said][];
  /** Where `paragraph`, `offset`, `side` and the page are found, if that is not here: the third place between two page breaks. */
  found?: Said;
}

export interface Case {
  pages: number;
  /** Every place of every line. */
  places: PlaceCase[];
  /** `band`: headers and footers are edited. `word`: what a double click takes. */
  clicks: { page: number; x: number; y: number; band?: boolean; hit: Said; word: [Said, Said] | "step" | null }[];
  /** On each page, line by line in the order of the page's pieces. */
  boxes: { from: At; to: At; rects: Box[][] }[];
}

const NEAR = 0.01;
/** Boxes that touch on a line are one, however many letters they were made of. */
function joined(boxes: Box[]): Box[] {
  const out: Box[] = [];
  for (const b of [...boxes].sort((p, q) => p[1] - q[1] || p[0] - q[0])) {
    const last = out[out.length - 1];
    if (last && Math.abs(last[1] - b[1]) < NEAR && Math.abs(last[3] - b[3]) < NEAR && Math.abs(last[0] + last[2] - b[0]) < NEAR) last[2] = b[0] + b[2] - last[0];
    else if (b[2] > NEAR) out.push([...b]);
  }
  return out;
}
const close = (a: number[], b: number[]) => a.length === b.length && a.every((v, i) => Math.abs(v - b[i]) < NEAR);

export function decodePages(bytes: Uint8Array[]): LinkedPages {
  const held = bytes.map((b) => decodeLinkedPage(b).linked);
  return (page) => held[page];
}

/** Every answer that is another one, and what the case leaves out: a case that tests less than all is no proof. */
export function differences(pages: LinkedPages, c: Case): string[] {
  const out: string[] = [];
  const said = (a: Answer<TextPlace> | null): Said | string => (!a ? null : !isAsk(a) ? [a.page, a.piece, a.line, a.index] : a.ask === "page" ? `page ${a.page}` : a.ask);
  const same = (what: string, is: unknown, want: unknown) => {
    if (JSON.stringify(is) !== JSON.stringify(want)) out.push(`${what}: ${JSON.stringify(is)} in place of ${JSON.stringify(want)}`);
  };
  /** The same with only one page loaded: that answer, or the question for another page. */
  const alone = (page: number): LinkedPages => (n) => (n === page ? pages(n) : null);
  const both = (what: string, page: number, want: Said, ask: (p: LinkedPages) => Answer<TextPlace> | null) => {
    same(what, said(ask(pages)), want);
    const one = said(ask(alone(page)));
    if (!(typeof one === "string" && one.startsWith("page "))) same(`${what}, one page loaded`, one, want);
  };
  const place = ([page, piece, line, index]: At): TextPlace | null => {
    const s = spotOf(pages, { page, piece, line });
    if (isAsk(s) || index > s.last) return null;
    const goesOn = s.line.ending === "wrap" || s.line.ending === "pageBreak";
    return { page, piece, line, index, paragraph: s.piece.paragraph, offset: s.line.offsets[index], start: s.line.start, side: goesOn && index === s.last ? "before" : "after" };
  };

  const all = new Set<string>();
  for (let n = 0; n < c.pages; n++) pages(n)!.pieces.forEach((p, piece) => p.lines.forEach((l, line) => l.offsets.forEach((_, i) => all.add([n, piece, line, i].join()))));
  for (const w of c.places) {
    const name = w.at.join();
    if (!all.delete(name)) out.push(`${name}: no such place, or twice`);
    const p = place(w.at);
    if (!p) continue;
    const [page] = w.at;
    const band = pages(page)!.pieces[w.at[1]].band;
    same(name, [p.paragraph, p.offset, p.side], [w.paragraph, w.offset, w.side]);
    const bar = caretBar(pages, p);
    if (isAsk(bar) || !close([bar.x, bar.y, bar.h], w.bar)) out.push(`${name} bar: ${JSON.stringify(bar)} in place of ${w.bar.join()}`);
    both(`${name} left`, page, w.left, (q) => stepChar(q, p, "back"));
    both(`${name} right`, page, w.right, (q) => stepChar(q, p, "forward"));
    both(`${name} word left`, page, w.wordLeft, (q) => stepWord(q, p, "back"));
    both(`${name} word right`, page, w.wordRight, (q) => stepWord(q, p, "forward"));
    both(`${name} home`, page, w.home, (q) => lineEdge(q, p, "back"));
    both(`${name} end`, page, w.end, (q) => lineEdge(q, p, "forward"));
    for (const [way, dir] of [["up", "back"], ["down", "forward"]] as const) {
      if (!w[way].length) out.push(`${name} ${way}: not in the case`);
      for (const [x, to] of w[way]) both(`${name} ${way} at ${x}`, page, to, (q) => stepLine(q, p, dir, x, band));
    }
    both(`${name} found again`, page, w.found === undefined ? w.at : w.found, (q) => placeOf(q, c.pages, { paragraph: w.paragraph, offset: w.offset, side: w.side, page }));
  }
  for (const name of all) out.push(`${name}: not in the case`);

  for (const { page, x, y, band, hit: to, word } of c.clicks) {
    const name = `page ${page} ${x},${y}${band ? " header" : ""}`;
    both(`${name} hit`, page, to, (q) => hit(q, page, x, y, band));
    const w = wordUnder(pages, page, x, y, band);
    same(`${name} word`, w && (isAsk(w) ? w.ask : [said(w.from), said(w.to)]), word);
  }
  for (const { from, to, rects } of c.boxes) {
    const [a, b] = [place(from), place(to)];
    const name = `${from.join()} to ${to.join()}`;
    if (!a || !b || rects.length !== c.pages) {
      out.push(`${name}: no such places, or not every page`);
      continue;
    }
    const { story } = pages(from[0])!.pieces[from[1]];
    rects.forEach((want, page) => {
      for (const [q, m, n] of [[pages, a, b], [pages, b, a], [alone(page), a, b]] as const) {
        const got = selectionRects(q, story, m, n, page);
        const is = isAsk(got) ? null : joined(got.map((r): Box => [r.x, r.y, r.w, r.h]));
        const wanted = joined(want);
        if (!is || is.length !== wanted.length || is.some((r, i) => !close(r, wanted[i]))) out.push(`${name} on page ${page}: ${JSON.stringify(is ?? got)} in place of ${JSON.stringify(wanted)}`);
      }
    });
  }
  return out;
}
