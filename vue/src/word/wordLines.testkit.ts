/**
 * Test kit: the text lines and links of the pages of `wordTestKit`, in the bytes Rust sends. They are
 * written by hand from what the page draws, one place before each character; the space a line wraps at
 * stands at the end of the upper line. Links go by the pieces' boxes, which is enough for these pages.
 */
import { vi, type Mock } from "vitest";
import { cssFont, graphemes, type DisplayList, type LineEnding, type LineLabel } from "amba-office-render";
import type { WordAnswer, WordStep, WordTypedAsk } from "./port";
import type { DocxFragmentInfo, DocxPageLayout, DocxParaTarget } from "./types";
import { linksBlock, varint, type LineSpec, type PieceSpec } from "../text/lines.testkit";
import { linedText } from "./linedText";
import type { PageText } from "./pageText";
import { addressOf } from "./storyTarget";
import { fragmentsOnPage } from "./wordDoc";
import { classOf, isAsk, lineEdge, stepLine, stepWord, wordUnder, hit, stepChar, decodeLinkedPage, placeOf, spotOf, placeOn, type LinkedPage, type LinkedPages, type TextPlace } from "./textLines";

const GENERATION = 1;
/** The name of a layout: no version, so that a spec fails where one is taken for the other. */
export const layoutName = (generation: number, fileVersion: string) => `layout ${generation} of <${fileVersion}>`;
type To = [page: number, piece: number, line: number];
interface Drawn {
  ch: string;
  x0: number;
  x1: number;
  baseline: number;
  style: number;
}
interface Line extends LineSpec {
  start: number;
  end: number;
  top: number;
  bottom: number;
  baseline: number;
  size: number;
  ending: LineEnding;
  places: [offset: number, x: number][];
  label: LineLabel | null;
  looks: [start: number, end: number, style: number][];
}
type Piece = Omit<PieceSpec, "lines"> & { lines: Line[]; frag: DocxFragmentInfo; story: string };
interface Style {
  font: string;
  size: number;
  color: number;
  caps?: boolean;
  /** Below the baseline. */
  shift?: number;
}

const lastOf = <T>(list: readonly T[]): T | undefined => list[list.length - 1];
const blank = (s: string) => /^\s+$/u.test(s);

/** What a page draws inside a box, line by line. */
function drawnIn(list: DisplayList, f: DocxFragmentInfo, others: DocxFragmentInfo[], styles: Style[]): Drawn[][] {
  const { x, y, w, h } = f.rect;
  const holds = (r: DocxFragmentInfo["rect"], px: number, py: number) => px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h;
  const rows = new Map<number, Drawn[]>();
  for (const item of list.items) {
    if (item.kind !== "glyphs") continue;
    const parts = graphemes(item.text);
    const at = (i: number) => item.glyphs[i]?.x ?? (lastOf(item.glyphs)?.x ?? 0) + 6;
    const mid = [item.x + (at(0) + at(parts.length)) / 2, item.y - item.size * 0.3] as const;
    if (mid[1] < y || mid[1] > y + h || item.x < x - 40 || item.x > x + w || !holds({ ...f.rect, x: x - 40, w: w + 40 }, ...mid)) continue;
    if (others.some((o) => o !== f && o.rect.w * o.rect.h < w * h && holds(o.rect, ...mid))) continue;
    const look = { font: list.fonts[item.font] ? cssFont(list.fonts[item.font], item.size) : "10px sans", size: item.size, color: item.color };
    let style = styles.findIndex((s) => s.font === look.font && s.size === look.size && s.color === look.color);
    if (style < 0) style = styles.push(look) - 1;
    const row = [...rows.keys()].find((b) => Math.abs(b - item.y) < 5) ?? item.y;
    rows.set(row, [...(rows.get(row) ?? []), ...parts.map((ch, i) => ({ ch, x0: item.x + at(i), x1: item.x + at(i + 1), baseline: row, style }))]);
  }
  return [...rows].sort(([a], [b]) => a - b).map(([, row]) => row.sort((a, b) => a.x0 - b.x0));
}

