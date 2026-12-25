/**
 * The lines of a paragraph that is typed in, as they are drawn over the page: those the layout answered for
 * its newest text (`typedAnswers`), or those of the page, with what was typed since put into the line where
 * it was typed. No line is broken here: letters go where the caret was, the rest of the line makes room or
 * closes up, and what a deletion leaves on other lines stays where it is until the layout answers.
 *
 * A row keeps its letters in the order of the text and in the order they stand in, from left to right; where
 * they stand follows from their widths. So whatever is typed, the letters drawn are those of the text, each
 * once.
 */
import { ref } from "vue";
import { cssFont, graphemes, rgbaToCss, type DisplayList, type Item, type LineStyle, type LaidTextLine } from "amba-office-render";
import { wordFonts } from "./port";
import type { DocxFormatChange, DocxFragmentInfo, DocxPtRect } from "./types";
import { OBJECT_CHAR, type Measure } from "./pageText";
import { changedSpan } from "./textChange";
import type { LeftToRight, TypedLines } from "./textLines";
import { cpLength } from "./typingModel";

/** Between two paragraphs in a text of several; a line break inside one is "\n". */
export const NEXT_PARAGRAPH = "\u2029";

export interface Look {
  font: string;
  size: number;
  /** RGBA. */
  color: number;
  /** Below the line's baseline, points. */
  shift: number;
  caps: boolean;
  /** Letter spacing, points. */
  spacing: number;
}

/** A coloured box of the drawing: a highlight behind the letters (`behind`), an underline, a strike. */
interface Bar {
  /** Its top, from the baseline. */
  y: number;
  h: number;
  color: number;
  behind: boolean;
}

export interface Letter {
  ch: string;
  /** Code points. */
  n: number;
  /** What is drawn for it where that is not `ch`: the number of a note or a field. */
  drawn?: string;
  w: number;
  x: number;
  look: Look;
  bars: Bar[];
  /** The right end it keeps as long as there is room: a tab's stop. */
  stop?: number;
  /** An inline picture: its top from the baseline, and its height. */
  picture?: { y: number; h: number };
}

/** Text drawn as one, from `x` on. */
export interface TypedPiece {
  text: string;
  x: number;
  y: number;
  font: string;
  color: string;
  spacing: number;
  /** Still composed: underlined. */
  comp: boolean;
  /** Drawn with pair kerning. */
  kern?: boolean;
}

export interface Row {
  /** The box it stands in: a fragment of the page, or the part of an answer between two breaks. */
  home: number;
  /** Offset of its first letter in the whole text. */
  from: number;
  letters: Letter[];
  /** The same from left to right. */
  seen: Letter[];
  /** Where its letters start; where the caret stands on an empty line. */
  left: number;
  /** The look of text typed into it when it is empty. */
  look: Look;
  top: number;
  bottom: number;
  baseline: number;
  ascent: number;
  descent: number;
  /** The text goes on in the next row. */
  wraps: boolean;
  /** The text behind it was removed, and what is left of it stands on a row below: a caret between them stands here. */
  cut?: boolean;
  /** The number or bullet before it. */
  label: TypedPiece[];
  /** The glyph runs it is drawn with; null: it was changed here, and is drawn from its letters. */
  runs: TypedPiece[] | null;
}

export interface TypedRows {
  /** Its paragraphs, with `NEXT_PARAGRAPH` between them. */
  text: string;
  rows: Row[];
}

const RTL = /[\p{Script=Hebrew}\p{Script=Arabic}\p{Script=Syriac}\p{Script=Thaana}\p{Script=Nko}]/u;
/** Letters that look different beside others. */
const JOINED = /[\p{Script=Arabic}\p{Script=Syriac}\p{Script=Nko}\p{Script=Mongolian}\p{Script=Devanagari}\p{Script=Bengali}\p{Script=Tamil}\p{Script=Telugu}\p{Script=Khmer}\p{Script=Myanmar}]/u;
const SPACE = /^\s+$/u;
const NOT_DRAWN = new Set(["\t", "\n", NEXT_PARAGRAPH, OBJECT_CHAR]);
/** The room a typed tab takes until its stop is known, points. */
const TAB = 36;

const widths = new Map<string, number>();
// A face still loading is measured with another family: those widths go once it is in.
/** Counts the faces that came: what is drawn with measured widths depends on it. */
const faces = ref(0);
wordFonts.onLoaded(() => {
  widths.clear();
  faces.value++;
});
/** How many faces have come; read in a drawing, it is made anew when one does. */
export const facesLoaded = () => faces.value;

