/**
 * Test kit of the Word page view: a synthetic laid-out document the way the Rust
 * commands serve it (layout JSON, one display list per page; bytes are `[page]` and the
 * decoder is replaced by a lookup), and a canvas context that records what is drawn.
 */
import type { DisplayList, Item } from "amba-office-render";
import type { DocxFragmentInfo, DocxHeadingInfo, DocxPageLayout } from "./types";

export const PAGE_W = 612;
export const PAGE_H = 792;
/** Points per character of the synthetic font. */
export const CHAR_W = 6;
const LEFT = 72;
const LINE = 18;

export interface FakeParagraph {
  text: string;
  /** Heading level, if any. */
  heading?: number;
  /** Starts a new page. */
  pageBreak?: boolean;
}

/** Lays paragraphs out one line each, 30 lines a page; returns the layout and the lists. */
export function fakeDocument(paras: FakeParagraph[], fileVersion = "1:100"): { layout: DocxPageLayout; lists: DisplayList[] } {
  const pages: Item[][] = [[]];
  const regions: DisplayList["regions"][] = [[]];
  const fragments: DocxFragmentInfo[] = [];
  const headings: DocxHeadingInfo[] = [];
  let y = 72;
  paras.forEach((p, i) => {
    if (p.pageBreak || y + LINE > PAGE_H - 72) {
      pages.push([]);
      regions.push([]);
      y = 72;
    }
    const page = pages.length - 1;
    const chars = Array.from(p.text);
    const baseline = y + 13;
    pages[page].push({
      kind: "glyphs",
      font: 0,
      size: 11,
      color: 0x000000ff,
      x: LEFT,
      y: baseline,
      letterSpacing: 0,
      text: p.text,
      glyphs: chars.map((_, k) => ({ id: k + 1, x: k * CHAR_W, y: 0 })),
    });
    const rect = { x: LEFT, y, w: PAGE_W - 2 * LEFT, h: LINE };
    regions[page].push({ rect, location: { kind: "textSpan", paragraph: i, start: 0, end: chars.length } });
    fragments.push({ paragraph: i, page, rect, start: 0, end: chars.length, text: p.text });
    if (p.heading) headings.push({ paragraph: i, level: p.heading, label: null, text: p.text, page, y });
    y += LINE;
  });
  const lists = pages.map(
    (items, i): DisplayList => ({
      version: 2,
      width: PAGE_W,
      height: PAGE_H,
      fonts: [{ family: "Carlito", weight: 400, italic: false, syntheticBold: false, syntheticItalic: false, face: 2, wght: null }],
      images: [],
      items,
      regions: regions[i],
    }),
  );
  const layout: DocxPageLayout = {
    fileVersion,
    pageCount: lists.length,
    pages: lists.map((_, i) => ({ width: PAGE_W, height: PAGE_H, label: String(i + 1) })),
    headings,
    fragments,
    paragraphCount: paras.length,
    truncated: false,
  };
  return { layout, lists };
}

/** A paragraph placed by hand on page 0: its box's left, top and width, its lines (joined by a
 * space, the wrap space not drawn), and the table cell it is in. */
export interface PlacedParagraph {
  x: number;
  y: number;
  w: number;
  lines: string[];
  cell?: { x: number; y: number; w: number; h: number };
}