/** How many of the first line's characters are the list label. */
function labelOf(row: Drawn[], text: string[]): number {
  const want = text.filter((c) => !blank(c)).slice(0, 12).join("");
  const from = (j: number) => row.slice(j).filter((c) => !blank(c.ch)).map((c) => c.ch).join("").slice(0, want.length);
  for (let j = 0; j < Math.min(row.length, 12); j++) if (want && !blank(row[j].ch) && (want.startsWith(from(j)) || from(j).startsWith(want))) return j;
  return want ? 0 : row.length;
}

function linesOf(list: DisplayList, f: DocxFragmentInfo, others: DocxFragmentInfo[], styles: Style[], goesOn: boolean): Line[] {
  const rows = drawnIn(list, f, others, styles);
  const text = graphemes(f.text);
  const style = Math.max(0, rows[0]?.[0]?.style ?? (styles.length ? 0 : styles.push({ font: '11px "Carlito"', size: 11, color: 0xff }) - 1));
  const n = Math.max(1, rows.length);
  const tall = f.rect.h / n;
  const make = (k: number, start: number): Line => {
    const top = f.rect.y + tall * k;
    return { text: "", start, end: start, top, bottom: top + tall, baseline: rows[k]?.[0]?.baseline ?? f.mark?.baseline ?? top + tall * 0.72, size: 11, ending: "end", places: [], label: null, looks: [] };
  };
  const skip = f.start === 0 && rows[0] ? labelOf(rows[0], text) : 0;
  const out = [make(0, f.start)];
  const middle = f.align === "center" ? f.rect.x + f.rect.w / 2 : f.align === "right" ? f.rect.x + f.rect.w : f.rect.x;
  let x = f.textX ?? f.mark?.x ?? rows[0]?.[skip]?.x0 ?? middle;
  if (skip) out[0].label = { text: rows[0].slice(0, skip).map((c) => c.ch).join(""), x0: rows[0][0].x0, x1: (x = rows[0][skip]?.x0 ?? f.textX ?? rows[0][skip - 1].x1), style };
  let [k, i, offset] = [0, skip, f.start];
  for (const ch of text) {
    const cps = [...ch].length;
    const picture = f.objects?.find((o) => o.at === offset);
    // Past the row's last character the text goes on in the next row, but for the blanks at the wrap.
    while (!blank(ch) && !picture && rows[k] && i >= rows[k].length && rows[k + 1]) {
      const line = out[k];
      line.places.push([offset, x]);
      line.end = offset;
      line.ending = /\n$/.test(line.text) ? "break" : "wrap";
      if (line.ending === "break") line.places.pop();
      [k, i] = [k + 1, 0];
      out.push(make(k, offset));
      x = rows[k][0].x0;
    }
    const d = rows[k]?.[i];
    // A tab or a blank that is not drawn stands before the next character that is.
    const own = !picture && d && (d.ch === ch || !blank(ch) || (blank(d.ch) && blank(ch)));
    if (own) {
      while (!blank(ch) && blank(rows[k][i]?.ch ?? "x")) i++;
      x = rows[k][i]?.x0 ?? x;
    } else if (picture) x = picture.x0;
    const line = out[k];
    line.places.push([offset, x]);
    line.text += ch;
    const s = (own ? rows[k][i]?.style : undefined) ?? lastOf(line.looks)?.[2] ?? style;
    const last = lastOf(line.looks);
    if (!picture) last && last[2] === s && last[1] === offset ? (last[1] += cps) : line.looks.push([offset, offset + cps, s]);
    if (picture) x = picture.x1;
    else if (own) x = rows[k][i++]?.x1 ?? x;
    else x = ch === "\t" ? (d?.x0 ?? x + 36) : x + 6;
    offset += cps;
  }
  const last = out[out.length - 1];
  last.places.push([offset, x]);
  last.end = offset;
  if (goesOn) last.ending = "pageBreak";
  for (const l of out) {
    if (!l.looks.length) l.looks.push([l.start, l.start, style]);
    // The x of the places never gets smaller.
    for (let j = 1; j < l.places.length; j++) l.places[j][1] = Math.max(l.places[j][1], l.places[j - 1][1]);
  }
  return out;
}