/** The width of `text`; NaN without a canvas to measure on. */
function widthOf(measure: Measure, text: string, font: string): number {
  const key = `${measure.kerned?.(font, text) ? "kern " : ""}${font}\n${text}`;
  const known = widths.get(key);
  if (known !== undefined) return known;
  const w = measure(text, font);
  if (!Number.isFinite(w) || w < 0) return NaN;
  if (widths.size > 5000) widths.clear();
  widths.set(key, w);
  return w;
}

/** The width of a space as its font has it, which a justified line does not keep to. */
export const spaceWidth = (l: Letter, measure: Measure) => widthOf(measure, " ", l.look.font) + l.look.spacing;

const said = (l: Letter) => l.drawn ?? (NOT_DRAWN.has(l.ch) ? "" : l.look.caps ? l.ch.toUpperCase() : l.ch);

/** Puts the letters where their widths take them. */
export function lay(row: Row) {
  let x = row.left;
  for (const l of row.seen) {
    l.x = x;
    if (l.stop !== undefined) l.w = Math.max(4, l.stop - x);
    x += l.w;
  }
}

export const rightOf = (row: Row) => {
  const last = row.seen[row.seen.length - 1];
  return last ? last.x + last.w : row.left;
};

/** Letters `[a, b)` around letter `i` that stand in another order than they are read, or that one alone. */
function turnedAround(row: Row, i: number): [number, number] {
  const at = new Map(row.letters.map((l, k) => [l, k]));
  let [a, most] = [0, -1];
  for (let k = 0; k < row.seen.length; k++) {
    most = Math.max(most, at.get(row.seen[k])!);
    if (most !== k) continue;
    if (i <= k) return [a, k + 1];
    a = k + 1;
  }
  return [i, i + 1];
}

/** Whether any letter of a row is read from right to left. */
const isTurned = (row: Row) => row.letters.some((l, i) => l !== row.seen[i]);

/** The x of the place before letter `i`; `i` can be behind the last. */
function placeX(row: Row, i: number): number {
  const [before, after] = [row.letters[i - 1], row.letters[i]];
  if (!before && !after) return row.left;
  if (!isTurned(row)) return after ? after.x : before.x + before.w;
  const [a, b] = turnedAround(row, after ? i : i - 1);
  const part = row.letters.slice(a, b);
  // A caret inside such text stands on the right of the letter that reads from right to left.
  if (after && i > a) return RTL.test(after.ch) || SPACE.test(after.ch) ? after.x + after.w : after.x;
  // Both ends stand where the part is drawn.
  return after ? Math.min(...part.map((l) => l.x)) : Math.max(...part.map((l) => l.x + l.w));
}

/** The number of the letter offset `at` of the row is before. */
function letterAt(row: Row, at: number): number {
  let i = 0;
  for (let o = 0; i < row.letters.length && o < at; i++) o += row.letters[i].n;
  return i;
}

const lengthOf = (row: Row) => row.letters.reduce((n, l) => n + l.n, 0);

/** The row and the place where offset `at` of the text is drawn; `upper`: at the end of a line that wraps, not at the start of the next. */
export function placeIn(rows: Row[], at: number, upper = false): { row: number; x: number } | null {
  for (let k = 0; k < rows.length; k++) {
    const r = rows[k];
    const end = r.from + lengthOf(r);
    if (at < r.from || at > end) continue;
    if (at === end && !(upper && r.wraps) && !r.cut && k + 1 < rows.length && rows[k + 1].from === end) continue;
    return { row: k, x: placeX(r, letterAt(r, at - r.from)) };
  }
  return null;
}

// ─── From the page and from an answer ───

const fontOf = (list: DisplayList, item: Extract<Item, { kind: "glyphs" }>) => (list.fonts[item.font] ? cssFont(list.fonts[item.font], item.size) : "");

/** The drawing of a line: its glyph runs from left to right, and its boxes. */
interface Drawn {
  runs: { x: number; text: string; font: string; color: number; spacing: number; y: number }[];
  bars: (Bar & { x0: number; x1: number })[];
}

