/**
 * The choices of the PDF dialog and how they map to the print overrides. Only the controls the person
 * touched become overrides, so each sheet of an "all sheets" job keeps its own page setup for
 * everything else.
 */
import { colLetters, type CellRect } from "amba-office-render";
import type { SheetPageSetup, SheetPdfSheets, SheetPrintOverrides } from "./sheetPdfPorts";

export type SheetsMode = "all" | "current" | "chosen";
export type PaperChoice = "a4" | "a3" | "letter" | "other";
export type FitChoice = "actual" | "width" | "page" | "custom";
export type MarginChoice = "normal" | "narrow" | "wide" | "other";

export interface PdfChoices {
  orientation: "portrait" | "landscape";
  paper: PaperChoice;
  fit: FitChoice;
  /** Percent, with `fit: "custom"`. */
  scale: number;
  margins: MarginChoice;
  gridLines: boolean;
  headings: boolean;
  /** `null` keeps the file's print area; "" clears it. */
  printArea: string | null;
  /** `null` keeps the file's title rows; "" clears them. */
  titleRows: string | null;
}

export type ChoiceKey = keyof PdfChoices;

export const PAPER_CODES: Record<Exclude<PaperChoice, "other">, number> = { a4: 9, a3: 8, letter: 1 };

/** The usual margin presets, inches: left, right, top, bottom, header, footer. */
export const MARGIN_PRESETS: Record<Exclude<MarginChoice, "other">, [number, number, number, number, number, number]> = {
  normal: [0.7, 0.7, 0.75, 0.75, 0.3, 0.3],
  narrow: [0.25, 0.25, 0.75, 0.75, 0.3, 0.3],
  wide: [1, 1, 1, 1, 0.5, 0.5],
};

const near = (a: number, b: number) => Math.abs(a - b) < 0.01;

/** The dialog's starting choices: what the sheet's own page setup says. */
export function choicesOf(s: SheetPageSetup): PdfChoices {
  const code = s.paperSize ?? 9;
  const paper = (Object.keys(PAPER_CODES) as Array<keyof typeof PAPER_CODES>).find((k) => PAPER_CODES[k] === code) ?? "other";
  const m = s.margins;
  const list = [m.left, m.right, m.top, m.bottom, m.header, m.footer];
  const margins = (Object.keys(MARGIN_PRESETS) as Array<keyof typeof MARGIN_PRESETS>).find((k) => MARGIN_PRESETS[k].every((v, i) => near(v, list[i]))) ?? "other";
  let fit: FitChoice = s.scale === 100 ? "actual" : "custom";
  if (s.fitToPage) fit = s.fitToWidth === 1 && s.fitToHeight === 1 ? "page" : s.fitToWidth === 1 && s.fitToHeight === 0 ? "width" : "custom";
  return { orientation: s.orientation, paper, fit, scale: s.scale, margins, gridLines: s.gridLines, headings: s.headings, printArea: null, titleRows: null };
}

/** The overrides of the touched choices. */
export function overridesOf(c: PdfChoices, touched: ReadonlySet<ChoiceKey>): SheetPrintOverrides {
  const o: SheetPrintOverrides = {};
  if (touched.has("orientation")) o.orientation = c.orientation;
  if (touched.has("paper") && c.paper !== "other") o.paperSize = PAPER_CODES[c.paper];
  if (touched.has("fit") || touched.has("scale")) {
    if (c.fit === "actual") o.scale = 100;
    else if (c.fit === "width") Object.assign(o, { fitToWidth: 1, fitToHeight: 0 });
    else if (c.fit === "page") Object.assign(o, { fitToWidth: 1, fitToHeight: 1 });
    else o.scale = Math.min(400, Math.max(10, Math.round(c.scale) || 100));
  }
  if (touched.has("margins") && c.margins !== "other") o.margins = [...MARGIN_PRESETS[c.margins]];
  if (touched.has("gridLines")) o.gridLines = c.gridLines;
  if (touched.has("headings")) o.headings = c.headings;
  if (c.printArea !== null) o.printArea = c.printArea;
  if (c.titleRows !== null) o.titleRows = c.titleRows;
  return o;
}

/** The sheets a job prints. */
export function sheetsOf(mode: SheetsMode, current: string, chosen: string[]): SheetPdfSheets {
  if (mode === "all") return { kind: "all" };
  return { kind: "named", names: mode === "current" ? [current] : chosen };
}

/** `A1:D20` of a selection. */
export function areaOf(r: CellRect): string {
  const a = `${colLetters(r.firstCol + 1)}${r.firstRow + 1}`;
  const b = `${colLetters(r.lastCol + 1)}${r.lastRow + 1}`;
  return a === b ? a : `${a}:${b}`;
}

/** `1:3`: the selection's rows. */
export function rowsOf(r: CellRect): string {
  return `${r.firstRow + 1}:${r.lastRow + 1}`;
}