/** Where the word keys and a double click stop. */
function marksOf(line: Line, before: string, after: string): [number, number][] {
  const parts = graphemes(line.text);
  const kindOf = (i: number) => classOf((k) => (k < 0 ? before : (parts[k] ?? after)), i);
  // The keys stop at an empty paragraph.
  if (!parts.length && !before && !after) return [[0, 7]];
  return line.places.map(([,], i): [number, number] => {
    const [l, r] = [parts[i - 1] ?? before, parts[i] ?? after];
    const [a, b] = [l ? kindOf(i - 1) : null, r ? kindOf(i) : null];
    let bits = 0;
    if (a === "word" && b !== "word") bits |= 1;
    if (b === "word" && a !== "word") bits |= 2;
    if (a !== b || a === "other") bits |= 4;
    const then = parts[i + 1] ?? (i + 1 >= parts.length ? after : "");
    if (a === "word" && b === "space" && then && !/^\p{P}$/u.test(then)) bits |= 8;
    return [i, bits];
  });
}

/** The pieces of a page. */
function piecesOf(l: DocxPageLayout, list: DisplayList | undefined, page: number, styles: Style[]): Piece[] {
  const base = l.storyBase ?? Infinity;
  const names: string[] = [];
  const own = l.fragments.filter((f) => f.page === page);
  return own.map((f): Piece => {
    const s = f.paragraph >= base ? l.stories?.[f.paragraph - base] : undefined;
    // All footnotes are one text, and all endnotes.
    const name = s ? s.kind.endsWith("note") ? s.kind : `${s.kind} ${s.part ?? ""} ${s.kind === "textBox" ? `${s.host} ${s.ordinal}` : ""}` : "";
    if (s && !names.includes(name)) names.push(name);
    const goesOn = l.fragments.some((g) => g.paragraph === f.paragraph && g.start >= f.end && g !== f && (g.page > page || own.indexOf(g) > own.indexOf(f)));
    return {
      frag: f,
      story: name,
      paragraph: f.paragraph,
      kind: s ? ["body", "header", "footer", "textBox", "footnote", "endnote"].indexOf(s.kind) : 0,
      id: s ? names.indexOf(name) : 0,
      rect: f.rect,
      cell: f.cell,
      repeated: !s && l.fragments.some((g) => g.paragraph === f.paragraph && g.start === f.start && g.page < page),
      lines: list ? linesOf(list, f, own, styles, goesOn) : [],
    };
  });
}