/** The items of `list` by the line they are on, between `x0` and `x1`. A page has much else. */
function drawnOn(list: DisplayList | null, lines: LaidTextLine[], left: number, right: number): Drawn[] {
  const out = lines.map((): Drawn => ({ runs: [], bars: [] }));
  if (!list || !lines.length) return out;
  // Labels and first lines may stand left of the box, and spaces and a word too long for it right of it.
  const x0 = Math.min(left, ...lines.map((l) => Math.min(l.xs[0], l.label?.x0 ?? Infinity)));
  const x1 = Math.max(right, ...lines.map((l) => l.xs[l.xs.length - 1]));
  const [top, bottom] = [lines[0].top - 2, lines[lines.length - 1].bottom + 2];
  for (const item of list.items) {
    if (item.kind === "glyphs") {
      if (item.y < top || item.y > bottom || item.x < x0 - 0.5 || item.x > x1 + 0.5) continue;
      // The nearest baseline: raised and lowered text is still on its line.
      let best = 0;
      for (let k = 1; k < lines.length; k++) if (Math.abs(lines[k].baseline - item.y) < Math.abs(lines[best].baseline - item.y)) best = k;
      out[best].runs.push({ x: item.x, y: item.y, text: item.text, font: fontOf(list, item), color: item.color, spacing: item.letterSpacing });
    } else if (item.kind === "fillRect") {
      const { x, y, w, h } = item.rect;
      if (y < top || y + h > bottom || x < x0 - 1 || x + w > x1 + 1) continue;
      const k = lines.findIndex((l) => y >= l.baseline - l.ascent * 1.4 - 1 && y + h <= l.baseline + l.descent * 1.6 + 1.5);
      if (k < 0) continue;
      const { baseline, ascent, descent } = lines[k];
      out[k].bars.push({ x0: x, x1: x + w, y: y - baseline, h, color: item.color, behind: h > (ascent + descent) * 0.5 });
    }
  }
  for (const d of out) d.runs.sort((a, b) => a.x - b.x);
  return out;
}

/** Gives letters that are drawn as something else (the number of a note, a field) what is drawn, and all of them the spacing of their run. */
function matchRuns(row: Row, runs: Drawn["runs"]) {
  const drawn = row.letters.filter((l) => !NOT_DRAWN.has(l.ch));
  runs.forEach((run, k) => {
    const end = runs[k + 1]?.x ?? Infinity;
    const own = drawn.filter((l) => l.x >= run.x - 0.1 && l.x < end - 0.1);
    if (!own.length) return;
    if (run.spacing) {
      const spaced = new Map<Look, Look>();
      for (const l of own) l.look = spaced.get(l.look) ?? (spaced.set(l.look, { ...l.look, spacing: run.spacing }), spaced.get(l.look)!);
    }
    const text = own.map(said).join("");
    if (text.trim() === run.text.trim() || !run.text.trim()) return;
    // Only where the file has another sign than the page: words of the same letters are left as they are.
    if (own.length > 1 && own.every((l) => /^[\p{L}\p{M}\s]+$/u.test(l.ch))) return;
    own.forEach((l, i) => (l.drawn = i ? "" : run.text));
  });
}

interface LineSource {
  line: LaidTextLine;
  leftToRight: LeftToRight | null;
  styles: LineStyle[];
  /** The text its offsets count. */
  text: string[];
  drawn: Drawn;
  home: number;
  from: number;
  /** An inline picture at an offset. */
  picture: (offset: number) => { y: number; h: number } | undefined;
}

const PLAIN: Look = { font: '400 11px "Carlito"', size: 11, color: 0x000000ff, shift: 0, caps: false, spacing: 0 };

