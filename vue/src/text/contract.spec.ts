// The lookups beside a second reader, written from the format's description alone: the bytes of the links are
// read here once more, and every rule for a click, a double click, a drag and copied text is worked out the
// plain way, place by place. The pages are those the crate wrote for `cases.spec.ts`.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { decodeTextLines, splitPageWithLines, type Rect, type TextPiece } from "amba-office-render";
import { describe, expect, it } from "vitest";
import { decodePages } from "./cases.testkit";
import { textBetween } from "./find";
import { wordUnder } from "./follow";
import { hit, inOrder, isAsk, placeOn, selectionRects, spotOf, type TextPlace } from "./lines";

const FOLDER = resolve(import.meta.dirname, "../../../tests/fixtures/text_links");
const names = existsSync(FOLDER) ? readdirSync(FOLDER).filter((f) => f.endsWith(".json")).map((f) => f.slice(0, -5)) : [];

type Ref = [page: number, piece: number, line: number];
interface Line {
  at: Ref;
  piece: TextPiece;
  band: boolean;
  story: string;
  again: boolean;
  start: number;
  top: number;
  bottom: number;
  bar: [top: number, height: number];
  /** By rising offset. */
  offsets: number[];
  xs: number[];
  /** The places from left to right, and the letter (the place before it) right of each but the last. */
  seen: number[];
  letters: number[];
  previous: Ref | null;
  next: Ref | null;
  joinsPrevious: boolean;
  joinsNext: boolean;
  breaks: boolean;
  bits: Map<number, number>;
  unknown: Set<number>;
}

function read(bytes: Uint8Array): Line[] {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const size = dv.getUint32(8, true);
  const { pieces } = decodeTextLines(splitPageWithLines(bytes.subarray(size)).lines);
  let i = 16;
  const u32 = () => dv.getUint32((i += 4) - 4, true);
  const v = () => {
    let n = 0;
    for (let k = 1; ; k *= 128) {
      const b = bytes[i++];
      n += (b & 127) * k;
      if (b < 128) return n;
    }
  };
  const zz = () => ((n) => (n & 1 ? -(n + 1) / 2 : n / 2))(v());
  const page = u32();
  const name = v();
  i += name;
  const target = (): Ref => [page + zz(), v(), v()];
  const targets = () => {
    const n = v();
    target();
    for (let k = 1; k < n; k++) (i += 4), target();
  };
  const out: Line[] = [];
  const count = v();
  for (let piece = 0; piece < count; piece++) {
    const f = bytes[i++];
    const kind = f & 7;
    const id = kind ? v() : 0;
    const lines = v();
    for (let line = 0; line < lines; line++) {
      const flags = dv.getUint16((i += 2) - 2, true);
      const near = (shift: number, step: number) => ((flags >> shift) & 3 ? ([page, piece, line + step] as Ref) : null);
      if ((flags & 3) === 2) targets();
      if (((flags >> 2) & 3) === 2) targets();
      const previous = ((flags >> 4) & 3) === 2 ? target() : near(4, -1);
      const next = ((flags >> 6) & 3) === 2 ? target() : near(6, 1);
      const bits = new Map<number, number>();
      for (let n = v(), k = 0; n > 0; n--) {
        const m = v();
        bits.set((k += m >> 4), m & 15);
      }
      const own = pieces[piece].lines[line];
      const places = Array.from(own.offsets, (offset, k) => ({ offset, x: own.xs[k] }));
      const runs: { left: number; steps: number[]; letters: { w: number; letter: number; place: number }[] }[] = [];
      if (flags & 2048)
        for (let n = v(), left = 0; n > 0; n--) {
          left += v();
          const m = v();
          runs.push({ left, steps: Array.from({ length: m - 1 }, v), letters: Array.from({ length: m }, () => ({ w: v() / 128, letter: v(), place: v() })) });
        }
      const offsets: number[] = [];
      const xs: number[] = [];
      const seen: number[] = [];
      const letters: number[] = [];
      for (const p of places) {
        const index = offsets.push(p.offset) - 1;
        xs.push(p.x);
        seen.push(index);
        const run = runs.find((r) => r.left === index);
        if (!run) {
          letters.push(index);
          continue;
        }
        let offset = p.offset;
        for (const s of run.steps) offsets.push((offset += s));
        let x = p.x;
        for (const l of run.letters) {
          letters.push(index + l.letter);
          x += l.w;
          // The place at the right end is the line's own next one.
          if (l.place < run.letters.length) (xs[index + l.place] = x), seen.push(index + l.place);
        }
      }
      letters.length = seen.length - 1;
      const unknown = new Set<number>();
      if (flags & 4096) for (let n = v(), k = 0; n > 0; n--) unknown.add((k += v()));
      const whole = kind >= 1 && kind <= 3;
      out.push({
        at: [page, piece, line],
        piece: pieces[piece],
        band: kind === 1 || kind === 2,
        story: kind > 3 ? `${kind}` : `${kind} ${id} ${whole ? page : ""}`,
        again: !!(f & 8),
        start: own.start,
        top: own.top,
        bottom: own.bottom,
        bar: [own.baseline - own.ascent, own.ascent + own.descent],
        offsets,
        xs,
        seen,
        letters,
        previous,
        next,
        joinsPrevious: !!(flags & 256),
        joinsNext: !!(flags & 512),
        breaks: !!(flags & 1024),
        bits,
        unknown,
      });
    }
  }
  expect(i).toBe(size);
  return out;
}