/** One page of hand-placed paragraphs (table cells, text columns) plus stroked lines (borders). */
export function fakePlaced(paras: PlacedParagraph[], borders: Array<[number, number, number, number]> = [], fileVersion = "1:100"): { layout: DocxPageLayout; lists: DisplayList[] } {
  const items: Item[] = [];
  const regions: DisplayList["regions"] = [];
  const fragments: DocxFragmentInfo[] = [];
  paras.forEach((p, i) => {
    const text = p.lines.join(" ");
    p.lines.forEach((line, k) => {
      const chars = Array.from(line);
      if (!chars.length) return;
      items.push({ kind: "glyphs", font: 0, size: 11, color: 0x000000ff, x: p.x, y: p.y + 13 + LINE * k, letterSpacing: 0, text: line, glyphs: chars.map((_, n) => ({ id: n + 1, x: n * CHAR_W, y: 0 })) });
    });
    const rect = { x: p.x, y: p.y, w: p.w, h: LINE * Math.max(1, p.lines.length) };
    const end = Array.from(text).length;
    regions.push({ rect, location: { kind: "textSpan", paragraph: i, start: 0, end } });
    fragments.push({ paragraph: i, page: 0, rect, start: 0, end, text, ...(p.cell ? { cell: p.cell } : {}) });
  });
  for (const [x0, y0, x1, y1] of borders) {
    items.push({ kind: "strokePath", path: [{ op: "moveTo", x: x0, y: y0 }, { op: "lineTo", x: x1, y: y1 }], stroke: { width: 1, cap: "butt", join: "miter", miterLimit: 10, dash: [], dashOffset: 0 }, color: 0x000000ff });
  }
  const list: DisplayList = {
    version: 2,
    width: PAGE_W,
    height: PAGE_H,
    fonts: [{ family: "Carlito", weight: 400, italic: false, syntheticBold: false, syntheticItalic: false, face: 2, wght: null }],
    images: [],
    items,
    regions,
  };
  const layout: DocxPageLayout = { fileVersion, pageCount: 1, pages: [{ width: PAGE_W, height: PAGE_H, label: "1" }], headings: [], fragments, paragraphCount: paras.length, truncated: false };
  return { layout, lists: [list] };
}

/** Left edge of a list's labels and of its items' text in {@link fakeList}, points. */
export const [LABEL_X, TEXT_X] = [72, 108];

/** One page of list items, 18 pt a line: each with its label ("": a paragraph in no list) and its text ("": an empty item). */
export function fakeList(items: Array<[label: string, text: string]>, fileVersion = "1:100"): { layout: DocxPageLayout; lists: DisplayList[] } {
  const doc = fakePlaced(items.map(([label, text], i) => ({ x: label ? TEXT_X : LABEL_X, y: 72 + LINE * i, w: 300, lines: text ? [text] : [] })), [], fileVersion);
  items.forEach(([label], i) => {
    if (!label) return;
    const glyphs = Array.from(label).map((_, n) => ({ id: n + 1, x: n * CHAR_W, y: 0 }));
    doc.lists[0].items.push({ kind: "glyphs", font: 0, size: 11, color: 0xff, x: LABEL_X, y: 85 + LINE * i, letterSpacing: 0, text: label, glyphs });
    Object.assign(doc.layout.fragments[i], { rect: { x: LABEL_X, y: 72 + LINE * i, w: 336, h: LINE }, textX: TEXT_X });
  });
  return doc;
}

/** `n` pages of body text, a heading at the top of each page, `per` paragraphs a page. */
export function fakeReport(n = 12, per = 3, word = "doanh thu"): FakeParagraph[] {
  const out: FakeParagraph[] = [];
  for (let p = 0; p < n; p++) {
    out.push({ text: p === n - 1 ? "Kết luận" : `Phần ${p + 1}`, heading: 1, pageBreak: p > 0 });
    for (let k = 0; k < per; k++) out.push({ text: `Trang ${p + 1} đoạn ${k + 1}: ${word} tăng.` });
  }
  return out;
}

/** A 2D context that accepts every call and records them. */
export function fakeContext() {
  const calls: Array<{ op: string; args: unknown[] }> = [];
  const state: Record<string | symbol, unknown> = { canvas: { width: 0, height: 0 } };
  const ctx = new Proxy(state, {
    get(t, k) {
      if (k in t) return t[k];
      if (k === "measureText") return (s: string) => ({ width: Array.from(s).length * CHAR_W });
      return (...args: unknown[]) => calls.push({ op: String(k), args });
    },
    set(t, k, v) {
      t[k] = v;
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, calls };
}
