/**
 * Test kit of the slide view: a synthetic drawn deck the way a host serves
 * it (layout JSON with text lines, the lines and links a caret follows, one display list per slide;
 * slide bytes are `[slide]` and the decoder is replaced by a lookup in the specs).
 */
import type { DisplayList } from "amba-office-render";
import type { PptxSlideLayout, SlidePtRect, SlideShapeInfo, SlideTextInfo } from "./types";
import { pageBytes, type LineSpec, type PieceSpec } from "../text/lines.testkit";
import { classOf } from "../text/words";
import { MARK } from "../text/lines";

export const SLIDE_W = 960;
export const SLIDE_H = 540;
/** Points per character of the synthetic font. */
export const CHAR_W = 10;

export interface FakeSlide {
  title: string;
  /** Body paragraphs, one line each. */
  body?: string[];
  notes?: string;
  hidden?: boolean;
  unreadable?: boolean;
  /** A picture shape (id 90, at x 600–900, y 200–400) with no text. */
  picture?: boolean;
  /** A chart shape (id 91, at x 60–360, y 300–500) with no text. */
  chart?: boolean;
  /** The chart lies over the picture (x 620–880, y 220–380) instead of beside it. */
  overlap?: boolean;
}

function line(slide: number, paragraph: number, text: string, x: number, y: number): SlideTextInfo {
  const chars = Array.from(text);
  return {
    slide,
    shape: String(paragraph + 2),
    paragraph,
    shapePara: 0,
    start: 0,
    text,
    rect: { x, y, w: chars.length * CHAR_W, h: 30 },
    carets: chars.map((_, i): [number, number] => [i, x + i * CHAR_W]).concat([[chars.length, x + chars.length * CHAR_W]]),
  };
}

function chartShape(overlap = false): SlideShapeInfo {
  const rect = overlap ? { x: 620, y: 220, w: 260, h: 160 } : { x: 60, y: 300, w: 300, h: 200 };
  return { id: "91", name: "Chart 10", kind: "shape", element: "chart", rect, frame: { ...rect }, rot: 0 };
}

/** The marks of a paragraph's places, as the layout has them. */
function marksOf(chars: string[], from: number, to: number): [number, number][] {
  const kind = (i: number) => (i < 0 || i >= chars.length ? null : classOf((k) => chars[k], i));
  return Array.from({ length: to - from + 1 }, (_, k): [number, number] => {
    const [a, b] = [kind(from + k - 1), kind(from + k)];
    const space = a === "word" && b === "space" && from + k + 1 < chars.length;
    return [k, (a === "word" && b !== "word" ? MARK.wordRight : 0) | (b === "word" && a !== "word" ? MARK.wordLeft : 0) | (a !== b || a === "other" ? MARK.edge : 0) | (space ? MARK.space : 0)];
  });
}

/** The lines and links of slide `slide`, from its texts and their `carets`; a line without any is turned text. */
function linesOf(layout: PptxSlideLayout, slide: number, cells: (t: SlideTextInfo) => SlidePtRect | undefined): string {
  const paragraphs = new Map<number, SlideTextInfo[]>();
  for (const t of layout.texts) if (t.slide === slide && t.carets.length) paragraphs.set(t.paragraph, [...(paragraphs.get(t.paragraph) ?? []), t]);
  if (!paragraphs.size) return "";
  const bodies: string[] = [];
  const pieces = [...paragraphs].map(([paragraph, own]): PieceSpec => {
    const body = `${own[0].editShape ?? own[0].shape} ${own[0].cell ?? ""}`;
    if (!bodies.includes(body)) bodies.push(body);
    const chars: string[] = [];
    for (const t of own) {
      while (chars.length < t.start) chars.push("\n");
      chars.push(...Array.from(t.text));
    }
    const lines = own.map((t, i): LineSpec => {
      const end = t.start + Array.from(t.text).length;
      const [last, broken] = [i === own.length - 1, own[i + 1]?.start > end];
      return { start: t.start, text: t.text + (broken ? "\n" : ""), x: t.rect.x, top: t.rect.y, height: t.rect.h, ending: last ? "end" : broken ? "break" : "wrap", places: t.carets, marks: marksOf(chars, t.start, end) };
    });
    const [x, y] = [Math.min(...own.map((t) => t.rect.x)), own[0].rect.y];
    const [right, bottom] = [Math.max(...own.map((t) => t.rect.x + t.rect.w)), Math.max(...own.map((t) => t.rect.y + t.rect.h))];
    return { paragraph, kind: 3, id: bodies.indexOf(body), rect: { x, y, w: right - x, h: bottom - y }, cell: cells(own[0]), lines };
  });
  return btoa(String.fromCharCode(...pageBytes({ generation: 0, fileVersion: "" }, pieces)));
}

