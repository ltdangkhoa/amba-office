/** The text lines Rust sends with each page, held for one layout, and what the layout is asked about by. */
import type { DocxComment, DocxFragmentInfo, DocxPageLayout } from "./types";
import type { LayoutChange } from "./textLines";

/** What a layout is asked about by: its own name, or its version where it came without one. */
export const nameOf = (l: DocxPageLayout) => l.seen || l.fileVersion;

/** What the held lines make of a new layout; `relinked` pages look the same but link to others. */
export function layoutChange(l: DocxPageLayout, delta: { baseVersion: string; changed: readonly number[]; relinked?: readonly number[] } | null): LayoutChange {
  const layout = { generation: l.generation ?? 0, fileVersion: l.fileVersion, seen: nameOf(l), pageCount: l.pageCount };
  return delta ? { kind: "delta", baseVersion: delta.baseVersion, changed: delta.changed, relinked: delta.relinked ?? [], layout } : { kind: "full", layout };
}

const fragmentAsWritten = (f: DocxFragmentInfo): DocxFragmentInfo => {
  if (!f.textRange) return f;
  const [start, end] = f.textRange;
  return { ...f, start, end, text: f.ownText ?? f.text, ...(f.objects ? { objects: f.objects.map((o) => ({ ...o, at: o.textAt ?? o.at })) } : {}) };
};
const commentAsWritten = (c: DocxComment): DocxComment => ({ ...c, start: c.textStart ?? c.start, end: c.textEnd ?? c.end });

/**
 * The layout with every offset and text as the lines and the edits count them: the characters of the
 * file. The layout itself counts what the page shows (capitals, the numbers of fields).
 */
export function countedAsWritten(l: DocxPageLayout): DocxPageLayout {
  return {
    ...l,
    fragments: l.fragments.map(fragmentAsWritten),
    ...(l.textBreaks ? { breaks: l.textBreaks } : {}),
    ...(l.revisions ? { revisions: l.revisions.map((r) => (r.textRange ? { ...r, start: r.textRange[0], end: r.textRange[1] } : r)) } : {}),
    ...(l.comments ? { comments: l.comments.map(commentAsWritten) } : {}),
  };
}