/** Links between the lines of different pieces, as the boxes lie; `around`: the pages before and after. */
function link(pieces: Piece[], page: number, around: (page: number) => Piece[]) {
  const of = (n: number, story: string) => around(n).map((p, piece) => ({ p, piece })).filter(({ p }) => p.story === story && p.lines.length);
  const rowAt = (list: { p: Piece; piece: number }[], n: number, dir: 1 | -1): [To, ...[number, To][]] | null => {
    if (!list.length) return null;
    const edge = (p: Piece) => (dir > 0 ? p.lines[0].top : -p.lines[p.lines.length - 1].bottom);
    const near = Math.min(...list.map(({ p }) => edge(p)));
    const row = list.filter(({ p }) => Math.abs(edge(p) - near) < 1).sort((a, b) => a.p.rect!.x - b.p.rect!.x);
    const to = ({ p, piece }: { p: Piece; piece: number }): To => [n, piece, dir > 0 ? 0 : p.lines.length - 1];
    return [to(row[0]), ...row.slice(1).map((r): [number, To] => [Math.fround(r.p.rect!.x), to(r)])];
  };
  pieces.forEach((p, i) => {
    const same = of(page, p.story);
    const whole = (p.kind ?? 0) >= 1 && (p.kind ?? 0) <= 3;
    const [first, last] = [p.lines[0], p.lines[p.lines.length - 1]];
    if (!first) return;
    first.up = rowAt(same.filter(({ p: q }) => q.lines[q.lines.length - 1].bottom <= first.top + 1), page, -1) ?? (whole ? null : rowAt(of(page - 1, p.story), page - 1, -1));
    last.down = rowAt(same.filter(({ p: q }) => q.lines[0].top >= last.bottom - 1), page, 1) ?? (whole ? null : rowAt(of(page + 1, p.story), page + 1, 1));
    const at = same.findIndex(({ piece }) => piece === i);
    const [back, next] = [same[at - 1] ?? (whole ? undefined : lastOf(of(page - 1, p.story))), same[at + 1] ?? (whole ? undefined : of(page + 1, p.story)[0])];
    const pageOf = (q: { p: Piece }) => q.p.frag.page;
    first.previous = back ? [pageOf(back), back.piece, back.p.lines.length - 1] : null;
    last.next = next ? [pageOf(next), next.piece, 0] : null;
    first.breaks = p.lines.length === 1 ? undefined : false;
    last.breaks = next?.p.paragraph !== p.paragraph;
    p.lines.forEach((l, k) => {
      if (k < p.lines.length - 1) l.breaks = l.ending === "break";
      l.marks = marksOf(l, k ? lastOf(graphemes(p.lines[k - 1].text))! : "", graphemes(p.lines[k + 1]?.text ?? "")[0] ?? "");
    });
  });
}

const ENDINGS: LineEnding[] = ["wrap", "break", "pageBreak", "end"];
const f32 = (...v: number[]) => [...new Uint8Array(new Float32Array(v).buffer)];
const u32 = (v: number) => [...new Uint8Array(new Uint32Array([v]).buffer)];
const str = (s: string) => [...varint(new TextEncoder().encode(s).length), ...new TextEncoder().encode(s)];
const box = (r: { x: number; y: number; w: number; h: number }) => f32(r.x, r.y, r.w, r.h);

function linesBytes(pieces: Piece[], styles: Style[]): number[] {
  const out = [...new TextEncoder().encode("AMBL"), 1, 0, 0, 0, ...varint(styles.length)];
  for (const s of styles) out.push(...str(s.font), ...f32(s.size, s.shift ?? 0), ...u32(s.color), s.caps ? 4 : 0);
  out.push(...varint(pieces.length));
  for (const p of pieces) {
    out.push(...varint(p.paragraph), p.cell ? 1 : 0, ...box(p.rect!), ...(p.cell ? box(p.cell) : []), ...varint(p.lines.length));
    for (const l of p.lines) {
      out.push(ENDINGS.indexOf(l.ending) | (l.label ? 4 : 0), ...varint(l.start), ...varint(l.end - l.start), ...f32(l.top, l.bottom, l.baseline, l.size * 0.9, l.size * 0.3));
      if (l.label) out.push(...str(l.label.text), ...f32(l.label.x0, l.label.x1), ...varint(l.label.style));
      out.push(...varint(l.places.length));
      let [o, x] = [l.start, 0];
      l.places.forEach(([offset, at], i) => {
        const to = Math.round(at * 128);
        out.push(...varint(offset - o), ...varint(i ? to - x : to * 2));
        [o, x] = [offset, to];
      });
      out.push(...varint(l.looks.length));
      let from = l.start;
      for (const [s, e, style] of l.looks) {
        out.push(...varint(s - from), ...varint(e - s), ...varint(style));
        from = e;
      }
    }
  }
  return out;
}