function rowOf(o: LineSource): Row {
  const { line: l } = o;
  const looks = new Map<number, Look>();
  const lookOf = (style: number | undefined): Look => {
    const s = style === undefined ? undefined : o.styles[style];
    if (!s) return PLAIN;
    if (!looks.has(style!)) looks.set(style!, { font: s.font, size: s.size, color: s.color, shift: s.shift, caps: s.caps || s.small_caps, spacing: 0 });
    return looks.get(style!)!;
  };
  let run = 0;
  const lookAt = (offset: number) => {
    while (run + 1 < l.styles.length && offset >= l.styles[run].end) run++;
    return lookOf(l.styles[run]?.style);
  };
  const letters: Letter[] = [];
  const put = (a: number, b: number, x: number, w: number) => {
    const ch = o.text.slice(a, b).join("");
    const letter: Letter = { ch, n: b - a, w, x, look: lookAt(a), bars: [] };
    if (ch === "\t") letter.stop = x + w;
    if (ch === OBJECT_CHAR) letter.picture = o.picture(a);
    letters.push(letter);
  };
  const last = l.offsets.length - 1;
  for (let i = 0; i < last; i++) put(l.offsets[i], l.offsets[i + 1], l.xs[i], l.xs[i + 1] - l.xs[i]);
  // A line break has no place behind it.
  if (l.end > l.offsets[last]) put(l.offsets[last], l.end, l.xs[last], 0);
  let seen = [...letters];
  if (o.leftToRight) {
    const { edges, letters: order } = o.leftToRight;
    seen = Array.from(order, (n, k) => Object.assign(letters[n], { x: l.xs[edges[k]], w: l.xs[edges[k + 1]] - l.xs[edges[k]] }));
    seen.push(...letters.slice(last));
  }
  const labelLook = l.label && lookOf(l.label.style);
  const isLabel = (run: { x: number }) => !!l.label && run.x < l.label.x1 - 1;
  const piece = (run: Drawn["runs"][number]): TypedPiece => ({ text: run.text, x: run.x, y: run.y, font: run.font, color: rgbaToCss(run.color), spacing: run.spacing, comp: false });
  const labels = o.drawn.runs.filter(isLabel).map(piece);
  if (l.label && labelLook && !labels.length) labels.push({ text: l.label.text.trimEnd(), x: l.label.x0, y: l.baseline + labelLook.shift, font: labelLook.font, color: rgbaToCss(labelLook.color), spacing: 0, comp: false });
  const row: Row = {
    home: o.home,
    from: o.from,
    letters,
    seen,
    left: seen[0]?.x ?? l.xs[0],
    look: lookOf(l.styles[0]?.style),
    top: l.top,
    bottom: l.bottom,
    baseline: l.baseline,
    ascent: l.ascent,
    descent: l.descent,
    wraps: l.ending !== "end",
    label: labels,
    runs: null,
  };
  // A text box over the paragraph has lines of its own there; the dots of a tab start anywhere in it.
  const starts = (r: Drawn["runs"][number], m: Letter) => (m.ch === "\t" ? r.x >= m.x - 0.6 && r.x <= m.x + m.w : Math.abs(m.x - r.x) < 0.6 && Math.abs(l.baseline + m.look.shift - r.y) < 0.75);
  const own = o.drawn.runs.filter((r) => !isLabel(r) && letters.some((m) => starts(r, m)));
  matchRuns(row, own);
  if (own.length) row.runs = own.filter((r) => r.text.trim()).map(piece);
  for (const { x0, x1, ...bar } of o.drawn.bars) {
    for (const letter of letters) {
      const mid = letter.x + letter.w / 2;
      if (letter.w > 0 && mid > x0 && mid < x1) letter.bars.push(bar);
    }
  }
  return row;
}

/** The lines a page has of one of its fragments. */
export interface PagePart {
  lines: LaidTextLine[];
  leftToRight: (LeftToRight | null)[];
  styles: LineStyle[];
  list: DisplayList | null;
}

/** The lines the pages have now of paragraphs drawn one after the other: the fragments of each, in order.
 * `part` is null where a page is not read; the text there has no place then. */
export function rowsOfPage(paragraphs: { frag: DocxFragmentInfo; part: PagePart | null }[][]): TypedRows {
  const out: TypedRows = { text: "", rows: [] };
  let at = 0;
  let home = 0;
  paragraphs.forEach((parts, p) => {
    for (const { frag, part } of parts) {
      if (part?.lines.length) {
        const text: string[] = [];
        // The offsets of a line count from the paragraph's start.
        Array.from(frag.text).forEach((c, i) => (text[frag.start + i] = c));
        const drawn = drawnOn(part.list, part.lines, frag.rect.x, frag.rect.x + frag.rect.w);
        part.lines.forEach((line, i) => {
          const picture = (offset: number) => {
            const o = frag.objects?.find((q) => (q.textAt ?? q.at) === offset);
            return o && { y: o.top - line.baseline, h: o.baseline - o.top };
          };
          out.rows.push(rowOf({ line, leftToRight: part.leftToRight[i], styles: part.styles, text, drawn: drawn[i], home, from: at + line.start - frag.start, picture }));
        });
      } else {
        const { x, y } = frag.rect;
        const letters = graphemes(frag.text).map((ch): Letter => ({ ch, n: cpLength(ch), w: 0, x, look: PLAIN, bars: [] }));
        out.rows.push({ home, from: at, letters, seen: [...letters], left: x, look: PLAIN, top: y, bottom: y, baseline: y, ascent: 0, descent: 0, wraps: false, label: [], runs: [] });
      }
      home++;
      at += frag.end - frag.start;
      out.text += frag.text;
    }
    if (p < paragraphs.length - 1) at = endParagraph(out, at);
  });
  return out;
}

/** The mark between two paragraphs is the last letter of the upper one. */
function endParagraph(out: TypedRows, at: number): number {
  const row = out.rows[out.rows.length - 1];
  out.text += NEXT_PARAGRAPH;
  if (!row) return at + 1;
  const mark: Letter = { ch: NEXT_PARAGRAPH, n: 1, w: 0, x: rightOf(row), look: row.letters[row.letters.length - 1]?.look ?? row.look, bars: [] };
  row.letters.push(mark);
  row.seen.push(mark);
  row.wraps = false;
  return at + 1;
}

