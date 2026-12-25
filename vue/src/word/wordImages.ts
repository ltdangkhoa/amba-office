/**
 * The inline pictures drawn on a Word page: every image item of the page's
 * display list that is an inline picture of a paragraph's fragment (`objects`), with the
 * paragraph it belongs to and which of its inline pictures it is (their order in its text).
 * The host addresses a picture by that pair (`docx_resize_image`, `docx_remove_image`), and
 * counts inline pictures only: a floating picture drawn over a paragraph's lines is not one
 * of them, so it is left out (it took the index of the inline picture beside it).
 */
import type { DisplayList, Rect } from "amba-office-render";
import type { DocxFragmentInfo } from "./types";

export interface WordPicture {
  page: number;
  paragraph: number;
  /** Position among the paragraph's pictures, from 0. */
  index: number;
  /** Page points. */
  rect: Rect;
}

/** Smallest width a picture is resized to by the handles, points. */
export const MIN_PICTURE_PT = 24;

export function picturesOnPage(list: DisplayList | null | undefined, frags: DocxFragmentInfo[], page: number): WordPicture[] {
  if (!list) return [];
  const found: Array<{ paragraph: number; at: number; rect: Rect }> = [];
  for (const it of list.items) {
    if (it.kind !== "image") continue;
    const r = it.dest;
    const cy = r.y + r.h / 2;
    for (const f of frags) {
      if (cy < f.rect.y || cy > f.rect.y + f.rect.h) continue;
      const o = f.objects?.find((ob) => Math.abs(ob.x0 - r.x) < 1 && Math.abs(ob.x1 - (r.x + r.w)) < 1);
      if (o) {
        found.push({ paragraph: f.paragraph, at: o.at, rect: r });
        break;
      }
    }
  }
  found.sort((a, b) => a.paragraph - b.paragraph || a.at - b.at);
  const next = new Map<number, number>();
  return found.map((p) => {
    const index = next.get(p.paragraph) ?? 0;
    next.set(p.paragraph, index + 1);
    return { page, paragraph: p.paragraph, index, rect: p.rect };
  });
}

/** The topmost picture holding the page point (x, y). */
export function pictureAt(pictures: WordPicture[], x: number, y: number): WordPicture | null {
  for (let i = pictures.length - 1; i >= 0; i--) {
    const r = pictures[i].rect;
    if (x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h) return pictures[i];
  }
  return null;
}

/** The share of an inline picture's width, at either side, where a press places the caret
 * (before the picture on the left, after it on the right) instead of selecting it. */
export const CARET_EDGE = 0.25;

/** Whether page x is in an edge band of `pic` and `pic` is an inline picture (a character of
 * its paragraph, listed in its fragment's `objects`): a caret place, not a selection. */
export function atCaretEdge(pic: WordPicture, frags: DocxFragmentInfo[], x: number): boolean {
  const r = pic.rect;
  const inline = frags.some((f) => f.paragraph === pic.paragraph && f.objects?.some((o) => Math.abs(o.x0 - r.x) < 1 && Math.abs(o.x1 - (r.x + r.w)) < 1));
  const band = r.w * CARET_EDGE;
  return inline && (x < r.x + band || x > r.x + r.w - band);
}

export type Corner = "nw" | "ne" | "sw" | "se";

/** The box of `rect` dragged by `corner` to `width` points wide, the ratio kept and the opposite corner fixed. */
export function resizedBox(rect: Rect, corner: Corner, width: number): Rect {
  const w = Math.max(MIN_PICTURE_PT, width);
  const h = (w * rect.h) / rect.w;
  return { x: corner.endsWith("w") ? rect.x + rect.w - w : rect.x, y: corner.startsWith("n") ? rect.y + rect.h - h : rect.y, w, h };
}

/** The width the pointer at page x `px` gives a picture dragged by `corner`. */
export function widthAtPointer(rect: Rect, corner: Corner, px: number): number {
  return Math.max(MIN_PICTURE_PT, corner.endsWith("e") ? px - rect.x : rect.x + rect.w - px);
}

/** The first image file of a paste or a drop (clipboard files, then file items), or null. */
export function imageFileOf(data: DataTransfer | null | undefined): File | null {
  if (!data) return null;
  for (const f of Array.from(data.files ?? [])) if (/^image\//i.test(f.type)) return f;
  for (const it of Array.from(data.items ?? [])) {
    if (it.kind === "file" && /^image\//i.test(it.type)) return it.getAsFile();
  }
  return null;
}
