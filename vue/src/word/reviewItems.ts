/**
 * The review pane's list: the layout's tracked changes grouped as Word's reviewing
 * pane shows them. Revisions next to each other of one author and one kind are one item (a
 * typed sentence spanning a new paragraph is one insertion); accept and reject send every id
 * of the item. Places are code points of the layout's paragraph text.
 */
import type { DocxRevision, DocxRevisionKind } from "./types";

export type ReviewKind = "insert" | "delete" | "moveFrom" | "moveTo" | "format" | "rowInsert" | "rowDelete" | "paragraphInsert" | "paragraphDelete";

export interface ReviewItem {
  ids: string[];
  kind: ReviewKind;
  author: string;
  date: string | null;
  color: number;
  text: string;
  /** From (paragraph, start) to (endParagraph, end); `whole` covers whole paragraphs. */
  paragraph: number;
  start: number;
  endParagraph: number;
  end: number;
  whole: boolean;
}

/** Author colours (`amba_office::docx_layout::AUTHOR_COLORS`). */
export const REVISION_COLORS = ["#b71c1c", "#1565c0", "#2e7d32", "#6a1b9a", "#e65100", "#00838f", "#ad1457", "#5d4037"];

export const revisionColor = (i: number) => REVISION_COLORS[((i % REVISION_COLORS.length) + REVISION_COLORS.length) % REVISION_COLORS.length];

const FAMILY: Record<DocxRevisionKind, ReviewKind> = {
  insert: "insert",
  paragraphInsert: "insert",
  delete: "delete",
  paragraphDelete: "delete",
  moveFrom: "moveFrom",
  moveTo: "moveTo",
  format: "format",
  paragraphFormat: "format",
  tableFormat: "format",
  rowInsert: "rowInsert",
  rowDelete: "rowDelete",
};
const MARKS = new Set<DocxRevisionKind>(["paragraphInsert", "paragraphDelete"]);
const WHOLE = new Set<DocxRevisionKind>(["paragraphFormat", "tableFormat", "rowInsert", "rowDelete"]);
const TEXT_CHARS = 80;

function short(s: string): string {
  const one = s.replace(/\s+/g, " ").trim();
  const cps = Array.from(one);
  return cps.length <= TEXT_CHARS ? one : `${cps.slice(0, TEXT_CHARS - 1).join("")}…`;
}

/** The layout's revisions as review items, in document order. */
export function reviewItems(revisions: DocxRevision[] | undefined): ReviewItem[] {
  const revs = [...(revisions ?? [])].sort((a, b) => a.paragraph - b.paragraph || a.start - b.start || a.end - b.end);
  const out: (ReviewItem & { kinds: DocxRevisionKind[]; texts: string[] })[] = [];
  for (const r of revs) {
    const family = FAMILY[r.kind];
    const g = out[out.length - 1];
    const last = g?.kinds[g.kinds.length - 1];
    const touching =
      !!g &&
      !g.whole &&
      !WHOLE.has(r.kind) &&
      ((r.paragraph === g.endParagraph && r.start <= g.end) || (r.paragraph === g.endParagraph + 1 && r.start === 0 && last !== undefined && MARKS.has(last)));
    if (g && touching && FAMILY[last!] === family && g.author === r.author) {
      g.ids.push(r.id);
      g.kinds.push(r.kind);
      if (r.text) g.texts.push(r.text);
      g.end = r.paragraph === g.endParagraph ? Math.max(g.end, r.end) : r.end;
      g.endParagraph = r.lastParagraph;
      if (r.date && (!g.date || r.date < g.date)) g.date = r.date;
      continue;
    }
    out.push({
      ids: [r.id],
      kind: family,
      author: r.author,
      date: r.date,
      color: r.color,
      text: "",
      paragraph: r.paragraph,
      start: r.start,
      endParagraph: r.lastParagraph,
      end: r.end,
      whole: WHOLE.has(r.kind),
      kinds: [r.kind],
      texts: r.text ? [r.text] : [],
    });
  }
  return out.map(({ kinds, texts, ...item }) => {
    let kind = item.kind;
    if (kinds.every((k) => k === "paragraphInsert")) kind = "paragraphInsert";
    else if (kinds.every((k) => k === "paragraphDelete")) kind = "paragraphDelete";
    return { ...item, kind, ids: [...new Set(item.ids)], text: short(texts.join(" ")) };
  });
}

type Place = [number, number];
const cmp = (a: Place, b: Place) => a[0] - b[0] || a[1] - b[1];

/** Items touching the range `from..to` (paragraph, offset); a caret inside or at an edge counts. */
export function itemsIn(items: ReviewItem[], from: Place, to: Place, textLength: (p: number) => number): ReviewItem[] {
  return items.filter((it) => {
    const a: Place = [it.paragraph, it.whole ? 0 : it.start];
    const b: Place = [it.endParagraph, it.whole ? textLength(it.endParagraph) : it.end];
    return cmp(a, to) <= 0 && cmp(from, b) <= 0;
  });
}