/** Gives the rows of `composed` the letters as they were typed, some of them of several characters. */
function asTyped(rows: Row[], composed: string, text: string, at: number) {
  const [from, to] = [graphemes(composed), graphemes(text)];
  if (from.length !== to.length) return;
  const typed = new Map<number, number>();
  let [a, b] = [0, 0];
  from.forEach((g, i) => {
    typed.set(a, b);
    a += cpLength(g);
    b += cpLength(to[i]);
  });
  typed.set(a, b);
  const all = Array.from(text);
  for (const row of rows) {
    let o = row.from - at;
    row.from = at + (typed.get(o) ?? o);
    let start = row.from - at;
    for (const l of row.letters) {
      o += l.n;
      const end = Math.max(start, typed.get(o) ?? start);
      l.ch = all.slice(start, end).join("");
      l.n = end - start;
      start = end;
    }
  }
}

/** The lines the layout answered for `texts`, in its own y; x from the left edge of the box. */
export function rowsOfAnswer(a: TypedLines, texts: string[]): TypedRows {
  const out: TypedRows = { text: "", rows: [] };
  let at = 0;
  let home = 0;
  texts.forEach((t, n) => {
    // Its offsets count the composed text.
    const composed = t.normalize("NFC");
    const text = Array.from(composed);
    const first = out.rows.length;
    for (const part of a.parts) {
      if (part.text !== n || !part.lines.length) continue;
      if (part.afterBreak) home++;
      const drawn = drawnOn(a.drawing, part.lines, 0, part.width);
      part.lines.forEach((line, i) => {
        const picture = (offset: number) => {
          const p = a.pictures.find((q) => q.text === n && q.offset === offset);
          return p && { y: p.rect.y - line.baseline, h: p.rect.h };
        };
        out.rows.push(rowOf({ line, leftToRight: part.leftToRight[i], styles: a.styles, text, drawn: drawn[i], home, from: at + line.start, picture }));
      });
    }
    if (composed !== t) asTyped(out.rows.slice(first), composed, t, at);
    at += cpLength(t);
    out.text += t;
    if (n < texts.length - 1) at = endParagraph(out, at);
  });
  return out;
}

/** The rows from paragraph `n` on. */
export function rowsFrom(all: TypedRows, n: number): TypedRows {
  if (!n) return all;
  const texts = all.text.split(NEXT_PARAGRAPH);
  const cut = texts.slice(0, n).reduce((k, t) => k + cpLength(t) + 1, 0);
  const rows = all.rows.filter((r) => r.from >= cut);
  const home = rows[0]?.home ?? 0;
  return { text: texts.slice(n).join(NEXT_PARAGRAPH), rows: rows.map((r) => ({ ...r, from: r.from - cut, home: r.home - home })) };
}

// ─── What was typed since ───

/** A format waiting at the caret, for characters of the whole text. */
export interface WaitingFormat {
  from: number;
  to: number;
  change: DocxFormatChange;
}

const rgba = (hex: string): number | undefined => (hex === "auto" ? 0x000000ff : /^[0-9a-f]{6}$/i.test(hex) ? ((parseInt(hex, 16) << 8) | 0xff) >>> 0 : undefined);

/** `font` (a CSS font) with what a format says of it. */
function fontWith(font: string, c: DocxFormatChange): string {
  const m = /^(italic |oblique )?(?:(\d+) )?([\d.]+)px (.*)$/.exec(font);
  if (!m) return font;
  const italic = c.italic ?? !!m[1];
  const weight = c.bold === undefined ? (m[2] ?? "400") : c.bold ? "700" : "400";
  return `${italic ? "italic " : ""}${weight} ${c.size ?? Number(m[3])}px ${m[4]}`;
}

type Like = Pick<Letter, "look" | "bars">;

/** The look and the boxes of text typed with a waiting format. */
function formatted({ look, bars }: Like, c: DocxFormatChange, row: Row): Like {
  const size = c.size ?? look.size;
  const next: Look = { ...look, font: fontWith(look.font, c), size, color: (c.color ? rgba(c.color) : undefined) ?? look.color };
  const own = bars.filter((b) => !((c.highlight !== undefined && b.behind) || (c.underline !== undefined && !b.behind && b.y >= 0) || (c.strike !== undefined && !b.behind && b.y < 0)));
  if (c.underline) own.push({ y: size * 0.1, h: size * 0.06, color: next.color, behind: false });
  if (c.strike) own.push({ y: -size * 0.28, h: size * 0.06, color: next.color, behind: false });
  const behind = c.highlight ? rgba(c.highlight) : undefined;
  if (behind !== undefined) own.push({ y: -row.ascent, h: row.ascent + row.descent, color: behind, behind: true });
  return { look: next, bars: own };
}