const outside = (v: number, a: number, b: number) => (v < a ? a - v : v > b ? v - b : 0);
const holds = (r: Rect | null, x: number, y: number) => !!r && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
/** Those of the smallest box that holds the point; null when there is none. */
function smallest(lines: Line[], box: "clip" | "cell", x: number, y: number): Line[] | null {
  const boxes = lines.map((l) => l.piece[box]).filter((r) => holds(r, x, y)) as Rect[];
  if (!boxes.length) return null;
  const least = boxes.reduce((a, b) => (b.w * b.h < a.w * a.h ? b : a));
  return lines.filter((l) => JSON.stringify(l.piece[box]) === JSON.stringify(least));
}
function clicked(all: Line[], x: number, y: number, band: boolean): Line | null {
  const edited = all.filter((l) => l.band === band);
  const free = edited.filter((l) => !l.piece.clip);
  let lines = smallest(edited, "clip", x, y) ?? (free.length ? free : edited);
  lines = lines.filter(({ piece: { clip }, top, bottom }) => !clip || !(bottom <= clip.y || top >= clip.y + clip.h));
  lines = smallest(lines, "cell", x, y) ?? lines;
  const far = (l: Line) => outside(y, l.top, l.bottom) + outside(x, l.piece.rect.x, l.piece.rect.x + l.piece.rect.w);
  const least = Math.min(...lines.map(far));
  const near = lines.filter((l) => far(l) === least);
  const width = Math.min(...near.map((l) => l.piece.rect.w));
  return near.find((l) => l.piece.rect.w === width) ?? null;
}
/** How many of the places seen from the left are not right of `x`, less one. */
const under = (l: Line, x: number) => l.seen.filter((p) => l.xs[p] <= x).length - 1;
function nearestTo(l: Line, x: number): number | "hit" {
  const k = under(l, x);
  if (k < 0) return l.seen[0];
  if (k === l.seen.length - 1) return l.seen[k];
  if (l.unknown.has(l.letters[k])) return "hit";
  return x < (l.xs[l.seen[k]] + l.xs[l.seen[k + 1]]) / 2 ? l.seen[k] : l.seen[k + 1];
}
function word(lineAt: (r: Ref) => Line, l: Line, x: number): [Ref, number][] | "step" {
  const lastOf = (q: Line) => q.offsets.length - 1;
  if (!lastOf(l)) return [[l.at, 0], [l.at, 0]];
  const k = under(l, x);
  const letter = k < 0 ? 0 : k >= l.seen.length - 1 ? lastOf(l) - 1 : l.letters[k];
  /** The joined lines as one run of places: where two are one offset both are there. */
  const run: [Line, number][] = l.offsets.map((_, i) => [l, i]);
  let at = letter;
  for (let q = l; q.previous && q.joinsPrevious; ) {
    q = lineAt(q.previous);
    run.unshift(...q.offsets.map((_, i): [Line, number] => [q, i]));
    at += q.offsets.length;
  }
  for (let q = l; q.next && q.joinsNext; ) {
    q = lineAt(q.next);
    run.push(...q.offsets.map((_, i): [Line, number] => [q, i]));
  }
  const edge = (n: number) => !!((run[n][0].bits.get(run[n][1]) ?? 0) & 4);
  let from = at;
  while (from > 0 && !edge(from)) from--;
  let to = at + 1;
  while (to < run.length - 1 && !edge(to)) to++;
  // The last place of a joined line and the first of the next one are one offset: the word ends on the upper line.
  if (run[to][1] === 0 && run[to - 1][0] !== run[to][0] && run[to - 1][0].joinsNext && to - 1 > at) to--;
  for (let n = from; n < to; n++) if (run[n][0].unknown.has(run[n][1])) return "step";
  if ((run[to][0].bits.get(run[to][1]) ?? 0) & 8 && run[to][1] < lastOf(run[to][0])) to++;
  return [[run[from][0].at, run[from][1]], [run[to][0].at, run[to][1]]];
}
type At = [line: Line, index: number];
const less = (a: number[], b: number[]) => {
  const n = a.findIndex((v, i) => v !== b[i]);
  return n < 0 ? 0 : a[n] - b[n];
};
const key = (l: Line) => [l.piece.paragraph, l.start, ...l.at];
const inReading = (a: At, b: At): [At, At] => (less([...key(a[0]), a[1]], [...key(b[0]), b[1]]) > 0 ? [b, a] : [a, b]);
function boxes(all: Line[], from: At, to: At): number[][] {
  return all.flatMap((l) => {
    const ends = [from, to].filter(([q]) => q === l);
    if (l.story !== from[0].story || (l.again && !ends.length) || less(key(l), key(from[0])) < 0 || less(key(l), key(to[0])) > 0) return [];
    const [a, b] = [l === from[0] ? from[1] : 0, l === to[0] ? to[1] : l.offsets.length - 1];
    return l.letters.flatMap((letter, k) => {
      if (letter < a || letter >= b) return [];
      let [x0, x1, y0, y1] = [l.xs[l.seen[k]], l.xs[l.seen[k + 1]], l.bar[0], l.bar[0] + l.bar[1]];
      const { clip } = l.piece;
      if (clip) [x0, x1, y0, y1] = [Math.max(x0, clip.x), Math.min(x1, clip.x + clip.w), Math.max(y0, clip.y), Math.min(y1, clip.y + clip.h)];
      return x1 > x0 && y1 > y0 ? [[x0, y0, x1, y1]] : [];
    });
  });
}
/** Boxes that touch on a line are one. */
function joined(list: number[][]): string {
  const out: number[][] = [];
  for (const b of [...list].sort((p, q) => p[1] - q[1] || p[0] - q[0])) {
    const last = out[out.length - 1];
    if (last && last[1] === b[1] && last[3] === b[3] && Math.abs(last[2] - b[0]) < 0.01) last[2] = Math.max(last[2], b[2]);
    else if (b[2] - b[0] > 0.001) out.push([...b]);
  }
  return out.map((b) => b.map((n) => n.toFixed(2)).join()).join(" ");
}