/** `layout` with the lines and links its texts have at the time they are asked for. */
export function withLines(layout: PptxSlideLayout, cells: (t: SlideTextInfo) => SlidePtRect | undefined = () => undefined): PptxSlideLayout {
  for (const t of layout.texts) if (!t.carets.length) t.cellBox = cells(t);
  return Object.defineProperty(layout, "lines", { configurable: true, enumerable: true, get: () => layout.slides.map((_, i) => linesOf(layout, i, cells)) });
}

export function fakeDeck(slides: FakeSlide[], fileVersion = "1:100"): { layout: PptxSlideLayout; lists: DisplayList[] } {
  const texts: SlideTextInfo[] = [];
  const lists = slides.map((s, i): DisplayList => {
    const lines = [line(i, 0, s.title, 60, 40), ...(s.body ?? []).map((b, k) => line(i, k + 1, b, 80, 140 + 40 * k))];
    texts.push(...lines);
    return {
      version: 2,
      width: SLIDE_W,
      height: SLIDE_H,
      fonts: [{ family: "Carlito", weight: 400, italic: false, syntheticBold: false, syntheticItalic: false, face: 2, wght: null }],
      images: [],
      items: [
        { kind: "fillRect", rect: { x: 0, y: 0, w: SLIDE_W, h: SLIDE_H }, color: 0xffffffff },
        ...lines.map((l) => ({
          kind: "glyphs" as const,
          font: 0,
          size: 24,
          color: 0x000000ff,
          x: l.rect.x,
          y: l.rect.y + 24,
          letterSpacing: 0,
          text: l.text,
          glyphs: Array.from(l.text).map((_, k) => ({ id: k + 1, x: k * CHAR_W, y: 0 })),
        })),
      ],
      regions: [],
    };
  });
  return {
    layout: withLines({
      fileVersion,
      width: SLIDE_W,
      height: SLIDE_H,
      slideCount: slides.length,
      slides: slides.map((s, i) => ({
        title: s.title,
        notes: s.notes ?? "",
        hidden: !!s.hidden,
        unreadable: s.unreadable,
        // The title is shape 2 ("Title 1"), each body paragraph its own text box (3, 4, …).
        shapes: texts
          .filter((t) => t.slide === i)
          .map((t): SlideShapeInfo => ({
            id: t.shape,
            kind: "shape",
            element: t.paragraph === 0 ? "title" : "text",
            name: t.paragraph === 0 ? "Title 1" : `Text ${t.paragraph}`,
            rect: { x: t.rect.x - 10, y: t.rect.y - 5, w: 500, h: t.rect.h + 10 },
            frame: { x: t.rect.x - 10, y: t.rect.y - 5, w: 500, h: t.rect.h + 10 },
            rot: 0,
          }))
          .concat(s.picture ? [{ id: "90", name: "Picture 9", kind: "picture", element: "picture", rect: { x: 600, y: 200, w: 300, h: 200 }, frame: { x: 600, y: 200, w: 300, h: 200 }, rot: 0 }] : [])
          .concat(s.chart ? [chartShape(s.overlap)] : []),
      })),
      texts,
      truncated: false,
    }),
    lists,
  };
}

/** A results deck of `n` slides with notes on the first. */
export function fakeReport(n = 4): FakeSlide[] {
  return Array.from({ length: n }, (_, i) => ({
    title: i === 0 ? "Kết quả kinh doanh quý III" : `Phần ${i + 1}`,
    body: i === 0 ? ["Doanh thu tăng 18%", "Biên lợi nhuận 14%"] : [`Doanh thu miền ${i}`],
    notes: i === 0 ? "Nhấn mạnh biên lợi nhuận" : "",
    hidden: i === n - 1,
  }));
}