/** The look of what is typed before letter `i`: that of the letter before it, or of the first one it replaces. */
function typedLike(row: Row, i: number, replaces: boolean): Like {
  const of = (l: Letter | undefined): Like | undefined => (l && l.ch !== OBJECT_CHAR ? { look: l.look, bars: l.bars } : undefined);
  const first = replaces ? of(row.letters[i]) : undefined;
  if (first) return first;
  // After the number of a note text goes on as before it.
  let k = i - 1;
  while (k > 0 && row.letters[k].look.shift < 0 && row.letters[k].drawn !== undefined) k--;
  return of(row.letters[k]) ?? of(row.letters[i - 1]) ?? of(row.letters[i]) ?? { look: row.look, bars: [] };
}

/** The width of `ch` behind `before`, as one text: letters that belong together stand closer. */
function widthAfter(measure: Measure, before: Letter | undefined, ch: string, look: Look, mean: number): number {
  if (ch === "\t") return TAB;
  if (NOT_DRAWN.has(ch)) return 0;
  const drawn = look.caps ? ch.toUpperCase() : ch;
  const near = before && before.look === look && !SPACE.test(before.ch) ? said(before) : "";
  const [w, w0] = [widthOf(measure, near + drawn, look.font), near ? widthOf(measure, near, look.font) : 0];
  return (Number.isFinite(w) && Number.isFinite(w0) ? Math.max(0, w - w0) : mean) + look.spacing;
}

/** Letters that change beside their neighbours: the whole word at letter `i` gets the width it has as one text. */
function fitWord(row: Row, i: number, measure: Measure) {
  const joined = (l: Letter | undefined) => !!l && JOINED.test(l.ch) && l.drawn === undefined;
  let [a, b] = [i, i];
  while (joined(row.letters[a - 1])) a--;
  while (joined(row.letters[b])) b++;
  for (let k = a; k < b; ) {
    let e = k + 1;
    while (e < b && row.letters[e].look === row.letters[k].look) e++;
    const word = row.letters.slice(k, e);
    const { font, spacing } = word[0].look;
    const alone = word.map((l) => widthOf(measure, said(l), font));
    const [all, sum] = [widthOf(measure, word.map(said).join(""), font), alone.reduce((x, w) => x + w, 0)];
    if (Number.isFinite(all) && sum > 0) word.forEach((l, n) => (l.w = (alone[n] * all) / sum + spacing));
    k = e;
  }
}

/** Where new letter `l`, before letter `i`, stands among the others: beside the one it is read after, on the side its script goes on. */
function stand(row: Row, i: number, l: Letter) {
  const [before, after] = [row.letters[i - 1], row.letters[i]];
  const { seen } = row;
  const at = (m: Letter) => seen.indexOf(m);
  const put = (k: number) => void seen.splice(k, 0, l);
  if (!before && !after) return put(seen.length);
  const own = RTL.test(l.ch);
  if (!own && !isTurned(row) && !RTL.test(before?.ch ?? "")) return put(before ? at(before) + 1 : 0);
  if (before && after && turnedAround(row, i - 1)[1] > i) {
    // Inside such text; the digits of a number go on to the right.
    const digit = (c: string) => /^[\p{Nd}\p{Script=Latin}]$/u.test(c);
    return put(at(before) + (digit(l.ch) && digit(before.ch) ? 1 : 0));
  }
  if (own && before && RTL.test(before.ch)) return put(at(before));
  if (own && after && RTL.test(after.ch)) return put(at(after) + 1);
  const [a, b] = turnedAround(row, before ? i - 1 : i);
  const ats = row.letters.slice(a, b).map(at);
  put(before ? Math.max(...ats) + 1 : Math.min(...ats));
}

/** `r` to be changed: with letters of its own, `keep` of them. */
export function copyOf(r: Row, keep: (l: Letter, end: number) => boolean = () => true): Row {
  const copies = new Map<Letter, Letter>();
  let end = r.from;
  for (const l of r.letters) if (keep(l, (end += l.n))) copies.set(l, { ...l });
  return { ...r, letters: [...copies.values()], seen: r.seen.flatMap((l) => copies.get(l) ?? []), runs: null };
}

export interface Typing {
  waiting?: WaitingFormat | null;
  align?: DocxFragmentInfo["align"];
}