describe.skipIf(!names.length)("a second reader of the format", () => {
  describe.each(names)("%s", (name) => {
    const { pages: n } = JSON.parse(readFileSync(join(FOLDER, `${name}.json`), "utf8")) as { pages: number };
    const bytes = Array.from({ length: n }, (_, p) => new Uint8Array(readFileSync(join(FOLDER, `${name}.${p}.bin`))));
    const mine = bytes.map(read);
    const theirs = decodePages(bytes);
    const lineAt = ([p, piece, line]: Ref) => mine[p].find((l) => l.at[1] === piece && l.at[2] === line)!;
    const said = (p: TextPlace) => [p.page, p.piece, p.line, p.index];
    const place = ([l, i]: At): TextPlace => {
      const [page, piece, line] = l.at;
      const s = spotOf(theirs, { page, piece, line });
      if (isAsk(s)) throw new Error("no such line");
      return placeOn(s, i);
    };

    /** Points on, beside and between everything that has an edge. */
    const points = (lines: Line[]) => {
      const around = (list: number[]) => [...new Set(list.flatMap((v) => [v - 0.4, v, v + 0.4]))];
      const xs = new Set<number>([-5, 9000]);
      for (const l of lines) {
        for (const [k, p] of l.seen.entries()) {
          xs.add(l.xs[p]).add(l.xs[p] + 0.01);
          if (k) xs.add((l.xs[p] + l.xs[l.seen[k - 1]]) / 2);
        }
        for (const r of [l.piece.rect, l.piece.cell, l.piece.clip]) if (r) for (const v of around([r.x, r.x + r.w])) xs.add(v);
      }
      const ys = around(lines.flatMap((l) => [l.top, (l.top + l.bottom) / 2, l.bottom, ...[l.piece.cell, l.piece.clip].flatMap((r) => (r ? [r.y, r.y + r.h] : []))]));
      return { xs: [...xs], ys: [-5, ...ys, 9000] };
    };

    it("click and double click", () => {
      const other: string[] = [];
      let asked = 0;
      mine.forEach((lines, page) => {
        const { xs, ys } = points(lines);
        const some = xs.length * ys.length > 60_000 ? Math.ceil((xs.length * ys.length) / 60_000) : 1;
        let k = 0;
        for (const band of [false, true])
          for (const y of ys)
            for (const x of xs) {
              if (k++ % some) continue;
              const l = clicked(lines, x, y, band);
              const i = l && nearestTo(l, x);
              const want = l && (i === "hit" ? "hit" : [...l.at, i]);
              const got = hit(theirs, page, x, y, band);
              const w = l && word(lineAt, l, x);
              const wantWord = w && (w === "step" ? w : w.map(([r, m]) => [...r, m]));
              const gotWord = wordUnder(theirs, page, x, y, band);
              asked++;
              const a = JSON.stringify([want, wantWord]);
              const b = JSON.stringify([got && (isAsk(got) ? got.ask : said(got)), gotWord && (isAsk(gotWord) ? gotWord.ask : [said(gotWord.from), said(gotWord.to)])]);
              if (a !== b) other.push(`page ${page} ${x},${y} ${band}: ${b} in place of ${a}`);
            }
      });
      expect(asked).toBeGreaterThan(100);
      expect(other.slice(0, 10)).toEqual([]);
    });

    it("the order of two places, their boxes on each page and the text between them", () => {
      const all = mine.flat();
      const ends: At[] = all.flatMap((l) => [...new Set([0, 1, l.offsets.length >> 1, l.offsets.length - 1])].filter((i) => i < l.offsets.length).map((i): At => [l, i]));
      const texts = bytes.map((_, p) => theirs(p)!.pieces.map((q) => q.lines.map((l) => "x".repeat(l.end - l.start)).join("")));
      const other: string[] = [];
      let pairs = 0;
      for (const a of ends)
        for (const b of ends) {
          if (a[0].story !== b[0].story) continue;
          pairs++;
          const [from, to] = inReading(a, b);
          const [p, q] = [place(a), place(b)];
          const about = `${[...a[0].at, a[1]]} to ${[...b[0].at, b[1]]}`;
          const got = inOrder(p, q).map(said);
          const want = [from, to].map(([l, i]) => [...l.at, i]);
          if (JSON.stringify(got) !== JSON.stringify(want)) other.push(`${about}: order ${JSON.stringify(got)}`);
          mine.forEach((lines, page) => {
            const rects = selectionRects((m) => (m === page ? theirs(m) : null), theirs(p.page)!.pieces[p.piece].story, p, q, page);
            const is = isAsk(rects) ? rects.ask : joined(rects.map((r) => [r.x, r.y, r.x + r.w, r.y + r.h]));
            const wanted = joined(boxes(lines, from, to));
            if (is !== wanted) other.push(`${about}, page ${page}: boxes ${is} in place of ${wanted}`);
          });
          // The next line on the way, as long as there is one: a header row drawn again may not be on it.
          let [l, text, steps] = [from[0], "", 0];
          for (; steps++ <= all.length; l = lineAt(l.next)) {
            const chars = (l === to[0] ? to[0].offsets[to[1]] : l.offsets[l.offsets.length - 1]) - (l === from[0] ? from[0].offsets[from[1]] : l.start);
            const lost = l === to[0] ? 0 : theirs(l.at[0])!.pieces[l.at[1]].lines[l.at[2]].end - l.offsets[l.offsets.length - 1];
            text += "x".repeat(Math.max(0, chars + lost));
            if (l === to[0] || !l.next) break;
            if (l.breaks) text += "\n";
          }
          const copied = textBetween(theirs, (m) => texts[m], p, q);
          const isText = isAsk(copied) ? copied.ask : copied.text;
          const wantText = l === to[0] ? text : "step";
          if (isText !== wantText) other.push(`${about}: text ${JSON.stringify(isText)} in place of ${JSON.stringify(wantText)}`);
        }
      expect(pairs).toBeGreaterThan(10);
      expect(other.slice(0, 10)).toEqual([]);
    });
  });
});