/** The answer for page `page` of `l`: links, lines and the drawing, here the bytes `drawing`; `change`: what a
 * spec has otherwise on its lines. */
export function pageWithLines(l: DocxPageLayout, listOf: (page: number) => DisplayList | undefined, page: number, drawing: ArrayLike<number> = [page], change?: (pieces: { paragraph: number; lines: LineSpec[] }[], styles: Style[]) => void): Uint8Array {
  const styles: Style[] = [];
  const pages = new Map<number, Piece[]>();
  const around = (n: number) => pages.get(n) ?? (pages.set(n, piecesOf(l, listOf(n), n, n === page ? styles : [])), pages.get(n)!);
  const pieces = around(page);
  link(pieces, page, around);
  change?.(pieces, styles);
  const lines = linesBytes(pieces, styles);
  const o = { generation: l.generation ?? GENERATION, page, fileVersion: l.fileVersion };
  return Uint8Array.from([...linksBlock(o, pieces), ...new TextEncoder().encode("AMBP"), ...u32(lines.length), ...u32(drawing.length), ...lines, ...Array.from(drawing)]);
}

/** The text of a page of the kit, as the page view reads it. */
export function textOnPage(l: DocxPageLayout, lists: readonly DisplayList[], page = 0): PageText {
  return linedText(decodeLinkedPage(pageWithLines(l, (n) => lists[n], page)).linked, fragmentsOnPage(l, page), false);
}

/** What the layout answers to a step, by the lines of all its pages; null for no such text. */
export function answerStep(l: DocxPageLayout, pages: LinkedPages, step: WordStep): WordAnswer | null {
  const band = step.area === "headersAndFooters";
  const from = placeOf(pages, l.pageCount, step.from);
  if (!from || isAsk(from)) return null;
  const dir = step.dir ?? "forward";
  const all = Array.from({ length: l.pageCount }, (_, n) => pages(n)!);
  /** The first or last place of the pieces that count. */
  const edge = (ok: (p: LinkedPage["pieces"][number]) => boolean): TextPlace | null => {
    const lines = all.flatMap((p) => p.pieces.flatMap((q, piece) => (ok(q) && !q.repeated ? q.lines.map((_, line) => ({ page: p.page, piece, line })) : [])));
    const at = lines[dir === "forward" ? lines.length - 1 : 0];
    const s = at && spotOf(pages, at);
    return s && !isAsk(s) ? placeOn(s, dir === "forward" ? s.last : 0) : null;
  };
  const { story } = pages(from.page)!.pieces[from.piece];
  const byPage = (): TextPlace | null => {
    const s = spotOf(pages, from);
    if (isAsk(s)) return null;
    let [page, y] = [from.page, s.line.top + (dir === "forward" ? 1 : -1) * step.distance!];
    for (; page < l.pageCount - 1 && y >= l.pages[page].height; page++) y -= l.pages[page].height;
    for (; page > 0 && y < 0; page--) y += l.pages[page - 1].height;
    const to = hit(pages, page, step.goalX!, y, band);
    const on = to && !isAsk(to) && pages(to.page)!.pieces[to.piece].story === story ? to : null;
    const ahead = on && (on.page - from.page || on.piece - from.piece || on.line - from.line) * (dir === "forward" ? 1 : -1) > 0;
    if (ahead && y >= 0) return on;
    const line = stepLine(pages, from, dir, step.goalX!, band);
    return isAsk(line) ? null : line;
  };
  const one = (to: TextPlace | null | { ask: string }) => (to && !("ask" in to) ? ([to, to] as const) : null);
  const ends = (): readonly [TextPlace, TextPlace] | null => {
    switch (step.by) {
      case "char":
        return one(stepChar(pages, from, dir));
      case "word":
        return one(stepWord(pages, from, dir));
      case "line":
        return one(stepLine(pages, from, dir, step.goalX!, band));
      case "page":
        return one(byPage());
      case "lineEdge":
        return one(lineEdge(pages, from, dir));
      case "storyEdge":
        return one(edge((p) => p.story === story));
      case "documentEdge":
        return one(edge((p) => p.story === "0 0"));
      case "place":
        return [from, from];
      case "paragraphAt": {
        const own = (which: "forward" | "back") => placeOf(pages, l.pageCount, { ...step.from, offset: which === "back" ? 0 : 1e9, side: "after" });
        const [a, b] = [own("back"), own("forward")];
        return a && b && !isAsk(a) && !isAsk(b) ? [a, b] : null;
      }
      case "wordAt": {
        const s = spotOf(pages, from);
        const w = isAsk(s) ? null : wordUnder(pages, from.page, s.line.xs[from.index] + 0.01, (s.line.top + s.line.bottom) / 2, band);
        return w && !isAsk(w) ? [w.from, w.to] : null;
      }
    }
  };
  const found = ends();
  const said = (p: TextPlace) => ({ ...p, x: pages(p.page)!.pieces[p.piece].lines[p.line].xs[p.index] });
  return found && { generation: l.generation ?? GENERATION, from: said(found[0]), to: said(found[1]), exact: true };
}

