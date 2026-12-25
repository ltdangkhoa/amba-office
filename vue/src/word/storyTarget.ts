/**
 * Header, footer, text-box and note paragraphs in the Word page view (footnotes
 * and endnotes too). The layout
 * lists them as `stories` and gives their fragments paragraph ids from `storyBase` on, so the
 * caret, typing and the format bar treat them like body paragraphs; only the commands need the
 * address the file names them by: the part or the text box, and the paragraph's index inside it
 * (`addressOf`, `rangeAddress`). A command for the body never sees such an id.
 */
import type { DocxFragmentInfo, DocxPageLayout, DocxParaTarget, DocxRange, DocxStoryInfo } from "./types";

/** The story paragraph `paragraph` is, null for a body paragraph. */
export function storyAt(l: DocxPageLayout | null | undefined, paragraph: number): DocxStoryInfo | null {
  if (!l?.stories || l.storyBase === undefined || paragraph < l.storyBase) return null;
  return l.stories[paragraph - l.storyBase] ?? null;
}

/** Whether the paragraph is one of a header or a footer. */
export function isHeaderFooter(s: DocxStoryInfo | null): boolean {
  return s?.kind === "header" || s?.kind === "footer";
}

/** Whether the paragraph is one of a footnote or an endnote (edited where the page draws it, no mode). */
export function isNote(s: DocxStoryInfo | null): boolean {
  return s?.kind === "footnote" || s?.kind === "endnote";
}

/** The part, text box or note a paragraph belongs to ("" for the body): two paragraphs join only inside one. */
export function storyKey(l: DocxPageLayout | null | undefined, paragraph: number): string {
  const s = storyAt(l, paragraph);
  if (!s) return "";
  if (isNote(s)) return `note:${s.part}:${s.note}`;
  return s.kind === "textBox" ? `box:${s.host}:${s.ordinal}` : `part:${s.part}`;
}

/** The text a paragraph is of, for the caret and a selection: all footnotes are one, and all endnotes. An edit stays in one note (`storyKey`). */
export function textKey(l: DocxPageLayout | null | undefined, paragraph: number): string {
  const s = storyAt(l, paragraph);
  return s && isNote(s) ? s.kind : storyKey(l, paragraph);
}

/** How the commands name a paragraph: its index in the body, or in the story `target`. */
export interface ParaAddress {
  paragraph: number;
  target?: DocxParaTarget;
}

/** The command address of a paragraph: its index and, for a story paragraph, the target. */
export function addressOf(l: DocxPageLayout | null | undefined, paragraph: number): ParaAddress {
  const s = storyAt(l, paragraph);
  if (!s) return { paragraph };
  const target: DocxParaTarget = isNote(s)
    ? { kind: "note", part: s.part ?? "", note: s.note ?? "" }
    : s.kind === "textBox"
      ? { kind: "textBox", host: s.host, ordinal: s.ordinal }
      : { kind: "part", part: s.part ?? "" };
  return { paragraph: s.index, target };
}

/** The target as a trailing argument only when there is one (a body call stays as it was). */
export const targetArgs = (a: { target?: DocxParaTarget }): [] | [DocxParaTarget] => (a.target ? [a.target] : []);

/** A range of paragraph ids as a range inside one story; null when its ends are in different ones. */
export function rangeAddress(l: DocxPageLayout | null | undefined, range: DocxRange): { range: DocxRange; target?: DocxParaTarget } | null {
  if (storyKey(l, range.from) !== storyKey(l, range.to)) return null;
  const a = addressOf(l, range.from);
  if (!a.target) return { range };
  return { range: { ...range, from: a.paragraph, to: addressOf(l, range.to).paragraph }, target: a.target };
}

/** Which fragments the page shows to the pointer and the caret: in body mode the body's, the
 * text boxes' (a box before the body text it floats over) and the notes', in header/footer mode
 * only those of the headers and footers (the body is dimmed). Cached per layout, so the lists keep their identity. */
const filtered = new WeakMap<DocxPageLayout, Map<string, DocxFragmentInfo[]>>();
export function visibleFragments(l: DocxPageLayout, page: number, all: DocxFragmentInfo[], headerFooterMode: boolean): DocxFragmentInfo[] {
  if (!l.stories?.length) return headerFooterMode ? [] : all;
  const key = `${headerFooterMode ? "h" : "b"}${page}`;
  let byKey = filtered.get(l);
  if (!byKey) filtered.set(l, (byKey = new Map()));
  let out = byKey.get(key);
  if (!out) {
    const kind = (f: DocxFragmentInfo) => storyAt(l, f.paragraph);
    if (headerFooterMode) out = all.filter((f) => isHeaderFooter(kind(f)));
    else {
      const boxes = all.filter((f) => kind(f)?.kind === "textBox");
      out = [...boxes, ...all.filter((f) => !kind(f) || isNote(kind(f)))];
    }
    byKey.set(key, out);
  }
  return out;
}
