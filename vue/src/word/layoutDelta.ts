/**
 * Layout updates of the Word page view (incremental layout): the host sends the pages that
 * changed since the layout the viewer holds (`docx_page_layout_update`), and `applyLayoutUpdate` rebuilds the full
 * layout from it exactly as the host's `patch` does. While only the first pages of an opened
 * file are laid out, `withPlaceholders` stands the rest in with pages of the last page's size
 * so the scroll height is about right.
 */
import type { DocxFragmentInfo, DocxLayoutUpdate, DocxPageLayout } from "./types";

/** The layout `old` becomes with `u` (the same object the host's full layout would be). */
export function applyLayoutUpdate(old: DocxPageLayout, u: DocxLayoutUpdate): DocxPageLayout {
  if (u.kind === "full") return u.layout;
  const n = u.layout.pageCount;
  const changed = new Map<number, number>(u.changed.map((p, i) => [p, i]));
  const out: DocxPageLayout = { ...u.layout };
  for (const name of u.same) (out as unknown as Record<string, unknown>)[name] = old[name];
  out.pages = Array.from({ length: n }, (_, i) => {
    const k = changed.get(i);
    return k !== undefined ? u.pages[k] : old.pages[i];
  });
  const base = u.layout.storyBase ?? Number.MAX_SAFE_INTEGER;
  const kept = old.fragments.filter((f) => f.page < n && !changed.has(f.page));
  const story = (f: DocxFragmentInfo) => (f.paragraph >= base ? 1 : 0);
  // Stable sort: fragments of one page keep their order (kept and changed pages are disjoint).
  out.fragments = [...kept, ...u.fragments].sort((a, b) => story(a) - story(b) || a.page - b.page);
  return out;
}

/** A first-pages layout padded to its estimated page count with placeholder pages. */
export function withPlaceholders(l: DocxPageLayout): DocxPageLayout {
  const est = l.partial?.estimate ?? 0;
  const last = l.pages[l.pages.length - 1];
  if (!last || est <= l.pageCount) return l;
  const pad = Array.from({ length: est - l.pageCount }, () => ({ ...last, label: "" }));
  return { ...l, pageCount: est, pages: [...l.pages, ...pad] };
}
