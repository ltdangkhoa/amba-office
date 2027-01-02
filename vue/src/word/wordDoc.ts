/**
 * Document-level text of the Word page view, from the layout's paragraph
 * fragments: paragraph texts, find hits with their page, and "go to a place" targets
 * (`#h=…`, `#"…"`, `#p3`, `#para=12`) resolved to a page, a y and the boxes to highlight.
 *
 * Fragment offsets count Unicode scalar values; JavaScript strings count UTF-16 units, so
 * offsets are converted at the boundary ({@link cpIndex}).
 */
import type { WordTarget } from "./port";
import type { DocxFragmentInfo, DocxPageLayout, DocxPtRect } from "./types";
import { containsText, findAllText, findQuote, sameText, type FindOptions } from "../text/quote";

export interface ParagraphText {
  paragraph: number;
  text: string;
  /** Fragments in placement order. */
  frags: DocxFragmentInfo[];
}

/** Code-point index of the UTF-16 offset `utf16` in `text`. */
export function cpIndex(text: string, utf16: number): number {
  let n = 0;
  for (let i = 0; i < utf16 && i < text.length; i++) {
    const c = text.charCodeAt(i);
    if (c < 0xdc00 || c > 0xdfff) n++;
  }
  return n;
}

const paraCache = new WeakMap<DocxPageLayout, Map<number, ParagraphText>>();
const pageFrags = new WeakMap<DocxPageLayout, Map<number, DocxFragmentInfo[]>>();

/** The fragments laid out on `page` (grouped once per layout: asked for on every render). */
export function fragmentsOnPage(layout: DocxPageLayout, page: number): DocxFragmentInfo[] {
  let byPage = pageFrags.get(layout);
  if (!byPage) {
    byPage = new Map();
    for (const f of layout.fragments) {
      const list = byPage.get(f.page);
      if (list) list.push(f);
      else byPage.set(f.page, [f]);
    }
    pageFrags.set(layout, byPage);
  }
  return byPage.get(page) ?? [];
}

/** Every body paragraph's text, rebuilt from its fragments (a repeated header row counts once). */
export function paragraphTexts(layout: DocxPageLayout): Map<number, ParagraphText> {
  const hit = paraCache.get(layout);
  if (hit) return hit;
  const out = new Map<number, ParagraphText>();
  for (const f of layout.fragments) {
    let p = out.get(f.paragraph);
    if (!p) {
      p = { paragraph: f.paragraph, text: "", frags: [] };
      out.set(f.paragraph, p);
    }
    p.frags.push(f);
  }
  for (const p of out.values()) {
    const chars: string[] = [];
    for (const f of [...p.frags].sort((a, b) => a.start - b.start)) {
      const piece = Array.from(f.text);
      for (let i = 0; i < piece.length; i++) {
        if (f.start + i >= chars.length) chars[f.start + i] = piece[i];
      }
    }
    p.text = Array.from(chars, (c) => c ?? " ").join("");
  }
  paraCache.set(layout, out);
  return out;
}

const breakCache = new WeakMap<DocxPageLayout, Map<number, number[]>>();

/** The page and column breaks of each paragraph, code points of its text. */
export function paragraphBreaks(layout: DocxPageLayout): Map<number, number[]> {
  const hit = breakCache.get(layout);
  if (hit) return hit;
  const out = new Map<number, number[]>();
  for (const [p, at] of layout.breaks ?? []) out.set(p, [...(out.get(p) ?? []), at]);
  breakCache.set(layout, out);
  return out;
}

/** The fragment of `p` that holds character `cp` (the last one for the end of the text). */
export function fragmentAt(p: ParagraphText, cp: number): DocxFragmentInfo | null {
  return p.frags.find((f) => cp >= f.start && cp < f.end) ?? p.frags.find((f) => cp === f.end) ?? p.frags[0] ?? null;
}

export interface DocHit {
  paragraph: number;
  /** Code points of the paragraph's text. */
  start: number;
  end: number;
  page: number;
  y: number;
}

/** Every occurrence of `query` (whitespace runs folded, case too unless `matchCase`), in page and reading order. */
export function findInDocument(layout: DocxPageLayout, query: string, opts: FindOptions = {}): DocHit[] {
  const order = new Map(layout.fragments.map((f, i) => [f, i]));
  const hits: Array<DocHit & { k: number }> = [];
  for (const p of paragraphTexts(layout).values()) {
    // Counted on from match to match: from the start of the text each time, a long one takes minutes.
    let at = 0;
    let cp = 0;
    const count = (to: number) => {
      cp += cpIndex(p.text.slice(at, to), to - at);
      at = to;
      return cp;
    };
    let f: DocxFragmentInfo | null = null;
    for (const [from, to] of findAllText(p.text, query, opts)) {
      const start = count(from);
      const end = count(to);
      if (!f || start < f.start || start >= f.end) f = fragmentAt(p, start);
      if (f) hits.push({ paragraph: p.paragraph, start, end, page: f.page, y: f.rect.y, k: order.get(f) ?? 0 });
    }
  }
  hits.sort((a, b) => a.page - b.page || a.k - b.k || a.start - b.start);
  return hits.map(({ k: _k, ...h }) => h);
}