/** `base` with `text` in place of its own, the caret at `caret`. Rows that a change does not touch stay the same objects. */
export function typedInto(base: TypedRows, text: string, caret: number, measure: Measure, o: Typing = {}): TypedRows {
  if (text === base.text || !base.rows.length) return base;
  const { from, to, oldTo } = changedSpan(base.text, text, caret);
  const now = Array.from(text);
  // The last row that starts before the change, or right there.
  let hit = 0;
  base.rows.forEach((r, k) => r.from <= from && (hit = k));
  const row = copyOf(base.rows[hit]);
  const width = rightOf(row) - row.left;

  // Letters of several characters go whole, and what is typed may join the letters beside it.
  let [i, start] = [0, row.from];
  while (i < row.letters.length && start + row.letters[i].n <= from) start += row.letters[i++].n;
  let [k, end] = [row.letters.length, row.from + lengthOf(row)];
  const beyond = oldTo > end;
  while (k > i && end - row.letters[k - 1].n >= oldTo) end -= row.letters[--k].n;
  /** The end of the change in the new text; what a deletion leaves on later rows stays there. */
  let stop = beyond ? to : end + to - oldTo;
  const letters = (a: number, b: number) => graphemes(now.slice(a, b).join(""));
  const plain = (l: Letter | undefined) => !!l && !NOT_DRAWN.has(l.ch) && l.drawn === undefined;
  const [before, after] = [row.letters[i - 1], row.letters[k]];
  if (plain(before) && letters(start - before.n, stop)[0] !== before.ch) {
    start -= before.n;
    i--;
  }
  if (!beyond && plain(after)) {
    const more = letters(start, stop + after.n);
    if (more[more.length - 1] !== after.ch) {
      stop += after.n;
      k++;
    }
  }

  const like = typedLike(row, i, oldTo > from);
  const drawn = row.letters.filter((l) => l.w > 0 && !NOT_DRAWN.has(l.ch));
  const mean = drawn.length ? drawn.reduce((s, l) => s + l.w, 0) / drawn.length : like.look.size * 0.5;
  const gone = new Set(row.letters.splice(i, k - i));
  if (!row.letters.length) row.look = like.look;
  row.seen = row.seen.filter((l) => !gone.has(l));
  const waiting = o.waiting && formatted(like, o.waiting.change, row);
  let at = start;
  for (const ch of letters(start, stop)) {
    const { look, bars } = waiting && at >= o.waiting!.from && at < o.waiting!.to ? waiting : like;
    const n = cpLength(ch);
    const l: Letter = { ch, n, w: widthAfter(measure, row.letters[i - 1], ch, look, mean), x: 0, look, bars };
    stand(row, i, l);
    row.letters.splice(i++, 0, l);
    at += n;
  }
  fitWord(row, i, measure);
  lay(row);
  const wider = rightOf(row) - row.left - width;
  if (wider && (o.align === "center" || o.align === "right")) {
    row.left -= o.align === "center" ? wider / 2 : wider;
    lay(row);
  }

  if (beyond) row.cut = true;
  const rows = [...base.rows.slice(0, hit), row];
  const shift = to - oldTo;
  for (const r of base.rows.slice(hit + 1)) {
    if (r.from >= oldTo) {
      rows.push(shift ? { ...r, from: r.from + shift } : r);
      continue;
    }
    const rest = copyOf(r, (_, e) => e > oldTo);
    const [first] = rest.letters;
    if (!first) continue;
    // Of a letter of several characters some may be left.
    const over = r.from + lengthOf(r) - lengthOf(rest) - oldTo;
    if (over < 0) Object.assign(first, { ch: Array.from(first.ch).slice(-over).join(""), n: first.n + over });
    rows.push({ ...rest, left: Math.min(...rest.seen.map((l) => l.x)), from: r.from + lengthOf(r) - lengthOf(rest) + shift, label: [] });
  }
  return { text, rows };
}

// ─── What is drawn ───