/** Where the answers of the kit start: none of its lines is where one of a page is, whose drawing stands in for theirs. */
const TYPED_TOP = 5000;

/** The lines of typed text, as the layout answers them: letters `width` wide, lines broken at the last space that fits into the paragraph's box. */
export function typedBytes(l: DocxPageLayout, listOf: (page: number) => DisplayList | undefined, ask: WordTypedAsk, target?: DocxParaTarget, drawing: ArrayLike<number> = [0], width = 6): Uint8Array | null {
  const shown = l.fragments.find((f) => {
    const a = addressOf(l, f.paragraph);
    return a.paragraph === ask.first && JSON.stringify(a.target ?? null) === JSON.stringify(target ?? null) && (ask.page === undefined || f.page === ask.page);
  });
  if (!shown) return null;
  const styles: Style[] = [];
  const painted = linesOf(listOf(shown.page) ?? { ...NO_LIST }, shown, fragmentsOnPage(l, shown.page), styles, false);
  const { rect } = shown;
  const pitch = painted[0].bottom - painted[0].top;
  /** Where the lines after the first one begin: an item's under its text. */
  const next = painted[0].label && shown.textX !== undefined ? shown.textX - rect.x : 0;
  const x0 = (shown.align ? rect.x : (painted[0].places[0]?.[1] ?? rect.x)) - rect.x;
  const lines: { text: number; start: number; chars: string[]; ending: LineEnding; first: boolean }[] = [];
  const wrapped = (s: string, text: number) => {
    const chars = Array.from(s.normalize("NFC"));
    let start = 0;
    for (;;) {
      const room = rect.w - (start ? next : x0) + 0.01;
      let [k, space, x] = [start, -1, 0];
      for (; k < chars.length && chars[k] !== "\n"; k++) {
        const w = chars[k] === "\t" ? 36 : width;
        if (blank(chars[k])) space = k;
        else if (x + w > room && k > start) break;
        x += w;
      }
      const broken = chars[k] === "\n";
      const end = broken ? k + 1 : k < chars.length && space >= start ? space + 1 : k;
      const goesOn = broken || end < chars.length;
      lines.push({ text, start, chars: chars.slice(start, end), ending: broken ? "break" : goesOn ? "wrap" : "end", first: start === 0 });
      if (!goesOn) return;
      start = end;
    }
  };
  ask.texts.forEach(wrapped);
  const top = (k: number) => TYPED_TOP + pitch * k;
  let caret = { text: ask.caret.text, piece: ask.caret.text, line: 0, x: 0, at: 0 };
  const composing: number[][] = [];
  const pieces = ask.texts.map((_, text): Piece => {
    const own = lines.flatMap((line, k) => (line.text === text ? [{ ...line, k }] : []));
    return {
      frag: shown,
      story: "",
      paragraph: 0,
      rect: { x: 0, y: top(own[0].k), w: rect.w, h: pitch * own.length },
      lines: own.map(({ start, chars, ending, first, k }, line): Line => {
        const seen = ending === "break" ? chars.length - 1 : chars.length;
        const free = rect.w - (chars.join("").trimEnd().length * width);
        let x = shown.align === "center" ? free / 2 : shown.align === "right" ? free : first ? x0 : next;
        const places: Line["places"] = [[start, x]];
        // A justified line ends at the right margin: its spaces are as wide as that takes, those at its end aside.
        const shownTo = chars.join("").trimEnd().length;
        const gaps = shown.align === "justify" && ending === "wrap" ? chars.slice(0, shownTo).filter(blank).length : 0;
        const wide = gaps ? (free - (first ? x0 : next)) / gaps : 0;
        for (let i = 0; i < seen; i++) places.push([start + i + 1, (x += chars[i] === "\t" ? 36 : width + (i < shownTo && blank(chars[i]) ? wide : 0))]);
        const at = ask.caret.offset;
        if (text === ask.caret.text && at >= start && at <= start + seen) caret = { text, piece: text, line, x: places[at - start][1], at: k };
        const c = ask.composing;
        if (c?.text === text && c.start < start + seen && c.end > start) {
          const [a, b] = [Math.max(c.start, start), Math.min(c.end, start + seen)].map((n) => places[n - start][1]);
          composing.push([a, top(k), b - a, pitch]);
        }
        const label = first && painted[0].label && { ...painted[0].label, x0: painted[0].label.x0 - rect.x, x1: painted[0].label.x1 - rect.x };
        return { text: chars.slice(0, seen).join(""), start, end: start + chars.length, top: top(k), bottom: top(k) + pitch, baseline: top(k) + painted[0].baseline - painted[0].top, size: 11, ending, places, label: label || null, looks: [[start, start + chars.length, painted[0].looks[0][2]]] };
      }),
    };
  });
  const old = l.fragments.filter((f) => f.page === shown.page && f.paragraph >= shown.paragraph && f.paragraph < shown.paragraph + ask.count);
  const before = old.reduce((n, f) => n + linesOf(listOf(f.page) ?? { ...NO_LIST }, f, fragmentsOnPage(l, f.page), [...styles], false).length, 0);
  const said = linesBytes(pieces, styles);
  const head = [
    ...f32(pitch * lines.length, pitch * before),
    ...[caret.text, caret.piece, caret.line].flatMap(u32),
    ...f32(caret.x, top(caret.at), top(caret.at) + pitch, top(caret.at) + pitch * 0.72),
    ...[pieces.length, composing.length, 0, 0].flatMap(u32),
    ...pieces.flatMap((p, text) => [...u32(text), ...u32(0), ...f32(p.rect!.y, p.rect!.h, rect.w)]),
    ...composing.flatMap((c) => f32(...c)),
  ];
  return Uint8Array.from([...new TextEncoder().encode("AMBT"), 1, 0, 3, 0, ...u32(12 + head.length), ...head, ...new TextEncoder().encode("AMBP"), ...u32(said.length), ...u32(drawing.length), ...said, ...Array.from(drawing)]);
}
const NO_LIST: DisplayList = { version: 2, width: 0, height: 0, fonts: [], images: [], items: [], regions: [] };

