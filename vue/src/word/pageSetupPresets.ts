/**
 * Page setup presets of the Word page setup dialog. Margins in mm.
 *
 * `congVan` is the Vietnamese administrative layout of Decree 30/2020/ND-CP (Appendix I: A4
 * portrait; margins top 20-25, bottom 20-25, left 30-35, right 15-20 mm): the smallest allowed
 * values are used so the text area is the widest the decree allows.
 */
import type { DocxMarginsMm, DocxPaperName } from "./types";

export type PresetId = "normal" | "congVan" | "narrow" | "landscape";

export interface PagePreset {
  id: PresetId;
  paper: DocxPaperName;
  orientation: "portrait" | "landscape";
  marginsMm: DocxMarginsMm;
}

export const PAGE_PRESETS: PagePreset[] = [
  { id: "normal", paper: "A4", orientation: "portrait", marginsMm: { top: 25.4, right: 25.4, bottom: 25.4, left: 25.4 } },
  { id: "congVan", paper: "A4", orientation: "portrait", marginsMm: { top: 20, right: 15, bottom: 20, left: 30 } },
  { id: "narrow", paper: "A4", orientation: "portrait", marginsMm: { top: 12.7, right: 12.7, bottom: 12.7, left: 12.7 } },
  { id: "landscape", paper: "A4", orientation: "landscape", marginsMm: { top: 25.4, right: 25.4, bottom: 25.4, left: 25.4 } },
];

/** The preset a page matches (paper, orientation and margins to 0.1 mm), if any. */
export function matchPreset(paper: string, orientation: string, m: DocxMarginsMm): PresetId | null {
  const near = (a: number, b: number) => Math.abs(a - b) < 0.15;
  const hit = PAGE_PRESETS.find((p) => p.paper === paper && p.orientation === orientation && near(p.marginsMm.top, m.top) && near(p.marginsMm.right, m.right) && near(p.marginsMm.bottom, m.bottom) && near(p.marginsMm.left, m.left));
  return hit?.id ?? null;
}