/** The text of a row; `comp`: the characters of the whole text still composed. */
export function piecesOf(row: Row, comp: [number, number] | null, measure: Measure): TypedPiece[] {
  const own = comp && comp[1] > row.from && comp[0] < row.from + lengthOf(row) ? comp : null;
  if (row.runs && !own) return row.runs;
  const out: TypedPiece[] = [];
  let at = row.from;
  /** The letter before, and which way its text goes on: 1 to the right, -1 to the left, 0: one letter so far. */
  let last: { l: Letter; to: -1 | 0 | 1; piece: TypedPiece } | null = null;
  for (const l of row.letters) {
    const composed = !!own && at >= own[0] && at < own[1];
    at += l.n;
    const text = said(l);
    if (!text) {
      if (l.drawn === undefined) last = null;
      continue;
    }
    const to: -1 | 0 | 1 = !last ? 0 : Math.abs(last.l.x + last.l.w - l.x) < 0.02 ? 1 : Math.abs(l.x + l.w - last.l.x) < 0.02 ? -1 : 0;
    if (last && to && (last.to === 0 || last.to === to) && last.l.look === l.look && last.piece.comp === composed) {
      last.piece.text += text;
      last.piece.x = Math.min(last.piece.x, l.x);
      last = { l, to, piece: last.piece };
    } else {
      const piece: TypedPiece = { text, x: l.x, y: row.baseline + l.look.shift, font: l.look.font, color: rgbaToCss(l.look.color), spacing: l.look.spacing, comp: composed };
      out.push(piece);
      last = { l, to: 0, piece };
    }
    // Spaces of a justified line are wider than the font has them: the next word starts at its place.
    if (SPACE.test(l.ch) && Math.abs(widthOf(measure, l.ch, l.look.font) + l.look.spacing - l.w) > 0.05) last = null;
  }
  return out;
}

export interface TypedBar {
  rect: DocxPtRect;
  color: string;
  behind: boolean;
}

/** The boxes behind and over the text of a row. */
export function barsOf(row: Row): TypedBar[] {
  const out: { bar: Bar; is: TypedBar }[] = [];
  for (const l of row.seen) {
    for (const bar of l.bars) {
      const same = out.find(({ bar: b, is }) => (b === bar || (b.y === bar.y && b.h === bar.h && b.color === bar.color)) && Math.abs(is.rect.x + is.rect.w - l.x) < 0.02);
      if (same) same.is.rect.w += l.w;
      else out.push({ bar, is: { rect: { x: l.x, y: row.baseline + bar.y, w: l.w, h: bar.h }, color: rgbaToCss(bar.color), behind: bar.behind } });
    }
  }
  return out.map(({ is }) => is);
}

/** The inline pictures of a row, by their offset in the whole text. */
export function picturesOf(row: Row): { at: number; rect: DocxPtRect }[] {
  let at = row.from;
  return row.letters.flatMap((l) => {
    const here = at;
    at += l.n;
    return l.picture ? [{ at: here, rect: { x: l.x, y: row.baseline + l.picture.y, w: l.w, h: l.picture.h } }] : [];
  });
}

const sameLook = (a: Look, b: Look) => a === b || (a.font === b.font && a.color === b.color && a.shift === b.shift);

/** Whether two rows look the same where they are. */
export function sameRow(a: Row, b: Row): boolean {
  const near = (x: number, y: number) => Math.abs(x - y) < 0.25;
  if (a.letters.length !== b.letters.length || Math.abs(a.baseline - b.baseline) > 0.1 || !near(a.left, b.left) || !near(rightOf(a), rightOf(b))) return false;
  if (a.label.map((l) => l.text).join() !== b.label.map((l) => l.text).join()) return false;
  return a.letters.every((l, i) => {
    const m = b.letters[i];
    return l.ch === m.ch && near(l.x, m.x) && sameLook(l.look, m.look) && l.bars.length === m.bars.length;
  });
}

/** `row` moved. */
export function movedRow(row: Row, dx: number, dy: number): Row {
  if (!dx && !dy) return row;
  const copy = copyOf(row);
  for (const l of copy.letters) {
    l.x += dx;
    if (l.stop !== undefined) l.stop += dx;
  }
  const piece = (p: TypedPiece): TypedPiece => ({ ...p, x: p.x + dx, y: p.y + dy });
  return { ...copy, left: row.left + dx, top: row.top + dy, bottom: row.bottom + dy, baseline: row.baseline + dy, label: row.label.map(piece), runs: row.runs?.map(piece) ?? null };
}

/** The offsets of the places of a row in the whole text, their x, its letters, and those from left to right where that is another order. */
export function placesOf(row: Row): { at: number[]; xs: number[]; chars: { ch: string; x0: number; x1: number }[]; seen: number[] | null } {
  const at = [row.from];
  for (const l of row.letters) at.push(at[at.length - 1] + l.n);
  const index = isTurned(row) ? new Map(row.letters.map((l, i) => [l, i])) : null;
  const xs = at.map((_, i) => (index || i === row.letters.length ? placeX(row, i) : row.letters[i].x));
  return { at, xs, chars: row.letters.map((l) => ({ ch: l.ch, x0: l.x, x1: l.x + l.w })), seen: index && row.seen.map((l) => index.get(l)!) };
}