/**
 * A spec's mock of `wordPages`, `api`: its pages come with lines. The layout goes by a name, which the mocked host takes for the version it stands for, as Rust does: a spec sees plain
 * versions, and fails where the page itself takes one for the other.
 * `listOf`: what the spec's decoder makes of these bytes, whose first is the page; `answer` are those the
 * spec answered for the page asked for, where the first means something else.
 * Typed text is answered by `typedBytes`; `ipc.typed`, called with the question, the version and that answer, may
 * wait, refuse or answer something else. A spec that says nothing of formats has a file without lists: a real one
 * always tells, and Backspace and Enter wait for it.
 */
export function linedPages<A extends object>(ipc: { layout: Mock; page: Mock; typed?: Mock }, listOf: (bytes: Uint8Array, page: number, answer: Uint8Array) => DisplayList | undefined, given: A): A {
  const told = "readDocxRunFormat" in given && vi.isMockFunction(given.readDocxRunFormat);
  const api = told ? given : { ...given, readDocxRunFormat: async () => ({ align: "left", styles: [], list: "none", listLevel: null }) };
  const layouts = new Map<string, DocxPageLayout>();
  /** The bytes a spec answered last for a page of a layout. */
  const drawn = new Map<DocxPageLayout, Uint8Array>();
  /** The drawings of its pages then: a spec may have others by the time something is typed. */
  const lists = new Map<DocxPageLayout, Map<number, DisplayList | undefined>>();
  const allOf = (l: DocxPageLayout, drawing: Uint8Array): LinkedPages => {
    const held = new Map<number, LinkedPage>();
    const list = (n: number) => listOf(Uint8Array.from([n, ...drawing.slice(1)]), n, drawing);
    return (n) => {
      if (n < 0 || n >= l.pageCount) return null;
      if (!held.has(n)) held.set(n, decodeLinkedPage(pageWithLines(l, list, n)).linked);
      return held.get(n)!;
    };
  };
  const versionOf = (a: unknown) => (typeof a === "string" ? (layouts.get(a)?.fileVersion ?? a) : a);
  const named = Object.entries(api).map(([name, f]) => [name, typeof f === "function" ? (...a: unknown[]) => (f as (...a: unknown[]) => unknown)(...a.map(versionOf)) : f]);
  return {
    ...(Object.fromEntries(named) as A),
    async fetchDocxPageLayout(project: string, path: string, markup?: boolean) {
      const l = (await ipc.layout(project, path, ...(markup ? [markup] : []))) as DocxPageLayout | null;
      if (!l) return l;
      const seen = layoutName(GENERATION, l.fileVersion);
      layouts.delete(seen);
      layouts.set(seen, structuredClone(l));
      return { ...l, generation: GENERATION, seen };
    },
    async fetchDocxTypedLines(_project: string, _path: string, version: string, ask: WordTypedAsk, _markup?: boolean, target?: DocxParaTarget) {
      const l = lastOf([...layouts.values()]);
      const drawing = l && drawn.get(l);
      const answer = l && drawing && typedBytes(l, (n) => lists.get(l)?.get(n) ?? listOf(Uint8Array.from([n, ...drawing.slice(1)]), n, drawing), ask, target, drawing);
      const own = await ipc.typed?.(ask, version, answer);
      if (!(own ?? answer)) throw { kind: "invalid", message: "typed_not_shown" };
      return own ?? answer;
    },
    async stepDocx(_project: string, _path: string, seen: string, step: WordStep) {
      const l = layouts.get(seen);
      if (!l) throw { kind: "conflict", message: "no-such-layout" };
      return answerStep(l, allOf(l, drawn.get(l) ?? new Uint8Array([0])), step);
    },
    async fetchDocxPage(project: string, path: string, page: number, seen: string, markup?: boolean, lines?: boolean) {
      const l = layouts.get(seen);
      if (!l) throw new Error(`no layout goes by ${seen}`);
      const drawing = (await ipc.page(project, path, page, l.fileVersion, ...(markup ? [markup] : []))) as Uint8Array;
      if (drawing) {
        drawn.set(l, drawing);
        lists.set(l, (lists.get(l) ?? new Map()).set(page, listOf(Uint8Array.from([page, ...drawing.slice(1)]), page, drawing)));
      }
      if (!lines) return drawing;
      return drawing && pageWithLines(l, (n) => listOf(Uint8Array.from([n, ...drawing.slice(1)]), n, drawing), page, drawing);
    },
  };
}