/** Where a target is: the page and y to scroll to, the boxes to highlight per page. */
export interface WordPlace {
  page: number;
  y: number;
  marks: Array<{ page: number; rect: DocxPtRect }>;
  /** A text to find on `page` once it is painted, for an exact highlight. */
  quote?: string;
  /** Outline the whole page (a page reference). */
  wholePage?: boolean;
  /** The page exists but its quote was not found on it. */
  missing?: boolean;
}

function placeOfParagraph(p: ParagraphText, quote?: string): WordPlace {
  const first = p.frags[0];
  return { page: first.page, y: first.rect.y, marks: p.frags.map((f) => ({ page: f.page, rect: f.rect })), quote };
}

/** The document's text, paragraphs in order joined by a space, with each paragraph's offset. */
function documentText(layout: DocxPageLayout): { text: string; parts: Array<{ p: ParagraphText; at: number }> } {
  const paras = [...paragraphTexts(layout).values()].sort((a, b) => a.paragraph - b.paragraph);
  let text = "";
  const parts: Array<{ p: ParagraphText; at: number }> = [];
  for (const p of paras) {
    if (text) text += " ";
    parts.push({ p, at: text.length });
    text += p.text;
  }
  return { text, parts };
}

/**
 * Resolves a target against the layout: a place, `null` when it is not in the document, or
 * `"unsupported"` for targets a Word file has no notion of (cells, slides, lines).
 */
export function resolveWordTarget(layout: DocxPageLayout, target: WordTarget): WordPlace | null | "unsupported" {
  const paras = paragraphTexts(layout);
  switch (target.kind) {
    case "heading": {
      const hs = layout.headings;
      const full = (h: (typeof hs)[number]) => (h.label ? `${h.label} ${h.text}` : h.text);
      const h =
        hs.find((h) => sameText(h.text, target.heading) || sameText(full(h), target.heading)) ??
        hs.find((h) => containsText(full(h), target.heading)) ??
        null;
      if (h) {
        const p = paras.get(h.paragraph);
        const marks = p ? p.frags.filter((f) => f.page === h.page).map((f) => ({ page: f.page, rect: f.rect })) : [];
        return { page: h.page, y: h.y, marks, quote: h.text };
      }
      // A heading Word does not mark as one: a paragraph with exactly that text.
      const p = [...paras.values()].find((p) => sameText(p.text, target.heading));
      return p ? placeOfParagraph(p, p.text) : null;
    }
    case "paragraph": {
      const p = paras.get(target.paragraph - 1);
      return p ? placeOfParagraph(p) : null;
    }
    case "comment": {
      // The paragraph a comment's range starts in.
      const at = layout.comments?.find((c) => c.id === target.comment)?.start;
      const p = at ? paras.get(at[0]) : undefined;
      return p ? placeOfParagraph(p) : null;
    }
    case "quote": {
      const doc = documentText(layout);
      const m = findQuote(doc.text, target.quote);
      if (!m) return null;
      const covered = doc.parts.filter(({ p, at }) => at < m.end && at + p.text.length > m.start);
      if (!covered.length) return null;
      const first = covered[0];
      const startCp = cpIndex(first.p.text, Math.max(0, m.start - first.at));
      const f = fragmentAt(first.p, startCp) ?? first.p.frags[0];
      const marks = covered.flatMap(({ p, at }) => {
        const s = cpIndex(p.text, Math.max(0, m.start - at));
        const e = cpIndex(p.text, Math.min(p.text.length, m.end - at));
        return p.frags.filter((fr) => fr.end > s && fr.start < Math.max(e, s + 1)).map((fr) => ({ page: fr.page, rect: fr.rect }));
      });
      return { page: f.page, y: f.rect.y, marks, quote: target.quote };
    }
    case "page": {
      const page = target.page - 1;
      if (page < 0 || page >= layout.pageCount) return null;
      if (!target.quote) return { page, y: 0, marks: [], wholePage: true };
      const onPage = layout.fragments.filter((f) => f.page === page);
      const text = onPage.map((f) => f.text).join(" ");
      const m = findQuote(text, target.quote);
      if (!m) return { page, y: 0, marks: [], wholePage: true, missing: true };
      let at = 0;
      const marks: WordPlace["marks"] = [];
      let y = 0;
      for (const f of onPage) {
        const end = at + f.text.length;
        if (at < m.end && end > m.start) {
          if (!marks.length) y = f.rect.y;
          marks.push({ page, rect: f.rect });
        }
        at = end + 1;
      }
      return { page, y, marks, quote: target.quote };
    }
    default:
      return "unsupported";
  }
}
