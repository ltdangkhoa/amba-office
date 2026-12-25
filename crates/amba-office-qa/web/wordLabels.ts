/**
 * List labels as the Word page view paints them: the bullet or number drawn before
 * a paragraph's first line, read from the viewer's page text, and whether the typed-text patch
 * keeps a label visible until the new layout is painted.
 */
import type { WordProbe } from "amba-office-vue/word";
import { wordView } from "./word";

export interface LabelBox {
  text: string;
  page: number;
  x0: number;
  /** Where the item's text starts. */
  x1: number;
}

type Lines = ReturnType<WordProbe["lines"]>;

/**
 * The label painted before paragraph `i` (null outside a list or when it is not painted).
 * `linesOf`: the lines of a page, when the caller has read them already.
 */
export function labelBox(i: number, linesOf: (page: number) => Lines = wordView().probe.lines): LabelBox | null {
  const pages = wordView().layout.value?.pages.length ?? 0;
  for (let page = 0; page < pages; page++) {
    const lines = linesOf(page) ?? [];
    const first = lines.find((l) => l.paragraph === i);
    if (!first) continue;
    const text = first.label.replace(/\s+/g, "");
    return first.labelBox && text ? { text, page, ...first.labelBox } : null;
  }
  return null;
}

/** Whether paragraph `i` is drawn, and without a label: not true of one that is on no drawn page. */
export function drawnWithoutLabel(i: number): boolean {
  const pages = wordView().layout.value?.pages.length ?? 0;
  const drawn = Array.from({ length: pages }, (_, page) => page).some((page) => wordView().probe.lines(page)?.some((l) => l.paragraph === i));
  return drawn && !labelBox(i);
}

/** The lines of a page as a reader sees them: a list item with its label in front. */
export const linesWithLabels = (page: number): string[] => (wordView().probe.lines(page) ?? []).map((l) => (l.label ? `${l.label} ${l.text}` : l.text).normalize("NFC"));

/** The labels of every paragraph of the layout, "" for a paragraph without one. */
export function allLabels(): string[] {
  const n = wordView().layout.value?.paragraphCount ?? 0;
  const read = new Map<number, Lines>();
  const linesOf = (page: number) => {
    if (!read.has(page)) read.set(page, wordView().probe.lines(page));
    return read.get(page)!;
  };
  return Array.from({ length: n }, (_, i) => labelBox(i, linesOf)?.text ?? "");
}

/**
 * Whether `label` is visible now, while typed text waits for its layout: outside the patch's white
 * cover, or drawn again by the patch. null: no patch is drawn, so there is nothing to judge.
 */
export function patchKeeps(label: LabelBox): boolean | null {
  const svg = wordView().el.querySelector<SVGSVGElement>('svg[data-patch="true"]');
  if (!svg) return null;
  const cover = Number(svg.querySelector("rect[data-cover]")?.getAttribute("x") ?? NaN);
  if (cover >= label.x1 - 0.5) return true;
  return Array.from(svg.querySelectorAll("text")).some((t) => Math.abs(Number(t.getAttribute("x")) - label.x0) < 0.5 && t.textContent === label.text);
}
